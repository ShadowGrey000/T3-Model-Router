use crate::engine;
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub fn root(arg: Option<&str>) -> Result<PathBuf> {
    if let Some(path) = arg {
        return Ok(std::path::absolute(path)?);
    }
    let exe = std::env::current_exe()?;
    for p in exe.ancestors().skip(1).take(5) {
        if p.join("bindings.local.json").exists() {
            return Ok(p.to_owned());
        }
    }
    Ok(std::env::current_dir()?)
}
pub fn s(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
pub fn rows(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
const REQUESTS: &str = "requests.local.json";
/// Whether finished requests and results are saved for History.
pub fn keeps_history(b: &V) -> bool {
    b["KeepHistory"] != false
}
/// The user's own words for a saved request, also when the AI improved them.
pub fn prompt(m: &V) -> &V {
    if m["OriginalPrompt"].is_string() { &m["OriginalPrompt"] } else { &m["Objective"] }
}
/// The prompt, its steps and what each run reported.
fn summary(m: &V) -> V {
    let tasks: Vec<_> = rows(&m["Tasks"])
        .iter()
        .map(|t| {
            json!({"kind":t["Kind"],"goal":t["Goal"],"state":t["State"],"ranOn":t["RanOn"],
                "tokens":t["ReportedTokens"],"handoff":t["Handoff"],"receipt":t["Receipt"]})
        })
        .collect();
    let improved = if m["OriginalPrompt"].is_string() { m["Objective"].clone() } else { V::Null };
    json!({"at":m["PlannedAt"],"workspace":s(&m["WorkspaceKey"]),"objective":prompt(m),"improved":improved,
        "mode":m["RoutingMode"].as_str().unwrap_or("Mission"),"profile":m["MissionProfile"],"tasks":tasks})
}
fn plain(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    m.file_attributes() & 0x400 == 0,
                    "Linked path refused: {}",
                    p.display()
                );
            }
            ensure!(!m.is_symlink(), "Linked path refused");
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
pub fn read(p: &Path) -> Result<V> {
    plain(p)?;
    ensure!(
        p.metadata()
            .with_context(|| format!("Cannot open {}", p.display()))?
            .len()
            < 1024 * 1024,
        "Oversized file"
    );
    let bytes = fs::read_to_string(p)?;
    serde_json::from_str(bytes.trim_start_matches('\u{feff}'))
        .with_context(|| format!("Invalid JSON in {}", p.display()))
}
pub fn atomic(p: &Path, val: &V) -> Result<()> {
    plain(p)?;
    let data = serde_json::to_vec_pretty(val)?;
    ensure!(
        data.len() + 1 < 1024 * 1024,
        "File exceeds router size limit"
    );
    let mut tmp = tempfile::NamedTempFile::new_in(p.parent().context("Missing parent")?)?;
    tmp.write_all(&data)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    // Windows refuses to replace a file while another program has it open. The app
    // reads these files often, so wait for it instead of failing the call.
    let mut tries = 0;
    loop {
        match tmp.persist(p) {
            Err(e) if tries < 40 && e.error.kind() == std::io::ErrorKind::PermissionDenied => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
                tmp = e.file;
            }
            done => return done.map(|_| ()).map_err(Into::into),
        }
    }
}
fn lock(p: &Path) -> Result<File> {
    plain(p)?;
    let mut opts = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    let f = opts
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p)
        .context("Router busy. Wait for the current operation to finish.")?;
    #[cfg(not(windows))]
    f.try_lock()?;
    Ok(f)
}
#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
    pub key: String,
    pub file: PathBuf,
    lock: PathBuf,
}
impl Store {
    pub fn new(root: &Path, workspace: &str) -> Result<Self> {
        let mut key = workspace.trim().trim_matches('"').to_owned();
        ensure!(
            !key.contains('\0') && key.chars().count() <= 500,
            "Invalid workspace"
        );
        if Path::new(&key).is_absolute() {
            key = std::path::absolute(&key)?
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .into();
        }
        let root = root.to_path_buf();
        if key.is_empty()
            || key.to_lowercase()
                == root
                    .to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_lowercase()
        {
            return Ok(Self {
                file: root.join("mission.local.json"),
                lock: root.join(".router.lock"),
                key: String::new(),
                root,
            });
        }
        let low = key.to_lowercase();
        let leaf = low.rsplit(['\\', '/']).next().unwrap_or("");
        let mut slug = leaf
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        if slug.is_empty() {
            slug = "project".into();
        }
        slug.truncate(28);
        let tag = format!(
            "{}-{:.12}",
            slug.trim_end_matches('-'),
            format!("{:x}", Sha256::digest(low.as_bytes()))
        );
        let dir = root.join("missions");
        plain(&dir)?;
        fs::create_dir_all(&dir)?;
        Ok(Self {
            root,
            key,
            file: dir.join(format!("{tag}.json")),
            lock: dir.join(format!("{tag}.lock")),
        })
    }
    pub(crate) fn project(&self) -> crate::project::Project {
        crate::project::Project::scan(if self.key.is_empty() {
            &self.root
        } else {
            Path::new(&self.key)
        })
    }
    pub fn acquire(&self) -> Result<File> {
        lock(&self.lock)
    }
    pub fn config(&self) -> Result<(V, V)> {
        let mut b = read(&self.root.join("bindings.local.json"))?;
        crate::claude::upgrade_all(&mut b);
        let r = read(&self.root.join("routes.json"))?;
        engine::validate(&b, &r)?;
        Ok((b, r))
    }
    pub fn mission(&self) -> Result<V> {
        if self.file.try_exists()? {
            read(&self.file)
        } else {
            Ok(V::Null)
        }
    }
    pub fn save(&self, m: &V) -> Result<()> {
        atomic(&self.file, m)
    }
    pub fn settings(&self, old: &(V, V), b: &V, r: &V) -> Result<()> {
        self.settings_for_mission(old, b, r, None)
    }
    pub fn settings_for_mission(
        &self,
        old: &(V, V),
        b: &V,
        r: &V,
        expected: Option<&V>,
    ) -> Result<()> {
        let _workspace = if expected.is_some() && !self.key.is_empty() {
            Some(self.acquire()?)
        } else {
            None
        };
        let _l = lock(&self.root.join(".router.lock"))?;
        ensure!(
            &self.config()? == old,
            "Settings changed elsewhere. Reload before editing."
        );
        engine::validate(b, r)?;
        // Validate edited script assignments before saving. Switching to an existing
        // script must remain possible so stale account assignments can be repaired.
        let name = crate::mission_profiles::Kind::Mission.active(b);
        if let Some(steps) = crate::mission_profiles::steps(b)
            && name == crate::mission_profiles::Kind::Mission.active(&old.0)
            && Some(steps) != crate::mission_profiles::steps(&old.0)
        {
            engine::call(
                "router_plan",
                &json!({"routingMode":"Mission", "mission":"Check script assignments", "aiRouting":false}),
                &mut b.clone(),
                r,
                &mut V::Null,
            )?;
        }
        let mut next = None;
        if let Some(expected) = expected.filter(|m| !m.is_null()) {
            let mut m = self.mission()?;
            ensure!(
                m == *expected,
                "Mission changed. Reload before switching workflows."
            );
            if engine::update_workflow(old, b, r, &mut m, &self.key)? {
                next = Some(m);
            }
        }
        let bp = self.root.join("bindings.local.json");
        if b != &old.0 {
            atomic(&bp, b)?;
        }
        if r != &old.1
            && let Err(e) = atomic(&self.root.join("routes.json"), r)
        {
            if b != &old.0 {
                atomic(&bp, &old.0)?;
            }
            return Err(e);
        }
        if let Some(m) = next
            && let Err(e) = self.save(&m)
        {
            if r != &old.1 {
                atomic(&self.root.join("routes.json"), &old.1)?;
            }
            if b != &old.0 {
                atomic(&bp, &old.0)?;
            }
            return Err(e);
        }
        Ok(())
    }
    /// Read T3's limits now, and drop limits that have reset from the saved request.
    pub fn sync_limits(&self) -> Result<()> {
        let _guard = self.acquire()?;
        let _global = if self.key.is_empty() {
            None
        } else {
            Some(lock(&self.root.join(".router.lock"))?)
        };
        let (b, _) = self.config()?;
        let Some(blocked) = crate::availability::snapshot(&self.root, &b)? else {
            return Ok(());
        };
        let mut m = self.mission()?;
        if m.is_object() && crate::availability::sync(&mut m, &blocked) {
            self.save(&m)?;
        }
        Ok(())
    }
    // The live runner already owns the workspace lock during a send.
    pub(crate) fn planning_limit(&self,b:&V,m:&mut V,alias:&str) -> Result<()> {
        let _global = if self.key.is_empty() {None} else {Some(lock(&self.root.join(".router.lock"))?)};
        crate::availability::confirm(&self.root,b,m,alias)
    }

    pub fn call(&self, name: &str, a: V) -> Result<V> {
        let _guard = self.acquire()?;
        self.locked(name, a, None)
    }
    pub fn edit(&self, expected: &V, name: &str, a: V) -> Result<V> {
        let _guard = self.acquire()?;
        ensure!(
            self.mission()? == *expected,
            "This mission changed. Check the latest steps before retrying."
        );
        self.locked(name, a, Some(expected.clone()))
    }
    pub(crate) fn locked(&self, name: &str, mut a: V, state: Option<V>) -> Result<V> {
        ensure!(a.is_object(), "Expected an argument object");
        a["workspace"] = json!(self.key);
        let _global = if !self.key.is_empty() {
            Some(lock(&self.root.join(".router.lock"))?)
        } else {
            None
        };
        let result = self.run(name, &a, state);
        // The Live view follows this. A failed write never fails the call.
        crate::activity::record(self, name, &a, &result);
        result
    }
    /// The caller holds the workspace lock and the root lock.
    fn run(&self, name: &str, a: &V, state: Option<V>) -> Result<V> {
        let (mut b, r) = self.config()?;
        ensure!(
            name != "router_mode"
                || a.get("profileOverrides").is_none()
                || b.get("MissionProfiles").is_none(),
            "Edit mission profiles in the T3 Model Router desktop app."
        );
        let bp = self.root.join("bindings.local.json");
        let orig = b.clone();
        let mut m = if let Some(state) = state {
            state
        } else if matches!(name, "router_mode" | "router_accounts" | "router_thinking") {
            V::Null
        } else {
            self.mission()?
        };
        let before = m.clone();
        let project =
            matches!(name, "router_plan" | "router_record_result").then(|| self.project());
        let blocked = if matches!(name, "router_plan" | "router_next_dispatch" | "router_thinking") {
            crate::availability::snapshot(&self.root, &b)?
        } else {
            None
        };
        let mut result = engine::call_available(name, a, &mut b, &r, &mut m, project, blocked.as_deref())?;
        if result["action"] == "choose_routes" {
            // Added after the revision, so a new reading never makes a choice stale.
            let left = crate::availability::left(&self.root, &b);
            for account in result["accounts"].as_array_mut().into_iter().flatten() {
                if let Some(n) = left.get(s(&account["account"])) {
                    account["quotaLeftPercent"] = json!(n.round() as i64);
                }
            }
        }
        if name == "router_record_result" && s(&a["outcome"]).eq_ignore_ascii_case("limit") {
            crate::availability::confirm(&self.root, &b, &mut m, s(&a["account"]))?;
        }
        if name == "router_policy" && a["clearLimited"] == true {
            crate::availability::clear(&self.root, &b, &before)?;
        }
        if b != orig {
            engine::validate(&b, &r)?;
            atomic(&bp, &b)?;
        }
        // A request made while history is off must stay out of the archive
        // even if saving is on again by the time the next prompt arrives.
        if !keeps_history(&b) && m.is_object() && m != before {
            m["NoHistory"] = json!(true);
        }
        if m != before {
            m["WorkspaceKey"] = json!(self.key);
            if name == "router_plan" {
                m["PlannedAt"] = json!(chrono::Local::now().to_rfc3339());
                if keeps_history(&b) && before["NoHistory"] != true {
                    self.archive(&before, &m);
                }
            }
            if let Err(e) = self.save(&m) {
                if b != orig {
                    atomic(&bp, &orig)?;
                }
                return Err(e);
            }
        }
        if name == "router_record_result" && keeps_history(&b) && m["NoHistory"] != true {
            self.log_result(a, &result);
        }
        Ok(result)
    }
    /// Keep a replaced request for History. A repeated plan of the same prompt
    /// that never ran is not a separate request.
    fn archive(&self, old: &V, new: &V) {
        let ran = rows(&old["Tasks"])
            .iter()
            .any(|t| t["Attempted"] == true || matches!(s(&t["State"]), "Done" | "Review"));
        if old.is_null() || !ran && prompt(old) == prompt(new) {
            return;
        }
        let path = self.root.join("missions").join(REQUESTS);
        let log = || -> Result<()> {
            fs::create_dir_all(self.root.join("missions"))?;
            let mut list = if path.exists() { read(&path)? } else { json!([]) };
            let entries = list.as_array_mut().context("Invalid request history")?;
            entries.push(summary(old));
            entries.drain(..entries.len().saturating_sub(50));
            // Long prompts can reach the shared file size limit before 50 entries.
            while entries.len() > 1 && serde_json::to_vec_pretty(entries)?.len() > 900_000 {
                entries.remove(0);
            }
            atomic(&path, &list)
        };
        if let Err(e) = log() {
            eprintln!("Request history unavailable: {e}");
        }
    }
    /// Past requests for every project, newest first, plus the latest saved
    /// request of each project other than this one.
    pub fn requests(&self) -> Vec<V> {
        let folder = self.root.join("missions");
        let mut list = read(&folder.join(REQUESTS))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let mut files = vec![self.root.join("mission.local.json")];
        files.extend(
            fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json")),
        );
        for path in files.iter().filter(|p| **p != self.file) {
            let Ok(saved) = read(path) else { continue };
            if !saved["Tasks"].is_array() || saved["NoHistory"] == true {
                continue;
            }
            let mut entry = summary(&saved);
            if entry["at"].is_null()
                && let Ok(time) = path.metadata().and_then(|m| m.modified())
            {
                entry["at"] = json!(chrono::DateTime::<chrono::Local>::from(time).to_rfc3339());
            }
            list.push(entry);
        }
        let time = |v: &V| chrono::DateTime::parse_from_rfc3339(s(&v["at"])).ok();
        list.sort_by_key(|v| std::cmp::Reverse(time(v)));
        list
    }
    /// How many replaced requests are saved.
    pub fn past_requests(&self) -> usize {
        read(&self.root.join("missions").join(REQUESTS)).map_or(0, |v| rows(&v).len())
    }
    /// Delete past requests and results. Each project keeps its latest request.
    pub fn clear_history(&self) -> Result<()> {
        let _l = lock(&self.root.join(".router.lock"))?;
        for name in [REQUESTS, "history.local.json"] {
            let path = self.root.join("missions").join(name);
            plain(&path)?;
            match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => (),
            }
        }
        Ok(())
    }
    fn log_result(&self, a: &V, result: &V) {
        let path = self.root.join("missions").join("history.local.json");
        let log = || -> Result<()> {
            plain(path.parent().unwrap())?;
            fs::create_dir_all(path.parent().unwrap())?;
            let mut history = if path.exists() {
                read(&path)?
            } else {
                json!([])
            };
            let entries = history.as_array_mut().context("Invalid event history")?;
            entries.push(json!({"at":chrono::Local::now().to_rfc3339(),"workspace":self.key,"step":a["step"],"account":a["account"],"outcome":a["outcome"],"action":result["action"],"next":result["nextAccount"],"tokens":result["recordedTokens"],"estimatedTokens":result["estimatedTokens"],"reportedTokens":result["reportedTokens"]}));
            entries.drain(..entries.len().saturating_sub(500));
            atomic(&path, &history)
        };
        if let Err(e) = log() {
            eprintln!("History unavailable: {e}");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_path() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path(), r"C:\Example\rust").unwrap();
        assert_eq!(st.file.file_name().unwrap(), "rust-d20c9d3cd43d.json");
    }
    #[test]
    fn saving_off_keeps_only_the_current_request() {
        let d = tempfile::tempdir().unwrap();
        let mut b: V = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
        b["AccountOrder"] = json!(["personal"]);
        atomic(&d.path().join("bindings.local.json"), &b).unwrap();
        fs::write(d.path().join("routes.json"), include_str!("../../routes.json")).unwrap();
        let st = Store::new(d.path(), "").unwrap();
        let request = |text: &str| {
            st.call("router_plan", json!({"mission":text,"routingMode":"Prompt"})).unwrap();
            let run = st.call("router_next_dispatch", json!({})).unwrap();
            let result = json!({"step":1,"outcome":"done","account":run["account"],"handoff":text});
            st.call("router_record_result", result).unwrap();
        };
        let saved = || {
            let files = fs::read_dir(d.path().join("missions")).unwrap().flatten();
            let text: String = files.map(|f| fs::read_to_string(f.path()).unwrap()).collect();
            text + &fs::read_to_string(&st.file).unwrap()
        };
        st.call("router_mode", json!({"keepHistory":false})).unwrap();
        request("Explain the first");
        request("Explain the second");
        assert!(!saved().contains("first") && saved().contains("second"));
        assert_eq!((st.past_requests(), st.requests().len()), (0, 0));
        st.call("router_mode", json!({"keepHistory":true})).unwrap();
        let other = Store::new(d.path(), "other").unwrap();
        assert!(other.requests().is_empty());
        request("Explain the third");
        assert!(!saved().contains("second"));
        assert_eq!(st.past_requests(), 0);
        assert_eq!(other.requests().len(), 1);
        request("Explain the fourth");
        assert!(saved().contains("third"));
        assert_eq!(st.past_requests(), 1);
        st.clear_history().unwrap();
        assert!(!saved().contains("third") && saved().contains("fourth"));
    }
    #[test]
    fn a_write_waits_for_a_reader() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.json");
        atomic(&p, &json!(1)).unwrap();
        let open = File::open(&p).unwrap();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            drop(open);
        });
        atomic(&p, &json!(2)).unwrap();
        reader.join().unwrap();
        assert_eq!(read(&p).unwrap(), json!(2));
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
    #[test]
    fn exclusive_and_atomic() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path(), "").unwrap();
        let _l = st.acquire().unwrap();
        assert!(st.acquire().is_err());
        st.save(&json!({"v":1})).unwrap();
        st.save(&json!({"v":2})).unwrap();
        assert_eq!(st.mission().unwrap()["v"], 2);
    }
}
