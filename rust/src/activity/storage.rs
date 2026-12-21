use super::*;
use crate::store::{self, atomic, plain, read, rows, s};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const RECORD_LIMIT: usize = 16 * 1024 * 1024;
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub(crate) fn tag(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(crate) fn fresh(prefix: &str) -> String {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let at = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    format!("{prefix}-{:x}-{at:x}-{seq:x}", std::process::id())
}

fn valid_key(id: &RequestId) -> Result<()> {
    // All on-disk keys are generated locally. Externally supplied identifiers
    // are never used as paths, including Windows reserved names.
    ensure!(
        (id.0.starts_with("req-") || id.0.starts_with("legacy-"))
            && id.0.len() <= 100
            && id
                .0
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        "Invalid request key"
    );
    Ok(())
}

#[derive(Clone, Debug)]
pub struct ActivityStore {
    root: PathBuf,
    dir: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub live: Vec<RequestRecord>,
    pub history: Vec<RequestRecord>,
    pub legacy: Vec<RequestRecord>,
    pub issues: Vec<LoadIssue>,
}

#[derive(Clone, Debug)]
pub struct LoadIssue {
    pub path: PathBuf,
    pub quarantined: bool,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardView {
    #[default]
    All,
    Project,
    Chat,
    Latest,
    Focus,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardSort {
    #[default]
    Latest,
    Oldest,
    Status,
    Project,
    Chat,
    Start,
    Elapsed,
    Progress,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardSource {
    #[default]
    Live,
    History,
    Both,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardRequestState {
    #[default]
    All,
    Active,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardTimeRange {
    #[default]
    Any,
    Hour,
    Day,
    Week,
    Month,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DashboardMetric {
    ActiveProjects,
    ActiveChats,
    RunningRequests,
    RunningTasks,
    QueuedTasks,
    AwaitingConfirmation,
    CompletedRequests,
    FailedRequests,
    ActiveAccounts,
    TokenUsage,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DashboardFilters {
    pub source: DashboardSource,
    pub request_state: DashboardRequestState,
    pub time_range: DashboardTimeRange,
    pub metric: Option<DashboardMetric>,
    pub project: Option<String>,
    pub chat: Option<String>,
    pub account: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub routing: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub search: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DashboardPreferences {
    pub view: DashboardView,
    pub sort: DashboardSort,
    pub compact: bool,
    pub statuses: Vec<ObservedStatus>,
    pub project_ids: Vec<String>,
    pub thread_ids: Vec<String>,
    pub pinned: Vec<RequestId>,
    pub expanded: Vec<RequestId>,
    pub focus: Option<RequestId>,
    pub filters: DashboardFilters,
    pub chat_view: Option<String>,
    pub freeze_order: bool,
}

#[derive(Serialize, Deserialize)]
struct PreferencesFile {
    version: u32,
    preferences: DashboardPreferences,
}

impl ActivityStore {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            dir: root.join("missions").join("activity").join("v2"),
        }
    }

    fn checked_folder(&self, name: &str) -> Result<PathBuf> {
        let path = self.dir.join(name);
        for p in [
            &self.root.join("missions"),
            &self.root.join("missions/activity"),
            &self.dir,
            &path,
        ] {
            plain(p)?;
        }
        Ok(path)
    }

    pub(crate) fn folder(&self, name: &str) -> Result<PathBuf> {
        let path = self.checked_folder(name)?;
        fs::create_dir_all(&path)?;
        Ok(path)
    }

    pub(crate) fn scope_pointer(&self, key: &Path) -> Result<PathBuf> {
        let name = key
            .file_name()
            .context("Missing scope name")?
            .to_string_lossy();
        Ok(self
            .checked_folder("scopes")?
            .join(format!("{}.json", tag(name.as_bytes()))))
    }

    pub(crate) fn new_id(&self) -> RequestId {
        RequestId(fresh("req"))
    }

    pub(crate) fn submission_id(
        &self,
        environment: &str,
        thread: &str,
        submission: &str,
    ) -> RequestId {
        RequestId(format!(
            "req-{}",
            tag(format!("{environment}\0{thread}\0{submission}"))
        ))
    }

    fn path(&self, folder: &str, id: &RequestId) -> Result<PathBuf> {
        valid_key(id)?;
        Ok(self.folder(folder)?.join(format!("{id}.json")))
    }

    fn quarantine(&self, id: &RequestId) -> Result<PathBuf> {
        self.path("quarantine", id)
    }

    pub(crate) fn read_slot(&self, folder: &str, id: &RequestId) -> Result<Option<RequestRecord>> {
        let path = self.path(folder, id)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        let record: RequestRecord =
            serde_json::from_value(store::read_with_limit(&path, RECORD_LIMIT)?)
                .context("Invalid activity record")?;
        ensure!(record.version == VERSION, "Unsupported activity version");
        ensure!(
            &record.request_id == id,
            "Activity record has the wrong request ID"
        );
        Ok(Some(record))
    }

    pub fn request(&self, id: &RequestId) -> Result<Option<RequestRecord>> {
        ensure!(
            !self.quarantine(id)?.try_exists()?,
            "Activity record is quarantined"
        );
        if let Some(record) = self.read_slot("live", id)? {
            return Ok(Some(record));
        }
        if let Some(record) = self.read_slot("history", id)? {
            return Ok(Some(record));
        }
        self.read_slot("retired", id)
    }

    pub fn mission(&self, id: &RequestId) -> Result<Value> {
        Ok(self
            .request(id)?
            .map_or(Value::Null, |request| request.mission))
    }

    pub(crate) fn native_pending(&self, environment: Option<&str>, thread: &str) -> Result<bool> {
        for path in self.entries("live")? {
            let Some(id) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|id| id.parse().ok())
            else {
                continue;
            };
            if let Ok(Some(record)) = self.read_slot("live", &id)
                && !record.sealed
                && record.mission["NativeReservation"].is_string()
                && (record.scope.thread_id.as_deref() == Some(thread)
                    || record.mission["ThreadId"] == thread)
                && environment.is_none_or(|id| {
                    record
                        .scope
                        .environment_id
                        .as_deref()
                        .is_none_or(|known| known == id)
                })
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn guard(&self, id: &RequestId) -> Result<File> {
        valid_key(id)?;
        store::wait_lock(&self.folder("locks")?.join(format!("{id}.lock")))
    }

    pub(crate) fn save_live(&self, record: &RequestRecord) -> Result<()> {
        store::atomic_with_limit(
            &self.path("live", &record.request_id)?,
            &serde_json::to_value(record)?,
            RECORD_LIMIT,
        )
    }

    /// Caller holds root, then request lock. A sealed live record is recoverable
    /// after a crash between its final write and the rename.
    pub(crate) fn finish(&self, record: &mut RequestRecord, keep_history: bool) -> Result<()> {
        use ObservedStatus::*;
        if !record.status.is_terminal() && !(record.sealed && record.status == Blocked) {
            return self.save_live(record);
        }
        record.sealed = true;
        if !keep_history || !record.history_eligible {
            record.scrub();
            self.save_live(record)?;
            let live = self.path("live", &record.request_id)?;
            let retired = self.path("retired", &record.request_id)?;
            return move_file(&live, &retired);
        }
        self.save_live(record)?;
        let live = self.path("live", &record.request_id)?;
        let history = self.path("history", &record.request_id)?;
        plain(&history)?;
        ensure!(!history.try_exists()?, "Request already archived");
        move_file(&live, &history)
    }

    pub fn recover(&self) -> Result<()> {
        let _root = store::wait_lock(&self.root.join(".router.lock"))?;
        let keep = self.keep_history()?;
        for entry in self.entries("live")? {
            let Some(id) = entry
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|x| x.parse().ok())
            else {
                continue;
            };
            let _request = self.guard(&id)?;
            if let Ok(Some(mut record)) = self.read_slot("live", &id)
                && record.sealed
            {
                self.finish(&mut record, keep)?;
            }
        }
        Ok(())
    }

    pub(crate) fn keep_history(&self) -> Result<bool> {
        let path = self.root.join("bindings.local.json");
        if path.try_exists()? {
            Ok(store::keeps_history(&read(&path)?))
        } else {
            Ok(true)
        }
    }

    /// Called during the settings transaction. An active request excluded by
    /// this change remains excluded if the setting is enabled again.
    pub(crate) fn exclude_active_history(&self) -> Result<()> {
        let preferences_path = self.dir.join("preferences.json");
        if preferences_path.try_exists()? {
            let _guard = store::wait_lock(&self.folder("locks")?.join("preferences.lock"))?;
            if let Ok(mut preferences) = self.preferences()
                && !preferences.filters.search.is_empty()
            {
                preferences.filters.search.clear();
                self.write_preferences(&preferences)?;
            }
        }
        for path in self.entries("live")? {
            let Some(id) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|x| x.parse().ok())
            else {
                continue;
            };
            let _guard = self.guard(&id)?;
            if let Ok(Some(mut record)) = self.read_slot("live", &id) {
                if record.sealed {
                    self.finish(&mut record, false)?;
                } else {
                    record.restrict();
                    record.revision += 1;
                    self.save_live(&record)?;
                }
            }
        }
        Ok(())
    }

    pub fn append(&self, event: ActivityEvent) -> Result<EventWrite> {
        let _root = store::wait_lock(&self.root.join(".router.lock"))?;
        let _request = self.guard(&event.request_id)?;
        let mut record = self
            .request(&event.request_id)?
            .context("Unknown request")?;
        let at = event.at;
        let affects_request = event.task_id.is_none();
        ensure!(
            event.source != EventSource::T3 || !affects_request || !event.status.is_terminal(),
            "A T3 turn cannot conclude a router request"
        );
        let write = apply(&mut record, event)?;
        if write == EventWrite::Applied {
            if affects_request {
                self.finish(&mut record, self.keep_history()?)?;
            } else {
                self.save_live(&record)?;
            }
            debug_assert!(record.updated_at >= at);
        }
        Ok(write)
    }

    /// Merge T3 metadata with a request using exact thread and run identities.
    /// A T3 turn may conclude an attempt. Only the router concludes a mission.
    pub fn sync_t3(&self, id: &RequestId, batch: &crate::live::ObservationBatch) -> Result<bool> {
        let _request = self.guard(id)?;
        let Some(mut record) = self.request(id)? else {
            return Ok(false);
        };
        if record.sealed || record.scope.identity_source != IdentitySource::TrustedT3 {
            return Ok(false);
        }
        let Some(parent_id) = record.scope.thread_id.as_deref() else {
            return Ok(false);
        };
        let scoped = |thread: &&crate::live::ThreadObservation| {
            record
                .scope
                .environment_id
                .as_ref()
                .is_none_or(|id| thread.environment_id.as_ref() == Some(id))
                && record
                    .scope
                    .project_id
                    .as_ref()
                    .is_none_or(|id| &thread.project_id == id)
        };
        let threads: Vec<_> = batch.threads.iter().filter(scoped).collect();
        let mut metadata_changed = false;
        if let Some(parent) = threads.iter().find(|t| t.thread_id == parent_id) {
            metadata_changed = record.parent_thread_id != parent.parent_thread_id
                || (record.history_eligible && record.chat_title != parent.title)
                || record.scope.project_id.is_none();
            record.parent_thread_id = parent.parent_thread_id.clone();
            if record.scope.project_id.is_none() {
                record.scope.project_id = Some(parent.project_id.clone());
            }
            if record.history_eligible {
                record.chat_title = parent.title.clone();
            }
        }
        let mut events = Vec::new();
        let mut active_run_seen = false;
        for task in &mut record.tasks {
            for attempt in &mut task.attempts {
                let Some(run) = attempt.run_id.as_deref() else {
                    continue;
                };
                let worker = threads.iter().find(|t| {
                    if let Some(worker) = &attempt.worker_thread_id {
                        if &t.thread_id != worker {
                            return false;
                        }
                    } else if t.thread_id != parent_id
                        && (!t.delegated || t.parent_thread_id.as_deref() != Some(parent_id))
                    {
                        return false;
                    }
                    let matching = if t.status.is_terminal() {
                        &t.latest_run_id
                    } else {
                        &t.active_run_id
                    };
                    matching.as_deref() == Some(run)
                });
                if let Some(t) = worker
                    && let Some(at) = t.updated_at
                {
                    active_run_seen |=
                        !t.status.is_terminal() && t.status != ObservedStatus::Unknown;
                    if t.thread_id != parent_id
                        && attempt.worker_thread_id.as_ref() != Some(&t.thread_id)
                    {
                        metadata_changed = true;
                        attempt.worker_thread_id = Some(t.thread_id.clone());
                    }
                    events.push(ActivityEvent {
                        event_id: EventId(format!(
                            "t3-{}",
                            tag(format!(
                                "{}:{}:{}:{at}:{:?}",
                                t.thread_id, run, attempt.attempt_id, t.status
                            ))
                        )),
                        request_id: id.clone(),
                        task_id: Some(task.task_id.clone()),
                        attempt_id: Some(attempt.attempt_id.clone()),
                        source: EventSource::T3,
                        source_sequence: None,
                        at,
                        status: t.status,
                    });
                }
            }
        }
        let now = Utc::now();
        if active_run_seen
            && record
                .last_seen_at
                .is_none_or(|at| now.signed_duration_since(at) >= TimeDelta::seconds(15))
        {
            record.last_seen_at = Some(now);
            metadata_changed = true;
        }
        let mut changed = metadata_changed;
        for event in events {
            changed |= apply(&mut record, event)? == EventWrite::Applied;
        }
        if changed {
            if metadata_changed {
                record.revision += 1;
            }
            self.save_live(&record)?;
        }
        Ok(changed)
    }

    pub fn preferences(&self) -> Result<DashboardPreferences> {
        let path = self.dir.join("preferences.json");
        if !path.try_exists()? {
            return Ok(DashboardPreferences::default());
        }
        let p: PreferencesFile = serde_json::from_value(read(&path)?)?;
        ensure!(
            p.version == VERSION,
            "Unsupported dashboard preferences version"
        );
        validate_preferences(&p.preferences)?;
        Ok(p.preferences)
    }

    pub fn save_preferences(&self, preferences: &DashboardPreferences) -> Result<()> {
        validate_preferences(preferences)?;
        let _root = store::wait_lock(&self.root.join(".router.lock"))?;
        let _guard = store::wait_lock(&self.folder("locks")?.join("preferences.lock"))?;
        self.preferences()?;
        let mut preferences = preferences.clone();
        if !self.keep_history()? {
            preferences.filters.search.clear();
        }
        self.write_preferences(&preferences)
    }

    fn write_preferences(&self, preferences: &DashboardPreferences) -> Result<()> {
        atomic(
            &self.dir.join("preferences.json"),
            &json!({
                "version": VERSION, "preferences": preferences
            }),
        )
    }

    fn entries(&self, folder: &str) -> Result<Vec<PathBuf>> {
        let path = self.dir.join(folder);
        plain(&path)?;
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        Ok(fs::read_dir(path)?
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
            .collect())
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_recent(usize::MAX)
    }

    /// Full live state and up to the requested number of recent archives.
    /// Passing zero keeps frequent dashboard refreshes independent of history size.
    pub fn snapshot_recent(&self, history_limit: usize) -> Snapshot {
        let mut snapshot = Snapshot::default();
        for folder in ["quarantine", "live", "history"] {
            if folder == "history" && history_limit == 0 {
                continue;
            }
            let mut paths = match self.entries(folder) {
                Ok(paths) => paths,
                Err(_) => {
                    snapshot.issues.push(issue(
                        self.dir.join(folder),
                        false,
                        "Cannot list activity records",
                    ));
                    continue;
                }
            };
            if folder == "history" && history_limit < paths.len() {
                paths.sort_by_cached_key(|path| {
                    std::cmp::Reverse(path.metadata().ok().and_then(|meta| meta.modified().ok()))
                });
                paths.truncate(history_limit);
            }
            for path in paths {
                if folder == "quarantine" {
                    snapshot
                        .issues
                        .push(issue(path, true, "Corrupt activity record"));
                    continue;
                }
                let id = path
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .and_then(|x| x.parse::<RequestId>().ok())
                    .filter(|id| valid_key(id).is_ok());
                let Some(id) = id else {
                    snapshot
                        .issues
                        .push(issue(path, false, "Invalid activity filename"));
                    continue;
                };
                match self.read_slot(folder, &id) {
                    Ok(Some(record)) if folder == "live" => snapshot.live.push(record),
                    Ok(Some(record)) => snapshot.history.push(record),
                    Ok(None) => {}
                    Err(_) => self.report_corruption(folder, &id, path, &mut snapshot),
                }
            }
        }
        let archived: std::collections::BTreeSet<_> =
            snapshot.history.iter().map(|r| &r.request_id).collect();
        snapshot
            .live
            .retain(|record| !archived.contains(&record.request_id));
        self.legacy(&mut snapshot);
        for list in [
            &mut snapshot.live,
            &mut snapshot.history,
            &mut snapshot.legacy,
        ] {
            list.sort_by(|a, b| {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| a.request_id.cmp(&b.request_id))
            });
        }
        snapshot
    }

    fn report_corruption(
        &self,
        folder: &str,
        id: &RequestId,
        path: PathBuf,
        snapshot: &mut Snapshot,
    ) {
        let quarantine = || -> Result<Option<PathBuf>> {
            let _guard = self.guard(id)?;
            // A transient sharing error or a writer finishing a rename can heal.
            if self.read_slot(folder, id).is_ok() {
                return Ok(None);
            }
            let target = self.quarantine(id)?;
            ensure!(!target.try_exists()?, "Already quarantined");
            plain(&path)?;
            move_file(&path, &target)?;
            Ok(Some(target))
        };
        match quarantine() {
            Ok(Some(target)) => {
                snapshot
                    .issues
                    .push(issue(target, true, "Corrupt activity record"))
            }
            Ok(None) => {}
            Err(_) => snapshot
                .issues
                .push(issue(path, false, "Unreadable activity record")),
        }
    }

    fn legacy(&self, snapshot: &mut Snapshot) {
        let missions = self.root.join("missions");
        let mut paths = vec![
            file(&self.root),
            self.root.join("mission.local.json"),
            missions.join("requests.local.json"),
            missions.join("history.local.json"),
        ];
        if let Ok(entries) = fs::read_dir(&missions) {
            paths.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
                path.extension().is_some_and(|ext| ext == "json")
                    && !paths_contains_legacy_name(path)
            }));
        }
        for path in paths {
            if !path.exists() {
                continue;
            }
            let Ok(value) = read(&path) else {
                snapshot
                    .issues
                    .push(issue(path, false, "Unreadable legacy activity"));
                continue;
            };
            let values = if value.is_array() {
                rows(&value)
            } else if path.ends_with("live.local.json") {
                rows(&value["requests"])
            } else {
                std::slice::from_ref(&value)
            };
            for (index, v) in values.iter().enumerate() {
                if let Some(record) = legacy_record(&path, index, v) {
                    snapshot.legacy.push(record);
                }
            }
        }
    }

    pub(crate) fn clear_archive(&self) -> Result<()> {
        for path in self.entries("history")? {
            plain(&path)?;
            fs::remove_file(path)?;
        }
        // A crash can leave a completed archive waiting for its final rename.
        for path in self.entries("live")? {
            let Some(id) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|x| x.parse().ok())
            else {
                continue;
            };
            let _guard = self.guard(&id)?;
            if let Some(mut record) = self
                .read_slot("live", &id)
                .ok()
                .flatten()
                .filter(|r| r.sealed && r.history_eligible)
            {
                self.finish(&mut record, false)?;
            }
        }
        Ok(())
    }
}

fn validate_preferences(preferences: &DashboardPreferences) -> Result<()> {
    for id in preferences
        .pinned
        .iter()
        .chain(&preferences.expanded)
        .chain(&preferences.focus)
    {
        valid_key(id)?;
    }
    ensure!(
        preferences
            .project_ids
            .iter()
            .chain(&preferences.thread_ids)
            .all(|id| valid_external_id(id)),
        "Invalid dashboard filter ID"
    );
    Ok(())
}

fn paths_contains_legacy_name(path: &Path) -> bool {
    [
        "live.local.json",
        "requests.local.json",
        "history.local.json",
    ]
    .iter()
    .any(|name| path.ends_with(name))
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    for attempt in 0..=20 {
        match fs::rename(from, to) {
            Err(e) if attempt < 20 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(25));
            }
            answer => return answer.map_err(Into::into),
        }
    }
    unreachable!()
}

fn issue(path: PathBuf, quarantined: bool, message: &str) -> LoadIssue {
    LoadIssue {
        path,
        quarantined,
        message: message.into(),
    }
}

pub(crate) fn apply(record: &mut RequestRecord, event: ActivityEvent) -> Result<EventWrite> {
    ensure!(
        event.request_id == record.request_id,
        "Event belongs to a different request"
    );
    ensure!(
        valid_external_id(event.event_id.as_str()),
        "Invalid event identifier"
    );
    if record
        .events
        .iter()
        .any(|seen| seen.event_id == event.event_id)
    {
        return Ok(EventWrite::Duplicate);
    }
    if record.sealed || record.status.is_terminal() {
        return Ok(EventWrite::Ignored);
    }
    let previous = record
        .events
        .iter()
        .filter(|seen| seen.task_id == event.task_id && seen.attempt_id == event.attempt_id);
    let out_of_order = previous.clone().any(|seen| {
        seen.source == event.source
            && seen
                .source_sequence
                .zip(event.source_sequence)
                .is_some_and(|(old, new)| old >= new)
    });
    if out_of_order || previous.clone().any(|seen| seen.at > event.at) {
        return Ok(EventWrite::Ignored);
    }
    let target = match (&event.task_id, &event.attempt_id) {
        (Some(task), attempt) => {
            let task = record
                .tasks
                .iter_mut()
                .find(|t| &t.task_id == task)
                .context("Unknown activity task")?;
            if let Some(attempt) = attempt {
                &mut task
                    .attempts
                    .iter_mut()
                    .find(|a| &a.attempt_id == attempt)
                    .context("Unknown activity attempt")?
                    .status
            } else {
                &mut task.status
            }
        }
        (None, None) => {
            if record.status_at.is_some_and(|at| event.at < at) {
                return Ok(EventWrite::Ignored);
            }
            &mut record.status
        }
        (None, Some(_)) => anyhow::bail!("An attempt event requires its task ID"),
    };
    if target.is_terminal()
        || matches!(
            event.status,
            ObservedStatus::Unknown | ObservedStatus::Stale
        )
        || (event.attempt_id.is_some()
            && matches!(
                target,
                ObservedStatus::Executing | ObservedStatus::Reviewing | ObservedStatus::Verifying
            )
            && event.status == ObservedStatus::Queued)
    {
        return Ok(EventWrite::Ignored);
    }
    *target = event.status;
    if event.task_id.is_none() {
        record.status_at = Some(event.at);
    }
    record.updated_at = record.updated_at.max(event.at);
    record.revision += 1;
    record.events.push(event);
    Ok(EventWrite::Applied)
}

fn legacy_record(path: &Path, index: usize, v: &Value) -> Option<RequestRecord> {
    if v["NoHistory"] == true {
        return None;
    }
    let m = v["Tasks"].is_array();
    let prompt = v["prompt"]
        .as_str()
        .or(v["objective"].as_str())
        .or_else(|| store::prompt(v).as_str());
    if !m && prompt.is_none() && v.get("step").is_none() {
        return None;
    }
    let id = RequestId(format!(
        "legacy-{}",
        tag(format!("{}:{index}", path.display()))
    ));
    let scope = Scope {
        workspace: v["WorkspaceKey"]
            .as_str()
            .or(v["workspace"].as_str())
            .unwrap_or_default()
            .into(),
        thread_id: v["ThreadId"]
            .as_str()
            .or(v["thread"].as_str())
            .filter(|x| !x.is_empty())
            .map(str::to_owned),
        identity_source: IdentitySource::Legacy,
        ..Scope::default()
    };
    let mut r = RequestRecord::new(id, scope, true);
    let date = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| s(&v[*k]).parse::<DateTime<Utc>>().ok())
    };
    let modified = path
        .metadata()
        .ok()
        .and_then(|meta| meta.modified().ok())
        .map(DateTime::<Utc>::from);
    r.started_at = date(&["started", "PlannedAt", "at"])
        .or(modified)
        .unwrap_or_default();
    r.updated_at = date(&["updated", "at"]).unwrap_or(r.started_at);
    r.prompt = prompt.map(str::to_owned);
    r.improved_prompt = v["improved"]
        .as_str()
        .or_else(|| v["OriginalPrompt"].as_str().and(v["Objective"].as_str()))
        .map(str::to_owned);
    r.routing_mode = v["RoutingMode"]
        .as_str()
        .or(v["mode"].as_str())
        .map(str::to_owned);
    r.status = match s(&v["phase"]) {
        "choosing" => ObservedStatus::Planning,
        "approval" => ObservedStatus::WaitingForConfirmation,
        "running" => ObservedStatus::Executing,
        "done" => ObservedStatus::Completed,
        "switching" => ObservedStatus::SwitchingAccounts,
        _ => ObservedStatus::Unknown,
    };
    if m {
        r.mission = v.clone();
    }
    for (i, task) in rows(&v[if m { "Tasks" } else { "tasks" }])
        .iter()
        .enumerate()
    {
        let mut t = router::task_from(task, TaskId(format!("task-{}", i + 1)));
        t.description = t
            .description
            .or_else(|| task["goal"].as_str().map(str::to_owned));
        t.result = t
            .result
            .or_else(|| task["handoff"].as_str().map(str::to_owned));
        r.tasks.push(t);
    }
    Some(r)
}

/// The old shared file is only used as a read fallback.
pub fn file(root: &Path) -> PathBuf {
    root.join("missions").join("live.local.json")
}

/// Compatibility shape for the existing Real time view.
pub fn requests(root: &Path) -> Vec<Value> {
    let snapshot = ActivityStore::new(root).snapshot_recent(24);
    let mut records: Vec<_> = snapshot
        .live
        .iter()
        .chain(&snapshot.history)
        .map(router::compat)
        .collect();
    if let Ok(legacy) = read(&file(root)) {
        records.extend(
            rows(&legacy["requests"])
                .iter()
                .filter(|r| r["NoHistory"] != true)
                .cloned(),
        );
    }
    records.sort_by(|a, b| s(&b["updated"]).cmp(s(&a["updated"])));
    records
}
