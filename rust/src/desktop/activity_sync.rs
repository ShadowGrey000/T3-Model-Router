use crate::{Duration, Instant, Store, V, eg, engine, json, mpsc, rows, s};
use router::{
    activity::{
        ActivityStore, DashboardPreferences, IdentitySource, RequestId, RequestRecord, Scope,
        Snapshot,
    },
    live::{self, ChatOpenTarget},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

const DISK_INTERVAL: Duration = Duration::from_millis(1750);
const T3_INTERVAL: Duration = Duration::from_secs(6);

pub(super) enum Command {
    Configure(Option<String>),
    Save(Box<DashboardPreferences>),
    Open(Scope),
    Plan(RequestId, u64),
    Shutdown(mpsc::Sender<()>),
}

pub(super) enum Update {
    Preferences(Box<DashboardPreferences>),
    Problem(String),
    Chat(Result<ChatOpenTarget, String>),
    Plan(RequestId, u64, Vec<PlannedRoute>),
}

#[derive(Default)]
pub(super) struct PlannedRoute {
    pub account: String,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub estimate: Option<u64>,
}

#[derive(Clone, Default)]
pub(super) struct DashboardSnapshot {
    pub current: Arc<Snapshot>,
    pub history: Arc<Vec<RequestRecord>>,
}

impl DashboardSnapshot {
    pub fn records(&self) -> impl Iterator<Item = &RequestRecord> {
        self.current
            .live
            .iter()
            .chain(self.history.iter())
            .chain(&self.current.legacy)
    }
}

pub(super) struct Monitor {
    pub commands: mpsc::Sender<Command>,
    pub updates: mpsc::Receiver<Update>,
    latest: Arc<Mutex<Option<DashboardSnapshot>>>,
}

impl Monitor {
    pub fn start(db: Store, ctx: eg::Context) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let output = Arc::clone(&latest);
        std::thread::spawn(move || {
            run(db, &ctx, &rx, &output, |update| {
                let _ = tx.send(update);
                ctx.request_repaint();
            });
        });
        Self {
            commands,
            updates,
            latest,
        }
    }

    pub fn take_snapshot(&self) -> Option<DashboardSnapshot> {
        self.latest.lock().ok()?.take()
    }

    pub fn shutdown(&self) {
        let (done, wait) = mpsc::channel();
        if self.commands.send(Command::Shutdown(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(5));
        }
    }
}

type FileStamps = BTreeMap<PathBuf, Option<(SystemTime, u64)>>;

fn file_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = fs::symlink_metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn disk_stamp(folders: &[PathBuf]) -> FileStamps {
    let files = folders
        .iter()
        .flat_map(|folder| fs::read_dir(folder).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"));
    folders
        .iter()
        .cloned()
        .chain(files)
        .map(|path| (path.clone(), file_stamp(&path)))
        .collect()
}

fn projects(snapshot: &Snapshot, configured: &Option<String>) -> Vec<String> {
    snapshot
        .live
        .iter()
        .filter(|request| request.scope.identity_source == IdentitySource::TrustedT3)
        .filter_map(|request| request.scope.project_id.clone())
        .chain(configured.iter().cloned())
        .collect()
}

fn planned_routes(db: &Store, mission: &V) -> anyhow::Result<Vec<PlannedRoute>> {
    let (mut bindings, routes) = db.config()?;
    let view = engine::call(
        "router_show",
        &json!({"workspace": s(&mission["WorkspaceKey"])}),
        &mut bindings,
        &routes,
        &mut mission.clone(),
    )?;
    Ok(rows(&view["tasks"])
        .iter()
        .map(|task| {
            let target = &task["primary"];
            let effort = target["delegateTarget"]["options"]
                .as_object()
                .and_then(|options| options.values().find_map(V::as_str))
                .unwrap_or_default();
            PlannedRoute {
                account: s(&target["account"]).to_owned(),
                provider: s(&target["driver"]).to_owned(),
                model: s(&target["model"]).to_owned(),
                effort: effort.to_owned(),
                estimate: target["estimatedTokens"].as_u64(),
            }
        })
        .collect())
}

fn run(
    db: Store,
    ctx: &eg::Context,
    rx: &mpsc::Receiver<Command>,
    latest: &Mutex<Option<DashboardSnapshot>>,
    notify: impl Fn(Update),
) {
    let store = ActivityStore::new(&db.root);
    if let Err(err) = store.recover() {
        notify(Update::Problem(format!("Could not recover activity storage: {err}")));
    }
    let prefs = store.preferences().unwrap_or_else(|err| {
        notify(Update::Problem(format!(
            "Could not load dashboard preferences: {err}"
        )));
        DashboardPreferences::default()
    });
    notify(Update::Preferences(Box::new(prefs)));

    let missions = db.root.join("missions");
    let live_paths = [
        missions.clone(),
        missions.join("activity/v2/live"),
        missions.join("activity/v2/quarantine"),
    ];
    let archive_path = [missions.join("activity/v2/history")];
    let legacy_mission = db.root.join("mission.local.json");
    let mut watch = crate::notify::Watch::new(chrono::Utc::now());
    let mut live_stamp = FileStamps::new();
    let mut archive_stamp = FileStamps::new();
    let mut snapshot = DashboardSnapshot::default();
    let mut configured_project = None;
    let mut cursor = 0;
    let mut disk_at = Instant::now();
    let mut observe_at = disk_at;
    let mut save: Option<(Box<DashboardPreferences>, Instant)> = None;
    loop {
        let now = Instant::now();
        if save.as_ref().is_some_and(|(_, at)| *at <= now)
            && let Some((prefs, _)) = save.take()
            && let Err(err) = store.save_preferences(&prefs)
        {
            notify(Update::Problem(format!(
                "Could not save dashboard preferences: {err}"
            )));
        }
        if disk_at <= now {
            disk_at = now + DISK_INTERVAL;
            let mut live = disk_stamp(&live_paths);
            live.insert(legacy_mission.clone(), file_stamp(&legacy_mission));
            let archive = disk_stamp(&archive_path);
            if live_stamp != live || archive_stamp != archive {
                let include_archive = archive_stamp != archive;
                live_stamp = live;
                archive_stamp = archive;
                let mut next = store.snapshot_recent(if include_archive { usize::MAX } else { 0 });
                if include_archive {
                    snapshot.history = Arc::new(std::mem::take(&mut next.history));
                }
                snapshot.current = Arc::new(next);
                watch.requests(&db, snapshot.current.live.iter().chain(snapshot.history.iter()));
                if let Ok(mut output) = latest.lock() {
                    *output = Some(snapshot.clone());
                }
                ctx.request_repaint();
            }
        }
        watch.limits(&db);
        if observe_at <= now {
            let project_ids = projects(&snapshot.current, &configured_project);
            let batch = live::observe_projects(&db, &project_ids, cursor);
            cursor = batch.next_project;
            for request in &snapshot.current.live {
                let scope = &request.scope;
                if scope.identity_source == IdentitySource::TrustedT3
                    && batch.threads.iter().any(|thread| {
                        scope.thread_id.as_ref() == Some(&thread.thread_id)
                            || (thread.delegated
                                && thread.parent_thread_id.is_some()
                                && thread.parent_thread_id == scope.thread_id)
                            || request
                                .tasks
                                .iter()
                                .flat_map(|task| &task.attempts)
                                .any(|attempt| {
                                    attempt.worker_thread_id.as_ref() == Some(&thread.thread_id)
                                })
                    })
                    && let Err(err) = store.sync_t3(&request.request_id, &batch)
                {
                    notify(Update::Problem(format!(
                        "Could not synchronize activity: {err}"
                    )));
                    break;
                }
            }
            observe_at = Instant::now() + T3_INTERVAL;
        }
        let mut deadline = disk_at.min(observe_at);
        if let Some((_, at)) = &save {
            deadline = deadline.min(*at);
        }
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Command::Configure(project)) => {
                configured_project = project;
                observe_at = Instant::now();
            }
            Ok(Command::Save(prefs)) => {
                save = Some((prefs, Instant::now() + Duration::from_millis(250)));
            }
            Ok(Command::Open(scope)) => {
                let target = live::resolve_chat_open(&db, &scope).map_err(|err| err.to_string());
                notify(Update::Chat(target));
            }
            Ok(Command::Plan(id, revision)) => {
                let routes = snapshot
                    .current
                    .live
                    .iter()
                    .find(|record| record.request_id == id && record.revision == revision)
                    .and_then(|record| planned_routes(&db, &record.mission).ok())
                    .unwrap_or_default();
                notify(Update::Plan(id, revision, routes));
            }
            Ok(Command::Shutdown(done)) => {
                if let Some((prefs, _)) = save {
                    let _ = store.save_preferences(&prefs);
                }
                let _ = done.send(());
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some((prefs, _)) = save {
                    let _ = store.save_preferences(&prefs);
                }
                break;
            }
        }
    }
}
