//! Register the router with T3 Code: account list, MCP server and custom frontend.
//! T3 rewrites its settings while it runs, so callers close it first.
use crate::{
    providers,
    store::{Store, rows, s},
};
use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, Visitor},
    ser::SerializeMap,
};
use serde_json::{Value as V, json, value::RawValue};
use std::{fs, io::Write, path::Path};

const SERVER: &str = "t3-model-router";

/// A JSON object that keeps the order and exact text of the members it does not change.
#[derive(Default)]
struct Members(Vec<(String, Box<RawValue>)>);
impl<'de> Deserialize<'de> for Members {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Members;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Members, A::Error> {
                let mut members = vec![];
                while let Some(member) = map.next_entry()? {
                    members.push(member);
                }
                Ok(Members(members))
            }
        }
        d.deserialize_map(Object)
    }
}
impl Serialize for Members {
    fn serialize<S: Serializer>(&self, out: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}
impl Members {
    fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("Cannot open {}", path.display()))?;
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("Invalid JSON in {}", path.display()))
    }
    fn write(&self, path: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Missing parent")?)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    fn get(&self, key: &str) -> Option<&RawValue> {
        self.0.iter().find(|(name, _)| name == key).map(|(_, value)| &**value)
    }
    fn value(&self, key: &str) -> V {
        self.get(key).and_then(|raw| serde_json::from_str(raw.get()).ok()).unwrap_or_default()
    }
    fn set(&mut self, key: &str, value: &impl Serialize) -> Result<()> {
        let raw = serde_json::value::to_raw_value(value)?;
        match self.0.iter_mut().find(|(name, _)| name == key) {
            Some(member) => member.1 = raw,
            None => self.0.push((key.to_owned(), raw)),
        }
        Ok(())
    }
    fn remove(&mut self, key: &str) {
        self.0.retain(|(name, _)| name != key);
    }
    /// The nested object under `key`, or an empty one.
    fn object(&self, key: &str) -> Result<Self> {
        self.get(key)
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()
            .with_context(|| format!("T3 setting {key} is not an object"))
            .map(Option::unwrap_or_default)
    }
}

/// True when `path` is `folder` or sits inside it. Windows paths ignore case.
fn within(path: &str, folder: &Path) -> bool {
    let clean = |text: &str| text.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (path, folder) = (clean(path), clean(&folder.to_string_lossy()));
    path == folder || path.starts_with(&(folder + "\\"))
}

/// Replace the sample accounts with the ones enabled in T3. Returns the added labels and
/// the accounts that still need a model ID.
fn import_accounts(b: &mut V, r: &V, found: &[V]) -> Result<(Vec<String>, Vec<String>)> {
    let sample: Vec<V> = rows(&b["Accounts"]).to_vec();
    let mut next = b.clone();
    let (mut added, mut skipped) = (vec![], vec![]);
    // Codex accounts first, each provider's main account before the others.
    let mut found: Vec<&V> = found.iter().collect();
    found.sort_by_key(|p| (p["Driver"] != "codex", !providers::has_template(b, p), p["Instance"] != p["Driver"]));
    for p in &found {
        let label = s(&p["Label"]).to_owned();
        match providers::add_priority(&mut next, r, p) {
            Ok(()) => added.push(label),
            Err(_) => skipped.push(label),
        }
    }
    if added.is_empty() {
        return Ok((added, skipped));
    }
    let unused = |a: &V| {
        sample.iter().any(|old| old["Alias"] == a["Alias"])
            && !added.iter().any(|label| a["Label"] == label.as_str())
    };
    let gone: Vec<V> = rows(&next["Accounts"]).iter().filter(|a| unused(a)).map(|a| a["Alias"].clone()).collect();
    next["Accounts"].as_array_mut().context("Missing accounts")?.retain(|a| !gone.contains(&a["Alias"]));
    // The samples have names such as backup_codex. Name every account after its T3 instance.
    let order: Vec<V> = rows(&next["AccountOrder"]).iter().filter(|a| !gone.contains(a)).cloned().collect();
    let mut renamed = vec![];
    for alias in &order {
        let account = next["Accounts"].as_array_mut().and_then(|list| list.iter_mut().find(|a| a["Alias"] == *alias));
        let account = account.context("Missing account")?;
        account["Alias"] = account["Instance"].clone();
        renamed.push(account["Alias"].clone());
    }
    let place = |alias: &V| found.iter().position(|p| p["Instance"] == *alias);
    renamed.sort_by_key(place);
    next["AccountOrder"] = json!(renamed);
    crate::engine::validate(&next, r)?;
    *b = next;
    Ok((added, skipped))
}

/// Connect this router folder to the T3 data folder. `frontend` also selects the extension.
pub fn connect(st: &Store, data: &Path, accounts: bool, frontend: Option<&Path>) -> Result<V> {
    let server = st.root.join("RouterMcp.exe");
    ensure!(server.is_file(), "RouterMcp.exe was not found in {}", st.root.display());
    let file = data.join("settings.json");
    let mut settings = if file.is_file() { Members::read(&file)? } else { Members::default() };
    let mut out = json!({"accounts": [], "needModel": []});
    if accounts && file.is_file() {
        let old = st.config()?;
        let mut b = old.0.clone();
        let (added, skipped) = import_accounts(&mut b, &old.1, &providers::discover_in(data)?)?;
        if b != old.0 {
            st.settings(&old, &b, &old.1)?;
        }
        out["accounts"] = json!(added);
        out["needModel"] = json!(skipped);
    }
    let mut servers = settings.object("mcpServers")?;
    let previous = servers.value(SERVER);
    let entry = json!({
        "enabled": previous["enabled"].as_bool().unwrap_or(true),
        "transport": {"type": "stdio", "command": server, "args": ["--root", st.root], "env": []}
    });
    if previous != entry {
        servers.set(SERVER, &entry)?;
        settings.set("mcpServers", &servers)?;
        fs::create_dir_all(data)?;
        settings.write(&file)?;
        if previous.is_object() && previous["transport"]["command"] != entry["transport"]["command"] {
            out["replaced"] = previous["transport"]["command"].clone();
        }
    }
    out["mcp"] = entry["transport"]["command"].clone();
    if let Some(folder) = frontend {
        ensure!(folder.is_absolute() && folder.join("index.html").is_file(), "No frontend in {}", folder.display());
        let file = data.join("desktop-settings.json");
        let mut desktop = if file.is_file() { Members::read(&file)? } else { Members::default() };
        desktop.set("customFrontend", &json!({"directory": folder}))?;
        desktop.write(&file)?;
        out["frontend"] = json!(folder);
    }
    Ok(out)
}

/// Remove what `connect` added, and nothing that points somewhere else. `bundles` is the
/// folder that holds the installed extension.
pub fn disconnect(root: &Path, data: &Path, bundles: Option<&Path>) -> Result<V> {
    let mut out = json!({"mcp": false, "frontend": false});
    let file = data.join("settings.json");
    if file.is_file() && bundles.is_none() {
        let mut settings = Members::read(&file)?;
        let mut servers = settings.object("mcpServers")?;
        if within(s(&servers.value(SERVER)["transport"]["command"]), root) {
            servers.remove(SERVER);
            settings.set("mcpServers", &servers)?;
            settings.write(&file)?;
            out["mcp"] = true.into();
        }
    }
    let file = data.join("desktop-settings.json");
    if file.is_file() {
        let mut desktop = Members::read(&file)?;
        if within(s(&desktop.value("customFrontend")["directory"]), bundles.unwrap_or(root)) {
            desktop.remove("customFrontend");
            desktop.write(&file)?;
            out["frontend"] = true.into();
        }
    }
    Ok(out)
}

/// T3's data folder for the signed-in Windows user.
pub fn data() -> Result<std::path::PathBuf> {
    providers::data()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = r#"{
  "zeta": 1.50,
  "providerInstances": {
    "work": {"driver": "codex", "displayName": "Work"},
    "claudeAgent": {"driver": "claudeAgent"},
    "cursor": {"driver": "cursor"},
    "off": {"driver": "codex", "enabled": false}
  },
  "mcpServers": {"other": {"enabled": false, "transport": {"type": "http", "url": "https://example.com"}}},
  "alpha": "kept"
}"#;

    fn install() -> (tempfile::TempDir, Store, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (root, data) = (dir.path().join("Router app"), dir.path().join("userdata"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(root.join("bindings.local.json"), include_str!("../../bindings.example.json")).unwrap();
        fs::write(root.join("routes.json"), include_str!("../../routes.json")).unwrap();
        fs::write(root.join("RouterMcp.exe"), "").unwrap();
        fs::write(data.join("settings.json"), SETTINGS).unwrap();
        fs::write(data.join("model-manifest.json"), r#"{"manifest":{"currentModels":{"claudeAgent":["claude-opus-5-5","claude-sonnet-5-5","claude-haiku-5-5"]}}}"#).unwrap();
        fs::write(data.join("desktop-settings.json"), r#"{"updateChannel":"nightly"}"#).unwrap();
        let st = Store::new(&root, "").unwrap();
        (dir, st, data)
    }

    #[test]
    fn connect_adds_only_its_own_entries_and_disconnect_removes_them() {
        let (dir, st, data) = install();
        let bundles = dir.path().join("Control Center");
        let page = bundles.join("one").join("frontend");
        fs::create_dir_all(&page).unwrap();
        fs::write(page.join("index.html"), "").unwrap();
        let out = connect(&st, &data, true, Some(&page)).unwrap();
        assert_eq!(out["accounts"], json!(["Work", "Claude"]));
        assert_eq!(out["needModel"], json!(["cursor"]));
        let (b, _) = st.config().unwrap();
        assert_eq!(b["AccountOrder"], json!(["work", "claudeAgent"]));
        assert_eq!(rows(&b["Accounts"]).len(), 2);
        assert!(b["Accounts"][0]["Models"]["gpt-6-luna"].is_array());

        let text = fs::read_to_string(data.join("settings.json")).unwrap();
        assert!(text.contains("\"zeta\": 1.50"));
        let order: Vec<_> = Members::read(&data.join("settings.json")).unwrap().0.into_iter().map(|m| m.0).collect();
        assert_eq!(order, ["zeta", "providerInstances", "mcpServers", "alpha"]);
        let saved: V = serde_json::from_str(&text).unwrap();
        assert_eq!(saved["mcpServers"]["other"]["enabled"], false);
        assert_eq!(saved["mcpServers"][SERVER]["enabled"], true);
        assert_eq!(saved["mcpServers"][SERVER]["transport"]["args"], json!(["--root", st.root]));
        assert!(fs::read_to_string(data.join("desktop-settings.json")).unwrap().contains("customFrontend"));

        // A second run changes nothing, and a server turned off in T3 stays off.
        connect(&st, &data, false, None).unwrap();
        assert_eq!(fs::read_to_string(data.join("settings.json")).unwrap(), text);
        fs::write(data.join("settings.json"), text.replacen("\"enabled\":true", "\"enabled\":false", 1)).unwrap();
        connect(&st, &data, false, None).unwrap();
        let saved: V = serde_json::from_str(&fs::read_to_string(data.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved["mcpServers"][SERVER]["enabled"], false);

        assert_eq!(disconnect(&st.root, &data, Some(&bundles)).unwrap(), json!({"mcp": false, "frontend": true}));
        assert_eq!(disconnect(&st.root, &data, None).unwrap(), json!({"mcp": true, "frontend": false}));
        let saved: V = serde_json::from_str(&fs::read_to_string(data.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved["mcpServers"].as_object().unwrap().len(), 1);
        assert_eq!(saved["alpha"], "kept");
    }

    #[test]
    fn imported_accounts_use_their_t3_names() {
        let (_dir, st, data) = install();
        fs::write(data.join("settings.json"), r#"{"providerInstances":{"antigravity":{"driver":"antigravity"},"codex":{"driver":"codex","displayName":"Main"},"alt":{"driver":"codex"}}}"#).unwrap();
        connect(&st, &data, true, None).unwrap();
        let (b, _) = st.config().unwrap();
        assert_eq!(b["AccountOrder"], json!(["codex", "alt", "antigravity"]));
        assert!(rows(&b["Accounts"]).iter().all(|a| a["Alias"] == a["Instance"]));
    }

    #[test]
    fn a_new_t3_code_without_saved_accounts_connects() {
        let (dir, st, data) = install();
        fs::write(data.join("settings.json"), r#"{"defaultTheme":"dark"}"#).unwrap();
        let before = st.config().unwrap().0;
        let out = connect(&st, &data, true, None).unwrap();
        assert_eq!((&out["accounts"], &out["needModel"]), (&json!([]), &json!([])));
        assert_eq!(st.config().unwrap().0, before);
        assert!(fs::read_to_string(data.join("settings.json")).unwrap().contains(SERVER));
        // Once T3 has signed in, its default account is imported.
        let caches = dir.path().join("caches");
        fs::create_dir(&caches).unwrap();
        fs::write(caches.join("codex.json"), r#"{"status":"ready","enabled":true,"models":[{"slug":"gpt-6-luna"}]}"#).unwrap();
        connect(&st, &data, true, None).unwrap();
        assert_eq!(st.config().unwrap().0["AccountOrder"], json!(["codex"]));
    }

    #[test]
    fn disconnect_leaves_other_installations_alone() {
        let (dir, st, data) = install();
        connect(&st, &data, false, None).unwrap();
        assert_eq!(disconnect(&dir.path().join("Router"), &data, None).unwrap()["mcp"], false);
        assert!(within(r"C:\Apps\Router\RouterMcp.exe", Path::new(r"c:\apps\router")));
        assert!(!within(r"C:\Apps\Router two\RouterMcp.exe", Path::new(r"C:\Apps\Router")));
    }
}
