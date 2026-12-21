#![cfg(windows)]

use router::{
    activity::{IdentitySource, Scope},
    live::{ChatOpenTarget, resolve_chat_open},
    store::Store,
};
use std::{fs, path::PathBuf, process::Command};

#[test]
fn resolve_chat_open_uses_the_exact_thread_and_manual_fallback() {
    if let Some(root) = std::env::var_os("ROUTER_CHAT_OPEN_FIXTURE") {
        let store = Store::new(&PathBuf::from(root), "Sample project").unwrap();
        let mut scope = Scope {
            environment_id: Some("environment".into()),
            project_id: Some("project".into()),
            workspace: store.key.clone(),
            thread_id: Some("chat-right".into()),
            identity_source: IdentitySource::TrustedT3,
        };
        assert_eq!(
            resolve_chat_open(&store, &scope).unwrap(),
            ChatOpenTarget::ThreadLink(
                "https://app.t3.codes/threads/environment/chat-right".into()
            )
        );
        scope.project_id = Some("different-project".into());
        assert_eq!(
            resolve_chat_open(&store, &scope).unwrap(),
            ChatOpenTarget::ProjectFallback {
                workspace: store.key.clone(),
                thread_id: "chat-right".into(),
            }
        );
        scope.thread_id = Some("chat-unavailable".into());
        assert_eq!(
            resolve_chat_open(&store, &scope).unwrap(),
            ChatOpenTarget::ProjectFallback {
                workspace: store.key.clone(),
                thread_id: "chat-unavailable".into(),
            }
        );
        scope.thread_id = None;
        scope.identity_source = IdentitySource::LocalOnly;
        assert!(resolve_chat_open(&store, &scope).is_err());
        return;
    }

    // Keep the mock CLI in a child test process so parallel tests can't see it.
    let temp = tempfile::tempdir().unwrap();
    let cli = temp.path().join("mock-t3.cmd");
    let script = [
        "@echo off",
        "if not \"%1 %2 %3 %4 %5 %6\"==\"thread show chat-right --messages 0 --json\" exit /b 1",
        r#"echo {"thread":{"threadId":"chat-right","projectId":"project","status":"running","link":"https://app.t3.codes/threads/environment/chat-right"}}"#,
    ].join("\r\n");
    fs::write(&cli, script).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "resolve_chat_open_uses_the_exact_thread_and_manual_fallback",
        ])
        .env("ROUTER_CHAT_OPEN_FIXTURE", temp.path())
        .env("T3_ROUTER_CLI", cli)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
