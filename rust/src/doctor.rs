//! Checks an installation and says how to repair what does not work. Reads only.
use crate::{
    live, providers,
    store::{self, Store, rows, s},
};
use serde_json::{Value as V, json};
use std::{
    net::{SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ok,
    /// Works, with a limitation the user may want to know about.
    Note,
    Problem,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub name: &'static str,
    pub state: State,
    pub detail: String,
    /// What to do about it. Empty when nothing is wrong.
    pub fix: &'static str,
}

fn check(name: &'static str, state: State, detail: impl Into<String>, fix: &'static str) -> Check {
    Check { name, state, detail: detail.into(), fix }
}

fn json_file(path: &Path) -> V {
    store::read(path).unwrap_or_default()
}

/// Every check, for this router folder and T3's data folder.
pub fn run(st: &Store) -> Vec<Check> {
    let mut found = Vec::new();
    let bindings = match st.config() {
        Ok((bindings, _)) => {
            found.push(check("Settings", State::Ok, "Settings and routing rules are valid.", ""));
            bindings
        }
        Err(e) => {
            found.push(check("Settings", State::Problem, format!("{e:#}"),
                "Correct bindings.local.json or routes.json, or run the installer again."));
            return found;
        }
    };
    found.push(match live::cli() {
        Ok(path) => check("T3 command line", State::Ok, path.display().to_string(), ""),
        Err(e) => check("T3 command line", State::Problem, format!("{e:#}"),
            "Open T3 Code once so it installs its command line tool."),
    });
    found.push(accounts(&bindings));
    let limited = crate::availability::limited(&st.root, &bindings);
    if !limited.is_empty() {
        found.push(check("Limits", State::Note, format!("Out of quota: {}", limited.join(", ")),
            "The router skips these accounts until they reset."));
    }
    if let Ok(data) = providers::data() {
        found.push(server(&st.root, &data));
        found.push(extension(&data));
    }
    found
}

fn accounts(bindings: &V) -> Check {
    const NAME: &str = "Accounts";
    let known = match providers::inventory() {
        Ok(known) => known,
        Err(e) => return check(NAME, State::Problem, format!("{e:#}"), "Open T3 Code once and sign in to an account."),
    };
    let excluded = rows(&bindings["ExcludedAccounts"]);
    let used: Vec<&V> = rows(&bindings["AccountOrder"])
        .iter()
        .filter(|alias| !excluded.contains(alias))
        .filter_map(|alias| rows(&bindings["Accounts"]).iter().find(|a| a["Alias"] == *alias))
        .collect();
    if used.is_empty() {
        return check(NAME, State::Problem, "Every account is excluded from routing.", "Include at least one account in Accounts.");
    }
    let missing: Vec<_> = used
        .iter()
        .filter(|a| !known.iter().any(|p| p["Instance"] == a["Instance"] && p["Enabled"] == true))
        .map(|a| s(&a["Label"]))
        .collect();
    if missing.is_empty() {
        check(NAME, State::Ok, format!("{} accounts are ready in T3 Code.", used.len()), "")
    } else {
        check(NAME, State::Problem, format!("Not enabled in T3 Code: {}", missing.join(", ")),
            "Enable them in T3 Code under Settings, Providers, or remove them from priority.")
    }
}

fn server(root: &Path, data: &Path) -> Check {
    const NAME: &str = "MCP server";
    const FIX: &str = "Close T3 Code, then run the installer again.";
    let entry = &json_file(&data.join("settings.json"))["mcpServers"]["t3-model-router"];
    let command = s(&entry["transport"]["command"]);
    if command.is_empty() {
        check(NAME, State::Problem, "T3 Code has no t3-model-router entry.", FIX)
    } else if !Path::new(command).is_file() {
        check(NAME, State::Problem, format!("Missing program: {command}"), FIX)
    } else if entry["enabled"] == false {
        check(NAME, State::Note, "Turned off in T3 Code.", "Turn it on under Settings, MCP servers to route from a chat.")
    } else if !rows(&entry["transport"]["args"]).iter().any(|arg| {
        s(arg).trim_end_matches(['\\', '/']).eq_ignore_ascii_case(root.to_string_lossy().trim_end_matches(['\\', '/']))
    }) {
        check(NAME, State::Note, "T3 Code uses another router folder.", "Run the installer for this folder to change it.")
    } else {
        check(NAME, State::Ok, command, "")
    }
}

fn extension(data: &Path) -> Check {
    const NAME: &str = "T3 Code extension";
    const UPDATE: &str = "Check for a router update. Routing through the MCP server still works.";
    let directory = json_file(&data.join("desktop-settings.json"))["customFrontend"]["directory"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let page = Path::new(&directory);
    if directory.is_empty() || !page.join("router-gateway.mjs").is_file() {
        return check(NAME, State::Note, "Not in use. Messages are not routed before they are sent.",
            "Run the installer to add the Router switch to T3 Code.");
    }
    let config = page.parent().map(|folder| json_file(&folder.join("bridge.json"))).unwrap_or_default();
    if !s(&config["problem"]).is_empty() {
        return check(NAME, State::Problem, "This T3 Code build changed too much for it. T3 Code uses its own interface after a restart.", UPDATE);
    }
    let port = config["port"].as_u64().and_then(|n| u16::try_from(n).ok()).unwrap_or_default();
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    if port != 0 && TcpStream::connect_timeout(&address, Duration::from_millis(600)).is_ok() {
        let missing = rows(&config["missing"]);
        let labels: Vec<_> = missing.iter().map(|feature| s(&feature["label"])).collect();
        if missing.iter().any(|feature| feature["id"] == "routing") {
            check(NAME, State::Problem, "This T3 Code build changed the code it connects to. Messages are sent without routing.", UPDATE)
        } else if config["only"] == "usage" {
            check(NAME, State::Note, "Shows account usage only. Messages are not routed before they are sent.",
                "Run the installer and choose T3 Model Router to add the Router switch.")
        } else if !labels.is_empty() {
            check(NAME, State::Note, format!("Works, but this T3 Code build has no place for: {}", labels.join(", ")), UPDATE)
        } else {
            check(NAME, State::Ok, "Its local bridge answers.", "")
        }
    } else {
        check(NAME, State::Problem, "Its local bridge is not running.",
            "Sign out of Windows and in again, or run the installer.")
    }
}

/// The same report for the command line and for scripts.
pub fn report(st: &Store) -> V {
    let checks = run(st);
    let word = |state| match state {
        State::Ok => "ok",
        State::Note => "note",
        State::Problem => "problem",
    };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "root": st.root,
        "healthy": checks.iter().all(|c| c.state != State::Problem),
        "checks": checks.iter().map(|c| {
            json!({"name":c.name,"state":word(c.state),"detail":c.detail,"fix":c.fix})
        }).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_server_entry_must_exist_and_point_to_this_folder() {
        let d = tempfile::tempdir().unwrap();
        let (root, data) = (d.path().join("Router"), d.path().join("userdata"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&data).unwrap();
        assert_eq!(server(&root, &data).state, State::Problem);
        let program = root.join("RouterMcp.exe");
        let write = |folder: &Path, enabled: bool| {
            let entry = json!({"enabled":enabled,"transport":{"command":program,"args":["--root",folder]}});
            store::atomic(&data.join("settings.json"), &json!({"mcpServers":{"t3-model-router":entry}})).unwrap();
        };
        write(&root, true);
        assert_eq!(server(&root, &data).state, State::Problem);
        fs::write(&program, "").unwrap();
        assert_eq!(server(&root, &data).state, State::Ok);
        write(&root, false);
        assert_eq!(server(&root, &data).state, State::Note);
        write(d.path(), true);
        assert_eq!(server(&root, &data).state, State::Note);
    }

    #[test]
    fn a_stopped_bridge_is_a_problem_and_a_running_one_is_not() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(extension(d.path()).state, State::Note);
        let page = d.path().join("bundle").join("frontend");
        fs::create_dir_all(&page).unwrap();
        fs::write(page.join("router-gateway.mjs"), "").unwrap();
        store::atomic(&d.path().join("desktop-settings.json"), &json!({"customFrontend":{"directory":page}})).unwrap();
        assert_eq!(extension(d.path()).state, State::Problem);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        store::atomic(&d.path().join("bundle/bridge.json"), &json!({"port":port})).unwrap();
        assert_eq!(extension(d.path()).state, State::Ok);
        let with = |extra: V| {
            let mut config = json!({"port":port});
            config.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            store::atomic(&d.path().join("bundle/bridge.json"), &config).unwrap();
            extension(d.path())
        };
        let partial = with(json!({"missing":[{"id":"rail","label":"prompt navigation"}]}));
        assert_eq!(partial.state, State::Note);
        assert!(partial.detail.contains("prompt navigation"));
        assert_eq!(with(json!({"missing":[{"id":"routing","label":"routing"}]})).state, State::Problem);
        let usage = with(json!({"only":"usage","missing":[]}));
        assert_eq!(usage.state, State::Note);
        assert!(usage.detail.contains("usage only"));
        assert_eq!(with(json!({"problem":"no page"})).state, State::Problem);
    }
}
