//! Import only account metadata. Never read or persist provider credentials.
use crate::store::s;
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
};
fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("USERPROFILE").context("No user profile")?,
    ))
}
pub(crate) fn data() -> Result<PathBuf> {
    Ok(std::env::var_os("T3CODE_HOME")
        .map(PathBuf::from)
        .unwrap_or(home()?.join(".t3"))
        .join("userdata"))
}
pub fn discover() -> Result<Vec<V>> {
    discover_in(&data()?)
}
pub(crate) fn discover_in(data: &std::path::Path) -> Result<Vec<V>> {
    Ok(inventory_in(data)?
        .into_iter()
        .filter(|p| p["Enabled"] == true)
        .collect())
}
pub fn inventory() -> Result<Vec<V>> {
    inventory_in(&data()?)
}
fn inventory_in(data: &std::path::Path) -> Result<Vec<V>> {
    let settings: V = serde_json::from_slice(&fs::read(data.join("settings.json"))?)?;
    // T3 refreshes this public catalog itself. Without it, the desktop app asks for a model ID.
    let manifest = fs::read(data.join("model-manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    accounts(&settings, &manifest)
}
/// Models T3 ships for a Claude account. Gateways such as OpenRouter share the
/// driver but only serve their own "vendor/model" IDs.
fn known_models(driver: &V, custom: &[&str], manifest: &V) -> Vec<String> {
    if driver != "claudeAgent" || crate::claude::gateway(custom.iter().copied()) {
        return vec![];
    }
    crate::store::rows(&manifest["manifest"]["currentModels"]["claudeAgent"])
        .iter()
        .filter_map(V::as_str)
        .map(str::to_owned)
        .collect()
}
fn accounts(settings: &V, manifest: &V) -> Result<Vec<V>> {
    let instances = settings["providerInstances"]
        .as_object()
        .context("T3 provider list unavailable")?;
    Ok(instances.iter().filter(|(_,p)|!s(&p["driver"]).is_empty()).map(|(id,p)|{
        let custom=crate::store::rows(&p["config"]["customModels"]).iter().filter_map(|m|m.as_str().or_else(||m["id"].as_str())).collect::<Vec<_>>();
        let label=p["displayName"].as_str().filter(|v|!v.trim().is_empty()).unwrap_or(if id=="claudeAgent" {"Claude"} else {id});
        json!({"Instance":id,"Label":label,"Driver":p["driver"],"Enabled":p["enabled"]!=false,"Usage":p["usageAccess"]=="allowed","KnownModels":known_models(&p["driver"],&custom,manifest),"CustomModels":custom})
    }).collect())
}
/// Every model T3 lists for this instance, without asking the user.
pub fn listed_models(p: &V) -> impl Iterator<Item = &str> {
    crate::store::rows(&p["CustomModels"])
        .iter()
        .chain(crate::store::rows(&p["KnownModels"]))
        .filter_map(V::as_str)
}
pub fn has_template(b: &V, p: &V) -> bool {
    matches!(s(&p["Driver"]), "codex" | "antigravity")
        && crate::store::rows(&b["Accounts"])
            .iter()
            .any(|a| a["Driver"] == p["Driver"])
}

pub fn import(b: &mut V, p: &V) -> Result<()> {
    let inherit = has_template(b, p);
    let list = b["Accounts"]
        .as_array_mut()
        .context("Missing account catalog")?;
    let mut models = json!({});
    if inherit {
        for a in list.iter().filter(|a| a["Driver"] == p["Driver"]) {
            for (k, v) in a["Models"].as_object().context("Invalid catalog")? {
                models[k] = v.clone();
            }
        }
    }
    for id in listed_models(p) {
        if models.get(id).is_none() {
            models[id] = if matches!(s(&p["Driver"]), "codex" | "antigravity") {
                json!(["medium"])
            } else if p["Driver"] == "claudeAgent" {
                json!(crate::claude::levels(id))
            } else {
                json!(["default"])
            };
        }
    }
    if let Some(a) = list.iter_mut().find(|a| a["Instance"] == p["Instance"]) {
        ensure!(
            a["Driver"] == p["Driver"],
            "Provider changed. Check the binding."
        );
        a["Label"] = p["Label"].clone();
        for (id, levels) in models.as_object().unwrap() {
            if a["Models"].get(id).is_none() {
                a["Models"][id] = levels.clone();
            }
        }
        crate::claude::upgrade(a);
    } else {
        ensure!(
            models.as_object().is_some_and(|x| !x.is_empty()),
            "{} needs at least one model. Type a model ID from T3's model picker, then choose Add to priority.",
            s(&p["Label"])
        );
        let mut alias = s(&p["Instance"]).to_owned();
        while list
            .iter()
            .any(|a| s(&a["Alias"]).eq_ignore_ascii_case(&alias))
        {
            alias.push('_');
        }
        let mut account = json!({"Alias":alias,"Instance":p["Instance"],"Driver":p["Driver"],"Label":p["Label"],"Models":models,"SoftTokenBudget":null});
        crate::claude::upgrade(&mut account);
        list.push(account);
    }
    Ok(())
}

pub fn add_priority(b: &mut V, r: &V, p: &V) -> Result<()> {
    let mut candidate = b.clone();
    import(&mut candidate, p)?;
    let alias = crate::store::rows(&candidate["Accounts"])
        .iter()
        .find(|a| a["Instance"] == p["Instance"])
        .context("Missing instance")?["Alias"]
        .clone();
    let order = candidate["AccountOrder"]
        .as_array_mut()
        .context("Missing priority")?;
    if !order.contains(&alias) {
        order.push(alias);
    }
    crate::engine::validate(&candidate, r)?;
    *b = candidate;
    Ok(())
}
#[derive(Default, Clone)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub samples: usize,
    pub quota: Vec<Quota>,
    pub when: String,
}
impl Usage {
    /// Smallest remaining share and its window. Skip Antigravity's separate
    /// third-party pool, which routing ignores as well.
    pub fn lowest(&self) -> Option<(f32, &str)> {
        self.quota
            .iter()
            .filter(|q| !q.third_party)
            .filter_map(|q| {
                let left: f32 = q.percentage.trim_end_matches('%').parse().ok()?;
                Some((left, q.window.as_str()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}
#[derive(Clone)]
pub struct Quota {
    pub third_party: bool,
    pub name: String,
    pub window: String,
    pub percentage: String,
    pub reset: String,
}
fn codex(id: &str) -> Result<Usage> {
    let hex = id.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let folder = data()?.join("usage/codex-samples").join(hex);
    let mut total = Usage::default();
    let mut seen = std::collections::HashSet::new();
    for file in fs::read_dir(folder)?
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|v| v == "jsonl"))
    {
        if !file.file_type()?.is_file() {
            continue;
        }
        for line in BufReader::new(fs::File::open(file.path())?)
            .lines()
            .map_while(Result::ok)
        {
            let Ok(v) = serde_json::from_str::<V>(&line) else {
                continue;
            };
            let payload = &v["payload"];
            let id = s(&payload["response_id"]);
            if v["type"] != "token_usage_record" || !id.is_empty() && !seen.insert(id.to_owned()) {
                continue;
            }
            let usage = &payload["usage"];
            total.samples += 1;
            total.input = total
                .input
                .saturating_add(usage["input_tokens"].as_u64().unwrap_or(0));
            total.output = total
                .output
                .saturating_add(usage["output_tokens"].as_u64().unwrap_or(0));
            if s(&v["timestamp"]) > total.when.as_str() {
                total.when = s(&v["timestamp"]).to_owned()
            }
        }
    }
    Ok(total)
}
fn antigravity(id: &str) -> Result<Usage> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let hash = format!("{:x}", Sha256::digest(id.as_bytes()));
    let profile = data()?
        .join("providers/antigravity")
        .join(hash)
        .join("antigravity-acp");
    let agy =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Local app data unavailable")?)
            .join("agy/bin/agy.exe");
    ensure!(
        profile.is_dir() && agy.is_file(),
        "No CLI profile available"
    );
    // Run the vendor's quota command in a disposable HOME. The CLI and ACP use
    // different folder names for the same profile. No token files are copied.
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join(".gemini");
    fs::create_dir(&folder)?;
    let link = folder.join("antigravity-cli");
    junction::create(&profile, &link)?;
    let result = (|| -> Result<Usage> {
        let mut child = Command::new(agy)
            .current_dir(temp.path())
            .creation_flags(0x08000000)
            .env("USERPROFILE", temp.path())
            .env("HOME", temp.path())
            .env_remove("GEMINI_HOME")
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
            .env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0")
            .args(["--log-file", "usage.log", "usage", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(18) {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Quota query timed out")
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let out = child.wait_with_output()?;
        ensure!(out.status.success(), "Quota unavailable");
        let v: V = serde_json::from_slice(&out.stdout)?;
        let mut u = Usage {
            when: chrono::Local::now().format("%H:%M:%S").to_string(),
            ..Default::default()
        };
        for row in s(&v["response"]).lines() {
            let fields = row.split('\t').collect::<Vec<_>>();
            if fields.len() >= 3 && fields[2].ends_with('%') {
                u.quota.push(Quota {
                    third_party: ["claude", "gpt"]
                        .iter()
                        .any(|name| fields[0].to_lowercase().contains(name)),
                    name: fields[0].to_owned(),
                    window: fields[1].to_owned(),
                    percentage: fields[2].to_owned(),
                    reset: fields.get(3).unwrap_or(&"").to_string(),
                });
            }
        }
        Ok(u)
    })();
    junction::delete(&link)?;
    result
}
fn limits(account: &V) -> Vec<Quota> {
    let limits = &account["limits"];
    if limits["unavailable"] == true { return vec![]; }
    crate::store::rows(&limits["windows"]).iter().filter_map(|w| {
        let left = w["remainingPercent"].as_f64().or_else(||w["usedPercent"].as_f64().map(|n|100.-n))?;
        let label = if w["windowDurationMins"] == 300 && matches!(s(&account["driver"]), "codex" | "claudeAgent") {
            "5h"
        } else { s(&w["label"]) };
        let name = if s(&w["id"]).starts_with("gemini-") && !label.starts_with("Gemini") {"Gemini"} else {""};
        Some(Quota {third_party:s(&w["id"]).starts_with("3p-"),name:name.into(),window:label.into(),percentage:format!("{}%",left.clamp(0.,100.)),reset:s(&w["resetsAt"]).into()})
    }).collect()
}
#[test]
fn remaining_windows() {
    let a=json!({"driver":"codex","limits":{"windows":[{"usedPercent":81,"windowDurationMins":300},{"remainingPercent":0,"label":"Weekly"},{"label":"Unknown"}]}});
    let q=limits(&a);
    assert_eq!(q.len(),2);
    assert_eq!((&q[0].window[..],&q[0].percentage[..]),("5h","19%"));
    assert_eq!(q[1].percentage,"0%");
    let mut u=Usage { quota:q, ..Default::default() };
    assert_eq!(u.lowest(), Some((0.,"Weekly")));
    u.quota[1].third_party=true;
    assert_eq!(u.lowest(), Some((19.,"5h")));
}
pub fn usage(probe: bool) -> Result<BTreeMap<String, Usage>> {
    let mut out = BTreeMap::new();
    let cached = crate::live::command_in(&data()?, &["usage","limits"], None)
        .ok().filter(|(code,_)|*code==0).map(|(_,v)|v).unwrap_or_default();
    for p in discover()?.iter().filter(|p| p["Usage"] == true) {
        let id = s(&p["Instance"]);
        let mut u = if p["Driver"] == "codex" { codex(id).unwrap_or_default() } else { Usage::default() };
        if let Some(a)=crate::store::rows(&cached["accounts"]).iter().find(|a|
            a["driver"]==p["Driver"] && s(&a["id"]).split_once(':').map_or(s(&a["id"]),|(_,v)|v)==id) {
            u.quota=limits(a);
        }
        if probe && p["Driver"]=="antigravity" && u.quota.is_empty()
            && let Ok(report)=antigravity(id) { u=report; }
        if u.samples>0 || !u.quota.is_empty() { out.insert(id.to_string(),u); }
    }
    Ok(out)
}
#[test]
fn imported_accounts_stay_inactive() {
    let mut b = json!({"Accounts":[{"Alias":"a","Driver":"codex","Instance":"first","Models":{"a":["low"]}}],"AccountOrder":["a"]});
    import(
        &mut b,
        &json!({"Instance":"second","Driver":"codex","Label":"Second"}),
    )
    .unwrap();
    assert_eq!(crate::store::rows(&b["Accounts"]).len(), 2);
    assert_eq!(b["AccountOrder"], json!(["a"]));
}

#[test]
#[ignore = "queries local T3 usage metadata and the vendor quota CLI"]
fn check_configured_usage() {
    let accounts = discover().unwrap();
    let results = usage(true).unwrap();
    for a in &accounts {
        let id = s(&a["Instance"]);
        let u = results.get(id);
        println!(
            "{id}  local samples={}   quota rows={}",
            u.is_some_and(|v| v.samples > 0),
            u.map_or(0, |v| v.quota.len())
        );
        if a["Driver"] == "antigravity" && a["Usage"] == true {
            assert!(u.is_some_and(|v| !v.quota.is_empty()));
        }
    }
}

#[test]
fn discovery_includes_new_drivers_and_omits_disabled_and_private_data() {
    let settings = json!({"providerInstances":{
        "one":{"driver":"codex"},
        "two":{"driver":"claudeAgent","displayName":"Alternate","enabled":true,"secret":"omit-me"},
        "three":{"driver":"codex","enabled":false}
    }});
    let manifest = json!({"manifest":{"currentModels":{"claudeAgent":["claude-opus-5-5"]}}});
    let inventory = accounts(&settings, &manifest).unwrap();
    assert_eq!(inventory.len(), 3);
    for p in &inventory {
        let known = p["Driver"] == "claudeAgent";
        assert_eq!(listed_models(p).count(), usize::from(known));
    }
    assert!(known_models(&json!("claudeAgent"), &["vendor/model:free"], &manifest).is_empty());
    assert!(known_models(&json!("claudeAgent"), &[], &V::Null).is_empty());
    let found: Vec<_> = inventory.iter().filter(|p| p["Enabled"] == true).collect();
    assert_eq!(found.len(), 2);
    assert!(
        found
            .iter()
            .any(|p| p["Driver"] == "claudeAgent" && p["Label"] == "Alternate")
    );
    assert!(!json!(found).to_string().contains("omit-me"));
}
