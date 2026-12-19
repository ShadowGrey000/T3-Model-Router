use crate::{
    engine, live,
    store::{self, Store, rows, s},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::io::{self, Read, Write};

const HELP: &str = "T3 Model Router   |   RouterCli [--root DIR] [--workspace DIR] COMMAND [--json]
  mode [--auto-route true|false] [--auto-execute ConfirmFirst|Automatic]
       [--fallback Off|Ask|Automatic] [--order a,b] [--budget alias=tokens|null]
       [--account-profile alias/Profile=model,effort | alias/Profile=auto]
  accounts | show | plan TEXT (or - for stdin) | dry-run [--step N | --all]
  override N [--goal TEXT] [--kind KIND] [--profile NAME] [--pin ALIAS]
       [--model MODEL] [--effort LEVEL] [--state Ready|Review|Done|Skipped]
  task-add TEXT [--kind KIND] [--at N] | task-remove N | task-move FROM TO
  policy [--order a,b] [--allow-provider-change true|false] [--notes TEXT]
       [--mark-limited ALIAS] [--clear-limited] [--reset-tokens] [--save-as-default]
  threads | attach THREAD_ID | suggest-plan | step | run";
fn stdin() -> Result<String> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    Ok(text)
}
fn choice(v: &V) -> V {
    let t = &v["delegateTarget"];
    let opt = if t["options"].get("thought_level").is_some() {
        "thought_level"
    } else {
        "reasoningEffort"
    };
    json!({"account":v["account"],"instance":t["providerInstanceId"],"model":t["model"],"driver":if opt=="thought_level"{"antigravity"}else{"codex"},"option":opt,"effort":t["options"][opt]})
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
    let (mut b, r) = st.config()?;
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
        // Preview any saved step without clearing the real Review guard.
        let mut preview = m.clone();
        preview["Tasks"][idx - 1]["State"] = json!("Ready");
        let d = engine::call(
            "router_next_dispatch",
            &json!({"step":idx,"workspace":st.key}),
            &mut b,
            &r,
            &mut preview,
        )?;
        if d["finished"] == true {
            break;
        }
        let mut row = choice(&d);
        for k in ["step", "kind", "goal", "prompt", "estimatedTokens"] {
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
pub fn main(preview: bool) -> Result<()> {
    let mut words = vec![];
    let mut a = json!({});
    let mut as_json = false;
    let mut all = false;
    let mut root = None;
    let mut ws = String::new();
    let mut iter = std::env::args().skip(1);
    while let Some(word) = iter.next() {
        match word.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--json" => as_json = true,
            "--all" => all = true,
            "--clear-limited" => a["clearLimited"] = true.into(),
            "--reset-tokens" => a["resetTokens"] = true.into(),
            "--save-as-default" => a["saveAsDefault"] = true.into(),
            key if key.starts_with("--") => {
                let value = iter.next().context("Missing flag value")?;
                match key {
                    "--root" => root = Some(value),
                    "--workspace" => ws = value,
                    "--order" => {
                        a["order"] = json!(value.split(',').map(str::trim).collect::<Vec<_>>())
                    }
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
        ensure!(!preview, "Usage: Preview [--json] MISSION");
        println!("{HELP}");
        return Ok(());
    }
    let cmd = if preview {
        "preview".to_owned()
    } else {
        words.remove(0)
    };
    ensure!(
        cmd == "mode" || a.get("profileOverrides").is_none(),
        "--account-profile requires mode"
    );
    let st = Store::new(&store::root(root.as_deref())?, &ws)?;
    let arg = |i: usize| words.get(i).context("Missing command argument");
    let mut result = match cmd.as_str() {
        "plan" | "preview" => {
            let text = if arg(0)? == "-" {
                stdin()?
            } else {
                words.join(" ")
            };
            a["mission"] = text.into();
            if preview {
                let (mut b, r) = st.config()?;
                let mut m = V::Null;
                let mut v = engine::call("router_plan", &a, &mut b, &r, &mut m)?;
                v["offline"] = true.into();
                view(v, &m)
            } else {
                st.call("router_plan", a)?
            }
        }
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
        _ => bail!("Unknown command. {HELP}"),
    };
    if result["tasks"].is_array() && !preview {
        result = view(result, &st.mission()?)
    }
    if as_json {
        println!("{result}");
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
