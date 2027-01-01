//! Moving settings between computers, and sharing Mission scripts.
use crate::{
    mission_profiles::{self, Kind},
    project_rules,
    store::{self, Store, rows, s},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::path::{Path, PathBuf};

const SETTINGS: &str = "t3-model-router-settings";
const SCRIPTS: &str = "t3-model-router-scripts";
const BACKUPS: &str = "settings-backups";
/// These belong to one computer and stay as they are.
const LOCAL: [&str; 2] = ["ProjectId", "Workspace"];

/// What an import changed.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    /// Names of the added scripts, or none when all settings were replaced.
    pub scripts: Vec<String>,
    pub backup: Option<PathBuf>,
    /// Accounts in the file that T3 does not have here, by label.
    pub missing: Vec<String>,
}

/// Every setting, including account names and labels. It holds no sign-ins.
pub fn settings(b: &V, r: &V) -> V {
    let mut bindings = b.clone();
    for key in LOCAL {
        bindings.as_object_mut().expect("settings").remove(key);
    }
    json!({"format":SETTINGS,"version":1,"app":env!("CARGO_PKG_VERSION"),"bindings":bindings,"routes":r})
}

/// The Mission scripts alone. Accounts and models are left out, because another
/// computer has others.
pub fn scripts(b: &V) -> Result<V> {
    let mut all = json!({});
    for (name, profile) in b["MissionProfiles"].as_object().into_iter().flatten() {
        let steps: Vec<V> = rows(&profile["steps"])
            .iter()
            .map(|step| json!({"Goal":step["Goal"],"Kind":step["Kind"],"Profile":step["Profile"]}))
            .collect();
        if !steps.is_empty() {
            all[name] = json!(steps);
        }
    }
    ensure!(all.as_object().is_some_and(|all| !all.is_empty()), "There are no Mission scripts to export.");
    Ok(json!({"format":SCRIPTS,"version":1,"app":env!("CARGO_PKG_VERSION"),"scripts":all}))
}

pub fn export(db: &Store, file: &Path, only_scripts: bool) -> Result<()> {
    let (b, r) = db.config()?;
    store::atomic(file, &if only_scripts { scripts(&b)? } else { settings(&b, &r) })
}

/// Read a file made by `export`. Nothing changes unless all of it is valid. The
/// settings before a full import are kept in the backups folder.
pub fn import(db: &Store, file: &Path, accounts: &[V]) -> Result<Imported> {
    let value = store::read(file)?;
    ensure!(
        matches!(s(&value["format"]), SETTINGS | SCRIPTS),
        "This file was not exported by T3 Model Router."
    );
    ensure!(value["version"] == 1, "This file comes from a newer T3 Model Router. Update first.");
    let old = db.config()?;
    if value["format"] == SCRIPTS {
        let (b, names) = add_scripts(&old, &value["scripts"])?;
        db.settings(&old, &b, &old.1)?;
        return Ok(Imported { scripts: names, ..Default::default() });
    }
    let mut b = value["bindings"].clone();
    ensure!(b.is_object() && value["routes"].is_object(), "The file is incomplete.");
    for key in LOCAL {
        b[key] = old.0[key].clone();
    }
    crate::claude::upgrade_all(&mut b);
    // Check before the backup, so a broken file leaves nothing behind.
    crate::engine::validate(&b, &value["routes"])?;
    project_rules::validate(&b, &value["routes"])?;
    let backup = backup(db, &old)?;
    db.settings(&old, &b, &value["routes"])?;
    let missing = rows(&b["Accounts"])
        .iter()
        .filter(|a| !accounts.iter().any(|known| known["Instance"] == a["Instance"] && known["Driver"] == a["Driver"]))
        .map(|a| s(&a["Label"]).to_owned())
        .collect();
    Ok(Imported { scripts: vec![], backup: Some(backup), missing })
}

fn backup(db: &Store, old: &(V, V)) -> Result<PathBuf> {
    let folder = db.root.join(BACKUPS);
    store::plain(&folder)?;
    std::fs::create_dir_all(&folder)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    let file = folder.join(format!("settings-{stamp}.local.json"));
    store::atomic(&file, &settings(&old.0, &old.1))?;
    Ok(file)
}

fn add_scripts(old: &(V, V), scripts: &V) -> Result<(V, Vec<String>)> {
    let mut b = old.0.clone();
    mission_profiles::initialize(&mut b, &old.1);
    let scripts = scripts.as_object().filter(|all| !all.is_empty()).context("The file has no scripts.")?;
    ensure!(scripts.len() <= 100, "The file has too many scripts.");
    let routes = b["MissionProfiles"][Kind::Mission.active(&b)]["routes"].clone();
    let mut added = Vec::new();
    for (name, steps) in scripts {
        let steps = rows(steps);
        ensure!((1..=18).contains(&steps.len()), "Script {name} must have 1 to 18 steps.");
        let steps: Vec<V> = steps
            .iter()
            .map(|step| {
                let class = rows(&old.1["Profiles"]).iter().any(|p| p["Name"] == step["Profile"]);
                // A class of its own may not exist here. Build fits most work.
                json!({"Goal":step["Goal"],"Kind":step["Kind"],"Profile":if class { s(&step["Profile"]) } else { "Build" }})
            })
            .collect();
        let name = free_name(&b, name)?;
        b["MissionProfiles"][&name] = json!({"routes":routes,"steps":steps});
        // Plan each script once, so a broken one is refused before anything is saved.
        let mut trial = b.clone();
        trial["ActiveMissionProfile"] = json!(name);
        let request = json!({"routingMode":"Mission","mission":"Check the script","aiRouting":false});
        crate::engine::call("router_plan", &request, &mut trial, &old.1, &mut V::Null)
            .with_context(|| format!("Script {name} is not valid"))?;
        added.push(name);
    }
    Ok((b, added))
}

/// The script's own name, or the next one that is free.
fn free_name(b: &V, name: &str) -> Result<String> {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(28).collect();
    let clean = match clean.trim() {
        "" => "Script",
        text => text,
    };
    let taken = Kind::Mission.names(b);
    let free = |name: &String| !taken.iter().any(|t| t.to_lowercase() == name.to_lowercase());
    std::iter::once(clean.to_owned())
        .chain((2..100).map(|n| format!("{clean} {n}")))
        .find(free)
        .map_or_else(|| bail!("Rename the script {clean} first."), Ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("bindings.local.json", include_str!("../../bindings.example.json"));
        write("routes.json", include_str!("../../routes.json"));
        let db = Store::new(dir.path(), "").unwrap();
        (dir, db)
    }

    #[test]
    fn settings_move_to_another_computer_and_the_old_ones_are_kept() {
        let (from, db) = fixture();
        db.call("router_mode", json!({"autoExecute":"Automatic","fallback":"Ask"})).unwrap();
        let file = from.path().join("out.json");
        export(&db, &file, false).unwrap();
        assert!(store::read(&file).unwrap()["bindings"].get("Workspace").is_none());

        let (_to, other) = fixture();
        let mut own = other.config().unwrap();
        own.0["Workspace"] = json!("D:\\Mine");
        store::atomic(&other.root.join("bindings.local.json"), &own.0).unwrap();
        let known = [json!({"Instance":"codex","Driver":"codex"})];
        let done = import(&other, &file, &known).unwrap();
        assert_eq!(done.missing, ["Backup Codex Account (opt-in)", "Backup Antigravity Account (opt-in)"]);
        let now = other.config().unwrap().0;
        assert_eq!((&now["Fallback"], &now["Workspace"]), (&json!("Ask"), &json!("D:\\Mine")));
        // The backup brings the earlier settings back.
        import(&other, &done.backup.unwrap(), &known).unwrap();
        assert_eq!(other.config().unwrap().0["Fallback"], "Off");
    }

    #[test]
    fn a_wrong_or_broken_file_changes_nothing() {
        let (dir, db) = fixture();
        let before = db.config().unwrap();
        let file = dir.path().join("in.json");
        let mut bad = settings(&before.0, &before.1);
        bad["bindings"]["Accounts"] = json!([]);
        for value in [json!({"some":"file"}), bad, json!({"format":SETTINGS,"version":2}),
            json!({"format":SCRIPTS,"version":1,"scripts":{"Odd":[{"Goal":"","Kind":"Change","Profile":"Build"}]}})] {
            store::atomic(&file, &value).unwrap();
            assert!(import(&db, &file, &[]).is_err());
        }
        assert_eq!(db.config().unwrap(), before);
        assert!(!dir.path().join(BACKUPS).exists());
    }

    #[test]
    fn shared_scripts_lose_their_accounts_and_never_replace_one() {
        let (dir, db) = fixture();
        let old = db.config().unwrap();
        let mut b = old.0.clone();
        mission_profiles::seed_examples(&mut b, &old.1);
        b["MissionProfiles"]["Three steps"]["steps"][0]["Pin"] = json!("personal");
        db.settings(&old, &b, &old.1).unwrap();
        let file = dir.path().join("scripts.json");
        export(&db, &file, true).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("personal"));
        let done = import(&db, &file, &[]).unwrap();
        assert_eq!(done.scripts, ["Three steps 2"]);
        let now = db.config().unwrap().0;
        assert_eq!(rows(&now["MissionProfiles"]["Three steps 2"]["steps"]).len(), 3);
        assert_eq!(now["MissionProfiles"]["Three steps"]["steps"][0]["Pin"], "personal");
    }
}
