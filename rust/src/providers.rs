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
    let path = data.join("settings.json");
    let text = fs::read_to_string(&path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut settings: V = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("Invalid JSON in {}", path.display()))?;
    add_defaults(&mut settings, data)?;
    // T3 refreshes this public catalog itself. Without it, the desktop app asks for a model ID.
    let manifest = fs::read(data.join("model-manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut found = accounts(&settings, &manifest)?;
    for account in &mut found {
        let gateway = crate::claude::gateway(listed_models(account));
        account["Models"] = json!(t3_models(data, s(&account["Instance"]), s(&account["Driver"]), gateway));
    }
    Ok(found)
}
/// T3 always has a Codex and a Claude account, and saves them only once they are edited.
/// Add the ones that it reports as signed in.
fn add_defaults(settings: &mut V, data: &std::path::Path) -> Result<()> {
    let saved = settings.as_object_mut().context("T3 settings are not an object")?;
    let saved = saved.entry("providerInstances").or_insert_with(|| json!({}));
    let saved = saved.as_object_mut().context("T3 setting providerInstances is not an object")?;
    for id in ["codex", "claudeAgent"] {
        let state = t3_state(data, id);
        if !saved.contains_key(id)
            && state["status"] == "ready"
            && state["enabled"] != false
            && state["auth"]["status"] != "unauthenticated"
        {
            saved.insert(id.into(), json!({"driver": id}));
        }
    }
    Ok(())
}
/// What T3 last saw for an account, or null. It also holds private data, so callers
/// only take the fields they need.
fn t3_state(data: &std::path::Path, instance: &str) -> V {
    let safe = !instance.is_empty()
        && instance.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        && !instance.starts_with('.');
    safe
        .then(|| data.parent().map(|t3| t3.join("caches").join(format!("{instance}.json"))))
        .flatten()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}
/// The models T3 itself offers for an account, from the list it refreshes.
fn t3_models(data: &std::path::Path, instance: &str, driver: &str, gateway: bool) -> Vec<V> {
    let list = t3_state(data, instance);
    // A signed-out or failing provider can report a partial list.
    if list["status"] != "ready" || list["enabled"] == false {
        return vec![];
    }
    crate::store::rows(&list["models"])
        .iter()
        // One ID the router cannot save would keep every account from being updated.
        .filter(|m| crate::engine::model_id(s(&m["slug"])).is_ok() && (!gateway || m["isCustom"] == true))
        .map(|m| {
            json!({"Id":m["slug"],"Name":m["name"].as_str().unwrap_or(s(&m["slug"])),"Levels":effort_levels(m, driver, gateway),
                "Default":m["isDefault"]==true,"Legacy":m["isLegacy"]==true})
        })
        .collect()
}
/// The effort levels T3 offers for a model, as the router saves them.
fn effort_levels(model: &V, driver: &str, gateway: bool) -> Vec<String> {
    let option = match driver {
        "codex" => "reasoningEffort",
        "antigravity" => "thought_level",
        "claudeAgent" if !gateway => "effort",
        _ => return vec!["default".into()],
    };
    let mut levels: Vec<String> = crate::store::rows(&model["capabilities"]["optionDescriptors"])
        .iter()
        .filter(|o| o["id"] == option)
        .flat_map(|o| crate::store::rows(&o["options"]))
        .filter_map(|level| level["id"].as_str().map(str::to_owned))
        .collect();
    // Default sends no level. Claude offers it as a choice of its own.
    if levels.is_empty() || driver == "claudeAgent" {
        levels.insert(0, "default".into());
    }
    levels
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
/// The models to offer for this instance, without asking the user. T3's own list
/// comes first. Its older models stay out unless they are already saved.
pub fn listed_models(p: &V) -> impl Iterator<Item = &str> {
    let own = crate::store::rows(&p["Models"]);
    let settings = own.is_empty();
    own.iter()
        .filter(|m| m["Legacy"] != true)
        .map(|m| &m["Id"])
        .chain(
            ["CustomModels", "KnownModels"]
                .into_iter()
                .filter(move |_| settings)
                .flat_map(|key| crate::store::rows(&p[key])),
        )
        .filter_map(V::as_str)
}
/// Display names by model ID, as T3 shows them.
pub fn names(inventory: &[V]) -> BTreeMap<String, String> {
    inventory
        .iter()
        .flat_map(|p| crate::store::rows(&p["Models"]))
        .map(|m| (s(&m["Id"]).to_owned(), s(&m["Name"]).to_owned()))
        .collect()
}
/// Whether an account's models are copied from another one, as T3 lists none.
pub fn has_template(b: &V, p: &V) -> bool {
    matches!(s(&p["Driver"]), "codex" | "antigravity")
        && crate::store::rows(&p["Models"]).is_empty()
        && crate::store::rows(&b["Accounts"])
            .iter()
            .any(|a| a["Driver"] == p["Driver"])
}

pub fn import(b: &mut V, p: &V) -> Result<()> {
    let inherit = has_template(b, p);
    let keep = crate::store::rows(&b["Accounts"]).iter().find(|a| a["Instance"] == p["Instance"]);
    let keep = keep.map_or(vec![], |a| named(b, &a["Alias"]));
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
    for m in crate::store::rows(&p["Models"]).iter().filter(|m| m["Legacy"] != true) {
        models[s(&m["Id"])] = m["Levels"].clone();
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
        sync_account(a, p, &keep);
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
        sync_account(&mut account, p, &keep);
        list.push(account);
    }
    fit_saved(b);
    Ok(())
}

/// Models of an account that other settings name: tool thinking, script steps and
/// saved model profiles. Those settings would be invalid without them.
fn named(b: &V, alias: &V) -> Vec<String> {
    let saved = |book: &str| b[book].as_object().into_iter().flat_map(|all| all.values());
    let steps = saved("MissionProfiles").flat_map(|p| crate::store::rows(&p["steps"])).filter(|s| s["Pin"] == *alias);
    let choices = saved("ModelProfiles").filter_map(|p| p["overrides"][s(alias)].as_object());
    steps
        .chain(choices.flat_map(|c| c.values()))
        .chain(Some(&b["ToolThinking"]).filter(|t| t["Account"] == *alias))
        .map(|choice| s(&choice["Model"]).to_owned())
        .filter(|id| !id.is_empty())
        .collect()
}

/// Move choices to a level their model still has.
fn fit(choices: Option<&mut V>, models: &V) {
    for choice in choices.and_then(V::as_object_mut).into_iter().flat_map(|c| c.values_mut()) {
        let levels = crate::store::rows(&models[s(&choice["Model"])]);
        if !levels.is_empty() && !levels.contains(&choice["Effort"]) {
            choice["Effort"] = crate::engine::nearest_effort(levels, s(&choice["Effort"]));
        }
    }
}

/// Do the same for saved model profiles, so each one can still be selected.
fn fit_saved(b: &mut V) {
    let accounts = b["Accounts"].clone();
    let book = b.get_mut("ModelProfiles").and_then(V::as_object_mut);
    for profile in book.into_iter().flat_map(|all| all.values_mut()) {
        for a in crate::store::rows(&accounts) {
            fit(profile.get_mut("overrides").and_then(|o| o.get_mut(s(&a["Alias"]))), &a["Models"]);
        }
    }
}

/// Bring one saved account in line with T3's list. Models in `keep` stay even
/// when T3 no longer lists them. Returns whether anything changed.
fn sync_account(a: &mut V, p: &V, keep: &[String]) -> bool {
    let listed = crate::store::rows(&p["Models"]);
    if listed.is_empty() || a["Driver"] != p["Driver"] {
        return false;
    }
    let before = a.clone();
    let mut models = serde_json::Map::new();
    let saved = before["Models"].as_object();
    for m in listed {
        let id = s(&m["Id"]);
        if m["Legacy"] != true || saved.is_some_and(|s| s.contains_key(id)) {
            models.insert(id.to_owned(), m["Levels"].clone());
        }
    }
    let chosen = before["ProfileOverrides"].as_object().into_iter().flat_map(|o| o.values());
    let chosen: Vec<&str> = chosen.map(|c| s(&c["Model"])).chain(keep.iter().map(String::as_str)).collect();
    for (id, levels) in saved.into_iter().flatten() {
        if chosen.contains(&id.as_str()) && !models.contains_key(id) {
            models.insert(id.clone(), levels.clone());
        }
    }
    a["Models"] = V::Object(models);
    let first = listed.iter().find(|m| m["Default"] == true);
    if let Some(m) = first {
        a["DefaultModel"] = m["Id"].clone();
    }
    crate::claude::upgrade(a);
    let models = a["Models"].clone();
    fit(a.get_mut("ProfileOverrides"), &models);
    *a != before
}

/// Update every saved account that T3 lists models for. Returns the labels of
/// the accounts that changed.
pub fn sync(b: &mut V, inventory: &[V]) -> Vec<String> {
    let keep: Vec<_> = crate::store::rows(&b["Accounts"]).iter().map(|a| named(b, &a["Alias"])).collect();
    let mut changed = vec![];
    for (a, keep) in b["Accounts"].as_array_mut().into_iter().flatten().zip(keep) {
        let Some(p) = inventory.iter().find(|p| p["Instance"] == a["Instance"]) else {
            continue;
        };
        let models = a["Models"].clone();
        if sync_account(a, p, &keep) && a["Models"] != models {
            changed.push(s(&a["Label"]).to_owned());
        }
    }
    fit_saved(b);
    changed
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
    /// The first limit at or below its level. Like routing, this skips
    /// Antigravity's third-party pool and limits that have reset since.
    pub fn reached(&self, level: impl Fn(&str) -> f64) -> Option<&Quota> {
        let now = chrono::Utc::now();
        self.quota.iter().find(|q| {
            !q.third_party
                && q.left().is_some_and(|left| f64::from(left) <= level(&q.id))
                && !chrono::DateTime::parse_from_rfc3339(&q.reset).is_ok_and(|t| t <= now)
        })
    }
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
    /// T3's ID for the limit. Empty when another program reported it.
    pub id: String,
    pub third_party: bool,
    pub name: String,
    pub window: String,
    pub percentage: String,
    pub reset: String,
    /// How long the limit's window lasts, if known.
    pub minutes: Option<i64>,
}
impl Quota {
    /// Where this limit is heading at the speed it was used so far.
    pub fn outlook(&self, now: chrono::DateTime<chrono::Utc>) -> Option<crate::forecast::Outlook> {
        let reset = chrono::DateTime::parse_from_rfc3339(&self.reset).ok()?.timestamp_millis();
        let left = f64::from(self.left()?);
        crate::forecast::Reading { left, reset, minutes: self.minutes? }.outlook(now.timestamp_millis())
    }
    pub fn left(&self) -> Option<f32> {
        self.percentage.trim_end_matches('%').parse().ok()
    }
    pub fn title(&self) -> String {
        format!("{} {}", self.name, self.window).trim().to_owned()
    }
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
                    id: String::new(),
                    third_party: ["claude", "gpt"]
                        .iter()
                        .any(|name| fields[0].to_lowercase().contains(name)),
                    name: fields[0].to_owned(),
                    window: fields[1].to_owned(),
                    percentage: fields[2].to_owned(),
                    reset: fields.get(3).unwrap_or(&"").to_string(),
                    minutes: None,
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
        Some(Quota {id:crate::availability::window_id(w).into(),third_party:s(&w["id"]).starts_with("3p-"),name:name.into(),window:label.into(),percentage:format!("{}%",left.clamp(0.,100.)),reset:s(&w["resetsAt"]).into(),minutes:crate::forecast::minutes(w)})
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
    assert_eq!(u.reached(|_|0.).unwrap().window,"Weekly");
    u.quota[1].third_party=true;
    assert!(u.reached(|_|18.).is_none());
    assert_eq!(u.reached(|_|19.).unwrap().window,"5h");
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
fn models_come_from_the_list_t3_keeps_for_each_account() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("userdata");
    let caches = dir.path().join("caches");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&caches).unwrap();
    let write = |file: PathBuf, v: V| fs::write(file, v.to_string()).unwrap();
    write(data.join("settings.json"), json!({"providerInstances":{
        "gem":{"driver":"antigravity"},
        "gate":{"driver":"claudeAgent","config":{"customModels":["vendor/x:free"]}},
        "claudeAgent":{"driver":"claudeAgent"},
        "off":{"driver":"codex"}
    }}));
    let effort = |id: &str, levels: &[&str]| json!({"optionDescriptors":[{"id":"other","options":[{"id":"no"}]},
        {"id":id,"options":levels.iter().map(|l| json!({"id":l})).collect::<Vec<_>>()}]});
    let lists = |gem: V| {
        write(caches.join("gem.json"), json!({"status":"ready","auth":{"email":"omit-me"},"models":gem}));
        write(caches.join("gate.json"), json!({"status":"ready","models":[
            {"slug":"claude-opus-5-5","capabilities":effort("effort", &["low"])},{"slug":"vendor/x:free","isCustom":true}]}));
        write(caches.join("claudeAgent.json"), json!({"status":"ready","models":[
            {"slug":"claude-opus-5-5","name":"Claude Opus 5.5","isDefault":true,"capabilities":effort("effort", &["low","high"])},
            {"slug":"claude-opus-4-5","isLegacy":true}]}));
        write(caches.join("off.json"), json!({"status":"error","models":[{"slug":"old"}]}));
    };
    lists(json!([
        {"slug":"gemini-helium","isDefault":true,"capabilities":effort("thought_level", &["low","high"])},
        {"slug":"gemini-orchestrator"}
    ]));
    let find = |id: &str| inventory_in(&data).unwrap().into_iter().find(|p| p["Instance"] == id).unwrap();
    assert!(!json!(inventory_in(&data).unwrap()).to_string().contains("omit-me"));
    assert_eq!(names(&[find("claudeAgent")])["claude-opus-5-5"], "Claude Opus 5.5");
    assert!(find("off")["Models"].as_array().unwrap().is_empty());
    // Another Antigravity account has different models. The new one does not copy them.
    let mut b = json!({"Accounts":[{"Alias":"first","Driver":"antigravity","Instance":"first","Models":{"gemini-neon":["low"]}}]});
    for id in ["gem", "gate", "claudeAgent"] {
        import(&mut b, &find(id)).unwrap();
    }
    assert_eq!(b["Accounts"][1]["Models"], json!({"gemini-helium":["low","high"],"gemini-orchestrator":["default"]}));
    assert_eq!(b["Accounts"][1]["DefaultModel"], "gemini-helium");
    assert_eq!(b["Accounts"][2]["Models"], json!({"vendor/x:free":["default"]}));
    assert_eq!(b["Accounts"][3]["Models"], json!({"claude-opus-5-5":["default","low","high"]}));
    // T3 swaps a model and drops a level. Chosen models stay, with a level they still have.
    b["Accounts"][1]["ProfileOverrides"] = json!({"Build":{"Model":"gemini-helium","Effort":"high"}});
    b["ToolThinking"] = json!({"Account":"gem","Model":"gemini-orchestrator"});
    lists(json!([
        {"slug":"gemini-helium","capabilities":effort("thought_level", &["low","medium"])},
        {"slug":"gemini-carbon","isDefault":true,"capabilities":effort("thought_level", &["low"])}
    ]));
    let inventory = inventory_in(&data).unwrap();
    assert_eq!(sync(&mut b, &inventory), ["gem"]);
    assert_eq!(b["Accounts"][1]["Models"], json!({"gemini-carbon":["low"],"gemini-helium":["low","medium"],"gemini-orchestrator":["default"]}));
    assert_eq!(b["Accounts"][1]["ProfileOverrides"]["Build"]["Effort"], "medium");
    assert_eq!(b["Accounts"][0]["Models"], json!({"gemini-neon":["low"]}));
    let once = b.clone();
    assert!(sync(&mut b, &inventory).is_empty());
    assert_eq!(b, once);
    // A saved profile and tool thinking still name models T3 has dropped. Both keep
    // working, also when the account is added again.
    let pair = |model: &str, effort: &str| json!({"overrides":{"gem":{"Build":{"Model":model,"Effort":effort}}}});
    b["ModelProfiles"] = json!({"Old":pair("gemini-carbon", "low"),"Other":pair("gemini-helium", "medium")});
    // One ID the router cannot save does not stop the rest.
    lists(json!([{"slug":"gemini-helium","capabilities":effort("thought_level", &["low"])},{"slug":"gemini-new[1m]"}]));
    let kept = json!({"gemini-carbon":["low"],"gemini-helium":["low"],"gemini-orchestrator":["default"]});
    sync(&mut b, &inventory_in(&data).unwrap());
    assert_eq!(b["Accounts"][1]["Models"], kept);
    assert_eq!(b["ModelProfiles"], json!({"Old":pair("gemini-carbon", "low"),"Other":pair("gemini-helium", "low")}));
    import(&mut b, &find("gem")).unwrap();
    assert_eq!(b["Accounts"][1]["Models"], kept);
    lists(json!([
        {"slug":"gemini-helium","capabilities":effort("thought_level", &["low","medium"])},
        {"slug":"gemini-carbon","isDefault":true,"capabilities":effort("thought_level", &["low"])}
    ]));
    // Accounts without choices of their own still pass the settings check.
    let mut b: V = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
    let r: V = serde_json::from_str(include_str!("../../routes.json")).unwrap();
    for id in ["gem", "gate", "claudeAgent"] {
        add_priority(&mut b, &r, &find(id)).unwrap();
    }
    sync(&mut b, &inventory);
    crate::engine::validate(&b, &r).unwrap();
}

#[test]
fn accounts_t3_has_not_saved_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("userdata");
    let caches = dir.path().join("caches");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&caches).unwrap();
    let settings = |v: V| fs::write(data.join("settings.json"), v.to_string()).unwrap();
    let state = |id: &str, v: V| fs::write(caches.join(format!("{id}.json")), v.to_string()).unwrap();
    let found = || discover_in(&data).unwrap().iter().map(|p| s(&p["Instance"]).to_owned()).collect::<Vec<_>>();
    // A new T3 Code saves no accounts.
    settings(json!({"defaultTheme":"dark"}));
    assert!(found().is_empty());
    state("codex", json!({"status":"ready","enabled":true,"auth":{"status":"authenticated"},"models":[{"slug":"gpt-6-luna"}]}));
    state("claudeAgent", json!({"status":"error","enabled":true,"auth":{"status":"unauthenticated"}}));
    state("antigravity", json!({"status":"disabled","enabled":false}));
    assert_eq!(found(), ["codex"]);
    assert_eq!(discover_in(&data).unwrap()[0]["Models"][0]["Id"], "gpt-6-luna");
    // After one account is edited, T3 saves that one and still has the other.
    state("claudeAgent", json!({"status":"ready","auth":{"status":"authenticated"}}));
    settings(json!({"providerInstances":{"codex":{"driver":"codex","displayName":"Main"}}}));
    assert_eq!(found().len(), 2);
    settings(json!({"providerInstances":{"codex":{"driver":"codex"},"claudeAgent":{"driver":"claudeAgent","enabled":false}}}));
    assert_eq!(found(), ["codex"]);
    // Broken settings still name the file.
    fs::write(data.join("settings.json"), "{").unwrap();
    assert!(format!("{:#}", discover_in(&data).unwrap_err()).contains("settings.json"));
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
