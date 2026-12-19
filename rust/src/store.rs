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
    tmp.persist(p)?;
    Ok(())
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
    pub fn acquire(&self) -> Result<File> {
        lock(&self.lock)
    }
    pub fn config(&self) -> Result<(V, V)> {
        let b = read(&self.root.join("bindings.local.json"))?;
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
        let _l = lock(&self.root.join(".router.lock"))?;
        ensure!(
            &self.config()? == old,
            "Settings changed elsewhere. Reload before editing."
        );
        engine::validate(b, r)?;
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
        Ok(())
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
        let (mut b, r) = self.config()?;
        let bp = self.root.join("bindings.local.json");
        let orig = b.clone();
        let mut m = if let Some(state) = state {
            state
        } else if matches!(name, "router_mode" | "router_accounts") {
            V::Null
        } else {
            self.mission()?
        };
        let before = m.clone();
        let result = engine::call(name, &a, &mut b, &r, &mut m)?;
        if b != orig {
            engine::validate(&b, &r)?;
            atomic(&bp, &b)?;
        }
        if m != before {
            m["WorkspaceKey"] = json!(self.key);
            if let Err(e) = self.save(&m) {
                if b != orig {
                    atomic(&bp, &orig)?;
                }
                return Err(e);
            }
        }
        if name == "router_record_result" {
            self.log_result(&a, &result);
        }
        Ok(result)
    }
    pub(crate) fn log_result(&self, a: &V, result: &V) {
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
            entries.push(json!({"at":chrono::Local::now().to_rfc3339(),"workspace":self.key,"step":a["step"],"account":a["account"],"outcome":a["outcome"],"action":result["action"],"next":result["nextAccount"],"tokens":result["recordedTokens"]}));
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
