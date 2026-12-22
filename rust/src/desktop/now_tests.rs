use super::*;
use router::activity::{
    ActivityStore, DashboardMetric, DashboardRequestState, DashboardSort, DashboardTimeRange,
    IdentitySource, ObservedStatus, RequestRecord, Snapshot,
};

#[test]
fn a_box_shows_one_line_of_a_longer_text() {
    assert_eq!(
        first_line("\n Find the cause.\r\n\r\n1. Fix it.\n"),
        "Find the cause."
    );
    assert_eq!(first_line(" "), "");
}

fn request(index: usize, status: &str, now: chrono::DateTime<Utc>) -> RequestRecord {
    serde_json::from_value(json!({
        "version": 2, "request_id": format!("req-test-{index}"),
        "scope": {
            "environment_id": "test", "project_id": "example", "workspace": "C:\\Example",
            "thread_id": "shared-chat", "identity_source": "TrustedT3"
        },
        "chat_title": "Release check", "status": status, "started_at": now, "updated_at": now,
        "revision": 1, "keep_history_at_creation": true, "history_eligible": true,
        "prompt": format!("Original prompt {index}"), "routing_mode": "Auto",
        "tasks": [
            {"task_id": "task-first", "dependencies": [], "status": "Completed", "attempts": [],
                "description": "First task", "result": "A result"},
            {"task_id": "task-second", "dependencies": ["task-first"], "status": "Executing",
                "description": "Dependent task", "attempts": [{
                    "attempt_id": "attempt-test", "status": "Executing", "started_at": now,
                    "account": "main", "model": "demo", "usage": {"kind": "Estimated", "tokens": 123}
                }]}
        ],
        "events": [], "mission": null
    })).unwrap()
}

#[test]
fn summary_and_filters_scope_requests_even_when_they_share_a_chat() {
    let now = Utc::now();
    let snapshot = Snapshot {
        live: vec![
            request(1, "Executing", now),
            request(2, "Executing", now - chrono::TimeDelta::minutes(5)),
        ],
        history: vec![request(3, "Completed", now)],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &snapshot.history, now, &plans);
    assert_eq!(entries[1].status, router::activity::ObservedStatus::Stale);
    let summary = Summary::collect(&entries);
    assert_eq!(
        (
            summary.projects.len(),
            summary.chats.len(),
            summary.accounts.len()
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (
            summary.running_requests,
            summary.running_tasks,
            summary.completed
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (summary.usage.actual, summary.usage.estimated),
        (None, Some(123))
    );

    let accounts = AccountLabels::new(
        &json!({"Accounts": [{"Alias": "main", "Label": "Work account", "Driver": "codex"}]}),
    );
    let mut prefs = DashboardPreferences::default();
    prefs.view = DashboardView::Chat;
    prefs.chat_view.clone_from(&entries[0].chat_key);
    prefs.filters.source = DashboardSource::Both;
    assert!(entries.iter().all(|entry| filters::visible(
        entry,
        &prefs,
        "work account",
        now,
        &accounts
    )));
    prefs.filters.metric = Some(router::activity::DashboardMetric::RunningTasks);
    assert!(filters::visible(
        &entries[0],
        &prefs,
        "dependent",
        now,
        &accounts
    ));
    assert!(!filters::visible(&entries[1], &prefs, "", now, &accounts));
    assert!(!filters::visible(&entries[2], &prefs, "", now, &accounts));
}

#[test]
fn a_request_without_a_chat_is_named_after_its_prompt() {
    let title = |prompt: Option<&str>| {
        let now = Utc::now();
        let mut record = request(1, "Completed", now);
        record.scope.identity_source = IdentitySource::LocalOnly;
        record.chat_title = None;
        record.prompt = prompt.map(str::to_owned);
        let snapshot = Snapshot {
            live: vec![record],
            ..Snapshot::default()
        };
        state::entries(&snapshot, &[], now, &BTreeMap::new())[0].chat.clone()
    };
    assert_eq!(title(Some("\n  Fix the login  \nand more")), "Fix the login");
    assert_eq!(
        title(Some("[Notes.txt](t3-context://v1/file/file_1) do these")),
        "Notes.txt do these"
    );
    assert_eq!(title(None), "Local request");
    // T3's title can be missing for a short run. Its chat ID says less than the prompt.
    let now = Utc::now();
    let mut untitled = request(1, "Completed", now);
    untitled.chat_title = None;
    let snapshot = Snapshot {
        live: vec![untitled],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entry = &state::entries(&snapshot, &[], now, &plans)[0];
    assert!(entry.chat_key.is_some());
    assert_eq!(entry.chat, "Original prompt 1");
    assert_eq!(title(Some("  \n ")), "Local request");
    assert!(title(Some(&"界".repeat(9000))).chars().count() <= 91);
}

#[test]
fn every_filter_that_hides_requests_is_named_and_removable() {
    let now = Utc::now();
    let snapshot = Snapshot {
        live: vec![request(1, "Executing", now)],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &[], now, &plans);
    let accounts = AccountLabels::new(&V::Null);
    let mut prefs = DashboardPreferences::default();
    assert!(filters::active(&prefs, &entries, &accounts).is_empty());
    prefs.statuses = vec![ObservedStatus::Failed];
    let f = &mut prefs.filters;
    f.metric = Some(DashboardMetric::CompletedRequests);
    f.request_state = DashboardRequestState::Failed;
    f.time_range = DashboardTimeRange::Hour;
    f.project = Some(entries[0].project_key.clone());
    f.search = "word".into();
    for field in [&mut f.chat, &mut f.account, &mut f.provider, &mut f.model, &mut f.effort, &mut f.routing] {
        *field = Some("x".into());
    }
    let mut left = filters::active(&prefs, &entries, &accounts);
    assert_eq!(left.len(), 12);
    assert_eq!(left[0].0, "Completed requests");
    while let Some((name, clear)) = left.first() {
        clear(&mut prefs);
        let next = filters::active(&prefs, &entries, &accounts);
        assert_eq!(next.len(), left.len() - 1, "{name}");
        left = next;
    }
    assert_eq!(prefs, DashboardPreferences::default());
}

#[test]
fn a_clicked_counter_is_forgotten_after_a_restart() {
    let temp = tempfile::tempdir().unwrap();
    let ctx = eg::Context::default();
    let open = || {
        let mut ui = Now::new(Store::new(temp.path(), "").unwrap(), &ctx);
        let limit = Instant::now() + Duration::from_secs(5);
        while ui.last_saved.is_none() && Instant::now() < limit {
            ui.apply_updates(&ctx, &V::Null);
            std::thread::sleep(Duration::from_millis(10));
        }
        ui
    };
    let mut ui = open();
    ui.prefs.filters.metric = Some(DashboardMetric::CompletedRequests);
    ui.prefs.compact = true;
    ui.save_preferences(true);
    assert!(ui.prefs.filters.metric.is_some());
    ui.shutdown();
    let ui = open();
    assert!(ui.prefs.compact);
    assert_eq!(ui.prefs.filters.metric, None);
    ui.shutdown();
}

#[test]
fn a_running_and_a_planned_route_name_the_same_provider() {
    let accounts = AccountLabels::new(&json!({"Accounts":[{"Alias":"main","Driver":"codex"}]}));
    let planned = state::Route {
        account: "main",
        ..Default::default()
    };
    let running = state::Route {
        provider: "codex",
        ..planned
    };
    assert_eq!(accounts.provider(planned), "ChatGPT");
    assert_eq!(accounts.provider(running), "ChatGPT");
}

#[test]
fn a_task_count_is_readable_and_absent_without_tasks() {
    let now = Utc::now();
    let mut empty = request(2, "Completed", now);
    empty.tasks.clear();
    let snapshot = Snapshot {
        history: vec![request(1, "Completed", now), empty],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &snapshot.history, now, &plans);
    let shown = |entry: &Entry<'_>| {
        let ctx = eg::Context::default();
        let mut words = String::new();
        let out = ctx.run(eg::RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| cards::progress(ui, entry));
        });
        for shape in &out.shapes {
            if let crate::Shape::Text(text) = &shape.shape {
                assert!(shape.clip_rect.contains_rect(text.visual_bounding_rect()));
                words.push_str(text.galley.text());
            }
        }
        words
    };
    assert_eq!(shown(&entries[0]), format!("{} / 2 tasks", entries[0].done));
    assert_eq!(shown(&entries[1]), "No tasks recorded");
}

#[test]
fn expanded_maps_with_shared_task_ids_lay_out_independently_at_both_widths() {
    let now = Utc::now();
    let snapshot = Snapshot {
        live: (0..55).map(|id| request(id, "Executing", now)).collect(),
        ..Snapshot::default()
    };
    let mut prefs = DashboardPreferences::default();
    prefs.expanded = snapshot
        .live
        .iter()
        .take(2)
        .map(|r| r.request_id.clone())
        .collect();
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &snapshot.history, now, &plans);
    let accounts = AccountLabels::new(&V::Null);
    let details = BTreeMap::new();
    let indexes: Vec<_> = (0..entries.len()).collect();
    for width in [740., 1180.] {
        let ctx = eg::Context::default();
        let mut heights = BTreeMap::new();
        let mut row_heights = BTreeMap::new();
        let mut requested_plans = Vec::new();
        let _ = ctx.run(
            eg::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1200.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut layout = CardLayout {
                        entries: &entries,
                        accounts: &accounts,
                        prefs: &prefs,
                        details: &details,
                        opening: None,
                        latest_collapsed: None,
                        requested_plans: &mut requested_plans,
                    };
                    let position = ui.cursor().min;
                    let outer = Rect::from_min_size(position, vec2(width, 1200.));
                    layout.group(ui, &indexes, outer, &mut heights, &mut row_heights);
                    assert!(
                        ui.min_rect().right() <= width,
                        "content overflow at {width}px"
                    );
                });
            },
        );
        assert_eq!(heights.len(), 2);
        assert!(heights.values().all(|height| *height > 250.));
        assert!(
            row_heights.len() < indexes.len() - 2,
            "offscreen rows must be deferred"
        );
    }
}

#[test]
fn each_live_filter_and_search_field_matches_only_the_intended_entries() {
    let now = Utc::now();
    let mut active = request(1, "Executing", now);
    active.scope.workspace = r"C:\DistinctParent\DistinctProject".into();
    active.chat_title = Some("Distinct chat title".into());
    active.tasks[1].attempts[0].effort = Some("high".into());
    let mut other = request(2, "WaitingForConfirmation", now);
    other.scope.project_id = Some("other-project".into());
    other.scope.thread_id = Some("other-chat".into());
    other.routing_mode = Some("Mission".into());
    other.tasks[1].status = ObservedStatus::WaitingForConfirmation;
    other.tasks[1].attempts[0].account = Some("other".into());
    other.tasks[1].attempts[0].model = Some("other-model".into());
    other.tasks[1].attempts[0].provider = Some("claude".into());
    let mut local = request(3, "Queued", now);
    local.scope.identity_source = IdentitySource::LocalOnly;
    local.scope.thread_id = None;
    local.chat_title = None;
    local.tasks[1].status = ObservedStatus::Queued;
    let mut archive = request(4, "Completed", now - chrono::TimeDelta::hours(2));
    archive.chat_title = active.chat_title.clone();
    let snapshot = Snapshot {
        live: vec![active, other, local],
        history: vec![archive, request(5, "Failed", now)],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &snapshot.history, now, &plans);
    let accounts = AccountLabels::new(&json!({
        "Accounts":[{"Alias":"main","Label":"Work account","Driver":"codex"}]
    }));
    let matching = |prefs: &DashboardPreferences| {
        entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                filters::visible(
                    entry,
                    prefs,
                    &prefs.filters.search.to_lowercase(),
                    now,
                    &accounts,
                )
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    assert!(entries[2].chat_key.is_none());
    assert_eq!(entries[2].chat, "Original prompt 3");
    let mut prefs = DashboardPreferences::default();
    assert_eq!(prefs.view, DashboardView::All);
    assert_eq!(matching(&prefs), [0, 1, 2]);
    for (search, expected) in [
        ("DISTINCTPROJECT", vec![0]),
        ("distinctparent", vec![0]),
        ("distinct chat title", vec![0]),
        ("original prompt 1", vec![0]),
        ("dependent task", vec![0, 1, 2]),
        ("work account", vec![0, 2]),
        ("main", vec![0, 2]),
        ("other-model", vec![1]),
        ("unmatched", vec![]),
    ] {
        prefs.filters.search = search.into();
        assert_eq!(matching(&prefs), expected, "{search}");
    }
    prefs.filters.search.clear();
    for (axis, value, expected) in [
        ("project", entries[1].project_key.as_str(), vec![1]),
        ("chat", entries[1].chat_key.as_deref().unwrap(), vec![1]),
        ("account", "other", vec![1]),
        ("provider", "claude", vec![1]),
        ("model", "other-model", vec![1]),
        ("effort", "high", vec![0]),
        ("routing", "Mission", vec![1]),
    ] {
        match axis {
            "project" => prefs.filters.project = Some(value.into()),
            "chat" => prefs.filters.chat = Some(value.into()),
            "account" => prefs.filters.account = Some(value.into()),
            "provider" => prefs.filters.provider = Some(value.into()),
            "model" => prefs.filters.model = Some(value.into()),
            "effort" => prefs.filters.effort = Some(value.into()),
            "routing" => prefs.filters.routing = Some(value.into()),
            _ => unreachable!(),
        }
        assert_eq!(matching(&prefs), expected, "{axis}");
        filters::reset(&mut prefs);
    }
    prefs.statuses = vec![ObservedStatus::WaitingForConfirmation];
    assert_eq!(matching(&prefs), [1]);
    prefs.filters.account = Some("other".into());
    prefs.filters.model = Some("demo".into());
    assert!(
        matching(&prefs).is_empty(),
        "route filters must match the same route"
    );
    filters::reset(&mut prefs);
    assert_eq!(matching(&prefs), [0, 1, 2]);

    prefs.filters.source = DashboardSource::Both;
    for (state, expected) in [
        (DashboardRequestState::Active, vec![0, 1, 2]),
        (DashboardRequestState::Completed, vec![3]),
        (DashboardRequestState::Failed, vec![4]),
    ] {
        prefs.filters.request_state = state;
        assert_eq!(matching(&prefs), expected);
    }
    prefs.filters.request_state = DashboardRequestState::All;
    prefs.filters.source = DashboardSource::History;
    assert_eq!(matching(&prefs), [3, 4]);
    prefs.filters.time_range = DashboardTimeRange::Hour;
    assert_eq!(matching(&prefs), [4]);
    prefs.filters.time_range = DashboardTimeRange::Day;
    assert_eq!(matching(&prefs), [3, 4]);
    prefs.filters.source = DashboardSource::Both;
    prefs.view = DashboardView::Chat;
    prefs.chat_view.clone_from(&entries[0].chat_key);
    assert_eq!(matching(&prefs), [0, 3, 4]);
    let projects = group(
        &entries,
        (0..entries.len()).collect(),
        DashboardView::Project,
    );
    assert_eq!(projects[0].1, [0, 2, 3, 4]);
    assert_eq!(projects[1].1, [1]);

    prefs.view = DashboardView::All;
    for (metric, expected) in [
        (DashboardMetric::ActiveProjects, vec![0, 1, 2]),
        (DashboardMetric::ActiveChats, vec![0, 1]),
        (DashboardMetric::RunningRequests, vec![0]),
        (DashboardMetric::RunningTasks, vec![0]),
        (DashboardMetric::QueuedTasks, vec![2]),
        (DashboardMetric::AwaitingConfirmation, vec![1]),
        (DashboardMetric::CompletedRequests, vec![3]),
        (DashboardMetric::FailedRequests, vec![4]),
        (DashboardMetric::ActiveAccounts, vec![0, 1, 2]),
        (DashboardMetric::TokenUsage, vec![0, 1, 2]),
    ] {
        prefs.filters.metric = Some(metric);
        assert_eq!(matching(&prefs), expected, "{metric:?}");
    }
}

#[test]
fn sorting_uses_each_selected_key_and_keeps_pins_and_frozen_order() {
    let now = Utc::now();
    let mut first = request(1, "Executing", now);
    first.started_at -= chrono::TimeDelta::seconds(60);
    first.scope.workspace = "B".into();
    first.chat_title = Some("B".into());
    let mut second = request(2, "Queued", now - chrono::TimeDelta::seconds(5));
    second.scope.workspace = "A".into();
    second.chat_title = Some("A".into());
    second.tasks[1].status = ObservedStatus::Completed;
    let snapshot = Snapshot {
        live: vec![first, second],
        ..Snapshot::default()
    };
    let plans = BTreeMap::new();
    let entries = state::entries(&snapshot, &[], now, &plans);
    for (sort, expected) in [
        (DashboardSort::Latest, [0, 1]),
        (DashboardSort::Oldest, [1, 0]),
        (DashboardSort::Start, [1, 0]),
        (DashboardSort::Elapsed, [0, 1]),
        (DashboardSort::Project, [1, 0]),
        (DashboardSort::Chat, [1, 0]),
        (DashboardSort::Status, [1, 0]),
        (DashboardSort::Progress, [1, 0]),
    ] {
        let mut indices = [0, 1];
        filters::order(&entries, &mut indices, sort, &[], &BTreeMap::new());
        assert_eq!(indices, expected, "{sort:?}");
        filters::order(
            &entries,
            &mut indices,
            sort,
            &[entries[0].id().clone()],
            &BTreeMap::new(),
        );
        assert_eq!(indices, [0, 1]);
        filters::order(
            &entries,
            &mut indices,
            sort,
            &[],
            &BTreeMap::from([(entries[1].id().clone(), 0)]),
        );
        assert_eq!(indices, [1, 0]);
    }
}

#[test]
fn live_snapshot_refresh_preserves_each_expanded_map_and_detail_selection() {
    let temp = tempfile::tempdir().unwrap();
    let ctx = eg::Context::default();
    let mut ui = Now::new(Store::new(temp.path(), "").unwrap(), &ctx);
    let now = Utc::now();
    let first = request(1, "Executing", now);
    let mut second = request(2, "Executing", now);
    ui.act(&ctx, &first.request_id, Action::Show(Detail::Map));
    ui.act(&ctx, &second.request_id, Action::Expand);
    second.updated_at += chrono::TimeDelta::seconds(1);
    second.revision += 1;
    ui.replace_snapshot(DashboardSnapshot {
        current: Snapshot {
            live: vec![second.clone(), first.clone()],
            ..Snapshot::default()
        }
        .into(),
        history: Default::default(),
    });
    assert!(ui.prefs.expanded.contains(&first.request_id));
    assert!(ui.prefs.expanded.contains(&second.request_id));
    assert!(matches!(
        ui.details.get(&first.request_id),
        Some(Detail::Map)
    ));
    ui.act(&ctx, &second.request_id, Action::Expand);
    assert_eq!(ui.prefs.expanded, [first.request_id]);
    ui.shutdown();
}

#[test]
fn monitor_startup_recovers_an_interrupted_archive() {
    let temp = tempfile::tempdir().unwrap();
    let live = temp
        .path()
        .join("missions/activity/v2/live/req-test-1.json");
    let history = temp
        .path()
        .join("missions/activity/v2/history/req-test-1.json");
    std::fs::create_dir_all(live.parent().unwrap()).unwrap();
    let mut sealed = json!(request(1, "Completed", Utc::now()));
    sealed["sealed"] = json!(true);
    store::atomic(&live, &sealed).unwrap();
    let ctx = eg::Context::default();
    let monitor = Monitor::start(Store::new(temp.path(), "").unwrap(), ctx);
    let loaded = monitor.updates.recv_timeout(Duration::from_secs(5));
    monitor.shutdown();
    assert!(matches!(loaded, Ok(Update::Preferences(_))));
    assert!(!live.exists() && history.exists());
}

#[test]
fn disk_snapshot_filter_sort_and_headless_frames_with_sixty_active_requests() {
    const SAMPLES: usize = 7;
    let temp = tempfile::tempdir().unwrap();
    let activity = ActivityStore::new(temp.path());
    let live = temp.path().join("missions/activity/v2/live");
    std::fs::create_dir_all(&live).unwrap();
    let now = Utc::now();
    for i in 0..60 {
        let mut record = request(i, "Executing", now - chrono::TimeDelta::seconds(i as i64));
        record.scope.workspace = format!(r"C:\Parent {}\Shared", i % 5);
        record.scope.project_id = Some(format!("project-{}", i % 5));
        record.scope.thread_id = Some(format!("chat-{i}"));
        store::atomic(
            &live.join(format!("{}.json", record.request_id)),
            &json!(record),
        )
        .unwrap();
    }
    let ctx = eg::Context::default();
    let monitor_root = tempfile::tempdir().unwrap();
    let mut ui = Now::new(Store::new(monitor_root.path(), "").unwrap(), &ctx);
    ui.prefs.view = DashboardView::Project;
    ui.prefs.filters.search = "original prompt".into();
    let accounts = AccountLabels::new(&V::Null);
    let mut loads = Vec::new();
    let mut filters_and_sorts = Vec::new();
    let mut frames = Vec::new();
    for i in 0..=SAMPLES {
        let start = Instant::now();
        let snapshot = activity.snapshot();
        let load = start.elapsed();
        assert_eq!(snapshot.live.len(), 60);
        assert!(snapshot.history.is_empty() && snapshot.issues.is_empty());
        let start = Instant::now();
        let entries = state::entries(&snapshot, &[], now, &ui.plans);
        let mut indexes: Vec<_> = (0..entries.len()).collect();
        filters::order(
            &entries,
            &mut indexes,
            DashboardSort::Elapsed,
            &[],
            &BTreeMap::new(),
        );
        indexes.retain(|&index| {
            filters::visible(
                &entries[index],
                &ui.prefs,
                "original prompt",
                now,
                &accounts,
            )
        });
        let filter_and_sort = start.elapsed();
        assert_eq!(indexes.len(), 60);
        let groups = group(&entries, indexes, DashboardView::Project);
        assert_eq!(groups.len(), 5);
        assert!(
            groups
                .iter()
                .all(|(label, group)| *label == Some("Shared") && group.len() == 12)
        );
        assert_eq!(Summary::collect(&entries).projects.len(), 5);
        assert_eq!(Summary::collect(&entries).chats.len(), 60);
        ui.replace_snapshot(DashboardSnapshot {
            current: snapshot.into(),
            history: Default::default(),
        });
        let start = Instant::now();
        let out = ctx.run(
            eg::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180., 800.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |panel| ui.render(panel, &V::Null));
            },
        );
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        let frame = start.elapsed();
        assert!(!meshes.is_empty());
        if i > 0 {
            loads.push(load);
            filters_and_sorts.push(filter_and_sort);
            frames.push(frame);
        }
    }
    ui.shutdown();
    let describe = |mut samples: Vec<Duration>| {
        samples.sort_unstable();
        format!(
            "median {:.2} ms, max {:.2} ms",
            samples[SAMPLES / 2].as_secs_f64() * 1000.,
            samples[SAMPLES - 1].as_secs_f64() * 1000.
        )
    };
    eprintln!(
        "60 active requests, {SAMPLES} warm samples (load / filter+sort / headless frame): {} / {} / {}",
        describe(loads),
        describe(filters_and_sorts),
        describe(frames)
    );
}
