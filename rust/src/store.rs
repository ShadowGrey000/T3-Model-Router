use crate::{activity::{self, ActivityStore, EventSource, IdentitySource, RequestId, RequestRecord, RouterUpdate, Scope}, engine};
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
pub(crate) fn plain(p: &Path) -> Result<()> {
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
    read_with_limit(p, 1024 * 1024)
}
pub(crate) fn read_with_limit(p: &Path, limit: usize) -> Result<V> {
    plain(p)?;
    ensure!(
        p.metadata()
            .with_context(|| format!("Cannot open {}", p.display()))?
            .len()
            < limit as u64,
        "Oversized file"
    );
    let bytes = fs::read_to_string(p)?;
    serde_json::from_str(bytes.trim_start_matches('\u{feff}'))
        .with_context(|| format!("Invalid JSON in {}", p.display()))
}
pub fn atomic(p: &Path, val: &V) -> Result<()> {
    atomic_with_limit(p, val, 1024 * 1024)
}
pub(crate) fn atomic_with_limit(p: &Path, val: &V, limit: usize) -> Result<()> {
    plain(p)?;
    let data = serde_json::to_vec_pretty(val)?;
    ensure!(
        data.len() + 1 < limit,
        "File exceeds router size limit"
    );
    let parent = p.parent().context("Missing parent")?;
    // Replacing a file fails past 260 characters unless Windows gets the extended form
    // of the path, which canonicalize returns. Records add about 175 to the root.
    let long = (p.as_os_str().len() > 200)
        .then(|| parent.canonicalize().ok())
        .flatten();
    let parent = long.as_deref().unwrap_or(parent);
    let p = &parent.join(p.file_name().context("Missing file name")?);
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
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
fn open_lock(p: &Path) -> Result<File> {
    plain(p)?;
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p)?)
}
fn lock(p: &Path) -> Result<File> {
    let file = open_lock(p)?;
    file.try_lock().context("Router busy. Wait for the current operation to finish.")?;
    Ok(file)
}
pub(crate) fn wait_lock(p: &Path) -> Result<File> {
    let file = open_lock(p)?;
    file.lock().context("Cannot acquire router transaction lock")?;
    Ok(file)
}
#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
    pub key: String,
    pub file: PathBuf,
    lock: PathBuf,
    scope: Scope,
    bound_request: Option<RequestId>,
    desktop_submission: bool,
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
                lock: root.join(".mission.lock"),
                key: String::new(),
                root,
                scope: Scope::default(),
                bound_request: None,
                desktop_submission: false,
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
        let scope = Scope { workspace: key.clone(), ..Scope::default() };
        Ok(Self {
            root,
            key,
            file: dir.join(format!("{tag}.json")),
            lock: dir.join(format!("{tag}.lock")),
            scope,
            bound_request: None,
            desktop_submission: false,
        })
    }
    /// Isolate the desktop plan without replacing the real workspace key.
    pub(crate) fn for_thread(mut self, environment: &str, thread: &str) -> Result<Self> {
        self = self.with_t3_scope(Some(environment), None, thread)?;
        self.desktop_submission = true;
        Ok(self)
    }
    /// Scope a tool caller by metadata supplied by the T3 runtime.
    pub fn with_t3_scope(mut self, environment: Option<&str>, project: Option<&str>, thread: &str) -> Result<Self> {
        let environment = environment.filter(|x| activity::valid_external_id(x));
        let project = project.filter(|x| activity::valid_external_id(x));
        ensure!(activity::valid_external_id(thread), "Invalid T3 thread ID");
        let environment_key = environment.unwrap_or("");
        let tag = format!("{:x}", Sha256::digest(format!("{environment_key}\0{thread}")));
        let folder = self.root.join("missions");
        plain(&folder)?;
        fs::create_dir_all(&folder)?;
        self.file = folder.join(format!("chat-{tag}.json"));
        self.lock = folder.join(format!("chat-{tag}.lock"));
        self.scope.environment_id = environment.map(str::to_owned);
        self.scope.project_id = project.map(str::to_owned);
        self.scope.thread_id = Some(thread.into());
        self.scope.identity_source = IdentitySource::TrustedT3;
        Ok(self)
    }
    pub(crate) fn with_project(mut self, project: Option<&str>) -> Self {
        self.scope.project_id = project.filter(|id| activity::valid_external_id(id)).map(str::to_owned);
        self
    }
    pub fn for_request(mut self, id: RequestId) -> Self {
        self.bound_request = Some(id);
        self
    }
    fn activity(&self) -> ActivityStore {
        ActivityStore::new(&self.root)
    }
    fn request_id(&self) -> Result<Option<RequestId>> {
        if let Some(id) = &self.bound_request {
            return Ok(Some(id.clone()));
        }
        let pointer = self.activity().scope_pointer(&self.file)?;
        if pointer.try_exists()? {
            let value = read(&pointer)?;
            ensure!(value["version"] == 2, "Unsupported mission scope pointer");
            Ok(Some(s(&value["requestId"]).parse()?))
        } else {
            Ok(None)
        }
    }
    fn point_to(&self, id: &RequestId) -> Result<()> {
        if self.bound_request.is_none() {
            let activity = self.activity();
            activity.folder("scopes")?;
            atomic(&activity.scope_pointer(&self.file)?, &json!({"version":2,"requestId":id}))?;
        }
        Ok(())
    }
    fn checked_request(&self, id: &RequestId) -> Result<Option<RequestRecord>> {
        let record = self.activity().request(id)?;
        if let Some(r) = &record {
            let scope = r.routing_scope.as_ref().unwrap_or(&r.scope);
            ensure!(
                scope.workspace.eq_ignore_ascii_case(&self.key)
                    && scope.environment_id == self.scope.environment_id
                    && scope.thread_id == self.scope.thread_id
                    && (self.scope.project_id.is_none() || scope.project_id == self.scope.project_id),
                "Request belongs to a different scope"
            );
        }
        Ok(record)
    }
    fn execution_request(&self, latest: Option<RequestId>) -> Result<Option<RequestId>> {
        let mut current = latest;
        if self.bound_request.is_some() {
            return Ok(current);
        }
        let mut seen = std::collections::BTreeSet::new();
        while let Some(id) = &current {
            ensure!(seen.insert(id.clone()), "Invalid planning request chain");
            let Some(request) = self.checked_request(id)? else { break; };
            if request.choice_revision.is_none() {
                break;
            }
            if request.planning_legacy {
                return Ok(None);
            }
            current = request.planning_parent;
        }
        Ok(current)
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
    pub(crate) fn pin_request(&self) -> Result<Self> {
        let _scope = self.acquire()?;
        if let Some(id) = self.execution_request(self.request_id()?)? {
            return Ok(self.clone().for_request(id));
        }
        let mission = self.legacy_mission()?;
        ensure!(mission.is_object(), "Plan a mission first");
        let id = self.activity().new_id();
        let pinned = self.clone().for_request(id.clone());
        pinned.save(&mission)?;
        self.point_to(&id)?;
        Ok(pinned)
    }

    pub(crate) fn save_attachment(&self, before: &V, mission: V, thread: &crate::live::ThreadObservation) -> Result<()> {
        let _scope = self.acquire()?;
        ensure!(self.mission()? == *before, "Request changed while selecting the T3 chat");
        let _root = self.global_lock()?;
        let activity = self.activity();
        let latest = self.request_id()?;
        let id = self.execution_request(latest.clone())?.unwrap_or_else(|| activity.new_id());
        let _guard = activity.guard(&id)?;
        let keep = activity.keep_history()?;
        let mut record = self.checked_request(&id)?
            .unwrap_or_else(|| RequestRecord::new(id.clone(), self.scope.clone(), keep));
        ensure!(!record.sealed, "Request is already closed");
        record.routing_scope = Some(self.scope.clone());
        record.scope.environment_id = thread.environment_id.clone();
        record.scope.project_id = Some(thread.project_id.clone());
        record.scope.thread_id = Some(thread.thread_id.clone());
        record.scope.identity_source = IdentitySource::TrustedT3;
        record.parent_thread_id = thread.parent_thread_id.clone();
        record.chat_title = thread.title.clone();
        let mut mission = mission;
        mission["RequestId"] = json!(id);
        activity::seal_task_ids(&mut mission);
        record.sync_mission(mission);
        if !keep || !record.history_eligible {
            record.restrict();
        }
        record.revision += 1;
        activity.save_live(&record)?;
        if latest.is_none() {
            self.point_to(&id)?;
        }
        Ok(())
    }

    pub(crate) fn replace_mission(&self, expected: &V, next: &V) -> Result<()> {
        let _scope = self.acquire()?;
        ensure!(self.mission()? == *expected, "Request changed while waiting for T3");
        self.save(next)
    }
    pub(crate) fn reserve_native(&self, expected: &V, next: &V, thread: &crate::live::ThreadObservation) -> Result<()> {
        let _scope = self.acquire()?;
        let _root = self.global_lock()?;
        ensure!(self.mission()? == *expected, "Request changed before reserving the T3 turn");
        let environment = thread.environment_id.as_deref();
        let id = &thread.thread_id;
        ensure!(
            !self.activity().native_pending(environment, id)? && !self.desktop_owns_in("", Some(id), environment),
            "Another router turn is pending in this chat"
        );
        self.save(next)
    }
    /// Prefer the thread ID supplied by the T3 provider runtime. Older clients
    /// can still recognize the exact request text within its workspace.
    pub fn desktop_owns(&self, prompt: &str, thread: Option<&str>) -> bool {
        self.desktop_owns_in(prompt, thread, None)
    }
    pub fn desktop_owns_in(&self, prompt: &str, thread: Option<&str>, environment: Option<&str>) -> bool {
        crate::submission::desktop_owns(self, prompt, thread, environment)
    }
    pub(crate) fn global_lock(&self) -> Result<File> {
        wait_lock(&self.root.join(".router.lock"))
    }

    pub(crate) fn submission_activity(&self, name: &str, data: V) -> Result<()> {
        self.record_activity(name, data, EventSource::DesktopSubmission)
    }

    pub(crate) fn record_activity(&self, name: &str, data: V, source: EventSource) -> Result<()> {
        let _global = self.global_lock()?;
        let activity = self.activity();
        let keep = activity.keep_history()?;
        let id = self.request_id()?.context("Missing submission request ID")?;
        let _request = activity.guard(&id)?;
        let mut record = self.checked_request(&id)?
            .unwrap_or_else(|| RequestRecord::new(id, self.scope.clone(), keep));
        if record.sealed {
            return Ok(());
        }
        record.record(RouterUpdate {
            name, args: &V::Null, result: &Ok(data), source,
        })?;
        if !keep || !record.history_eligible {
            record.restrict();
        }
        activity.finish(&mut record, keep)
    }
    pub fn config(&self) -> Result<(V, V)> {
        let mut b = read(&self.root.join("bindings.local.json"))?;
        crate::claude::upgrade_all(&mut b);
        let r = read(&self.root.join("routes.json"))?;
        engine::validate(&b, &r)?;
        Ok((b, r))
    }
    pub fn mission(&self) -> Result<V> {
        if let Some(id) = self.execution_request(self.request_id()?)? {
            return Ok(self.checked_request(&id)?.map_or(V::Null, |record| record.mission));
        }
        self.legacy_mission()
    }
    fn legacy_mission(&self) -> Result<V> {
        if self.file.try_exists()? {
            read(&self.file)
        } else {
            Ok(V::Null)
        }
    }
    fn legacy_planning_state(&self) -> Result<V> {
        let mission = self.legacy_mission()?;
        if mission["NoHistory"] == true {
            Ok(engine::routing_context(&mission))
        } else {
            Ok(mission)
        }
    }
    pub fn save(&self, m: &V) -> Result<()> {
        let activity = self.activity();
        let latest = self.request_id()?;
        let id = self.execution_request(latest.clone())?.unwrap_or_else(|| activity.new_id());
        let _request = activity.guard(&id)?;
        let keep = activity.keep_history()?;
        let mut record = self.checked_request(&id)?
            .unwrap_or_else(|| RequestRecord::new(id.clone(), self.scope.clone(), keep));
        ensure!(!record.sealed, "Request is already closed");
        let mut mission = m.clone();
        activity::seal_task_ids(&mut mission);
        if mission.is_object() {
            mission["RequestId"] = json!(id);
        }
        record.sync_mission(mission);
        record.revision += 1;
        if !keep || !record.history_eligible {
            record.restrict();
        }
        activity.save_live(&record)?;
        if latest.is_none() {
            self.point_to(&id)?;
        }
        Ok(())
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
        let _workspace = if expected.is_some() {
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
        crate::project_rules::validate(b, r)?;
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
            ensure!(m["NativeReservation"].is_null(), "Check the pending T3 turn before editing this request");
            if engine::update_workflow(old, b, r, &mut m, &self.key)? {
                next = Some(m);
            }
        }
        let bp = self.root.join("bindings.local.json");
        if keeps_history(&old.0) && !keeps_history(b) {
            self.activity().exclude_active_history()?;
        }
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
    pub(crate) fn refresh_limits(&self) -> Result<()> {
        let (b, _) = self.config()?;
        crate::availability::refresh(&self.root, &b)
    }

    /// Let a waiting request try accounts again whose limit has no known reset time.
    pub(crate) fn probe_limits(&self) -> Result<()> {
        const AFTER_MS: i64 = 10 * 60 * 1000;
        let shared = {
            let _root = self.global_lock()?;
            let (b, _) = self.config()?;
            crate::availability::probe(&self.root, &b, AFTER_MS)?
        };
        if shared.is_some() {
            return Ok(());
        }
        // Older settings keep limits only in the request itself.
        let Some(id) = self.execution_request(self.request_id()?)? else { return Ok(()) };
        if self.checked_request(&id)?.is_some_and(|record| {
            !record.sealed && (chrono::Utc::now() - record.updated_at).num_milliseconds() >= AFTER_MS
        }) {
            self.locked("router_policy", json!({"clearLimited":true}), None)?;
        }
        Ok(())
    }

    /// Read T3's limits now, and drop limits that have reset from the saved request.
    pub fn sync_limits(&self) -> Result<()> {
        self.refresh_limits()?;
        let _scope = self.acquire()?;
        let _root = self.global_lock()?;
        let (b, _) = self.config()?;
        let Some(blocked) = crate::availability::snapshot(&self.root, &b)? else {
            return Ok(());
        };
        if let Some(id) = self.execution_request(self.request_id()?)?
            && self.checked_request(&id)?.is_some_and(|request| request.sealed)
        {
            return Ok(());
        }
        let mut m = self.mission()?;
        if m.is_object() && crate::availability::sync(&mut m, &blocked) {
            self.save(&m)?;
        }
        Ok(())
    }

    pub(crate) fn planning_limit(&self,b:&V,m:&mut V,alias:&str) -> Result<()> {
        let _root = self.global_lock()?;
        crate::availability::confirm(&self.root,b,m,alias)
    }

    pub fn call(&self, name: &str, a: V) -> Result<V> {
        if matches!(name, "router_plan" | "router_next_dispatch" | "router_thinking") {
            self.refresh_limits()?;
        }
        let _scope = self.acquire()?;
        self.locked(name, a, None)
    }
    pub fn edit(&self, expected: &V, name: &str, a: V) -> Result<V> {
        let _scope = self.acquire()?;
        ensure!(
            self.mission()? == *expected,
            "This mission changed. Check the latest steps before retrying."
        );
        self.locked(name, a, Some(expected.clone()))
    }
    pub(crate) fn locked(&self, name: &str, mut a: V, state: Option<V>) -> Result<V> {
        ensure!(a.is_object(), "Expected an argument object");
        a["workspace"] = json!(self.key);
        let project = matches!(name, "router_plan" | "router_record_result").then(|| self.project());
        let _root = self.global_lock()?;
        let (mut b, routes) = self.config()?;
        let original = b.clone();
        let bp = self.root.join("bindings.local.json");
        let activity = self.activity();
        ensure!(
            name != "router_mode" || a.get("profileOverrides").is_none() || b.get("MissionProfiles").is_none(),
            "Edit mission profiles in the T3 Model Router desktop app."
        );
        let blocked = if matches!(name, "router_plan" | "router_next_dispatch" | "router_thinking") {
            crate::availability::snapshot(&self.root, &b)?
        } else {
            None
        };
        if name == "router_thinking" {
            let mut own = crate::project_rules::apply(&b, &self.key);
            return engine::call_available(name, &a, &mut own, &routes, &mut V::Null, project, blocked.as_deref());
        }
        if matches!(name, "router_mode" | "router_accounts") {
            let result = engine::call_available(name, &a, &mut b, &routes, &mut V::Null, project, blocked.as_deref())?;
            if b != original {
                engine::validate(&b, &routes)?;
                if keeps_history(&original) && !keeps_history(&b) {
                    activity.exclude_active_history()?;
                }
                atomic(&bp, &b)?;
            }
            return Ok(result);
        }

        // Lock order is scope, root, request. No T3 transport calls occur here.
        let latest = self.request_id()?;
        let new_plan = self.bound_request.is_none() && name == "router_plan" && a["aiDecision"].is_null();
        // The opaque revision carries the request ID even when a caller has
        // omitted requestId from an AI continuation.
        let decision = a["aiDecision"]["revision"].as_str().and_then(|revision| revision.split_once('~'));
        let decision_id: Option<RequestId> = decision.map(|(id, _)| id.parse()).transpose()?;
        if let Some(id) = &decision_id {
            ensure!(self.bound_request.as_ref().is_none_or(|bound| bound == id), "AI decision belongs to a different request");
        }
        if let Some((_, engine_revision)) = decision {
            a["aiDecision"]["revision"] = json!(engine_revision);
        }
        let selected = if name == "router_plan" { latest.clone() } else { self.execution_request(latest.clone())? };
        let id = decision_id.clone().or_else(|| selected.clone().filter(|_| !new_plan)).unwrap_or_else(|| activity.new_id());
        let _request = activity.guard(&id)?;
        let existing = self.checked_request(&id)?;
        let mut record = existing.clone().unwrap_or_else(|| RequestRecord::new(id.clone(), self.scope.clone(), keeps_history(&b)));
        if self.bound_request.is_some() && name == "router_plan" && a["aiDecision"].is_null() {
            ensure!(record.mission.is_null() && record.choice_revision.is_none() && !record.sealed, "Request was already planned");
        }
        if name == "router_plan" && a["aiDecision"].is_object() {
            ensure!(record.choice_revision.as_deref() == a["aiDecision"]["revision"].as_str() && record.choice_revision.is_some(),
                "The pending AI choice changed or was already decided");
        }
        let legacy = selected.is_none() && self.bound_request.is_none();
        let pending = existing.as_ref().and_then(|r| r.mission["NativeReservation"].as_str());
        if !new_plan && !matches!(name, "router_show") && let Some(pending) = pending {
            ensure!(a["nativeReservation"] == pending && state.is_some(), "Review the pending T3 turn before continuing");
        }
        if name == "router_record_result" {
            let run = a["runId"].as_str().filter(|id| !id.is_empty());
            if let Some(run) = run {
                for (index, task) in record.tasks.iter().enumerate() {
                    if let Some(attempt) = task.attempts.iter().find(|attempt| attempt.run_id.as_deref() == Some(run)) {
                        ensure!(a["step"].as_u64() == Some(index as u64 + 1), "Run belongs to a different task");
                        ensure!(!attempt.result_recorded, "Run receipt was already recorded");
                        ensure!(attempt.account.as_deref().is_none_or(|account| a["account"] == account), "Run belongs to a different account");
                    }
                }
            }
            if let Some(id) = a["taskId"].as_str() {
                let expected = a["step"].as_u64().and_then(|step| step.checked_sub(1)).and_then(|i| record.tasks.get(i as usize));
                ensure!(expected.is_some_and(|task| task.task_id.as_str() == id), "Receipt belongs to a different task");
            }
        }
        let mut previous_unavailable = false;
        let mut before = if let Some(state) = state {
            state
        } else if new_plan {
            let previous = self.execution_request(latest.clone()).and_then(|current| {
                if let Some(parent) = current {
                    record.planning_parent = Some(parent.clone());
                    self.checked_request(&parent).map(|r| r.map_or(V::Null, planning_state))
                } else {
                    record.planning_legacy = self.file.try_exists()?;
                    self.legacy_planning_state()
                }
            });
            match previous {
                Ok(mission) => mission,
                Err(_) => {
                    // Report policy carry-over failure while keeping the old
                    // request isolated from the fresh request's storage.
                    previous_unavailable = true;
                    record.planning_parent = None;
                    record.planning_legacy = false;
                    V::Null
                }
            }
        } else if name == "router_plan" && record.choice_revision.is_some() {
            if let Some(parent) = &record.planning_parent {
                self.checked_request(parent)?.map_or(V::Null, planning_state)
            } else if record.planning_legacy {
                self.legacy_planning_state()?
            } else {
                V::Null
            }
        } else if legacy {
            self.legacy_mission()?
        } else {
            record.mission.clone()
        };
        if before["NoHistory"] == true && !new_plan {
            record.history_eligible = false;
        }
        if record.sealed {
            ensure!(matches!(name, "router_show" | "router_next_dispatch"), "This request is already closed");
            if name == "router_next_dispatch" && record.status == activity::ObservedStatus::Completed {
                return Ok(json!({"finished":true,"requestId":id}));
            }
        }

        let mut mission = before.clone();
        let mut result = if name == "router_plan" {
            a["expiringQuota"] = json!(crate::availability::expiring(&self.root, &b));
            // A project's own rules shape its plan. The saved settings stay as they are.
            let mut own = crate::project_rules::apply(&b, &self.key);
            engine::call_available(name, &a, &mut own, &routes, &mut mission, project, blocked.as_deref())
        } else {
            engine::call_available(name, &a, &mut b, &routes, &mut mission, project, blocked.as_deref())
        };
        if let Ok(value) = &mut result {
            if value["action"] == "choose_routes" {
                let left = crate::availability::left(&self.root, &b);
                for account in value["accounts"].as_array_mut().into_iter().flatten() {
                    if let Some(n) = left.get(s(&account["account"])) {
                        account["quotaLeftPercent"] = json!(n.round() as i64);
                    }
                }
                if b["LearnFromResults"] != false {
                    let runs = crate::outcomes::load(&self.root).unwrap_or_default();
                    let models: Vec<&str> = rows(&value["accounts"]).iter()
                        .filter_map(|account| account["models"].as_object()).flat_map(|models| models.keys().map(String::as_str)).collect();
                    let record = crate::outcomes::track_record(&runs, &models, chrono::Utc::now());
                    if !record.is_empty() {
                        value["trackRecord"] = json!(record);
                    }
                }
            }
            if name == "router_record_result" && s(&a["outcome"]).eq_ignore_ascii_case("limit") {
                crate::availability::confirm(&self.root, &b, &mut mission, s(&a["account"]))?;
            }
            if name == "router_policy" && a["clearLimited"] == true {
                crate::availability::clear(&self.root, &b, &before)?;
            }
            if b != original {
                engine::validate(&b, &routes)?;
                atomic(&bp, &b)?;
            }
            if value.is_object() && (existing.is_some() || activity::tracks(name) || mission != before) {
                value["requestId"] = json!(id);
                if previous_unavailable {
                    value["previousRequestUnavailable"] = json!(true);
                }
            }
        }

        let changed = result.is_ok() && mission != before;
        let observe = !record.sealed && a["deferActivity"] != true && activity::tracks(name)
            && (result.is_ok() || name == "router_plan");
        if !changed && !observe {
            return result;
        }
        if changed || (existing.is_none() && !new_plan && result.is_ok() && before.is_object()) {
            if !changed {
                mission = std::mem::take(&mut before);
            }
            mission["WorkspaceKey"] = json!(self.key);
            mission["RequestId"] = json!(id);
            if let Some(thread) = &self.scope.thread_id {
                mission["ThreadId"] = json!(thread);
            }
            if name == "router_plan" {
                mission["PlannedAt"] = json!(record.started_at);
                record.planning_parent = None;
                record.planning_legacy = false;
            }
            if !record.history_eligible || !keeps_history(&b) {
                mission["NoHistory"] = json!(true);
            }
            activity::seal_task_ids(&mut mission);
            record.sync_mission(mission);
            record.revision += 1;
        }
        if observe {
            record.record(RouterUpdate {
                name, args: &a, result: &result,
                source: if self.desktop_submission { EventSource::DesktopSubmission } else { EventSource::Router },
            })?;
        }
        if let Ok(value) = &mut result
            && value["action"] == "choose_routes"
            && let Some(revision) = record.choice_revision.as_deref()
        {
            value["revision"] = json!(format!("{id}~{revision}"));
        }
        if name == "router_next_dispatch" && let Ok(value) = &mut result
            && let Some(index) = value["step"].as_u64().and_then(|step| step.checked_sub(1))
            && let Some(task) = record.tasks.get(index as usize)
        {
            value["taskId"] = json!(task.task_id);
            if observe && let Some(attempt) = task.attempts.last() {
                value["attemptId"] = json!(attempt.attempt_id);
            }
        }
        if record.status == activity::ObservedStatus::Blocked && self.desktop_submission {
            record.sealed = true;
        }
        if !record.history_eligible || !keeps_history(&b) {
            record.restrict();
        }
        if name == "router_record_result" && result.is_ok() && keeps_history(&b)
            && let Err(error) = crate::outcomes::record(&self.root, &record)
        {
            // The run itself is saved. Only its place in the statistics is lost.
            eprintln!("Result statistics not updated: {error:#}");
        }
        if let Err(error) = activity.finish(&mut record, keeps_history(&b)) {
            if b != original {
                atomic(&bp, &original)?;
            }
            return Err(error);
        }
        if (new_plan && result.is_ok()) || latest.is_none() || latest.as_ref() == Some(&id) {
            self.point_to(&id)?;
        }
        result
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
        let activity = self.activity().snapshot();
        let mut workspaces = std::collections::BTreeSet::new();
        list.extend(activity.history.iter().chain(
            activity.live.iter().filter(|r| {
                !r.scope.workspace.eq_ignore_ascii_case(&self.key)
                    && r.history_eligible && r.mission.is_object()
                    && workspaces.insert(r.scope.workspace.to_lowercase())
            })
        ).filter(|r| r.history_eligible && r.mission.is_object()).map(|r| {
            let mut entry = summary(&r.mission);
            entry["status"] = json!(r.status);
            entry["id"] = json!(r.request_id);
            entry
        }));
        let time = |v: &V| chrono::DateTime::parse_from_rfc3339(s(&v["at"])).ok();
        list.sort_by_key(|v| std::cmp::Reverse(time(v)));
        list
    }
    /// How many finished requests are saved, including those of older versions.
    pub fn past_requests(&self) -> usize {
        let saved = self.activity().snapshot();
        saved.history.len()
            + saved
                .legacy
                .iter()
                .filter(|r| r.status.is_terminal() || r.mission.is_null())
                .count()
    }
    /// Compatibility data for the existing per-project history panel.
    pub fn result_history(&self) -> Vec<V> {
        let legacy = self.root.join("missions").join("history.local.json");
        let mut history = read(&legacy).map_or_else(|_| vec![], |v| rows(&v).to_vec());
        let snapshot = self.activity().snapshot();
        for request in snapshot.history.iter().chain(&snapshot.live).filter(|r| r.history_eligible) {
            for (step, task) in request.tasks.iter().enumerate() {
                for attempt in task.attempts.iter().filter(|attempt| attempt.result_recorded) {
                    use activity::{ObservedStatus, UsageKind};
                    let at = request.events.iter().rev().find(|e| e.attempt_id.as_ref() == Some(&attempt.attempt_id))
                        .map_or(attempt.started_at, |e| e.at);
                    let fallback = request.fallbacks.iter().find(|change|
                        change.task_id == task.task_id && change.attempt_id.as_ref() == Some(&attempt.attempt_id));
                    let outcome = attempt.outcome.as_deref().unwrap_or(match attempt.status {
                        ObservedStatus::Completed => "done",
                        ObservedStatus::Blocked => "blocked",
                        ObservedStatus::Failed if fallback.is_some() => "limit",
                        _ => "error",
                    });
                    let next = fallback.map(|decision| &decision.next_account);
                    let usage = attempt.usage;
                    history.push(json!({
                        "at":at,"workspace":request.scope.workspace,"step":step+1,"account":attempt.account,
                        "outcome":outcome,"next":next,"tokens":usage.map(|u| u.tokens),
                        "action":attempt.result_action,
                        "estimatedTokens":usage.filter(|u| u.kind == UsageKind::Estimated).map(|u| u.tokens),
                        "reportedTokens":usage.filter(|u| u.kind == UsageKind::Actual).map(|u| u.tokens),
                    }));
                }
            }
        }
        history.sort_by_key(|event| chrono::DateTime::parse_from_rfc3339(s(&event["at"])).ok());
        history.drain(..history.len().saturating_sub(500));
        history
    }
    /// Delete finished requests and results, also those of older versions.
    pub fn clear_history(&self) -> Result<()> {
        let _l = self.global_lock()?;
        self.activity().clear_archive()?;
        crate::outcomes::clear(&self.root)?;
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
}

fn planning_state(record: RequestRecord) -> V {
    if record.mission.is_null() {
        record.routing_context
    } else if !record.history_eligible {
        engine::routing_context(&record.mission)
    } else {
        record.mission
    }
}

pub(crate) fn submission_fingerprint(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.trim().as_bytes()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_and_replaces_files_in_very_deep_folders() {
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("a".repeat(120)).join("b".repeat(120));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("record.json");
        for n in 1..=2 {
            atomic(&file, &json!({"n": n})).unwrap();
            assert_eq!(read(&file).unwrap()["n"], n);
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }
    #[test]
    fn legacy_path() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path(), r"C:\Example\rust").unwrap();
        assert_eq!(st.file.file_name().unwrap(), "rust-d20c9d3cd43d.json");
    }
    #[test]
    fn history_exclusion_survives_reenable_and_scrubs_terminal_content() {
        let d = tempfile::tempdir().unwrap();
        let mut b: V = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
        b["AccountOrder"] = json!(["personal"]);
        b["QuotaRerouting"] = json!(false);
        atomic(&d.path().join("bindings.local.json"), &b).unwrap();
        fs::write(d.path().join("routes.json"), include_str!("../../routes.json")).unwrap();
        let st = Store::new(d.path(), "").unwrap();
        let plan = |text| {
            st.call("router_plan", json!({"mission":text,"routingMode":"Prompt","aiRouting":false}))
                .unwrap()["requestId"].as_str().unwrap().parse::<RequestId>().unwrap()
        };
        let finish = |id: &RequestId, handoff| {
            let request = st.clone().for_request(id.clone());
            let run = request.call("router_next_dispatch", json!({})).unwrap();
            request.call("router_record_result", json!({
                "step":1,"outcome":"done","account":run["account"],"handoff":handoff
            })).unwrap();
        };
        st.call("router_mode", json!({"keepHistory":false})).unwrap();
        let first = plan("Private creation");
        st.call("router_mode", json!({"keepHistory":true})).unwrap();
        finish(&first, "Private first handoff");
        let second = plan("Private after switching");
        st.call("router_mode", json!({"keepHistory":false})).unwrap();
        st.call("router_mode", json!({"keepHistory":true})).unwrap();
        finish(&second, "Private second handoff");
        assert_eq!((st.past_requests(), st.requests().len()), (0, 0));
        for id in [&first, &second] {
            let record = st.activity().request(id).unwrap().unwrap();
            assert!(record.mission.is_null() && record.prompt.is_none() && !record.history_eligible);
            assert!(record.tasks.is_empty() && record.events.is_empty());
        }
        let third = plan("Public third request");
        let carried = st.clone().for_request(third.clone()).mission().unwrap();
        assert!(carried["SessionTokens"].as_object().is_some_and(|t| !t.is_empty()));
        assert!(!carried.to_string().contains("Private"));
        finish(&third, "Public third handoff");
        assert_eq!(st.past_requests(), 1);
        assert_eq!(st.activity().snapshot().history[0].request_id, third);
        let fourth = plan("Fourth is still active");
        st.clear_history().unwrap();
        let snapshot = st.activity().snapshot();
        assert!(snapshot.history.is_empty());
        assert_eq!(snapshot.live[0].request_id, fourth);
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

    #[test]
    fn the_routing_ai_sees_how_models_did_unless_the_user_turned_it_off() {
        let d = tempfile::tempdir().unwrap();
        let mut b: V = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
        b["AiRouting"] = json!(true);
        let save = |b: &V| atomic(&d.path().join("bindings.local.json"), b).unwrap();
        save(&b);
        fs::write(d.path().join("routes.json"), include_str!("../../routes.json")).unwrap();
        let run = |n: usize| json!({"id":n.to_string(),"request":"r","step":1,"at":chrono::Utc::now(),"kind":"Change",
            "class":"Build","account":"personal","model":"gpt-6.2-sol","end":"Done"});
        atomic(&d.path().join("outcomes.local.json"), &json!({"version":1,"runs":[run(1),run(2),run(3)]})).unwrap();
        let st = Store::new(d.path(), "P").unwrap();
        let ask = || st.call("router_plan", json!({"mission":"Fix the button"})).unwrap();
        assert_eq!(ask()["trackRecord"], json!([{"kind":"Change","model":"gpt-6.2-sol","runs":3,"successPercent":100}]));
        b["LearnFromResults"] = json!(false);
        save(&b);
        assert!(ask()["trackRecord"].is_null());
    }
}
