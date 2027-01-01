use crate::{
    engine, live,
    store::{self, Store, rows, s},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};

const HELP: &str = "T3 Model Router

Usage: RouterCli [--root DIR] [--workspace DIR] [--request-id ID] COMMAND [--json]

Plan and follow a request
  plan TEXT | plan -              Plan a request. - reads it from stdin
       [--routing-mode Prompt|Auto|Mission] [--ai-routing true|false] [--ai-decision FILE] [--notes TEXT]
  show                            Show the saved plan
  dry-run [--step N | --all]      Show what would run, without sending anything
  override N                      Change one step
       [--goal TEXT] [--kind KIND] [--profile NAME] [--pin ALIAS] [--model MODEL] [--effort LEVEL]
       [--state Ready|Review|Done|Skipped]
  task-add TEXT [--kind KIND] [--at N] | task-remove N | task-move FROM TO
  policy                          Change the rules of the saved plan
       [--order a,b] [--fallback Off|Ask|Automatic] [--allow-provider-change true|false] [--auto-route true|false]
       [--auto-execute ConfirmFirst|Automatic] [--notes TEXT] [--budget alias=tokens|null]
       [--mark-limited ALIAS] [--clear-limited] [--reset-tokens] [--save-as-default]

Run it in a T3 thread
  threads | attach THREAD_ID | suggest-plan | step | run

Settings for new requests
  accounts                        List accounts, models and task classes
  mode                            Show the settings, or change them with these options
       [--auto-route true|false] [--auto-execute ConfirmFirst|Automatic] [--routing-mode Prompt|Auto|Mission]
       [--ai-routing true|false] [--improve-prompts true|false] [--auto-accept-enhanced true|false]
       [--model-routing true|false] [--model-preset Default|Auto|Custom|Light|Medium|High|Ultra|Max]
       [--effort-preset Default|Auto|Custom|Lower|Higher|Extra|Ultra|Max]
       [--account-routing Off|Ai|Custom] [--class-order Class=a,b | Class=auto]
       [--account-profile alias/Profile=model,effort | alias/Profile=auto]
       [--order a,b] [--priority alias=High|Medium|Low] [--excluded-accounts a,b | none] [--budget alias=tokens|null]
       [--fallback Off|Ask|Automatic] [--allow-provider-change true|false] [--quota-rerouting true|false]
       [--switch-at 0-99] [--custom-switch-levels true|false] [--switch-level alias/LIMIT=0-99 | alias/LIMIT=default]
       [--fallback-at-one-percent true|false] [--rotation-loop true|false] [--rotation-check-seconds 5-3600]
       [--history true|false] [--learn-from-results true|false] [--ask-ai-when-unsure true|false]
       [--escalate-on-failure true|false] [--parallel-read-only true|false] [--use-expiring-quota true|false]
  export FILE [--scripts]         Save all settings to a file, or only the Mission scripts
  import FILE                     Replace the settings with those of a file, or add its scripts

Results
  rate REQUEST_ID good|bad|none   Say whether a result was good. Routing learns from it [--step N]
  insights [--days N]             Show how accounts, models and kinds of task did

Installation
  doctor                          Check the installation and say how to repair it
  open-router                     Open the desktop app
  connect-t3 [--import-accounts] [--frontend DIR] | disconnect-t3 [--extension DIR]   (close T3 Code first)
  --version | --help";
const PREVIEW_HELP: &str = "T3 Model Router preview

Usage: Preview [--root DIR] [--workspace DIR] [--routing-mode Prompt|Auto|Mission] [--json] TEXT

Shows how a request would be split and routed. Sends and saves nothing.";
fn stdin() -> Result<String> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    // Windows PowerShell 5.1 starts piped text with a byte-order mark.
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}
fn choice(v: &V) -> V {
    let t = &v["delegateTarget"];
    let opt = t["options"]
        .as_object()
        .and_then(|o| o.keys().next())
        .map(String::as_str)
        .unwrap_or("");
    json!({"account":v["account"],"priority":v["priority"],"instance":t["providerInstanceId"],"model":t["model"],"driver":v["driver"],"option":opt,"effort":t["options"][opt].as_str().unwrap_or("default")})
}
fn view(mut v: V, m: &V) -> V {
    if let Some(ts) = v["tasks"].as_array_mut() {
        for t in ts {
            t["why"] = t["reason"].clone();
            t["choices"] = json!(
                std::iter::once(&t["primary"])
                    .chain(rows(&t["fallbacks"]))
                    .filter(|x| x.is_object())
                    .map(choice)
                    .collect::<Vec<_>>()
            );
        }
        v["threadId"] = m["ThreadId"].clone();
        v["lastRun"] = m["LastRun"].clone();
    }
    v
}
pub fn dry(st: &Store, all: bool, step: Option<usize>) -> Result<V> {
    let _l = st.acquire()?;
    let (b, r) = st.config()?;
    let m = st.mission()?;
    let mut steps = vec![];
    ensure!(m.is_object(), "Plan a mission first");
    let mut pending = rows(&m["Tasks"])
        .iter()
        .enumerate()
        .filter(|(_, t)| !matches!(s(&t["State"]), "Done" | "Skipped"))
        .map(|(i, _)| i + 1);
    let indices: Vec<_> = match step {
        Some(i) => vec![i],
        None if all => pending.collect(),
        None => vec![pending.next().context("All tasks are already finished.")?],
    };
    for idx in indices {
        ensure!(idx > 0 && idx <= rows(&m["Tasks"]).len(), "Invalid step");
        let d = engine::preview_step(&b, &r, &m, &st.key, idx-1)?;
        if d["action"] == "wait_and_retry" {
            let task = &m["Tasks"][idx - 1];
            steps.push(json!({"step":idx,"kind":task["Kind"],"goal":task["Goal"],"waiting":d["message"]}));
            continue;
        }
        let mut row = choice(&d);
        for k in ["routingMode", "modelPreset", "scripted", "step", "kind", "goal", "prompt", "estimatedTokens"] {
            row[k] = d[k].clone();
        }
        row["configureCommand"] = d["cliCommands"]["configure"].clone();
        row["sendCommand"] = d["cliCommands"]["send"].clone();
        row["fallbacks"] = json!(
            rows(&d["fallbacks"])
                .iter()
                .map(|f| {
                    let c = choice(f);
                    format!(
                        "{} / {} / {}",
                        s(&c["account"]),
                        s(&c["model"]),
                        s(&c["effort"])
                    )
                })
                .collect::<Vec<_>>()
        );
        steps.push(row);
    }
    Ok(json!({"dryRun":true,"threadId":m["ThreadId"],"fallback":m["Fallback"],"steps":steps}))
}
fn boolean(t: &str) -> Result<bool> {
    match t.to_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => bail!("Expected true or false"),
    }
}

fn control_panel(st: &Store, request: V) -> Result<V> {
    fn revision(mission: &V) -> String {
        format!("{:x}", Sha256::digest(mission.to_string().as_bytes()))
    }

    // Resolve only Router-owned mission files, never a path supplied by the panel.
    let mut projects = Vec::new();
    if let Ok(entries) = std::fs::read_dir(st.root.join("missions")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) != Some("json")
                || !entry.file_type().is_ok_and(|t| t.is_file())
                || path.ends_with("history.local.json")
            {
                continue;
            }
            let Ok(saved) = store::read(&path) else { continue };
            let key = s(&saved["WorkspaceKey"]);
            if !key.is_empty() && Store::new(&st.root, key).is_ok_and(|candidate| candidate.file == path) {
                projects.push(key.to_owned());
            }
        }
    }
    let activity = crate::activity::ActivityStore::new(&st.root).snapshot();
    projects.extend(activity.live.iter().chain(&activity.history)
        .map(|r| &r.scope.workspace).filter(|name| !name.is_empty()).cloned());
    projects.sort();
    projects.dedup();
    let selected;
    let st = if let Some(key) = request["panelProject"].as_str() {
        ensure!(key.is_empty() || projects.iter().any(|k| k == key), "Saved mission unavailable");
        selected = Store::new(&st.root, key)?;
        &selected
    } else {
        st
    };
    let m = st.mission()?;
    let version = revision(&m);
    let action = s(&request["action"]);
    if action == "selectProfile" {
        let current = st.config()?;
        let profiles = crate::mission_profiles::summary(&current.0, &current.1);
        ensure!(
            request["profileRevision"] == profiles["revision"],
            "Profiles changed. Refresh and retry."
        );
        crate::mission_profiles::Kind::Mission.select(st, &current, s(&request["name"]))?;
    } else if action != "status" {
        ensure!(
            request["revision"] == version,
            "Mission changed. Reload and retry."
        );
        let name = match action {
            "enabled" => "router_policy",
            "override" => "router_override",
            "recover" => "router_policy",
            _ => bail!("Unknown panel operation"),
        };
        let args = match action {
            "enabled" => {
                json!({"autoRoute": request["enabled"].as_bool().context("Expected enabled switch")?})
            }
            "override" => {
                let step = request["step"].as_u64().context("Expected step")?;
                let index = usize::try_from(step.checked_sub(1).context("Expected step")?)?;
                ensure!(
                    m["Tasks"][index]["State"] == "Ready",
                    "Only ready steps can be reassigned"
                );
                json!({"step": step, "pin": request["pin"], "model": request["model"], "effort": request["effort"]})
            }
            "recover" => json!({"clearLimited": true}),
            _ => unreachable!(),
        };
        st.edit(&m, name, args)?;
    }

    // The live runner holds a writer lock across a send. Atomic snapshots let
    // the panel continue to show the Review receipt while the runner waits.
    let m = st.mission()?;
    let (mut bindings, routes) = st.config()?;
    let args = json!({"workspace": st.key});
    let mode = engine::call("router_mode", &args, &mut bindings, &routes, &mut V::Null)?;
    let accounts = engine::call(
        "router_accounts",
        &args,
        &mut bindings,
        &routes,
        &mut V::Null,
    )?;
    let mission = if m.is_null() {
        V::Null
    } else {
        view(
            engine::call("router_show", &args, &mut bindings, &routes, &mut m.clone())?,
            &m,
        )
    };
    let history = st.result_history();
    let recent: Vec<_> = history.iter()
        .rev()
        .filter(|event| event["workspace"] == st.key)
        .take(30)
        .collect();
    Ok(
        json!({"panelProject":st.key,"projects":projects,"revision": revision(&m), "mission": mission, "mode": mode, "accounts": accounts, "history": recent,
            "profiles": crate::mission_profiles::summary(&bindings, &routes),
            "toolThinking": bindings["ToolThinking"]}),
    )
}
/// Results by account, model, project and kind of task.
fn insights(st: &Store, days: Option<i64>) -> Result<V> {
    use crate::outcomes::{Run, tally};
    let since = days.map(|n| chrono::Utc::now() - chrono::TimeDelta::days(n.clamp(1, 3650)));
    let mut runs = crate::outcomes::load(&st.root)?;
    runs.retain(|run| since.is_none_or(|at| run.at >= at));
    let group = |name: fn(&Run) -> String| -> Vec<V> {
        tally(&runs, name).into_iter().map(|t| json!({"name":t.name,"runs":t.runs,
            "successPercent":t.success().map(|n| n.round() as i64),"reportedTokens":t.tokens,"limitsHit":t.switches})).collect()
    };
    Ok(json!({"runs":runs.len(),"accounts":group(|r| r.account.clone()),"models":group(|r| r.model.clone()),
        "projects":group(|r| r.project.clone()),"kinds":group(|r| r.kind.clone())}))
}
pub fn main(preview: bool) -> Result<()> {
    let mut words = vec![];
    let mut a = json!({});
    let mut as_json = false;
    let mut all = false;
    let mut only_scripts = false;
    let mut days = None;
    let mut import = false;
    let mut folder = None;
    let mut root = None;
    let mut ws = String::new();
    let mut request_id = None;
    let mut iter = std::env::args().skip(1);
    while let Some(word) = iter.next() {
        match word.as_str() {
            "--help" | "-h" => {
                println!("{}", if preview { PREVIEW_HELP } else { HELP });
                return Ok(());
            }
            "--version" | "-V" => {
                println!("T3 Model Router {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--json" => as_json = true,
            "--all" => all = true,
            "--scripts" => only_scripts = true,
            "--import-accounts" => import = true,
            "--clear-limited" => a["clearLimited"] = true.into(),
            "--reset-tokens" => a["resetTokens"] = true.into(),
            "--save-as-default" => a["saveAsDefault"] = true.into(),
            key if key.starts_with("--") => {
                let value = iter.next().context("Missing flag value")?;
                match key {
                    "--root" => root = Some(value),
                    "--frontend" | "--extension" => folder = Some(std::path::absolute(value)?),
                    "--workspace" => ws = value,
                    "--request-id" => request_id = Some(value.parse()?),
                    "--order" => {
                        a["order"] = json!(value.split(',').map(str::trim).collect::<Vec<_>>())
                    }
                    "--priority" => {
                        let (alias,tier) = value.split_once('=').context("Expected --priority alias=High|Medium|Low")?;
                        a["priorities"][alias] = json!(tier);
                    }
                    "--model-preset" => a["modelPreset"] = value.into(),
                    "--effort-preset" => a["effortPreset"] = value.into(),
                    "--account-routing" => a["accountRouting"] = value.into(),
                    "--class-order" => {
                        let (class, order) = value
                            .split_once('=')
                            .context("Expected Class=alias,alias or Class=auto")?;
                        a["classOrder"][class] = if order == "auto" {
                            V::Null
                        } else {
                            json!(order.split(',').map(str::trim).collect::<Vec<_>>())
                        };
                    }
                    "--ai-routing" => a["aiRouting"] = boolean(&value)?.into(),
                    "--model-routing" => a["modelRouting"] = boolean(&value)?.into(),
                    "--quota-rerouting" => a["quotaRerouting"] = boolean(&value)?.into(),
                    "--improve-prompts" => a["improvePrompts"] = boolean(&value)?.into(),
                    "--auto-accept-enhanced" => a["autoAcceptEnhanced"] = boolean(&value)?.into(),
                    "--rotation-loop" => a["rotationLoop"] = boolean(&value)?.into(),
                    "--rotation-check-seconds" => a["rotationCheckSeconds"] = value.parse::<i32>()?.into(),
                    "--excluded-accounts" => {
                        a["excludedAccounts"] = if value.trim().is_empty() || value == "none" {
                            json!([])
                        } else {
                            json!(value.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>())
                        };
                    }
                    "--fallback-at-one-percent" => a["fallbackAtOnePercent"] = boolean(&value)?.into(),
                    "--switch-at" => a["switchAtPercent"] = value.parse::<i32>()?.into(),
                    "--custom-switch-levels" => a["customSwitchLevels"] = boolean(&value)?.into(),
                    "--switch-level" => {
                        let (limit, level) = value.split_once('=').context("Use alias/LIMIT=percent")?;
                        let (alias, window) = limit.split_once('/').context("Use alias/LIMIT=percent")?;
                        a["switchLevels"][alias][window] =
                            if level == "default" { V::Null } else { level.parse::<i32>()?.into() };
                    }
                    "--learn-from-results" => a["learnFromResults"] = boolean(&value)?.into(),
                    "--ask-ai-when-unsure" => a["askAiWhenUnsure"] = boolean(&value)?.into(),
                    "--escalate-on-failure" => a["escalateOnFailure"] = boolean(&value)?.into(),
                    "--parallel-read-only" => a["parallelReadOnly"] = boolean(&value)?.into(),
                    "--use-expiring-quota" => a["useExpiringQuota"] = boolean(&value)?.into(),
                    "--days" => days = Some(value.parse::<i64>()?),
                    "--history" => a["keepHistory"] = boolean(&value)?.into(),
                    "--ai-decision" => a["aiDecision"] = store::read(std::path::Path::new(&value))?,
                    "--routing-mode" => a["routingMode"] = value.into(),
                    "--auto-route" => a["autoRoute"] = boolean(&value)?.into(),
                    "--allow-provider-change" => a["allowProviderChange"] = boolean(&value)?.into(),
                    "--auto-execute" => a["autoExecute"] = value.into(),
                    "--mark-limited" => a["markLimited"] = value.into(),
                    "--at" | "--step" => a["step"] = value.parse::<usize>()?.into(),
                    "--account-profile" => {
                        let (key, selection) = value
                            .split_once('=')
                            .context("Expected alias/Profile=model,effort or alias/Profile=auto")?;
                        let (alias, profile) =
                            key.split_once('/').context("Expected alias/Profile")?;
                        a["profileOverrides"][alias][profile] = if selection == "auto" {
                            V::Null
                        } else {
                            let (model, effort) =
                                selection.split_once(',').context("Expected model,effort")?;
                            json!({"model":model,"effort":effort})
                        };
                    }
                    "--budget" => {
                        let (k, n) = value.split_once('=').context("Expected alias=tokens")?;
                        a["softTokenBudgets"][k] = if n == "null" {
                            V::Null
                        } else {
                            n.parse::<u64>()?.into()
                        };
                    }
                    "--goal" | "--kind" | "--profile" | "--pin" | "--model" | "--effort"
                    | "--state" | "--fallback" | "--notes" => {
                        a[&key[2..]] =
                            if value == "-" && matches!(key, "--pin" | "--model" | "--effort") {
                                "auto".into()
                            } else {
                                value.into()
                            }
                    }
                    _ => bail!("Unknown option {key}"),
                }
            }
            _ => words.push(word),
        }
    }
    if words.is_empty() {
        ensure!(!preview, "{PREVIEW_HELP}");
        println!("{HELP}");
        return Ok(());
    }
    let cmd = if preview {
        "preview".to_owned()
    } else {
        words.remove(0)
    };
    ensure!(matches!(cmd.as_str(), "mode" | "plan" | "preview") || a.get("routingMode").is_none(),
        "--routing-mode requires mode, plan or preview");
    ensure!(
        cmd == "mode" || a.get("profileOverrides").is_none(),
        "--account-profile requires mode"
    );
    ensure!(cmd == "mode" || a.get("priorities").is_none(),"--priority requires mode");
    ensure!(cmd == "mode" || a.get("modelPreset").is_none(),"--model-preset requires mode");
    for (key, flag) in [("effortPreset", "--effort-preset"), ("accountRouting", "--account-routing"), ("classOrder", "--class-order"), ("modelRouting", "--model-routing"), ("quotaRerouting", "--quota-rerouting"), ("improvePrompts", "--improve-prompts"), ("keepHistory", "--history"),
        ("learnFromResults", "--learn-from-results"), ("askAiWhenUnsure", "--ask-ai-when-unsure"), ("escalateOnFailure", "--escalate-on-failure"),
        ("parallelReadOnly", "--parallel-read-only"), ("useExpiringQuota", "--use-expiring-quota"),
        ("autoAcceptEnhanced", "--auto-accept-enhanced"), ("rotationLoop", "--rotation-loop"), ("rotationCheckSeconds", "--rotation-check-seconds"),
        ("excludedAccounts", "--excluded-accounts"), ("fallbackAtOnePercent", "--fallback-at-one-percent"),
        ("switchAtPercent", "--switch-at"), ("customSwitchLevels", "--custom-switch-levels"), ("switchLevels", "--switch-level")] {
        ensure!(cmd == "mode" || a.get(key).is_none(), "{flag} requires mode");
    }
    ensure!(cmd == "export" || !only_scripts, "--scripts requires export");
    ensure!(cmd == "insights" || days.is_none(), "--days requires insights");
    ensure!(matches!(cmd.as_str(),"mode"|"plan") || a.get("aiRouting").is_none(),"--ai-routing requires mode or plan");
    ensure!(cmd=="plan" || a.get("aiDecision").is_none(),"--ai-decision requires plan");
    ensure!(matches!(cmd.as_str(), "connect-t3" | "disconnect-t3") || !import && folder.is_none(), "That option requires connect-t3 or disconnect-t3");
    let mut st = Store::new(&store::root(root.as_deref())?, &ws)?;
    if let Some(id) = request_id {
        ensure!(!preview && (cmd != "plan" || a["aiDecision"].is_object()),
            "A new plan gets a fresh request ID");
        st = st.for_request(id);
    }
    let arg = |i: usize| words.get(i).context("Missing command argument");
    let mut result = match cmd.as_str() {
        "connect-t3" if !preview => crate::setup::connect(&st, &crate::setup::data()?, import, folder.as_deref())?,
        "disconnect-t3" if !preview => crate::setup::disconnect(&st.root, &crate::setup::data()?, folder.as_deref())?,
        "doctor" if !preview => crate::doctor::report(&st),
        "open-router" if !preview => {
            crate::tray::open_router(&st.root)?;
            json!({"opened": true})
        }
        "control-panel" if !preview => control_panel(&st, serde_json::from_str(&stdin()?)?)?,
        "submission" if !preview => crate::submission::handle(&st, &serde_json::from_str(&stdin()?)?)?,
        "enhance" if !preview => {
            let request: V = serde_json::from_str(&stdin()?)?;
            let (bindings, _) = st.config()?;
            ensure!(bindings["Enhance"]["Manual"] == true && bindings["Enhance"]["On"] != true,
                "Enable Enhance manually in the router app first.");
            live::improve(&st, crate::store::s(&request["project"]), crate::store::s(&request["text"]),
                &engine::enhance_instruction(&bindings), None)?
        }
        "plan" | "preview" => {
            let text = if arg(0)? == "-" {
                stdin()?
            } else {
                words.join(" ")
            };
            a["mission"] = text.into();
            if preview {
                let (mut b, r) = st.config()?;
                let mut m = st
                    .mission()
                    .ok()
                    .filter(|m| m["Calibration"].is_object())
                    .map(|m| json!({"Calibration":m["Calibration"]}))
                    .unwrap_or_default();
                a["preservePolicy"] = json!(false);
                a["aiRouting"] = json!(false);
                let mut v = engine::call_with_project(
                    "router_plan",
                    &a,
                    &mut b,
                    &r,
                    &mut m,
                    Some(st.project()),
                )?;
                v["offline"] = true.into();
                view(v, &m)
            } else {
                st.call("router_plan", a)?
            }
        }
        "export" => {
            let file = std::path::absolute(arg(0)?)?;
            crate::transfer::export(&st, &file, only_scripts)?;
            json!({"exported":file})
        }
        "import" => {
            let known = crate::providers::inventory().unwrap_or_default();
            let done = crate::transfer::import(&st, &std::path::absolute(arg(0)?)?, &known)?;
            json!({"imported":if done.scripts.is_empty() { "settings" } else { "scripts" },"scripts":done.scripts,
                "backup":done.backup,"accountsNotInT3":done.missing})
        }
        "rate" => {
            let good = match arg(1)?.as_str() {
                "good" => Some(true),
                "bad" => Some(false),
                "none" => None,
                _ => bail!("Use good, bad or none"),
            };
            json!({"rated":crate::outcomes::rate(&st, arg(0)?, a["step"].as_u64().map(|n| n as usize), good)?})
        }
        "insights" => insights(&st, days)?,
        "mode" | "accounts" | "policy" | "show" => st.call(&format!("router_{cmd}"), a)?,
        "override" => {
            a["step"] = arg(0)?.parse::<usize>()?.into();
            st.call("router_override", a)?
        }
        "task-add" | "task-remove" | "task-move" => {
            a["action"] = cmd[5..].into();
            if cmd == "task-add" {
                a["goal"] = arg(0)?.clone().into();
            } else {
                a["step"] = arg(0)?.parse::<usize>()?.into();
                if cmd == "task-move" {
                    a["toStep"] = arg(1)?.parse::<usize>()?.into();
                }
            }
            st.call("router_task_edit", a)?
        }
        "dry-run" => dry(&st, all, a["step"].as_u64().map(|n| n as usize))?,
        "threads" => json!(live::list(&st, &st.config()?.0)?),
        "attach" => live::attach(&st, arg(0)?)?,
        "step" | "run" | "suggest-plan" => live::run(
            &st,
            &cmd,
            |p| eprintln!("{p}"),
            |msg| {
                eprint!("{msg} [y/N] ");
                let _ = io::stderr().flush();
                let mut v = String::new();
                io::stdin().read_line(&mut v).is_ok() && v.trim().eq_ignore_ascii_case("y")
            },
            &std::sync::atomic::AtomicBool::new(false),
        )?,
        _ => bail!("Unknown command: {cmd}. Run RouterCli --help for the list."),
    };
    if result["tasks"].is_array() && !preview {
        result = view(result, &st.mission()?)
    }
    if as_json {
        println!("{result}");
    } else if let Some(checks) = result["checks"].as_array().filter(|_| cmd == "doctor") {
        println!("T3 Model Router {}\n{}\n", s(&result["version"]), s(&result["root"]));
        for c in checks {
            let mark = match s(&c["state"]) {
                "ok" => "OK     ",
                "note" => "NOTE   ",
                _ => "PROBLEM",
            };
            println!("{mark}  {}: {}", s(&c["name"]), s(&c["detail"]));
            if !s(&c["fix"]).is_empty() {
                println!("         {}", s(&c["fix"]));
            }
        }
    } else if let Some(text) = result["summaryMarkdown"].as_str() {
        println!("{text}");
    } else {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    if preview {
        ensure!(
            !rows(&result["tasks"])
                .iter()
                .any(|t| rows(&t["choices"]).is_empty()),
            "No compatible assignment"
        )
    }
    Ok(())
}
