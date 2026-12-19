//! Live T3 transport. User prose only travels over stdin. Recheck the target before each send.
use crate::{
    engine,
    store::{Store, rows, s},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn cli() -> Result<PathBuf> {
    let p = std::env::var_os("USERPROFILE").map(|v| PathBuf::from(v).join(".t3/bin/t3.cmd"));
    let cli = [
        std::env::var_os("T3_ROUTER_CLI").map(PathBuf::from),
        std::env::var_os("T3CODE_CLI_PATH").map(PathBuf::from),
        p,
    ]
    .into_iter()
    .flatten()
    .find(|p| p.is_absolute() && p.is_file())
    .context("Set T3_ROUTER_CLI to the full T3 CLI path")?;
    ensure!(
        !cli.to_string_lossy()
            .contains(['%', '!', '&', '|', '^', '<', '>', '"', '\r', '\n']),
        "Unsafe T3 CLI path"
    );
    Ok(cli)
}
pub fn command(st: &Store, args: &[&str], input: Option<&str>) -> Result<(i32, V)> {
    ensure!(
        args.iter().all(|v| !v.is_empty()
            && v.len() <= 220
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:\\=-/".contains(&b))),
        "Unsafe T3 argument"
    );
    let mut cmd = Command::new(cli()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(&st.root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let data = input.unwrap_or("").to_owned();
    thread::spawn(move || {
        let _ = pipe.write_all(data.as_bytes());
    });
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(8 * 1024 * 1024).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(if input.is_some() { 3600 } else { 30 }) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("T3 timed out. Inspect the thread before retrying.")
        }
        thread::sleep(Duration::from_millis(60));
    };
    let bytes = rx.recv_timeout(Duration::from_secs(3))?;
    let v = serde_json::from_slice(&bytes)
        .context("No valid T3 response. Check T3 Code and the selected thread.")?;
    Ok((status.code().unwrap_or(-1), v))
}
fn query(st: &Store, args: &[&str]) -> Result<V> {
    let (code, v) = command(st, args, None)?;
    ensure!(code == 0, "T3 refused this query");
    Ok(v)
}
fn eligible(t: &V, b: &V) -> bool {
    t["projectId"] == b["ProjectId"]
        && matches!(
            s(&t["status"]),
            "idle" | "completed" | "failed" | "cancelled" | "interrupted" | "rolled_back"
        )
        && t["relationshipToParent"] != "subagent"
        && t["activeRunId"].is_null()
        && t["worktreePath"].is_null()
        && t["pendingRequestCount"].as_u64().unwrap_or(0) == 0
        && rows(&t["pendingBackgroundTasks"]).is_empty()
        && [
            "archived",
            "waitingForInput",
            "blockedOnThreadWait",
            "readOnly",
        ]
        .iter()
        .all(|k| t[*k] != true)
}
pub fn list(st: &Store, b: &V) -> Result<Vec<V>> {
    ensure!(
        st.key.is_empty() || st.key.eq_ignore_ascii_case(s(&b["Workspace"])),
        "Use T3 Chat for a different workspace. This CLI is bound to the project in bindings.local.json."
    );
    let l = query(
        st,
        &["thread", "list", "--project", s(&b["ProjectId"]), "--json"],
    )?;
    Ok(rows(&l)
        .iter()
        .filter(|t| eligible(t, b))
        .cloned()
        .collect())
}
fn inspect(st: &Store, b: &V, id: &str) -> Result<V> {
    ensure!(
        !id.starts_with('-') && list(st, b)?.iter().filter(|v| v["threadId"] == id).count() == 1,
        "Select an idle project thread first"
    );
    let show = query(st, &["thread", "show", id, "--messages", "0", "--json"])?;
    let t = &show["thread"];
    ensure!(
        eligible(t, b)
            && t["threadId"] == id
            && t["archived"] == false
            && t["pendingRequestCount"] == 0
            && ["latestRunId", "worktreePath", "activeRunId"]
                .iter()
                .all(|k| t.get(*k).is_some())
            && [
                "runtimeMode",
                "interactionMode",
                "providerInstanceId",
                "model"
            ]
            .iter()
            .all(|k| !s(&t[*k]).is_empty()),
        "Incomplete or busy T3 thread"
    );
    Ok(show)
}
pub fn attach(st: &Store, id: &str) -> Result<V> {
    let _guard = st.acquire()?;
    let mut m = st.mission()?;
    ensure!(m.is_object(), "Plan a mission first");
    let (b, _) = st.config()?;
    let t = inspect(st, &b, id)?;
    m["ThreadId"] = json!(id);
    m["LastRun"] = t["thread"]["latestRunId"].as_str().unwrap_or("").into();
    st.save(&m)?;
    Ok(json!({"attached":id}))
}
fn matches(v: &V, target: &V, k: &str) -> bool {
    v["instanceId"] == target["providerInstanceId"]
        && v["model"] == target["model"]
        && rows(&v["options"]).iter().filter(|o| o["id"] == k).count() == 1
        && rows(&v["options"])
            .iter()
            .any(|o| o["id"] == k && o["value"] == target["options"][k])
}
fn prepare(st: &Store, b: &V, id: &str, target: &V, prior: &V) -> Result<()> {
    let p = &prior["thread"];
    let inst = s(&target["providerInstanceId"]);
    let model = s(&target["model"]);
    let opt = target["options"]
        .as_object()
        .context("Missing options")?
        .keys()
        .next()
        .context("Missing effort")?;
    let cur = query(st, &["thread", "configure", id, "--json"])?;
    ensure!(
        cur["instanceId"] == p["providerInstanceId"] && cur["model"] == p["model"],
        "Thread selection changed"
    );
    if !matches(&cur, target, opt) {
        ensure!(
            rows(&cur["options"]).iter().all(|o| match s(&o["id"]) {
                "reasoningEffort" | "thought_level" => true,
                "serviceTier" => o["value"] == "default",
                "cyberAccessProgram" => o["value"] == "standard",
                _ => false,
            }),
            "Custom options would be overwritten"
        );
        let v = query(
            st,
            &[
                "thread",
                "configure",
                id,
                "--provider",
                inst,
                "--model",
                model,
                "--option",
                &format!("{}={}", opt, s(&target["options"][opt])),
                "--json",
            ],
        )?;
        ensure!(
            matches(&v, target, opt),
            "Model or effort was not confirmed"
        );
    }
    let now = inspect(st, b, id)?;
    let t = &now["thread"];
    ensure!(
        t["providerInstanceId"] == inst
            && t["model"] == model
            && ["latestRunId", "runtimeMode", "interactionMode"]
                .iter()
                .all(|k| t[*k] == p[*k]),
        "Thread changed before send"
    );
    Ok(())
}
fn send(st: &Store, b: &V, id: &str, target: &V, prior: &V, prompt: &str, plan: bool) -> Result<V> {
    let schema = if plan {
        "schemas/plan.json"
    } else {
        "schemas/handoff.json"
    };
    let (code, v) = command(
        st,
        &[
            "thread",
            "send",
            id,
            "-",
            "--wait",
            "--json",
            "--output-schema",
            schema,
        ],
        Some(prompt),
    )?;
    let p = &prior["thread"];
    ensure!(
        v["threadId"] == id
            && !s(&v["runId"]).is_empty()
            && v["runId"] != p["latestRunId"]
            && matches!((code, s(&v["status"])), (0, "completed") | (1, "failed")),
        "Missing, waiting or uncertain run receipt"
    );
    let status = inspect(st, b, id)?;
    let t = &status["thread"];
    ensure!(
        t["latestRunId"] == v["runId"]
            && t["status"] == v["status"]
            && t["model"] == target["model"]
            && t["providerInstanceId"] == target["providerInstanceId"]
            && t["runtimeMode"] == p["runtimeMode"]
            && t["interactionMode"] == p["interactionMode"],
        "Thread changed during send"
    );
    if code == 1 {
        ensure!(
            v["reply"].is_null()
                && v["output"].is_null()
                && v["error"] == status["error"]
                && !s(&v["error"]).is_empty(),
            "Unconfirmed T3 error"
        );
    } else {
        ensure!(
            v["error"].is_null() && v["output"].is_object(),
            "Missing structured result"
        );
    }
    Ok(v)
}
fn proposal(m: &mut V, r: &V, out: &V) -> Result<()> {
    let tasks = rows(&out["tasks"]);
    ensure!(
        !tasks.is_empty() && tasks.len() <= r["MaxTasks"].as_u64().unwrap_or(0) as usize,
        "Invalid task count"
    );
    let mut items = Vec::new();
    for t in tasks {
        ensure!(
            (1..=1000).contains(&s(&t["goal"]).trim().chars().count()),
            "Invalid proposed goal"
        );
        let rule = rows(&r["RulesByKind"])
            .iter()
            .find(|k| k["Kind"] == t["kind"])
            .context("Invalid task kind")?;
        let profile = match s(&t["complexity"]) {
            "simple" => "Quick",
            "critical" => "Critical",
            "normal" => s(&rule["Profile"]),
            _ => bail!("Invalid complexity"),
        };
        items.push(json!({"Kind":t["kind"],"Goal":t["goal"],"Profile":profile,"Reason":"T3 proposal","State":"Ready","Pin":"","Model":"","Effort":"","Receipt":"","Handoff":"","Attempted":false}));
    }
    m["Tasks"] = json!(items);
    Ok(())
}
pub fn run(
    st: &Store,
    action: &str,
    mut progress: impl FnMut(&str),
    mut ask: impl FnMut(&str) -> bool,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<V> {
    let _guard = st.acquire()?;
    let (mut b, r) = st.config()?;
    let plan = action == "suggest-plan";
    let mut m = st.mission()?;
    engine::call(
        "router_show",
        &json!({"workspace":st.key}),
        &mut b,
        &r,
        &mut m,
    )?;
    let id = s(&m["ThreadId"]).to_owned();
    ensure!(!id.is_empty(), "Attach an idle T3 thread first");
    let mut state = m.clone();
    if plan {
        state["Tasks"] = json!([{"Kind":"Design","Profile":"Reason","Goal":"Propose a plan","State":"Ready","Reason":"T3 planning","Pin":"","Model":"","Effort":"","Receipt":"","Handoff":"","Attempted":false}]);
    }
    let mut tried = std::collections::HashSet::new();
    loop {
        ensure!(
            !stop.load(std::sync::atomic::Ordering::Relaxed),
            "Stopped between tasks"
        );
        let d = engine::call(
            "router_next_dispatch",
            &json!({"workspace":st.key}),
            &mut b,
            &r,
            &mut state,
        )?;
        if d["finished"] == true {
            return Ok(d);
        }
        let step = d["step"].as_u64().context("No dispatch step")? as usize;
        let account = s(&d["account"]);
        ensure!(
            tried.insert((step, account.to_owned())),
            "No further compatible fallback"
        );
        let target = &d["delegateTarget"];
        let prompt = if plan {
            format!(
                "Propose a read-only task breakdown. Do not edit or execute the mission. Return tasks matching the plan schema. Limit {} tasks.\n{}\n{}",
                r["MaxTasks"],
                s(&m["Objective"]),
                s(&m["Notes"])
            )
        } else {
            s(&d["prompt"]).to_owned()
        };
        progress(&format!(
            "Step {step}   /   {account}   /   {}",
            s(&target["model"])
        ));
        let prior = inspect(st, &b, &id)?;
        ensure!(
            s(&m["LastRun"]).is_empty() || prior["thread"]["latestRunId"] == m["LastRun"],
            "Thread advanced. Review and reattach before continuing."
        );
        prepare(st, &b, &id, target, &prior)?;
        ensure!(
            !stop.load(std::sync::atomic::Ordering::Relaxed),
            "Stopped before sending"
        );
        if !plan {
            let task = &mut m["Tasks"][step - 1];
            task["Attempted"] = json!(true);
            task["State"] = json!("Review");
            task["Receipt"] = json!(format!("{account} / awaiting T3 receipt"));
            st.save(&m)?;
        }
        let v = send(st, &b, &id, target, &prior, &prompt, plan)?;
        let failed = v["status"] == "failed";
        m["LastRun"] = v["runId"].clone();
        if plan && !failed {
            proposal(&mut m, &r, &v["output"])?;
            let view = engine::call(
                "router_show",
                &json!({"workspace":st.key}),
                &mut b,
                &r,
                &mut m,
            )?;
            st.save(&m)?;
            return Ok(view);
        }
        let mut result =
            json!({"workspace":st.key,"step":step,"account":account,"runId":v["runId"]});
        if failed {
            result["outcome"] = json!("limit");
            result["handoff"] = v["error"].clone();
        } else {
            let h = &v["output"];
            ensure!(
                matches!(s(&h["outcome"]), "done" | "blocked")
                    && (1..=1200).contains(&s(&h["handoff"]).trim().chars().count()),
                "Invalid handoff. Review the thread."
            );
            result["outcome"] = h["outcome"].clone();
            result["handoff"] = h["handoff"].clone();
        }
        let response = if plan {
            let ans = engine::call("router_record_result", &result, &mut b, &r, &mut state)?;
            m["Limited"] = state["Limited"].clone();
            st.save(&m)?;
            st.log_result(&result, &ans);
            ans
        } else {
            // The on-disk task stays in Review until the receipt is validated.
            state["LastRun"] = v["runId"].clone();
            let ans = st.locked("router_record_result", result, Some(state))?;
            m = st.mission()?;
            state = m.clone();
            ans
        };
        match s(&response["action"]) {
            "continue" if action == "run" => (),
            "continue" | "mission_complete" => return Ok(response),
            "retry_with_fallback" => (),
            "ask_user" if ask(s(&response["message"])) => (),
            _ => bail!(
                "{}",
                response["message"].as_str().unwrap_or("Review required")
            ),
        }
    }
}
