use router::store::{self, Store};
use serde_json::{Value, json};
use std::{fs, process::Command};

fn demo() -> (tempfile::TempDir, Store) {
    let temp = tempfile::tempdir().unwrap();
    let st = Store::new(temp.path(), "").unwrap();
    let mut b: Value = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
    b["AccountOrder"] = json!(["personal", "backup_codex"]);
    b["Fallback"] = json!("Automatic");
    store::atomic(&temp.path().join("bindings.local.json"), &b).unwrap();
    fs::write(
        temp.path().join("routes.json"),
        include_str!("../../routes.json"),
    )
    .unwrap();
    (temp, st)
}
#[test]
fn legacy_preview_works_for_review_but_cannot_dispatch() {
    let (_temp, st) = demo();
    st.call("router_plan", json!({"mission":"Explain the workflow"}))
        .unwrap();
    st.call("router_override", json!({"step":1,"state":"Review"}))
        .unwrap();
    assert!(st.call("router_next_dispatch", json!({})).is_err());
    let saved = st.mission().unwrap();
    for (all, step) in [(true, None), (false, None), (false, Some(1))] {
        let d = router::cli::dry(&st, all, step).unwrap();
        assert_eq!(d["steps"][0]["step"], 1);
    }
    assert_eq!(st.mission().unwrap(), saved);
    st.call("router_override", json!({"step":1,"state":"Done"}))
        .unwrap();
    assert!(router::cli::dry(&st, false, None).is_err());
    assert_eq!(
        Command::new(env!("CARGO_BIN_EXE_Preview"))
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}
#[test]
fn software_rewrite_is_a_change_but_prose_is_writing() {
    let (_temp, st) = demo();
    let p = st
        .call(
            "router_plan",
            json!({"mission":"Rewrite T3 Model Router entirely in Rust"}),
        )
        .unwrap();
    assert!(
        p["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["kind"] == "Change")
    );
    let p = st
        .call(
            "router_plan",
            json!({"mission":"Rewrite the release notes"}),
        )
        .unwrap();
    assert_eq!(p["tasks"][0]["kind"], "Write");
}
#[test]
fn stale_desktop_edits_do_not_overwrite_mcp_changes() {
    let (_temp, st) = demo();
    let old = st.config().unwrap();
    st.call("router_mode", json!({"autoRoute":true})).unwrap();
    assert!(st.settings(&old, &old.0, &old.1).is_err());
    assert_eq!(st.config().unwrap().0["AutoRoute"], true);
}
#[test]
fn simulated_thread_receipts_and_fallback() {
    for (mode, action) in [
        ("success", "run"),
        ("raw", "run"),
        ("limit", "run"),
        ("auth", "run"),
        ("waiting", "run"),
        ("mismatch", "run"),
        ("busy", "run"),
        ("limit", "suggest-plan"),
        ("auth", "suggest-plan"),
        ("ai", "suggest-plan"),
    ] {
        let (temp, st) = demo();
        if action == "suggest-plan" {
            let old = st.config().unwrap();
            let mut bindings = old.0.clone();
            bindings["Fallback"] = json!("Ask");
            bindings["ToolThinking"] = json!({"Account":"backup_codex","Model":"gpt-6-luna"});
            st.settings(&old, &bindings, &old.1).unwrap();
        }
        st.call("router_plan", json!({"mission":"Explain the workflow","routingMode":if mode=="raw" {"Prompt"} else {"Mission"}}))
            .unwrap();
        let mut m = st.mission().unwrap();
        m["ThreadId"] = json!("th");
        st.save(&m).unwrap();
        let mut revision = String::new();
        let system_temp = temp.path().join("RUNNER~1");
        fs::create_dir(&system_temp).unwrap();
        if mode == "ai" {
            st.call("router_mode", json!({"aiRouting":true})).unwrap();
            let req = st
                .call(
                    "router_plan",
                    json!({"mission":"Explain the workflow","routingMode":"Mission"}),
                )
                .unwrap();
            revision = req["revision"].as_str().unwrap().split_once('~').unwrap().1.to_string();
        }
        let cli = temp.path().join("mock.cmd");
        let mock = r#"@echo off
setlocal
set "provider=codex"
if exist second set "provider=codex_instance_id_from_t3"
set "run=null"
set "error=null"
set "state=idle"
if "%CASE%"=="busy" set "state=running"
if exist first set "run="r1""
if exist first set "state=completed"
if exist first if "%CASE%"=="limit" set "state=failed"
if exist first if "%CASE%"=="limit" set "error="usage_limit_reached""
if exist first if "%CASE%"=="auth" set "state=failed"
if exist first if "%CASE%"=="auth" set "error="401 unauthorized""
if exist secondrun set "run="r2""
if exist secondrun set "state=completed"
if exist secondrun set "error=null"
set t={"projectId":"00000000-0000-0000-0000-000000000000","threadId":"th","providerInstanceId":"%provider%","status":"%state%","worktreePath":null,"activeRunId":null,"latestRunId":%run%,"pendingRequestCount":0,"archived":false,"model":"gpt-6-luna","runtimeMode":"default","interactionMode":"default"}
goto %~2
:list
echo [%t%]
exit /b 0
:show
echo {"thread":%t%,"error":%error%}
exit /b 0
:configure
if "%~5"=="codex_instance_id_from_t3" type nul >second
if exist second set "provider=codex_instance_id_from_t3"
set "effort=medium"
if "%~9"=="reasoningEffort=high" set "effort=high"
echo {"instanceId":"%provider%","model":"gpt-6-luna","options":[{"id":"reasoningEffort","value":"%effort%"}]}
exit /b 0
:send
more >received.txt
if "%CASE%"=="raw" goto raw
if exist first goto retry
type nul >first
if "%CASE%"=="limit" goto limit
if "%CASE%"=="auth" goto auth
if "%CASE%"=="waiting" goto waiting
set "receipt=r1"
if "%CASE%"=="mismatch" set "receipt=r0"
goto ok
:retry
type nul >secondrun
set "receipt=r2"
:ok
if "%ACTION%"=="suggest-plan" goto plan
echo {"threadId":"th","runId":"%receipt%","status":"completed","output":{"outcome":"done","handoff":"verified"}}
exit /b 0
:raw
if not "%~7"=="" exit /b 2
type nul >first
echo {"threadId":"th","runId":"r1","status":"completed","reply":"Plain answer"}
exit /b 0
:plan
if "%CASE%"=="ai" goto ai
echo {"threadId":"th","runId":"%receipt%","status":"completed","output":{"tasks":[{"kind":"Explain","complexity":"normal","goal":"Explain the fallback"}]}}
exit /b 0
:ai
if not exist "%~8" exit /b 3
copy /y "%~8" captured-ai-schema.json >nul
echo {"threadId":"th","runId":"%receipt%","status":"completed","output":{"revision":"%ROUTE_REV%","tasks":[{"kind":"Explain","profile":"Survey","goal":"Explain the workflow","account":"backup_codex","model":"gpt-6.1-terra","effort":"high","reason":"Explain the full control flow."}]}}
exit /b 0
:limit
echo {"threadId":"th","runId":"r1","status":"failed","error":"usage_limit_reached"}
exit /b 1
:auth
echo {"threadId":"th","runId":"r1","status":"failed","error":"401 unauthorized"}
exit /b 1
:waiting
echo {"threadId":"th","runId":"r1","status":"waiting"}
exit /b 2
"#;
        fs::write(&cli, mock.replace('\n', "\r\n")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_RouterCli"))
            .env("T3_ROUTER_CLI", cli)
            .env("TEMP", &system_temp)
            .env("TMP", &system_temp)
            .env("CASE", mode)
            .env("ROUTE_REV", revision)
            .env("ACTION", action)
            .args(["--root", temp.path().to_str().unwrap(), action, "--json"])
            .output()
            .unwrap();
        let saved = st.mission().unwrap();
        let retry = mode == "limit" || (action == "suggest-plan" && mode == "auth");
        assert_eq!(
            out.status.success(),
            matches!(mode, "success" | "raw" | "ai") || retry,
            "{mode} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if mode == "ai" {
            let captured = fs::read(temp.path().join("captured-ai-schema.json"))
                .expect("the mock CLI should capture the AI output schema");
            let schema: Value = serde_json::from_slice(&captured).unwrap();
            let item = &schema["properties"]["tasks"]["items"];
            assert!(item["required"].as_array().unwrap().contains(&json!("goal")));
            assert_eq!(item["properties"]["goal"]["minLength"], 1);
            assert!(!fs::read_dir(temp.path()).unwrap().any(|entry| {
                entry.unwrap().file_name().to_string_lossy().starts_with(".ai-route-")
            }));
        }
        if mode == "raw" {
            assert_eq!(
                fs::read_to_string(temp.path().join("received.txt"))
                    .unwrap()
                    .trim(),
                "Explain the workflow"
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap()["reply"],
                "Plain answer"
            );
        }
        assert_eq!(temp.path().join("secondrun").exists(), retry);
        if action == "suggest-plan" {
            assert_eq!(saved["Tasks"][0]["State"], "Ready");
            assert_eq!(saved["PlanningSender"]["providerInstanceId"], "codex");
            if mode == "ai" {
                assert_eq!(saved["AiRouting"], true);
                assert_eq!(saved["Tasks"][0]["AiRoute"]["account"], "backup_codex");
                assert_eq!(saved["Tasks"][0]["AiRoute"]["model"], "gpt-6.1-terra");
                assert!(
                    fs::read_to_string(temp.path().join("received.txt"))
                        .unwrap()
                        .contains("choose_routes")
                );
            }
            if mode == "auth" {
                assert_eq!(saved["LastRun"], "r2");
                assert_eq!(saved["Limited"], json!([]));
            }
            if mode == "limit" {
                assert_eq!(saved["LastRun"], "r2");
                assert_eq!(saved["Limited"], json!(["personal"]));
                assert_eq!(saved["Tasks"][0]["Goal"], "Explain the fallback");
            }
            continue;
        }
        let state = match mode {
            "busy" => "Ready",
            "success" | "raw" | "limit" => "Done",
            _ => "Review",
        };
        assert_eq!(saved["Tasks"][0]["State"], state, "{mode}");
        if mode == "limit" {
            let history = st.result_history();
            assert_eq!(history[0]["next"], "backup_codex");
            assert_eq!(history[1]["outcome"], "done");
        }
    }
}
#[test]
fn live_runs_set_claude_effort_and_clear_it_for_default() {
    for (effort, option) in [("high", "effort=high"), ("default", "")] {
        let (temp, st) = demo();
        let old = st.config().unwrap();
        let mut b = old.0.clone();
        let pair = json!({"Model":"claude-opus-5-5","Effort":effort});
        b["Accounts"].as_array_mut().unwrap().push(json!({
            "Alias":"claude","Instance":"claudeAgent","Driver":"claudeAgent","Label":"Claude",
            "Models":{"claude-opus-5-5":["default","high"]},
            "ProfileOverrides":{"Build":pair,"Reason":pair,"Survey":pair,"Quick":pair}}));
        b["AccountOrder"] = json!(["claude"]);
        st.settings(&old, &b, &old.1).unwrap();
        st.call("router_plan", json!({"mission":"Explain the cache","routingMode":"Prompt"}))
            .unwrap();
        let mut m = st.mission().unwrap();
        m["ThreadId"] = json!("th");
        st.save(&m).unwrap();
        // T3 reports its resolved defaults, so an unset effort still reads as a value.
        let mock = r#"@echo off
setlocal
set "run=null"
set "state=idle"
if exist sent set "run="r1""
if exist sent set "state=completed"
set t={"projectId":"00000000-0000-0000-0000-000000000000","threadId":"th","providerInstanceId":"claudeAgent","status":"%state%","worktreePath":null,"activeRunId":null,"latestRunId":%run%,"pendingRequestCount":0,"archived":false,"model":"claude-opus-5-5","runtimeMode":"default","interactionMode":"default"}
goto %~2
:list
echo [%t%]
exit /b 0
:show
echo {"thread":%t%,"error":null}
exit /b 0
:configure
set "effort=low"
if "%~4"=="--provider" set "effort=medium"
if "%~4"=="--provider" echo %~9>configured.txt
if "%~9"=="effort=high" set "effort=high"
echo {"instanceId":"claudeAgent","model":"claude-opus-5-5","options":[{"id":"effort","value":"%effort%"},{"id":"fastMode","value":false}]}
exit /b 0
:send
more >nul
type nul >sent
echo {"threadId":"th","runId":"r1","status":"completed","reply":"Answer"}
exit /b 0
"#;
        let cli = temp.path().join("mock.cmd");
        fs::write(&cli, mock.replace('\n', "\r\n")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_RouterCli"))
            .env("T3_ROUTER_CLI", cli)
            .args(["--root", temp.path().to_str().unwrap(), "run", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{effort}: {}", String::from_utf8_lossy(&out.stderr));
        let sent = fs::read_to_string(temp.path().join("configured.txt")).unwrap();
        assert_eq!(sent.contains("effort="), !option.is_empty(), "{effort}: {sent}");
        assert!(sent.contains(option));
        assert_eq!(st.mission().unwrap()["Tasks"][0]["State"], "Done");
    }
}
