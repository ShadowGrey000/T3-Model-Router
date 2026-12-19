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
    for mode in ["success", "limit", "auth", "waiting", "mismatch", "busy"] {
        let (temp, st) = demo();
        st.call("router_plan", json!({"mission":"Explain the workflow"}))
            .unwrap();
        let mut m = st.mission().unwrap();
        m["ThreadId"] = json!("th");
        st.save(&m).unwrap();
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
echo {"instanceId":"%provider%","model":"gpt-6-luna","options":[{"id":"reasoningEffort","value":"medium"}]}
exit /b 0
:send
more >received.txt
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
echo {"threadId":"th","runId":"%receipt%","status":"completed","output":{"outcome":"done","handoff":"verified"}}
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
            .env("CASE", mode)
            .args(["--root", temp.path().to_str().unwrap(), "run", "--json"])
            .output()
            .unwrap();
        let saved = st.mission().unwrap();
        assert_eq!(
            out.status.success(),
            matches!(mode, "success" | "limit"),
            "{mode} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(temp.path().join("secondrun").exists(), mode == "limit");
        let state = match mode {
            "busy" => "Ready",
            "success" | "limit" => "Done",
            _ => "Review",
        };
        assert_eq!(saved["Tasks"][0]["State"], state, "{mode}");
        if mode == "limit" {
            let history = store::read(&temp.path().join("missions/history.local.json")).unwrap();
            assert_eq!(history[0]["next"], "backup_codex");
            assert_eq!(history[1]["outcome"], "done");
        }
    }
}
