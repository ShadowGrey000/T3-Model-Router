use super::*;
use crate::{
    live::{ObservationBatch, ThreadObservation},
    store::{Store, atomic},
};
use serde_json::{Value as V, json};
use std::{collections::BTreeSet, fs, sync::Barrier};

fn fixture() -> (tempfile::TempDir, Store, ActivityStore) {
    let dir = tempfile::tempdir().unwrap();
    let mut bindings: V =
        serde_json::from_str(include_str!("../../../bindings.example.json")).unwrap();
    bindings["QuotaRerouting"] = json!(false);
    bindings["AutoExecute"] = json!("Automatic");
    atomic(&dir.path().join("bindings.local.json"), &bindings).unwrap();
    fs::write(
        dir.path().join("routes.json"),
        include_str!("../../../routes.json"),
    )
    .unwrap();
    let store = Store::new(dir.path(), "sample").unwrap();
    let log = ActivityStore::new(dir.path());
    (dir, store, log)
}

fn plan(store: &Store, prompt: &str) -> RequestId {
    let reply = store
        .call(
            "router_plan",
            json!({"mission":prompt,"routingMode":"Prompt","aiRouting":false}),
        )
        .unwrap();
    reply["requestId"].as_str().unwrap().parse().unwrap()
}

fn run(store: &Store, id: &RequestId, attempt: &str, tokens: Option<u64>) -> V {
    let store = store.clone().for_request(id.clone());
    let dispatch = store.call("router_next_dispatch", json!({})).unwrap();
    let mut args = json!({"step":1,"outcome":"done","account":dispatch["account"],
        "runId":attempt,"taskId":dispatch["taskId"],"handoff":"Done"});
    if let Some(tokens) = tokens {
        args["tokensUsed"] = json!(tokens);
    }
    store.call("router_record_result", args).unwrap()
}

fn scoped(root: &std::path::Path, workspace: &str, project: &str, chat: &str) -> Store {
    Store::new(root, workspace)
        .unwrap()
        .with_t3_scope(Some("env"), Some(project), chat)
        .unwrap()
}

fn start(store: &Store, id: &RequestId, run: &str) -> V {
    let request = store.clone().for_request(id.clone());
    let mut dispatch = request.call("router_next_dispatch", json!({})).unwrap();
    dispatch["runId"] = json!(run);
    request
        .record_activity(
            "router_next_dispatch",
            dispatch.clone(),
            EventSource::Router,
        )
        .unwrap();
    dispatch
}

fn result(store: &Store, id: &RequestId, dispatch: &V, outcome: &str, handoff: &str) -> V {
    store
        .clone()
        .for_request(id.clone())
        .call(
            "router_record_result",
            json!({
                "step":dispatch["step"], "taskId":dispatch["taskId"], "account":dispatch["account"],
                "runId":dispatch["runId"], "outcome":outcome, "handoff":handoff
            }),
        )
        .unwrap()
}

#[test]
fn one_chat_then_five_chats_in_one_project_and_the_three_project_acceptance_layout() {
    let wallpaper = ("Wallpaper Creator", "wallpaper");
    for (layout, expected_projects) in [
        ([wallpaper; 5], vec![("wallpaper", 5)]),
        (
            [
                wallpaper,
                wallpaper,
                wallpaper,
                ("Meridian", "meridian"),
                ("T3 Model Router", "router"),
            ],
            vec![("wallpaper", 3), ("meridian", 1), ("router", 1)],
        ),
    ] {
        let (dir, _, log) = fixture();
        for (index, (workspace, project)) in layout.into_iter().enumerate() {
            let chat = format!("chat-{index}");
            let store = scoped(dir.path(), workspace, project, &chat);
            let id = plan(&store, "Same prompt, same model");
            start(&store, &id, &format!("run-{index}"));
            let snapshot = log.snapshot();
            assert_eq!(snapshot.live.len(), index + 1);
            assert!(snapshot.history.is_empty() && snapshot.issues.is_empty());
            assert!(
                snapshot
                    .live
                    .iter()
                    .all(|r| r.status == ObservedStatus::Executing)
            );
        }
        let snapshot = log.snapshot();
        for (project, count) in expected_projects {
            assert_eq!(
                snapshot
                    .live
                    .iter()
                    .filter(|r| r.scope.project_id.as_deref() == Some(project))
                    .count(),
                count
            );
        }
        assert_eq!(
            snapshot
                .live
                .iter()
                .filter_map(|r| r.scope.thread_id.as_deref())
                .collect::<BTreeSet<_>>()
                .len(),
            5
        );
        assert_eq!(
            snapshot
                .live
                .iter()
                .filter_map(|r| r.tasks[0].attempts[0].run_id.as_deref())
                .collect::<BTreeSet<_>>()
                .len(),
            5
        );
        assert_eq!(
            snapshot
                .live
                .iter()
                .filter_map(|r| r.tasks[0].attempts[0].model.as_deref())
                .collect::<BTreeSet<_>>()
                .len(),
            1
        );
    }
}

#[test]
fn five_projects_keep_same_named_workspaces_and_concurrent_writes_separate() {
    let (dir, _, log) = fixture();
    let (other, _, other_log) = fixture();
    let barrier = Barrier::new(11);
    let mut submitted = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for index in 0..11 {
            let barrier = &barrier;
            let project = format!("project-{}", index / 2);
            let workspace = format!(r"C:\Parent {}\Shared", index / 2);
            let root = if index == 10 {
                other.path()
            } else {
                dir.path()
            };
            workers.push(scope.spawn(move || {
                let store = scoped(root, &workspace, &project, &format!("chat-{index}"));
                barrier.wait();
                let id = plan(&store, "Same prompt");
                start(&store, &id, &format!("run-{index}"));
                (id, project, workspace)
            }));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    let (other_id, _, _) = submitted.pop().unwrap();
    let snapshot = log.snapshot();
    assert_eq!(snapshot.live.len(), 10);
    assert!(snapshot.issues.is_empty() && other_log.snapshot().issues.is_empty());
    assert_eq!(other_log.snapshot().live[0].request_id, other_id);
    assert!(log.request(&other_id).unwrap().is_none());
    for (id, project, workspace) in submitted {
        let record = log.request(&id).unwrap().unwrap();
        assert_eq!(record.scope.project_id.as_deref(), Some(project.as_str()));
        assert_eq!(record.scope.workspace, workspace);
        assert_eq!(record.status, ObservedStatus::Executing);
    }
}

fn scripted(store: &Store) -> RequestId {
    let path = store.root.join("bindings.local.json");
    let mut bindings = crate::store::read(&path).unwrap();
    bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Design","Profile":"Reason","Goal":"Write acceptance criteria"},
        {"Kind":"Change","Profile":"Build","Goal":"Implement against the criteria"}
    ]);
    atomic(&path, &bindings).unwrap();
    store
        .call(
            "router_plan",
            json!({
                "mission":"Add a parser", "routingMode":"Mission", "aiRouting":false
            }),
        )
        .unwrap()["requestId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn sequential_mission_keeps_task_dependencies_and_archives_both_results() {
    let (_dir, st, log) = fixture();
    let id = scripted(&st);
    let first = start(&st, &id, "run-first");
    let request = st.clone().for_request(id.clone());
    assert!(
        request
            .call("router_next_dispatch", json!({"step":2}))
            .is_err()
    );
    let record = log.request(&id).unwrap().unwrap();
    assert_eq!(record.tasks.len(), 2);
    assert_eq!(
        record.tasks[1].dependencies,
        [record.tasks[0].task_id.clone()]
    );
    assert_eq!(record.tasks[1].status, ObservedStatus::Queued);
    assert_eq!(
        result(&st, &id, &first, "done", "Criteria ready")["action"],
        "continue"
    );
    let second = start(&st, &id, "run-second");
    assert_eq!(second["step"], 2);
    assert!(
        second["prompt"]
            .as_str()
            .unwrap()
            .contains("Criteria ready")
    );
    assert_eq!(
        result(&st, &id, &second, "done", "Parser ready")["action"],
        "mission_complete"
    );
    let archive = log.snapshot().history.pop().unwrap();
    assert_eq!(archive.request_id, id);
    assert_eq!(archive.tasks[0].result.as_deref(), Some("Criteria ready"));
    assert_eq!(archive.tasks[1].result.as_deref(), Some("Parser ready"));
    assert_ne!(archive.tasks[0].task_id, archive.tasks[1].task_id);
    assert!(archive.mission["Tasks"].is_array());
}

#[test]
fn delegated_worker_receipts_can_arrive_in_parallel_for_two_tasks() {
    let (dir, _, log) = fixture();
    let st = scoped(dir.path(), "sample", "project", "parent");
    let id = scripted(&st);
    let dispatch = start(&st, &id, "run-first");
    // A worker supplied by T3 can be observed independently of the router's
    // ordered dispatcher. Simulate a second reported dispatch in this mission.
    let mut second = dispatch;
    second["step"] = json!(2);
    second["runId"] = json!("run-second");
    st.for_request(id.clone())
        .record_activity("router_next_dispatch", second, EventSource::Router)
        .unwrap();
    for (suffix, status) in [
        ("second", ObservedStatus::Completed),
        ("first", ObservedStatus::Failed),
    ] {
        let observation = ThreadObservation {
            environment_id: Some("env".into()),
            project_id: "project".into(),
            thread_id: format!("worker-{suffix}"),
            parent_thread_id: Some("parent".into()),
            delegated: true,
            title: None,
            status,
            active_run_id: None,
            latest_run_id: Some(format!("run-{suffix}")),
            updated_at: Some(Utc::now()),
            link: None,
        };
        assert!(
            log.sync_t3(
                &id,
                &ObservationBatch {
                    threads: vec![observation],
                    ..Default::default()
                }
            )
            .unwrap()
        );
        let record = log.request(&id).unwrap().unwrap();
        assert_eq!(record.status, ObservedStatus::Executing);
        assert_eq!(
            record.tasks[1].attempts[0].status,
            ObservedStatus::Completed
        );
        assert_eq!(
            record.tasks[0].attempts[0].status,
            if suffix == "second" {
                ObservedStatus::Executing
            } else {
                ObservedStatus::Failed
            }
        );
    }
}

#[test]
fn overlapping_limits_preserve_the_account_fallback_and_cross_provider_attempts() {
    let (dir, root, log) = fixture();
    let (mut bindings, _) = root.config().unwrap();
    bindings["AccountOrder"] = json!(["personal", "backup_antigravity"]);
    bindings["Fallback"] = json!("Automatic");
    bindings["AllowProviderChange"] = json!(true);
    atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
    let chats: Vec<_> = (0..2)
        .map(|i| {
            let st = scoped(dir.path(), "sample", "project", &format!("chat-{i}"));
            let id = plan(&st, "Explain the fallback");
            let dispatch = start(&st, &id, &format!("primary-{i}"));
            assert_eq!(dispatch["account"], "personal");
            (st, id, dispatch)
        })
        .collect();
    let barrier = Barrier::new(chats.len());
    std::thread::scope(|scope| {
        let workers: Vec<_> = chats
            .iter()
            .map(|(st, id, dispatch)| {
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    let fallback = result(st, id, dispatch, "limit", "usage_limit_reached");
                    assert_eq!(fallback["nextAccount"], "backup_antigravity");
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
    });
    for (_, id, _) in &chats {
        let record = log.request(id).unwrap().unwrap();
        assert_eq!(record.status, ObservedStatus::SwitchingAccounts);
        assert_eq!(record.fallbacks.len(), 1);
        assert_eq!(record.fallbacks[0].task_id, record.tasks[0].task_id);
        assert_eq!(
            record.fallbacks[0].attempt_id.as_ref(),
            Some(&record.tasks[0].attempts[0].attempt_id)
        );
    }
    let (st, id, _) = &chats[0];
    let retry = start(st, id, "retry-first");
    assert_eq!(retry["account"], "backup_antigravity");
    result(st, id, &retry, "done", "Recovered independently");
    let snap = log.snapshot();
    assert_eq!(snap.live[0].request_id, chats[1].1);
    let archived = &snap.history[0];
    assert_eq!(archived.request_id, *id);
    assert_eq!(
        archived.tasks[0]
            .attempts
            .iter()
            .map(|a| a.provider.as_deref())
            .collect::<Vec<_>>(),
        [Some("codex"), Some("antigravity")]
    );
    assert_eq!(archived.fallbacks[0].next_account, "backup_antigravity");
    assert_eq!(
        archived.tasks[0].result.as_deref(),
        Some("Recovered independently")
    );
    let archive = dir
        .path()
        .join("missions/activity/v2/history")
        .join(format!("{id}.json"));
    let live = dir
        .path()
        .join("missions/activity/v2/live")
        .join(format!("{id}.json"));
    fs::rename(&archive, &live).unwrap(); // interruption before the archive rename
    root.clear_history().unwrap();
    log.recover().unwrap();
    let deleted = log.snapshot();
    assert!(deleted.history.is_empty() && !live.exists());
    assert_eq!(deleted.live[0].request_id, chats[1].1);
}

#[test]
fn two_chats_can_run_on_different_providers_at_the_same_time() {
    let (dir, root, log) = fixture();
    let codex = scoped(dir.path(), "sample", "project", "codex-chat");
    let other = scoped(dir.path(), "sample", "project", "other-provider-chat");
    let first = plan(&codex, "Explain the parser");
    start(&codex, &first, "codex-run");
    let (mut bindings, _) = root.config().unwrap();
    bindings["AccountOrder"] = json!(["backup_antigravity"]);
    atomic(&root.root.join("bindings.local.json"), &bindings).unwrap();
    let second = plan(&other, "Explain the parser");
    start(&other, &second, "antigravity-run");
    let snapshot = log.snapshot();
    assert_eq!(snapshot.live.len(), 2);
    for (id, provider) in [(first, "codex"), (second, "antigravity")] {
        let record = snapshot.live.iter().find(|r| r.request_id == id).unwrap();
        assert_eq!(record.status, ObservedStatus::Executing);
        assert_eq!(
            record.tasks[0].attempts[0].provider.as_deref(),
            Some(provider)
        );
    }
}

#[test]
fn desktop_cancellation_completion_and_failure_are_independent_across_chats() {
    let (_dir, root, log) = fixture();
    let path = root.root.join("bindings.local.json");
    let mut bindings = crate::store::read(&path).unwrap();
    bindings["RoutingMode"] = json!("Prompt");
    bindings["AiRouting"] = json!(false);
    atomic(&path, &bindings).unwrap();
    let mut requests: Vec<_> = (0..4)
        .map(|i| {
            json!({
                "id":format!("submission-{i}"), "thread":format!("chat-{i}"),
                "environment":"env", "workspace":"sample", "projectId":"project",
                "message":format!("message-{i}"), "prompt":"Check the parser", "explicit":true
            })
        })
        .collect();
    let call = |request: &mut V, action| {
        request["action"] = json!(action);
        crate::submission::handle(&root, request).unwrap()
    };
    let ids: Vec<RequestId> = requests
        .iter_mut()
        .map(|request| {
            call(request, "start")["plan"]["requestId"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    call(&mut requests[0], "cancel");
    assert_eq!(log.snapshot().live.len(), 3);
    for (i, status) in [(1, "completed"), (2, "failed")] {
        let request = &mut requests[i];
        let dispatch = call(request, "next");
        call(request, "arm");
        request["target"] = dispatch["delegateTarget"].clone();
        request["run"] = json!(format!("run-{i}"));
        request["status"] = json!(status);
        request["handoff"] = json!("A successful result");
        request["error"] = json!("Worker stopped unexpectedly");
        assert_eq!(call(request, "receipt")["phase"], "closed");
        assert_eq!(log.snapshot().live.len(), 3 - i);
    }
    let snapshot = log.snapshot();
    for (id, status) in ids.iter().zip([
        ObservedStatus::Canceled,
        ObservedStatus::Completed,
        ObservedStatus::Failed,
    ]) {
        let archived = snapshot
            .history
            .iter()
            .find(|r| &r.request_id == id)
            .unwrap();
        assert_eq!(archived.status, status);
    }
    assert_eq!(snapshot.live[0].request_id, ids[3]);
}

#[test]
fn reopening_storage_never_treats_a_missing_run_as_completed() {
    let (dir, local, log) = fixture();
    let chat = scoped(dir.path(), "sample", "project", "lost-chat");
    let incomplete = plan(&chat, "In progress");
    let finished = plan(&local, "Completed");
    start(&chat, &incomplete, "run-lost");
    assert!(
        log.sync_t3(
            &incomplete,
            &ObservationBatch {
                threads: vec![ThreadObservation {
                    environment_id: Some("env".into()),
                    project_id: "project".into(),
                    thread_id: "lost-chat".into(),
                    parent_thread_id: None,
                    delegated: false,
                    title: Some("Previously observed".into()),
                    status: ObservedStatus::Executing,
                    active_run_id: Some("run-lost".into()),
                    latest_run_id: None,
                    updated_at: Some(Utc::now()),
                    link: None,
                }],
                ..Default::default()
            }
        )
        .unwrap()
    );
    run(&local, &finished, "run-finished", None);
    drop(log);
    let reopened = ActivityStore::new(dir.path());
    reopened.recover().unwrap();
    assert!(
        !reopened
            .sync_t3(
                &incomplete,
                &ObservationBatch {
                    unavailable_projects: vec!["project".into()],
                    ..Default::default()
                }
            )
            .unwrap()
    );
    let snapshot = reopened.snapshot();
    assert_eq!(snapshot.live[0].request_id, incomplete);
    assert_eq!(snapshot.live[0].status, ObservedStatus::Executing);
    let later = Utc::now() + TimeDelta::minutes(10);
    assert_eq!(
        snapshot.live[0].effective_status(later, TimeDelta::minutes(3)),
        ObservedStatus::Stale
    );
    assert_eq!(snapshot.history[0].request_id, finished);
    assert_eq!(
        snapshot.history[0].effective_status(later, TimeDelta::minutes(3)),
        ObservedStatus::Completed
    );
    assert_ne!(incomplete, finished);
    assert!(snapshot.live[0].last_seen_at.is_some());
    assert_eq!(
        snapshot.history[0].scope.identity_source,
        IdentitySource::LocalOnly
    );
    assert!(snapshot.history[0].scope.thread_id.is_none());
}

#[test]
fn disabling_history_scrubs_saved_search_with_the_dashboard_closed() {
    let (dir, st, log) = fixture();
    let mut prefs = DashboardPreferences::default();
    prefs.filters.search = "Private search terms".into();
    log.save_preferences(&prefs).unwrap();
    assert_eq!(log.preferences().unwrap(), prefs);
    st.call("router_mode", json!({"keepHistory":false}))
        .unwrap();
    let path = dir.path().join("missions/activity/v2/preferences.json");
    assert!(!fs::read_to_string(&path).unwrap().contains("Private"));
    log.save_preferences(&prefs).unwrap();
    assert!(log.preferences().unwrap().filters.search.is_empty());
    st.call("router_mode", json!({"keepHistory":true})).unwrap();
    assert!(log.preferences().unwrap().filters.search.is_empty());
}

#[test]
fn concurrent_events_for_the_same_request_merge_and_deduplicate() {
    let (_dir, st, log) = fixture();
    let id = scripted(&st);
    let request = log.request(&id).unwrap().unwrap();
    let events: Vec<_> = request
        .tasks
        .iter()
        .enumerate()
        .map(|(i, task)| ActivityEvent {
            event_id: format!("start-task-{i}").parse().unwrap(),
            request_id: id.clone(),
            task_id: Some(task.task_id.clone()),
            attempt_id: None,
            source: EventSource::Router,
            source_sequence: Some(1),
            at: Utc::now(),
            status: ObservedStatus::Executing,
        })
        .collect();
    let barrier = Barrier::new(4);
    let writes = std::thread::scope(|scope| {
        let workers: Vec<_> = events
            .iter()
            .cycle()
            .take(4)
            .map(|event| {
                let barrier = &barrier;
                let writer = ActivityStore::new(&st.root);
                scope.spawn(move || {
                    barrier.wait();
                    writer.append(event.clone()).unwrap()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        writes.iter().filter(|w| **w == EventWrite::Applied).count(),
        2
    );
    assert_eq!(
        writes
            .iter()
            .filter(|w| **w == EventWrite::Duplicate)
            .count(),
        2
    );
    let stored = log.request(&id).unwrap().unwrap();
    assert_eq!(stored.events.len(), request.events.len() + 2);
    assert!(
        stored
            .tasks
            .iter()
            .all(|task| task.status == ObservedStatus::Executing)
    );
}

#[test]
fn identical_requests_remain_addressable_across_chats_projects_and_environments() {
    let (dir, local, log) = fixture();
    let one = local
        .clone()
        .with_t3_scope(Some("env"), Some("project"), "chat-a")
        .unwrap();
    let two = local
        .clone()
        .with_t3_scope(Some("env"), Some("project"), "chat-b")
        .unwrap();
    let other_environment = local
        .clone()
        .with_t3_scope(Some("env-other"), Some("project"), "chat-a")
        .unwrap();
    let other_project = Store::new(dir.path(), "other project").unwrap();
    let ids = [
        plan(&one, "same"),
        plan(&one, "same"),
        plan(&two, "same"),
        plan(&other_environment, "same"),
        plan(&other_project, "same"),
    ];
    assert_eq!(
        ids.iter().collect::<std::collections::BTreeSet<_>>().len(),
        ids.len()
    );
    assert_eq!(log.snapshot().live.len(), ids.len());
    assert!(two.clone().for_request(ids[0].clone()).mission().is_err());
    assert!(
        other_environment
            .clone()
            .for_request(ids[0].clone())
            .mission()
            .is_err()
    );
    run(&one, &ids[0], "run-a", Some(31));
    run(&two, &ids[2], "run-b", None);
    let snap = log.snapshot();
    assert_eq!((snap.live.len(), snap.history.len()), (3, 2));
    let actual = log.request(&ids[0]).unwrap().unwrap().usage();
    let estimate = log.request(&ids[2]).unwrap().unwrap().usage();
    assert_eq!((actual.actual, actual.estimated), (Some(31), None));
    assert!(estimate.actual.is_none() && estimate.estimated.is_some());
    assert_eq!(one.mission().unwrap()["RequestId"], json!(ids[1]));
}

#[test]
fn distinct_requests_and_long_prompts_survive_over_fifty_writes() {
    let (_dir, st, log) = fixture();
    let long = "\u{754c}".repeat(24_000);
    let first = plan(&st, &long);
    let mut threads = Vec::new();
    for index in 0..5 {
        let st = st
            .clone()
            .with_t3_scope(
                Some("environment"),
                Some("project"),
                &format!("chat-{index}"),
            )
            .unwrap();
        threads.push(std::thread::spawn(move || {
            (0..10).map(|_| plan(&st, "Identical")).collect::<Vec<_>>()
        }));
    }
    for worker in threads {
        assert_eq!(worker.join().unwrap().len(), 10);
    }
    let snapshot = log.snapshot();
    assert_eq!(snapshot.live.len(), 51);
    assert!(snapshot.issues.is_empty());
    assert_eq!(
        log.request(&first).unwrap().unwrap().prompt.as_deref(),
        Some(long.as_str())
    );
}

#[test]
fn out_of_order_or_replayed_events_cannot_regress_or_reopen_a_request() {
    let (_dir, st, log) = fixture();
    let id = plan(&st, "Observe the run");
    let at = Utc::now();
    let make = |name: &str, seq, seconds, status| ActivityEvent {
        event_id: name.parse().unwrap(),
        request_id: id.clone(),
        task_id: None,
        attempt_id: None,
        source: EventSource::Router,
        source_sequence: Some(seq),
        at: at + TimeDelta::seconds(seconds),
        status,
    };
    let event = make("execute", 10_000, 10, ObservedStatus::Executing);
    assert_eq!(log.append(event.clone()).unwrap(), EventWrite::Applied);
    assert_eq!(log.append(event).unwrap(), EventWrite::Duplicate);
    assert_eq!(
        log.append(make("older-sequence", 9_999, 11, ObservedStatus::Planning))
            .unwrap(),
        EventWrite::Ignored
    );
    assert_eq!(
        log.append(make("older-time", 10_001, 9, ObservedStatus::Planning))
            .unwrap(),
        EventWrite::Ignored
    );
    let request = log.request(&id).unwrap().unwrap();
    assert_eq!(
        request.effective_status(at + TimeDelta::minutes(10), TimeDelta::minutes(1)),
        ObservedStatus::Stale
    );
    assert_eq!(
        log.append(make("finished", 10_002, 13, ObservedStatus::Completed))
            .unwrap(),
        EventWrite::Applied
    );
    assert_eq!(
        log.append(make("late", 10_003, 14, ObservedStatus::Executing))
            .unwrap(),
        EventWrite::Ignored
    );
    assert_eq!(
        log.request(&id).unwrap().unwrap().status,
        ObservedStatus::Completed
    );
}

#[test]
fn ai_revisions_keep_overlapping_identical_choices_with_their_request() {
    let (_dir, st, log) = fixture();
    let ask = json!({"mission":"Inspect","routingMode":"Prompt","aiRouting":true});
    let first = st.call("router_plan", ask.clone()).unwrap();
    let second = st.call("router_plan", ask.clone()).unwrap();
    assert_eq!(
        (first["action"].as_str(), second["action"].as_str()),
        (Some("choose_routes"), Some("choose_routes"))
    );
    assert_ne!(first["revision"], second["revision"]);
    let first_id: RequestId = first["requestId"].as_str().unwrap().parse().unwrap();
    let second_id: RequestId = second["requestId"].as_str().unwrap().parse().unwrap();
    let account = &first["accounts"][0];
    let pair = &account["profileDefaults"]["Reason"];
    let mut decision = ask.clone();
    decision["aiDecision"] = json!({
        "revision":first["revision"],"prompt":"Inspect",
        "tasks":[{"kind":"Diagnose","profile":"Reason","account":account["account"],
            "model":pair[0],"effort":pair[1],"reason":"Inspect the stated issue."}]
    });
    assert!(
        st.clone()
            .for_request(second_id.clone())
            .call("router_plan", decision.clone())
            .is_err()
    );
    let reply = st.call("router_plan", decision).unwrap();
    assert_eq!(reply["requestId"], first["requestId"]);
    assert!(log.mission(&first_id).unwrap().is_object());
    assert!(log.mission(&second_id).unwrap().is_null());
    assert!(st.mission().unwrap().is_null());
}

#[test]
fn corrupt_record_is_quarantined_and_other_requests_remain_readable() {
    let (dir, st, log) = fixture();
    let broken = plan(&st, "Break this file");
    let intact = plan(&st, "Keep this file");
    let path = dir
        .path()
        .join("missions/activity/v2/live")
        .join(format!("{broken}.json"));
    fs::write(&path, "broken").unwrap();
    assert!(log.request(&broken).is_err());
    let snapshot = log.snapshot();
    assert_eq!(snapshot.live[0].request_id, intact);
    let issue = snapshot.issues.iter().find(|i| i.quarantined).unwrap();
    assert_eq!(fs::read_to_string(&issue.path).unwrap(), "broken");
    assert!(log.request(&broken).is_err());
    assert!(!path.exists());
    let latest = dir
        .path()
        .join("missions/activity/v2/live")
        .join(format!("{intact}.json"));
    fs::write(latest, "also broken").unwrap();
    let new = st
        .call(
            "router_plan",
            json!({"mission":"Fresh","routingMode":"Prompt","aiRouting":false}),
        )
        .unwrap();
    assert_eq!(new["previousRequestUnavailable"], true);
}

#[test]
fn legacy_activity_and_plans_are_read_without_rewriting_them() {
    let (dir, _st, log) = fixture();
    let missions = dir.path().join("missions");
    let root_plan = dir.path().join("mission.local.json");
    let chat_plan = missions.join("chat-legacy.json");
    let old_activity = missions.join("live.local.json");
    let old_history = missions.join("history.local.json");
    let inputs = [
        (&root_plan, json!({"Objective":"old root","Tasks":[]})),
        (
            &chat_plan,
            json!({"Objective":"old chat","ThreadId":"old-chat","Tasks":[]}),
        ),
        (
            &old_activity,
            json!({"requests":[{"workspace":"sample","prompt":"old activity","phase":"running"}]}),
        ),
        (
            &old_history,
            json!([{"step":1,"outcome":"done","workspace":"sample"}]),
        ),
    ];
    for (path, value) in &inputs {
        atomic(path, value).unwrap();
    }
    // The receipt has no request left to belong to. It stays on the History page.
    assert_eq!(log.snapshot().legacy.len(), 3);
    assert!(
        log.snapshot()
            .legacy
            .iter()
            .all(|r| r.scope.identity_source == IdentitySource::Legacy)
    );
    for (path, value) in inputs {
        assert_eq!(crate::store::read(path).unwrap(), value);
    }
}

fn legacy_job(missions: &std::path::Path) -> (V, V, V) {
    let live = json!({"requests":[{
        "workspace":"C:\\one","prompt":"Build it","phase":"done","mode":"Auto",
        "started":"2026-01-02T10:00:00Z","updated":"2026-01-02T11:00:00Z",
        "events":[
            {"at":"2026-01-02T10:00:00Z","kind":"ai","text":"Chat AI is choosing tasks, accounts and models","step":null},
            {"at":"2026-01-02T10:02:00Z","kind":"run","text":"Task 1 started","step":1,"account":"a","model":"m1"},
            {"at":"2026-01-02T10:03:00Z","kind":"warn","text":"Task 1 hit a usage limit","step":1,"account":"a"},
            {"at":"2026-01-02T10:03:00Z","kind":"plan","text":"Moving task 1 to the next account","step":1,"account":"b"},
            {"at":"2026-01-02T10:10:00Z","kind":"done","text":"Task 1 finished","step":1,"account":"b"},
            {"at":"2026-01-02T10:11:00Z","kind":"run","text":"Task 2 started","step":2,"account":"b","model":"m2"},
            {"at":"2026-01-02T11:00:00Z","kind":"done","text":"Task 2 finished","step":2,"account":"b"}
        ]
    }]});
    let plan = json!({
        "Objective":"Build it","WorkspaceKey":"C:\\one","PlannedAt":"2026-01-02T10:01:00Z",
        "Tasks":[
            {"Kind":"Design","Goal":"Plan","State":"Done","Handoff":"Planned","AiRoute":{"account":"a","model":"m1","effort":"high"},"RanOn":{"account":"b","model":"m1","effort":"low"}},
            {"Kind":"Change","Goal":"Write","State":"Done","Handoff":"Written","RanOn":{"account":"b","model":"m2","effort":"low"}}
        ]
    });
    let receipts = json!([
        {"at":"2026-01-02T10:03:00Z","workspace":"C:\\one","step":1,"account":"a","outcome":"limit","action":"retry_with_fallback","next":"b"},
        {"at":"2026-01-02T10:10:00Z","workspace":"C:\\one","step":1,"account":"b","outcome":"done","action":"continue","estimatedTokens":500},
        {"at":"2026-01-02T11:00:00Z","workspace":"C:\\one","step":2,"account":"b","outcome":"done","action":"mission_complete","reportedTokens":70,"estimatedTokens":90}
    ]);
    atomic(&missions.join("live.local.json"), &live).unwrap();
    atomic(&missions.join("one-plan.json"), &plan).unwrap();
    atomic(&missions.join("history.local.json"), &receipts).unwrap();
    (live, plan, receipts)
}

#[test]
fn one_legacy_job_is_one_request_with_its_plan_attempts_and_fallback() {
    use ObservedStatus::*;
    let (dir, _st, log) = fixture();
    let missions = dir.path().join("missions");
    std::fs::create_dir_all(&missions).unwrap();
    legacy_job(&missions);
    let legacy = log.snapshot().legacy;
    assert_eq!(legacy.len(), 1);
    let request = &legacy[0];
    assert_eq!(request.status, Completed);
    assert_eq!(request.tasks.len(), 2);
    assert!(request.tasks.iter().all(|task| task.status == Completed));
    assert_eq!(request.tasks[0].result.as_deref(), Some("Planned"));
    let runs: Vec<_> = request.tasks[0]
        .attempts
        .iter()
        .map(|a| (a.account.as_deref(), a.model.as_deref(), a.effort.as_deref(), a.status))
        .collect();
    assert_eq!(
        runs,
        [
            (Some("a"), Some("m1"), Some("high"), Failed),
            (Some("b"), Some("m1"), Some("low"), Completed),
        ]
    );
    assert_eq!(request.tasks[1].attempts.len(), 1);
    assert_eq!(request.fallbacks.len(), 1);
    assert_eq!(request.fallbacks[0].next_account, "b");
    let usage = request.usage();
    assert_eq!((usage.actual, usage.estimated), (Some(70), Some(500)));
    assert_eq!(request.events.len(), 7);
    let ids: std::collections::BTreeSet<_> = request
        .tasks
        .iter()
        .flat_map(|task| &task.attempts)
        .map(|a| &a.attempt_id)
        .collect();
    assert_eq!(ids.len(), 3);
}

#[test]
fn legacy_plans_and_receipts_never_join_a_request_they_may_not_belong_to() {
    let (dir, _st, log) = fixture();
    let missions = dir.path().join("missions");
    std::fs::create_dir_all(&missions).unwrap();
    let (live, plan, receipts) = legacy_job(&missions);
    let path = missions.join("one-plan.json");
    for (key, value) in [
        ("WorkspaceKey", "C:\\two"),
        ("PlannedAt", "2026-01-02T12:00:00Z"),
        ("Objective", "Build something else"),
    ] {
        let mut other = plan.clone();
        other[key] = json!(value);
        atomic(&path, &other).unwrap();
        let legacy = log.snapshot().legacy;
        assert_eq!(legacy.len(), 2, "{key}");
        let owner = legacy.iter().find(|r| r.mission.is_null()).unwrap();
        assert!(owner.tasks.iter().all(|task| task.result.is_none()), "{key}");
    }
    // A different chat with the same words, project and time stays separate.
    let mut other = plan.clone();
    other["ThreadId"] = json!("chat-b");
    let mut chat = live.clone();
    chat["requests"][0]["thread"] = json!("chat-a");
    atomic(&path, &other).unwrap();
    atomic(&missions.join("live.local.json"), &chat).unwrap();
    assert_eq!(log.snapshot().legacy.len(), 2);
    // Two equal candidates are ambiguous, so neither is chosen.
    atomic(&path, &plan).unwrap();
    atomic(&missions.join("same-plan.json"), &plan).unwrap();
    atomic(&missions.join("live.local.json"), &live).unwrap();
    assert_eq!(log.snapshot().legacy.len(), 3);
    std::fs::remove_file(missions.join("same-plan.json")).unwrap();
    // A receipt from another project or time adds nothing to this request.
    let mut far = receipts.clone();
    far[0]["workspace"] = json!("C:\\two");
    far[1]["at"] = json!("2026-01-03T10:00:00Z");
    atomic(&missions.join("history.local.json"), &far).unwrap();
    let legacy = log.snapshot().legacy;
    assert_eq!(legacy.len(), 1);
    assert!(legacy[0].fallbacks.is_empty());
    assert_eq!(legacy[0].usage().estimated, None);
}

#[test]
fn deleting_history_removes_finished_legacy_work_and_keeps_the_rest() {
    let (dir, st, log) = fixture();
    let missions = dir.path().join("missions");
    std::fs::create_dir_all(&missions).unwrap();
    let (mut live, plan, _) = legacy_job(&missions);
    let recent = json!({"workspace":"C:\\two","prompt":"Still going","phase":"running",
        "started":Utc::now().to_rfc3339(),"updated":Utc::now().to_rfc3339()});
    live["requests"].as_array_mut().unwrap().push(recent);
    atomic(&missions.join("live.local.json"), &live).unwrap();
    let mut open = plan.clone();
    open["Objective"] = json!("Unfinished");
    open["Tasks"][1]["State"] = json!("Ready");
    atomic(&missions.join("open-plan.json"), &open).unwrap();
    let mut reserved = plan.clone();
    reserved["NativeReservation"] = json!({"id":"x"});
    atomic(&missions.join("reserved-plan.json"), &reserved).unwrap();
    atomic(&missions.join("notes.json"), &json!({"mine":true})).unwrap();
    let current = self::plan(&st, "Current v2 request");
    assert!(st.past_requests() > 0);
    st.clear_history().unwrap();
    assert!(!missions.join("one-plan.json").exists());
    assert!(!missions.join("history.local.json").exists());
    for name in ["open-plan.json", "reserved-plan.json", "notes.json"] {
        assert!(missions.join(name).exists(), "{name}");
    }
    let left = crate::store::read(&missions.join("live.local.json")).unwrap();
    assert_eq!(crate::store::rows(&left["requests"]).len(), 1);
    assert_eq!(left["requests"][0]["prompt"], "Still going");
    assert_eq!(log.snapshot().live[0].request_id, current);
}

#[test]
fn legacy_phases_keep_their_recorded_ending() {
    use ObservedStatus::*;
    let (dir, _st, log) = fixture();
    let missions = dir.path().join("missions");
    std::fs::create_dir_all(&missions).unwrap();
    let old = "2026-01-02T10:00:00Z";
    let now = Utc::now().to_rfc3339();
    let event = |kind: &str, text: &str| json!([{"at":old,"kind":kind,"text":text,"step":null}]);
    for (phase, at, events, expected) in [
        ("refused", old, json!([]), Failed),
        ("stopped", old, event("warn", "Router stopped before another turn was sent"), Canceled),
        ("stopped", old, event("warn", "Task 1 is blocked and needs you"), Blocked),
        ("stopped", old, event("error", "Task 1 failed"), Failed),
        ("done", old, json!([]), Completed),
        ("between", old, json!([]), Unknown),
        ("approval", old, json!([]), Unknown),
        ("approval", now.as_str(), json!([]), WaitingForConfirmation),
    ] {
        let value = json!({"requests":[{"prompt":"x","phase":phase,"started":at,"updated":at,"events":events}]});
        atomic(&missions.join("live.local.json"), &value).unwrap();
        assert_eq!(log.snapshot().legacy[0].status, expected, "{phase} {at}");
    }
}

#[test]
fn preferences_round_trip_only_typed_filters_and_request_keys() {
    let (_dir, st, activity) = fixture();
    let id = plan(&st, "A distinctive private prompt");
    activity
        .save_preferences(&DashboardPreferences {
            view: DashboardView::Focus,
            compact: true,
            pinned: vec![id.clone()],
            focus: Some(id.clone()),
            ..DashboardPreferences::default()
        })
        .unwrap();
    let read = activity.preferences().unwrap();
    assert_eq!(read.view, DashboardView::Focus);
    assert_eq!(read.focus, Some(id));
    let path = st.root.join("missions/activity/v2/preferences.json");
    assert!(!fs::read_to_string(path).unwrap().contains("distinctive"));
}

#[test]
fn recovery_removes_only_old_leftovers_of_finished_requests() {
    let (dir, st, log) = fixture();
    let id = plan(&st, "Still running");
    let v2 = dir.path().join("missions/activity/v2");
    let closed = v2.join("submissions/chat/closed");
    fs::create_dir_all(&closed).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 60 * 60);
    let file = |path: std::path::PathBuf, aged: bool| {
        let file = fs::File::create(&path).unwrap();
        if aged {
            file.set_modified(old).unwrap();
        }
        path
    };
    let gone = [
        file(closed.join("req-old.json"), true),
        file(v2.join("locks/req-old.lock"), true),
    ];
    let kept = [
        file(closed.join("req-new.json"), false),
        file(v2.join("submissions/chat/req-open.json"), true),
        file(v2.join("locks/req-new.lock"), false),
        file(v2.join("locks/preferences.lock"), true),
        file(v2.join(format!("locks/{id}.lock")), true),
    ];
    log.recover().unwrap();
    assert!(gone.iter().all(|p| !p.exists()));
    assert!(kept.iter().all(|p| p.exists()));
}

#[test]
fn a_repeated_t3_status_does_not_grow_the_record() {
    let (_dir, st, log) = fixture();
    let id = plan(&st, "Repeat");
    let task = log.request(&id).unwrap().unwrap().tasks[0].task_id.clone();
    let event = |name: &str| ActivityEvent {
        event_id: name.parse().unwrap(),
        request_id: id.clone(),
        task_id: Some(task.clone()),
        attempt_id: None,
        source: EventSource::T3,
        source_sequence: None,
        at: Utc::now(),
        status: ObservedStatus::Executing,
    };
    assert_eq!(log.append(event("t3-1")).unwrap(), EventWrite::Applied);
    let count = log.request(&id).unwrap().unwrap().events.len();
    log.append(event("t3-2")).unwrap();
    assert_eq!(log.request(&id).unwrap().unwrap().events.len(), count);
}

#[test]
fn terminal_archive_recovery_rechecks_history_before_finishing() {
    let (dir, st, log) = fixture();
    let id = plan(&st, "Private terminal content");
    run(&st, &id, "run-recover", None);
    let name = format!("{id}.json");
    let archived = dir.path().join("missions/activity/v2/history").join(&name);
    let live = dir.path().join("missions/activity/v2/live").join(&name);
    fs::rename(&archived, &live).unwrap();
    log.recover().unwrap();
    assert!(archived.exists());

    fs::rename(&archived, &live).unwrap();
    let (mut bindings, _) = st.config().unwrap();
    bindings["KeepHistory"] = json!(false);
    atomic(&dir.path().join("bindings.local.json"), &bindings).unwrap();
    log.recover().unwrap();
    assert!(!archived.exists() && !live.exists());
    let retired = log.request(&id).unwrap().unwrap();
    assert!(retired.prompt.is_none() && retired.mission.is_null() && !retired.history_eligible);
}

#[test]
fn excluded_active_notes_cannot_carry_into_a_new_history_eligible_request() {
    let (_dir, st, _) = fixture();
    st.call("router_mode", json!({"keepHistory":false}))
        .unwrap();
    st.call("router_plan", json!({
        "mission":"Explain the workflow","notes":"private notes","routingMode":"Mission","aiRouting":false
    })).unwrap();
    assert_eq!(st.mission().unwrap()["Notes"], "private notes");
    st.call("router_mode", json!({"keepHistory":true})).unwrap();
    st.call(
        "router_plan",
        json!({
            "mission":"Explain the result","routingMode":"Mission","aiRouting":false
        }),
    )
    .unwrap();
    assert_eq!(st.mission().unwrap()["Notes"], "");
}

#[test]
fn t3_run_updates_match_the_exact_worker_and_never_conclude_the_mission() {
    let (_dir, local, log) = fixture();
    let st = local
        .with_t3_scope(Some("env"), Some("project"), "parent")
        .unwrap();
    let id = plan(&st, "Inspect");
    let request = st.for_request(id.clone());
    let mut dispatch = request.call("router_next_dispatch", json!({})).unwrap();
    dispatch["runId"] = json!("worker-run");
    request
        .record_activity("router_next_dispatch", dispatch, EventSource::Router)
        .unwrap();
    let make = |thread: &str, parent: &str, project: &str, status| ThreadObservation {
        environment_id: Some("env".into()),
        project_id: project.into(),
        thread_id: thread.into(),
        parent_thread_id: Some(parent.into()),
        delegated: true,
        title: None,
        status,
        active_run_id: None,
        latest_run_id: Some("worker-run".into()),
        updated_at: Some(Utc::now()),
        link: None,
    };
    let wrong = ObservationBatch {
        threads: vec![make(
            "worker",
            "different-parent",
            "project",
            ObservedStatus::Completed,
        )],
        ..ObservationBatch::default()
    };
    assert!(!log.sync_t3(&id, &wrong).unwrap());
    assert!(!log.sync_t3(&id, &ObservationBatch::default()).unwrap());
    let right = ObservationBatch {
        threads: vec![make(
            "worker",
            "parent",
            "project",
            ObservedStatus::Completed,
        )],
        ..ObservationBatch::default()
    };
    assert!(log.sync_t3(&id, &right).unwrap());
    let r = log.request(&id).unwrap().unwrap();
    assert_eq!(r.status, ObservedStatus::Executing);
    assert_eq!(r.tasks[0].attempts[0].status, ObservedStatus::Completed);
    assert_eq!(
        r.tasks[0].attempts[0].worker_thread_id.as_deref(),
        Some("worker")
    );
}
