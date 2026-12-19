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
fn data() -> Result<PathBuf> {
    Ok(std::env::var_os("T3CODE_HOME")
        .map(PathBuf::from)
        .unwrap_or(home()?.join(".t3"))
        .join("userdata"))
}
pub fn discover() -> Result<Vec<V>> {
    let settings: V = serde_json::from_slice(&fs::read(data()?.join("settings.json"))?)?;
    let instances = settings["providerInstances"]
        .as_object()
        .context("T3 provider list unavailable")?;
    Ok(instances.iter().filter(|(_,p)|p["enabled"]!=false && matches!(s(&p["driver"]),"codex"|"antigravity")).map(|(id,p)|{
        json!({"Instance":id,"Label":p["displayName"].as_str().unwrap_or(id),"Driver":p["driver"],"Usage":p["usageAccess"]=="allowed"})
    }).collect())
}
pub fn import(b: &mut V, p: &V) -> Result<()> {
    let list = b["Accounts"]
        .as_array_mut()
        .context("Missing account catalog")?;
    if let Some(a) = list.iter_mut().find(|a| a["Instance"] == p["Instance"]) {
        ensure!(
            a["Driver"] == p["Driver"],
            "Provider changed. Check the binding."
        );
        a["Label"] = p["Label"].clone();
    } else {
        let mut alias = s(&p["Instance"]).to_owned();
        while list.iter().any(|a| a["Alias"] == alias) {
            alias.push('_');
        }
        let mut models = json!({});
        for a in list.iter().filter(|a| a["Driver"] == p["Driver"]) {
            for (k, v) in a["Models"].as_object().context("Invalid catalog")? {
                models[k] = v.clone()
            }
        }
        ensure!(
            models.as_object().is_some_and(|x| !x.is_empty()),
            "No model template for this provider"
        );
        list.push(json!({"Alias":alias,"Instance":p["Instance"],"Driver":p["Driver"],"Label":p["Label"],"Models":models,"SoftTokenBudget":null}));
    }
    Ok(())
}
#[derive(Default, Clone)]
pub struct Usage {
    pub sampled: u64,
    pub quota: Vec<String>,
    pub when: String,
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
            if v["type"] != "token_usage_record"
                || !seen.insert(s(&payload["response_id"]).to_string())
            {
                continue;
            }
            let usage = &payload["usage"];
            total.sampled += usage["input_tokens"].as_u64().unwrap_or(0)
                + usage["output_tokens"].as_u64().unwrap_or(0);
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
                u.quota.push(format!(
                    "{}    {}    {}    {}",
                    fields[0],
                    fields[1],
                    fields[2],
                    fields.get(3).unwrap_or(&"")
                ));
            }
        }
        Ok(u)
    })();
    junction::delete(&link)?;
    result
}
pub fn usage(probe: bool) -> Result<BTreeMap<String, Usage>> {
    let mut out = BTreeMap::new();
    for p in discover()?.iter().filter(|p| p["Usage"] == true) {
        let id = s(&p["Instance"]);
        let u = if p["Driver"] == "codex" {
            codex(id)
        } else if probe {
            antigravity(id)
        } else {
            continue;
        };
        if let Ok(u) = u {
            out.insert(id.to_string(), u);
        }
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
            u.is_some_and(|v| v.sampled > 0),
            u.map_or(0, |v| v.quota.len())
        );
        if a["Driver"] == "antigravity" && a["Usage"] == true {
            assert!(u.is_some_and(|v| !v.quota.is_empty()));
        }
    }
}
