//! Desktop submission protocol. The browser owns T3 commands and their receipts.
//! The journal reserves each command before the browser can issue it.
use crate::{
    activity::ActivityStore,
    engine,
    store::{self, Store, rows, s},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{fs, path::{Path, PathBuf}};

fn id(value: &V) -> Result<&str> {
    let value = s(value);
    ensure!(
        (1..=160).contains(&value.len())
            && value.bytes().all(|c| c.is_ascii_alphanumeric() || b":._-".contains(&c)),
        "Invalid submission identifier"
    );
    Ok(value)
}

fn enabled(root: &Store, request: &V) -> Result<bool> {
    // The disabled path reads one local file. It does not initialize a plan,
    // scan the project, check quota, or contact a provider.
    let bindings = store::read(&root.root.join("bindings.local.json"))?;
    let automatic = match bindings.get("AutoRoute") {
        None => false,
        Some(value) => value.as_bool().context("Invalid Router switch setting")?,
    };
    Ok(automatic || request["explicit"] == true)
}

pub(crate) fn handle(root: &Store, request: &V) -> Result<V> {
    let action = s(&request["action"]);
    if action == "enabled" {
        return Ok(json!({"enabled":enabled(root, request)?}));
    }

    let request_id = id(&request["id"])?;
    let thread = id(&request["thread"])?;
    let environment = id(&request["environment"])?;
    let workspace = s(&request["workspace"]);
    ensure!(!workspace.is_empty(), "Missing project workspace");
    let st = Store::new(&root.root, workspace)?.for_thread(environment, thread)?
        .with_project(request["projectId"].as_str());
    if matches!(action, "start" | "decision" | "next") && (action != "start" || enabled(root, request)?) {
        st.refresh_limits()?;
    }
    let _guard = st.acquire()?;
    let activity = ActivityStore::new(&root.root);
    let router_request = activity.submission_id(environment, thread, request_id);
    let folder = journal_folder(&st)?;
    let active_path = folder.join(format!("{router_request}.json"));
    let closed_path = folder.join("closed").join(format!("{router_request}.json"));
    let path = if active_path.try_exists()? || !closed_path.try_exists()? { active_path } else { closed_path };
    let legacy_path = st.file.with_extension("submission");
    let legacy = legacy_journal(&legacy_path, &activity, &folder, environment, thread)?;
    let exists = path.try_exists()?;
    let from_legacy = !exists && legacy.as_ref().is_some_and(|v| v["id"] == request_id);
    let mut journal = if exists {
        read_journal(&path)?
    } else if from_legacy {
        legacy.clone().unwrap()
    } else {
        json!({"version":2,"phase":"idle"})
    };
    if journal["workspace"].is_string() {
        ensure!(s(&journal["workspace"]).eq_ignore_ascii_case(&st.key), "Submission belongs to a different workspace");
    }
    if journal["phase"] == "recording" && activity.request(&router_request)?.is_some_and(|r| r.sealed) {
        save_phase(&path, &mut journal, "closed")?;
    }
    let workspace_key = st.key.clone();
    let active = || active_journal(&folder, legacy.as_ref(), &workspace_key);
    if action == "status" {
        if journal["phase"] == "idle" {
            return Ok(active()?.as_ref().map_or_else(|| public_status(&journal), public_status));
        }
        return Ok(public_status(&journal));
    }
    if action == "rate" {
        ensure!(journal["phase"] == "closed", "The request has not finished");
        let rated = crate::outcomes::rate(&st, router_request.as_str(), None, request["good"].as_bool())?;
        return Ok(json!({"rated":rated}));
    }
    let legacy_scope = st.clone();
    let st = st.for_request(router_request.clone());
    if action == "start" {
        if !enabled(root, request)? {
            return Ok(json!({"enabled":false}));
        }
        if journal["phase"] == "closed" {
            bail!("This request was already routed.");
        }
        if journal["phase"] != "idle" {
            return Ok(json!({"enabled":true,"recovery":public_status(&journal)}));
        }
        if request["independent"] != true && let Some(previous) = active()? {
            return Ok(json!({"enabled":true,"recovery":public_status(&previous)}));
        }
        ensure!(!legacy.as_ref().is_some_and(|v| rows(&v["seen"]).contains(&json!(request_id))),
            "This request was already routed.");
        ensure!(request["prompt"].is_string(), "Missing prompt");
        journal = json!({
            "version":2,"phase":"planning","id":request_id,"requestId":router_request,
            "workspace":st.key,"thread":thread,"environment":environment,
            "promptFingerprint":store::submission_fingerprint(s(&request["prompt"])),
        });
        store::atomic(&path, &journal)?;
        st.submission_activity("submission_queued", V::Null)?;
    } else {
        ensure!(journal["id"] == request_id, "Stale submission");
        if from_legacy {
            let mission = legacy_scope.mission()?;
            if mission.is_object() {
                st.save(&mission)?;
            }
            journal["version"] = json!(2);
            journal["requestId"] = json!(router_request);
            journal["environment"] = json!(environment);
            store::atomic(&path, &journal)?;
        }
    }

    match action {
        "start" | "decision" => {
            let deciding = action == "decision";
            ensure!(!deciding || journal["phase"] == "choosing", "No AI decision is pending");
            let mission = request["prompt"].as_str().context("Missing prompt")?;
            ensure!(journal["promptFingerprint"] == store::submission_fingerprint(mission), "Submission prompt changed");
            let mut args = json!({"mission":mission,"preservePolicy":false});
            if let Some(targets) = request.get("hostTargets") {
                args["hostTargets"] = targets.clone();
                if request["hostDriver"].is_string() {
                    args["hostDriver"] = request["hostDriver"].clone();
                }
            }
            if deciding {
                args["aiDecision"] = request["decision"].clone();
                ensure!(args["aiDecision"].is_object(), "Missing AI decision");
            }
            let planned = st.locked("router_plan", args, None);
            let mut plan = match planned {
                Ok(plan) => plan,
                Err(error) => {
                    if deciding {
                        st.submission_activity("submission_stopped", V::Null)?;
                    }
                    save_phase(&path, &mut journal, "closed")?;
                    return Err(error);
                }
            };
            if plan["action"] == "choose_routes" {
                ensure!(!deciding, "Routing settings changed. Send again to request a fresh plan.");
                let thinking = st.locked("router_thinking", json!({
                    "purpose":if plan["improvePrompt"].is_string() { "enhance" } else { "initial" },
                    "sender":request.get("sender")
                }), None)?;
                let mode = st.locked("router_mode", json!({}), None)?;
                plan["thinkingFallback"] = mode["fallback"].clone();
                save_phase(&path, &mut journal, "choosing")?;
                let schema = engine::decision_schema(&plan)?;
                return Ok(json!({
                    "enabled":true, "choice":plan, "thinking":thinking["candidates"],
                    "schema":schema,
                }));
            }
            let auto_accept_enhanced = st
                .config()
                .ok()
                .is_some_and(|(b, _)| b["Enhance"]["AutoAccept"] == true);
            let review_enhanced = plan["originalPrompt"].is_string() && !auto_accept_enhanced;
            let confirmation = plan["autoExecute"] == "ConfirmFirst";
            save_phase(
                &path,
                &mut journal,
                if confirmation || review_enhanced { "approval" } else { "ready" },
            )?;
            Ok(json!({
                "enabled": true,
                "confirm": confirmation,
                "reviewEnhanced": review_enhanced,
                "autoAcceptEnhanced": auto_accept_enhanced,
                "plan": plan
            }))
        }
        "approve" => {
            ensure!(journal["phase"] == "approval", "No approval is pending");
            if request["useOriginal"] == true {
                let mut saved = st.mission()?;
                if let Some(original) = saved["OriginalPrompt"].as_str().map(str::to_owned) {
                    // Prompt mode sends one task whose goal is the whole prompt.
                    if saved["RoutingMode"] == "Prompt" {
                        saved["Tasks"][0]["Goal"] = json!(original);
                    }
                    saved["Objective"] = json!(original);
                    if let Some(map) = saved.as_object_mut() {
                        map.remove("OriginalPrompt");
                    }
                    st.save(&saved)?;
                }
            }
            save_phase(&path, &mut journal, "ready")?;
            st.submission_activity("submission_approved", V::Null)?;
            Ok(json!({}))
        }
        "thinking" => {
            ensure!(journal["phase"] == "choosing", "No AI decision is pending");
            let thinking_thread = id(&request["thinkingThread"])?;
            let mut threads = rows(&journal["thinkingThreads"]).to_vec();
            threads.push(json!(thinking_thread));
            journal["thinkingThreads"] = json!(threads);
            store::atomic(&path, &journal)?;
            st.submission_activity("submission_thinking", json!({"threadId":thinking_thread}))?;
            Ok(json!({}))
        }
        "next" => {
            ensure!(journal["phase"] == "ready", "The request is not ready to dispatch");
            let message = id(&request["message"])?;
            let mut dispatch = st.locked("router_next_dispatch", json!({"deferActivity":true}), None)?;
            if dispatch["action"] == "wait_and_retry" {
                st.probe_limits()?;
                dispatch = st.locked("router_next_dispatch", json!({"deferActivity":true}), None)?;
            }
            if dispatch["action"] == "wait_and_retry" {
                // Nothing is reserved. The browser asks again after the interval.
                st.submission_activity("router_next_dispatch", dispatch.clone())?;
                return Ok(dispatch);
            }
            ensure!(dispatch["finished"] != true, "This request already finished");
            journal["message"] = json!(message);
            journal["dispatch"] = json!({
                "step":dispatch["step"], "account":dispatch["account"],
                "target":dispatch["delegateTarget"],
                "driver":dispatch["driver"], "estimatedTokens":dispatch["estimatedTokens"],
            });
            save_phase(&path, &mut journal, "reserved")?;
            Ok(dispatch)
        }
        "arm" => {
            ensure!(
                journal["phase"] == "reserved" && journal["message"] == request["message"],
                "This command was already issued or canceled"
            );
            {
                let _root = st.global_lock()?;
                ensure!(!activity.native_pending(Some(environment), thread)?
                    && !journals(&folder, legacy.as_ref())?.iter().any(|other|
                        other["id"] != request_id && matches!(s(&other["phase"]), "issued" | "recording")),
                    "Another native turn is pending in this chat");
                journal["run"] = V::Null;
                save_phase(&path, &mut journal, "issued")?;
            }
            st.submission_activity("submission_issued", V::Null)?;
            Ok(json!({}))
        }
        "observed" => {
            let run = observed(request, &journal)?;
            ensure!(!journal["run"].is_string() || journal["run"] == run, "The T3 run ID changed");
            if journal["run"] != run {
                journal["run"] = json!(run);
                store::atomic(&path, &journal)?;
            }
            dispatch_activity(&st, &journal, run)?;
            Ok(json!({}))
        }
        "receipt" => {
            let run = observed(request, &journal)?;
            ensure!(!journal["run"].is_string() || journal["run"] == run, "The T3 run ID changed");
            let terminal = s(&request["status"]);
            let error = s(&request["error"]);
            let outcome = match terminal {
                "completed" if request["failed"] == true => "failed",
                "completed" if request["blocked"] == true => "blocked",
                "completed" => "done",
                "failed" if request["limit"] == true || engine::usage_limit(error) => "limit",
                "failed" | "cancelled" | "interrupted" | "rolled_back" => "error",
                _ => bail!("T3 run is not terminal"),
            };
            let handoff = match outcome {
                "limit" if !engine::usage_limit(error) => format!("usage_limit_reached: {error}"),
                "limit" => error.into(),
                "error" if !error.is_empty() => error.into(),
                "error" => terminal.into(),
                _ => request["handoff"].as_str().unwrap_or("See the reply in the T3 conversation.").into(),
            };
            let mut args = json!({
                "step":journal["dispatch"]["step"], "account":journal["dispatch"]["account"],
                "runId":run, "outcome":outcome, "receiptStatus":terminal,
                "handoff":handoff.chars().take(1200).collect::<String>(),
            });
            if request["tokensUsed"].as_i64().is_some_and(|n| n > 0) {
                args["tokensUsed"] = request["tokensUsed"].clone();
            }
            // A crash between recording the engine result and publishing the
            // next phase requires review, never a repeated result or send.
            dispatch_activity(&st, &journal, run)?;
            journal["run"] = json!(run);
            save_phase(&path, &mut journal, "recording")?;
            let result = st.locked("router_record_result", args, None)?;
            let phase = match s(&result["action"]) {
                "ask_user" if result["escalated"] == true => "approval",
                "continue" | "retry_with_fallback" | "wait_and_retry" => "ready",
                "ask_user" if outcome == "limit" && result["nextAccount"].is_string() => "approval",
                _ => "closed",
            };
            journal["run"] = json!(run);
            save_phase(&path, &mut journal, phase)?;
            let rateable = phase == "closed" && outcome != "limit" && terminal == "completed"
                && st.config().is_ok_and(|(b, _)| store::keeps_history(&b));
            Ok(json!({"phase":phase,"result":result,"rateable":rateable}))
        }
        "cancel" => {
            ensure!(
                matches!(s(&journal["phase"]), "planning" | "choosing" | "approval" | "ready" | "reserved"),
                "A T3 command may have run. Review the conversation before clearing it."
            );
            st.submission_activity("submission_stopped", json!({}))?;
            save_phase(&path, &mut journal, "closed")?;
            Ok(json!({}))
        }
        // Explicit recovery does not submit anything. The user must inspect
        // the T3 thread first and choose separately whether to send again.
        "reviewed" if request["confirmed"] == true => {
            st.submission_activity("submission_stopped", json!({}))?;
            save_phase(&path, &mut journal, "closed")?;
            Ok(json!({}))
        }
        _ => bail!("Unknown submission action"),
    }
}

fn save_phase(path: &Path, journal: &mut V, phase: &str) -> Result<()> {
    journal["phase"] = json!(phase);
    if phase == "closed"
        && let Some(fields) = journal.as_object_mut() {
            for key in ["promptFingerprint", "thinkingThreads", "dispatch", "seen"] {
                fields.remove(key);
            }
        }
    store::atomic(path, journal)?;
    if phase == "closed" {
        let parent = path.parent().context("Missing journal directory")?;
        if !parent.ends_with("closed") {
            let closed = parent.join("closed");
            store::plain(&closed)?;
            fs::create_dir_all(&closed)?;
            let destination = closed.join(path.file_name().context("Missing journal file name")?);
            store::plain(&destination)?;
            // A sharing violation can leave the scrubbed, closed journal in
            // place. Both locations are recognized for replay protection.
            if !destination.try_exists()? {
                let _ = fs::rename(path, destination);
            }
        }
    }
    Ok(())
}

fn journal_folder(st: &Store) -> Result<PathBuf> {
    let tag = st.file.file_stem().and_then(|v| v.to_str()).context("Missing chat scope")?;
    let folder = ActivityStore::new(&st.root).folder("submissions")?.join(tag);
    store::plain(&folder)?;
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

fn read_journal(path: &Path) -> Result<V> {
    let journal = store::read(path)?;
    ensure!(matches!(journal["version"].as_u64(), Some(1 | 2)), "Unsupported submission journal");
    ensure!(journal["id"].is_string() && journal["phase"].is_string(), "Invalid submission journal");
    Ok(journal)
}

fn legacy_journal(path: &Path, activity: &ActivityStore, folder: &Path, environment: &str, thread: &str) -> Result<Option<V>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let old = read_journal(path)?;
    let request_id = id(&old["id"])?;
    let router_request = activity.submission_id(environment, thread, request_id);
    let file = format!("{router_request}.json");
    if folder.join(&file).try_exists()? || folder.join("closed").join(file).try_exists()? {
        return Ok(None);
    }
    Ok(Some(old))
}

fn journals(folder: &Path, legacy: Option<&V>) -> Result<Vec<V>> {
    let mut list: Vec<V> = legacy.cloned().into_iter().collect();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|ext| ext == "json") {
            list.push(read_journal(&entry.path())?);
        }
    }
    Ok(list)
}

fn active_journal(folder: &Path, legacy: Option<&V>, workspace: &str) -> Result<Option<V>> {
    Ok(journals(folder, legacy)?.into_iter().filter(|j| {
        j["phase"] != "closed" && j["phase"] != "idle"
            && s(&j["workspace"]).eq_ignore_ascii_case(workspace)
    }).min_by_key(|j| (!matches!(s(&j["phase"]), "issued" | "recording"), s(&j["id"]).to_owned())))
}

fn dispatch_activity(st: &Store, journal: &V, run: &str) -> Result<()> {
    let dispatch = &journal["dispatch"];
    st.submission_activity("router_next_dispatch", json!({
        "step":dispatch["step"],"account":dispatch["account"],
        "delegateTarget":dispatch["target"],"runId":run,
        "driver":dispatch["driver"],"estimatedTokens":dispatch["estimatedTokens"],
    }))
}

pub(crate) fn desktop_owns(st: &Store, prompt: &str, thread: Option<&str>, environment: Option<&str>) -> bool {
    let fingerprint = store::submission_fingerprint(prompt);
    let missions = st.root.join("missions");
    let live_submissions = missions.join("activity/v2/submissions");
    let matching = |value: &V| {
        !matches!(s(&value["phase"]), "" | "idle" | "closed")
            && environment.is_none_or(|id| value["environment"].as_str().is_none_or(|known| known == id))
            && match thread {
                Some(thread) => value["thread"] == thread ||
                    rows(&value["thinkingThreads"]).iter().any(|entry| entry == thread),
                None => s(&value["workspace"]).eq_ignore_ascii_case(&st.key) && value["promptFingerprint"] == fingerprint,
            }
    };
    let mut migrated = std::collections::BTreeSet::new();
    for entry in fs::read_dir(live_submissions).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
            continue;
        }
        let scope = entry.file_name();
        for folder in [entry.path(), entry.path().join("closed")] {
            for journal in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = journal.path();
                if path.extension().is_some_and(|ext| ext == "json")
                    && let Ok(value) = read_journal(&path)
                {
                    migrated.insert((scope.clone(), s(&value["id"]).to_owned()));
                    if matching(&value) {
                        return true;
                    }
                }
            }
        }
    }
    fs::read_dir(missions).into_iter().flatten().flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "submission"))
        .filter_map(|entry| {
            let path = entry.path();
            let value = read_journal(&path).ok()?;
            let scope = path.file_stem()?.to_owned();
            (!migrated.contains(&(scope, s(&value["id"]).to_owned()))).then_some(value)
        })
        .any(|value| matching(&value))
}

fn public_status(journal: &V) -> V {
    json!({
        "phase":journal["phase"], "id":journal["id"], "message":journal["message"],
        "run":journal["run"],
        "target":journal["dispatch"]["target"], "requestId":journal["requestId"],
        "thinkingThreads":rows(&journal["thinkingThreads"]),
    })
}

fn observed<'a>(request: &'a V, journal: &V) -> Result<&'a str> {
    ensure!(
        journal["phase"] == "issued" && journal["message"] == request["message"],
        "No matching T3 command is pending"
    );
    ensure!(request["target"] == journal["dispatch"]["target"], "T3 ran a different target");
    id(&request["run"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(auto: bool) -> (tempfile::TempDir, Store, V) {
        let directory = tempfile::tempdir().unwrap();
        let root = Store::new(directory.path(), "").unwrap();
        let mut bindings: V = serde_json::from_str(include_str!("../../bindings.example.json")).unwrap();
        bindings["AutoRoute"] = json!(auto);
        bindings["AutoExecute"] = json!("Automatic");
        bindings["RoutingMode"] = json!("Prompt");
        bindings["AiRouting"] = json!(false);
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        let routes: V = serde_json::from_str(include_str!("../../routes.json")).unwrap();
        store::atomic(&root.root.join("routes.json"), &routes).unwrap();
        let request = json!({
            "id":"req-1","thread":"chat-1","environment":"env-1","workspace":"A project",
            "prompt":"Check the parser.","message":"msg-1",
        });
        (directory, root, request)
    }

    fn call(root: &Store, request: &mut V, action: &str) -> Result<V> {
        request["action"] = json!(action);
        handle(root, request)
    }

    /// The saved plan of the fixture's request.
    fn saved(root: &Store) -> Store {
        Store::new(&root.root, "A project").unwrap().for_thread("env-1", "chat-1").unwrap()
            .for_request(ActivityStore::new(&root.root).submission_id("env-1", "chat-1", "req-1"))
    }

    #[test]
    fn disabled_submission_requires_a_per_request_override() {
        let (_directory, root, mut request) = fixture(false);
        assert_eq!(call(&root, &mut request, "enabled").unwrap()["enabled"], false);
        assert_eq!(call(&root, &mut request, "start").unwrap()["enabled"], false);
        request["explicit"] = json!(true);
        assert_eq!(call(&root, &mut request, "start").unwrap()["enabled"], true);
        assert!(Store::new(&root.root, "A project").unwrap().desktop_owns("Check the parser.", None));
        assert!(root.desktop_owns("Rephrased task", Some("chat-1")));
        assert!(!root.desktop_owns("Rephrased task", Some("different-chat")));
        call(&root, &mut request, "cancel").unwrap();
        assert!(!Store::new(&root.root, "A project").unwrap().desktop_owns("Check the parser.", None));
        request["explicit"] = json!(false);
        assert_eq!(call(&root, &mut request, "enabled").unwrap()["enabled"], false);
    }

    #[test]
    fn a_limited_request_waits_and_stays_open_until_an_account_resets() {
        let (_directory, root, mut request) = fixture(true);
        let (mut bindings, _) = root.config().unwrap();
        bindings["RotationLoop"] = json!(true);
        bindings["Fallback"] = json!("Automatic");
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        call(&root, &mut request, "start").unwrap();
        let chat = saved(&root);
        let aliases: Vec<_> = rows(&bindings["Accounts"]).iter().map(|a| a["Alias"].clone()).collect();
        for alias in aliases {
            chat.locked("router_policy", json!({"markLimited":alias}), None).unwrap();
        }
        let waiting = call(&root, &mut request, "next").unwrap();
        assert_eq!(waiting["action"], "wait_and_retry");
        assert!(waiting["delegateTarget"].is_null());
        assert_eq!(call(&root, &mut request, "status").unwrap()["phase"], "ready");
        assert_ne!(crate::activity::requests(&root.root)[0]["phase"], "failed");
        chat.locked("router_policy", json!({"clearLimited":true}), None).unwrap();
        assert!(call(&root, &mut request, "next").unwrap()["delegateTarget"].is_object());
        call(&root, &mut request, "arm").unwrap();
    }

    #[test]
    fn choosing_the_original_prompt_replaces_the_improved_goal() {
        let (_directory, root, mut request) = fixture(true);
        let (mut bindings, _) = root.config().unwrap();
        bindings["AutoExecute"] = json!("ConfirmFirst");
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        call(&root, &mut request, "start").unwrap();
        let chat = saved(&root);
        let mut plan = chat.mission().unwrap();
        plan["OriginalPrompt"] = json!("Check the parser.");
        plan["Objective"] = json!("An improved prompt");
        plan["Tasks"][0]["Goal"] = json!("An improved prompt");
        chat.save(&plan).unwrap();
        request["useOriginal"] = json!(true);
        call(&root, &mut request, "approve").unwrap();
        let dispatch = call(&root, &mut request, "next").unwrap();
        assert!(s(&dispatch["prompt"]).contains("Check the parser."));
        assert!(!s(&dispatch["prompt"]).contains("improved"));
    }

    #[test]
    fn reservation_is_durable_and_a_receipt_must_match_the_native_turn() {
        let (_directory, root, mut request) = fixture(true);
        call(&root, &mut request, "start").unwrap();
        let dispatch = call(&root, &mut request, "next").unwrap();
        assert!(crate::activity::requests(&root.root)[0]["run"].is_null());
        call(&root, &mut request, "arm").unwrap();
        assert!(call(&root, &mut request, "arm").is_err());
        assert!(call(&root, &mut request, "cancel").is_err());
        request["run"] = json!("run-1");
        request["status"] = json!("completed");
        assert!(call(&root, &mut request, "receipt").is_err());
        request["target"] = dispatch["delegateTarget"].clone();
        call(&root, &mut request, "observed").unwrap();
        let activity = &crate::activity::requests(&root.root)[0];
        assert_eq!(activity["run"]["id"], "run-1");
        assert_eq!(activity["run"]["thread"], "chat-1");
        assert_eq!(activity["run"]["target"], dispatch["delegateTarget"]);
        assert_eq!(call(&root, &mut request, "receipt").unwrap()["phase"], "closed");
        assert!(call(&root, &mut request, "receipt").is_err());
        assert!(call(&root, &mut request, "start").is_err());
    }

    #[test]
    fn independent_requests_share_a_chat_without_sharing_a_native_turn() {
        let (_directory, root, mut first) = fixture(true);
        let mut second = first.clone();
        second["id"] = json!("req-2");
        second["message"] = json!("msg-2");
        call(&root, &mut first, "start").unwrap();
        let recovery = call(&root, &mut second, "start").unwrap();
        assert_eq!(recovery["recovery"]["id"], first["id"]);
        second["independent"] = json!(true);
        let second_plan = call(&root, &mut second, "start").unwrap();
        assert!(second_plan["plan"]["requestId"].is_string());
        let a = call(&root, &mut first, "next").unwrap();
        let b = call(&root, &mut second, "next").unwrap();
        assert_ne!(a["requestId"], b["requestId"]);
        call(&root, &mut first, "arm").unwrap();
        assert!(call(&root, &mut second, "arm").is_err());
        first["run"] = json!("run-1");
        first["status"] = json!("completed");
        first["target"] = a["delegateTarget"].clone();
        call(&root, &mut first, "receipt").unwrap();
        call(&root, &mut second, "arm").unwrap();
        second["target"] = b["delegateTarget"].clone();
        second["run"] = json!("run-1");
        second["message"] = first["message"].clone();
        assert!(call(&root, &mut second, "observed").is_err());
    }

    #[test]
    fn renderer_respects_a_cli_reservation_in_the_same_chat() {
        let (_directory, root, mut request) = fixture(true);
        call(&root, &mut request, "start").unwrap();
        call(&root, &mut request, "next").unwrap();
        let cli = Store::new(&root.root, "A project").unwrap();
        let plan = cli.call("router_plan", json!({
            "mission":"Check CLI isolation","routingMode":"Prompt","aiRouting":false
        })).unwrap();
        let cli = cli.for_request(plan["requestId"].as_str().unwrap().parse().unwrap());
        let ready = cli.mission().unwrap();
        let mut reserved = ready.clone();
        reserved["ThreadId"] = request["thread"].clone();
        reserved["NativeReservation"] = json!("existing-cli-turn");
        cli.save(&reserved).unwrap();
        assert!(call(&root, &mut request, "arm").is_err());
        cli.replace_mission(&reserved, &ready).unwrap();
        call(&root, &mut request, "arm").unwrap();
    }

    #[test]
    fn host_skips_unavailable_targets_without_modifying_account_settings() {
        let (_directory, root, mut request) = fixture(true);
        let before = store::read(&root.root.join("bindings.local.json")).unwrap();
        request["hostTargets"] = json!({"unknown-provider":["irrelevant-model"]});
        call(&root, &mut request, "start").unwrap();
        assert!(call(&root, &mut request, "next").is_err());
        assert_eq!(store::read(&root.root.join("bindings.local.json")).unwrap(), before);
    }

    /// Send the next step and report how it ended, as the browser does.
    fn turn(root: &Store, request: &mut V, n: usize, receipt: V) -> V {
        request["message"] = json!(format!("msg-{n}"));
        let dispatch = call(root, request, "next").unwrap();
        call(root, request, "arm").unwrap();
        request["run"] = json!(format!("run-{n}"));
        request["target"] = dispatch["delegateTarget"].clone();
        for (key, value) in receipt.as_object().unwrap() {
            request[key] = value.clone();
        }
        call(root, request, "receipt").unwrap()
    }

    #[test]
    fn a_failed_check_asks_before_the_retry_and_every_result_is_remembered() {
        let (_directory, root, mut request) = fixture(true);
        let (mut bindings, _) = root.config().unwrap();
        bindings["RoutingMode"] = json!("Auto");
        bindings["AutoExecute"] = json!("ConfirmFirst");
        bindings["EscalateOnFailure"] = json!(true);
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        request["prompt"] = json!("Fix the button, then test the form");
        call(&root, &mut request, "start").unwrap();
        call(&root, &mut request, "approve").unwrap();
        turn(&root, &mut request, 1, json!({"status":"completed"}));
        let failed = turn(&root, &mut request, 2, json!({"status":"completed","failed":true}));
        assert_eq!((&failed["phase"], &failed["result"]["escalated"]), (&json!("approval"), &json!(true)));
        let waiting = ActivityStore::new(&root.root).snapshot().live[0].status;
        assert_eq!(waiting, crate::activity::ObservedStatus::WaitingForConfirmation);
        call(&root, &mut request, "approve").unwrap();
        request["failed"] = json!(false);
        turn(&root, &mut request, 3, json!({"status":"completed"}));
        request["good"] = json!(true);
        assert!(call(&root, &mut request, "rate").is_err());
        let done = turn(&root, &mut request, 4, json!({"status":"completed"}));
        assert_eq!((&done["phase"], &done["rateable"]), (&json!("closed"), &json!(true)));

        use crate::outcomes::{End, load};
        let ends = |root: &Store| load(&root.root).unwrap().iter().map(|r| (r.step, r.kind.clone(), r.end, r.good)).collect::<Vec<_>>();
        let change = "Change".to_owned();
        assert_eq!(ends(&root)[0], (1, change.clone(), End::Failed, None));
        assert_eq!(ends(&root)[2], (3, change, End::Done, None));
        assert_eq!(call(&root, &mut request, "rate").unwrap()["rated"], 4);
        // The rejected change stays bad. The fix made the request good.
        assert_eq!(ends(&root).iter().map(|(.., good)| *good).collect::<Vec<_>>(), [None, Some(true), Some(true), Some(true)]);
        root.clear_history().unwrap();
        assert!(load(&root.root).unwrap().is_empty());
    }

    #[test]
    fn results_are_not_remembered_while_history_is_off() {
        let (_directory, root, mut request) = fixture(true);
        let (mut bindings, _) = root.config().unwrap();
        bindings["KeepHistory"] = json!(false);
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        call(&root, &mut request, "start").unwrap();
        let done = turn(&root, &mut request, 1, json!({"status":"completed"}));
        assert_eq!((&done["phase"], &done["rateable"]), (&json!("closed"), &json!(false)));
        assert!(crate::outcomes::load(&root.root).unwrap().is_empty());
        assert!(!root.root.join("outcomes.local.json").exists());
    }

    #[test]
    fn a_project_is_planned_with_its_own_rules() {
        let (_directory, root, mut request) = fixture(true);
        let (mut bindings, _) = root.config().unwrap();
        crate::project_rules::set(&mut bindings, "A project", "AccountOrder", json!(["backup_codex"]));
        crate::project_rules::set(&mut bindings, "A project", "AutoExecute", json!("ConfirmFirst"));
        store::atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
        let plan = call(&root, &mut request, "start").unwrap();
        assert_eq!((&plan["confirm"], &plan["plan"]["order"]), (&json!(true), &json!(["backup_codex"])));
        assert_eq!(root.config().unwrap().0, bindings);
        request["workspace"] = json!("Another project");
        request["thread"] = json!("chat-2");
        let plan = call(&root, &mut request, "start").unwrap();
        assert_eq!((&plan["confirm"], &plan["plan"]["order"]), (&json!(false), &json!(["personal"])));
    }
}
