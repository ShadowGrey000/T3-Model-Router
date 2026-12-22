use super::activity_sync::PlannedRoute;
use crate::{BTreeMap, BTreeSet, V, rows, s};
use chrono::{DateTime, TimeDelta, Utc};
use router::activity::{
    AttemptRecord, DashboardMetric, IdentitySource, ObservedStatus, RequestId, RequestRecord,
    Snapshot, TaskId, TaskRecord, UsageTotals,
};

pub(super) const STALE_AFTER: TimeDelta = TimeDelta::minutes(3);

pub(super) const STATUSES: &[(ObservedStatus, &str)] = {
    use ObservedStatus::*;
    &[
        (Queued, "Queued"),
        (Analyzing, "Analyzing"),
        (ImprovingPrompt, "Improving prompt"),
        (Planning, "Planning"),
        (SelectingAccount, "Selecting account"),
        (SelectingModel, "Selecting model"),
        (Thinking, "Thinking"),
        (WaitingForConfirmation, "Waiting for confirmation"),
        (WaitingForUserInput, "Waiting for user input"),
        (Executing, "Executing"),
        (Delegating, "Delegating"),
        (Verifying, "Verifying"),
        (Reviewing, "Reviewing"),
        (SwitchingAccounts, "Switching accounts"),
        (Retrying, "Retrying"),
        (Paused, "Paused"),
        (Completed, "Completed"),
        (Failed, "Failed"),
        (Canceled, "Canceled"),
        (Blocked, "Blocked"),
        (Disconnected, "Disconnected"),
        (Unknown, "Unknown"),
        (Stale, "Stale"),
    ]
};

pub(super) fn status_name(status: ObservedStatus) -> &'static str {
    STATUSES[status_index(status)].1
}

pub(super) fn status_index(status: ObservedStatus) -> usize {
    STATUSES
        .iter()
        .position(|(value, _)| *value == status)
        .expect("status label")
}

pub(super) fn running(status: ObservedStatus) -> bool {
    use ObservedStatus::*;
    matches!(
        status,
        Analyzing
            | ImprovingPrompt
            | Planning
            | SelectingAccount
            | SelectingModel
            | Thinking
            | Executing
            | Delegating
            | Verifying
            | Reviewing
            | SwitchingAccounts
            | Retrying
    )
}

pub(super) fn live_status(status: ObservedStatus) -> bool {
    !status.is_terminal() && status != ObservedStatus::Stale
}

pub(super) fn project_name(workspace: &str, project: Option<&str>) -> String {
    workspace
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .or(project)
        .unwrap_or("Default project")
        .to_owned()
}

/// Prompt text with T3's attachment links reduced to the file name.
pub(super) fn readable(prompt: &str) -> std::borrow::Cow<'_, str> {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[([^\]\n]+)\]\(t3-context://[^)\s]*\)").expect("link pattern")
    });
    LINK.replace_all(prompt, "$1")
}

fn prompt_title(prompt: &str) -> Option<String> {
    // The start is enough for a title, also for a very long prompt.
    let end = prompt.char_indices().nth(2000).map_or(prompt.len(), |(at, _)| at);
    let text = readable(&prompt[..end]);
    let line = super::now::preview(super::now::first_line(&text), 90);
    (!line.is_empty()).then_some(line)
}

#[derive(Clone, Copy, Default)]
pub(super) struct Route<'a> {
    pub account: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
}

impl<'a> Route<'a> {
    pub fn from_attempt(attempt: &'a AttemptRecord) -> Self {
        Self {
            account: attempt.account.as_deref().unwrap_or_default(),
            provider: attempt.provider.as_deref().unwrap_or_default(),
            model: attempt.model.as_deref().unwrap_or_default(),
            effort: attempt.effort.as_deref().unwrap_or_default(),
        }
    }

    fn planned(task: &'a V) -> Self {
        Self {
            account: field(&[
                &task["RanOn"]["account"],
                &task["Pin"],
                &task["AiRoute"]["account"],
            ]),
            provider: field(&[&task["RanOn"]["provider"], &task["RanOn"]["driver"]]),
            model: field(&[
                &task["RanOn"]["model"],
                &task["Model"],
                &task["AiRoute"]["model"],
            ]),
            effort: field(&[
                &task["RanOn"]["effort"],
                &task["Effort"],
                &task["AiRoute"]["effort"],
            ]),
        }
    }

    fn preview(route: &'a PlannedRoute) -> Self {
        Self {
            account: &route.account,
            provider: &route.provider,
            model: &route.model,
            effort: &route.effort,
        }
    }
}

fn field<'a>(values: &[&'a V]) -> &'a str {
    values
        .iter()
        .map(|value| s(value))
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

pub(super) struct AccountLabels(pub BTreeMap<String, (String, String)>);

impl AccountLabels {
    pub fn new(bindings: &V) -> Self {
        Self(
            rows(&bindings["Accounts"])
                .iter()
                .filter_map(|account| {
                    let alias = account["Alias"].as_str()?;
                    let label = account["Label"]
                        .as_str()
                        .filter(|label| !label.is_empty())
                        .unwrap_or(alias);
                    Some((
                        alias.into(),
                        (
                            label.into(),
                            crate::provider(s(&account["Driver"])).0.into(),
                        ),
                    ))
                })
                .collect(),
        )
    }

    pub fn name<'a>(&'a self, alias: &'a str) -> &'a str {
        self.0.get(alias).map_or(alias, |(name, _)| name)
    }

    pub fn provider<'a>(&'a self, route: Route<'a>) -> &'a str {
        if route.provider.is_empty() {
            self.0
                .get(route.account)
                .map_or("", |(_, provider)| provider)
        } else {
            // Runs record T3's driver name, planned routes the account's label.
            crate::provider(route.provider).0
        }
    }
}

pub(super) struct Entry<'a> {
    pub record: &'a RequestRecord,
    pub status: ObservedStatus,
    pub history: bool,
    pub project: String,
    pub project_key: String,
    pub chat: String,
    pub chat_key: Option<String>,
    pub current: Option<&'a TaskRecord>,
    pub done: usize,
    pub running: usize,
    pub queued: usize,
    pub awaiting: usize,
    pub elapsed: i64,
    pub last_activity: DateTime<Utc>,
    planned: Option<&'a [PlannedRoute]>,
}

impl<'a> Entry<'a> {
    fn new(
        record: &'a RequestRecord,
        archived: bool,
        legacy: bool,
        now: DateTime<Utc>,
        planned: Option<&'a [PlannedRoute]>,
    ) -> Self {
        let scope = &record.scope;
        let environment = scope.environment_id.as_deref().unwrap_or_default();
        let project_id = scope.project_id.as_deref();
        let status = if archived {
            record.status
        } else {
            record.effective_status(now, STALE_AFTER)
        };
        let history = archived
            || record.status.is_terminal()
            || (legacy
                && !matches!(status, ObservedStatus::WaitingForConfirmation)
                && !running(status));
        let project_key = format!("{environment}\n{}", project_id.unwrap_or(&scope.workspace));
        let chat_key = scope
            .thread_id
            .as_ref()
            .filter(|_| scope.identity_source == IdentitySource::TrustedT3)
            .map(|chat| format!("{environment}\n{chat}"));
        let chat = record
            .chat_title
            .clone()
            .or_else(|| record.prompt.as_deref().and_then(prompt_title))
            .or_else(|| chat_key.as_ref().and(scope.thread_id.clone()))
            .unwrap_or_else(|| "Local request".into());
        let done = record
            .tasks
            .iter()
            .filter(|task| task.status == ObservedStatus::Completed)
            .count();
        let running_count = record
            .tasks
            .iter()
            .filter(|task| running(task.status))
            .count();
        let queued = record
            .tasks
            .iter()
            .filter(|task| task.status == ObservedStatus::Queued)
            .count();
        let mut awaiting = record
            .tasks
            .iter()
            .filter(|task| task.status == ObservedStatus::WaitingForConfirmation)
            .count();
        let current = record
            .tasks
            .iter()
            .find(|task| running(task.status))
            .or_else(|| record.tasks.iter().find(|task| !task.status.is_terminal()));
        if awaiting == 0 && status == ObservedStatus::WaitingForConfirmation {
            awaiting = usize::from(current.is_some());
        }
        let last_activity = record
            .updated_at
            .max(record.last_seen_at.unwrap_or(record.updated_at));
        let end = if history || !live_status(status) {
            last_activity
        } else {
            now
        };
        Self {
            record,
            status,
            history,
            project: project_name(&scope.workspace, project_id),
            project_key,
            chat,
            chat_key,
            current,
            done,
            running: running_count,
            queued,
            awaiting,
            elapsed: (end - record.started_at).num_seconds().max(0),
            last_activity,
            planned,
        }
    }

    pub fn id(&self) -> &'a RequestId {
        &self.record.request_id
    }

    pub fn live(&self) -> bool {
        !self.history && live_status(self.status)
    }

    pub fn progress(&self) -> f32 {
        if self.record.tasks.is_empty() {
            f32::from(self.status == ObservedStatus::Completed)
        } else {
            self.done as f32 / self.record.tasks.len() as f32
        }
    }

    pub fn mission_task(&self, index: usize) -> &'a V {
        self.record.mission["Tasks"].get(index).unwrap_or(&V::Null)
    }

    pub fn route(&self, index: usize) -> Route<'a> {
        self.record.tasks[index]
            .attempts
            .last()
            .map(Route::from_attempt)
            .or_else(|| self.planned?.get(index).map(Route::preview))
            .unwrap_or_else(|| Route::planned(self.mission_task(index)))
    }

    pub fn estimate(&self, index: usize) -> Option<u64> {
        self.record.tasks[index].attempts.is_empty().then_some(())?;
        self.planned?.get(index)?.estimate
    }

    pub fn current_route(&self) -> Route<'a> {
        self.current
            .and_then(|current| self.task_index(&current.task_id))
            .or_else(|| self.record.tasks.len().checked_sub(1))
            .map(|index| self.route(index))
            .unwrap_or_default()
    }

    pub fn task_index(&self, id: &TaskId) -> Option<usize> {
        self.record
            .tasks
            .iter()
            .position(|task| &task.task_id == id)
    }

    pub fn routes(&self) -> impl Iterator<Item = Route<'a>> + '_ {
        self.record
            .tasks
            .iter()
            .enumerate()
            .flat_map(|(index, task)| {
                task.attempts
                    .iter()
                    .map(Route::from_attempt)
                    .chain(std::iter::once(self.route(index)))
            })
    }

    pub fn active_attempts(&self) -> impl Iterator<Item = &'a AttemptRecord> + '_ {
        self.record
            .tasks
            .iter()
            .flat_map(|task| task.attempts.last())
            .filter(|attempt| {
                self.live()
                    && (running(attempt.status)
                        || matches!(
                            attempt.status,
                            ObservedStatus::WaitingForConfirmation
                                | ObservedStatus::WaitingForUserInput
                        ))
            })
    }

    pub fn active_accounts(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.active_attempts()
            .filter_map(|attempt| attempt.account.as_deref())
    }

    pub fn metric(&self, metric: DashboardMetric) -> bool {
        use DashboardMetric::*;
        match metric {
            ActiveProjects => self.live(),
            ActiveChats => self.live() && self.chat_key.is_some(),
            RunningRequests => self.live() && running(self.status),
            RunningTasks => self.live() && self.running > 0,
            QueuedTasks => self.live() && self.queued > 0,
            AwaitingConfirmation => self.live() && self.awaiting > 0,
            CompletedRequests => self.status == ObservedStatus::Completed,
            FailedRequests => self.status == ObservedStatus::Failed,
            ActiveAccounts => self.active_accounts().next().is_some(),
            TokenUsage => self.live(),
        }
    }
}

pub(super) fn entries<'a>(
    snapshot: &'a Snapshot,
    history: &'a [RequestRecord],
    now: DateTime<Utc>,
    plans: &'a BTreeMap<RequestId, (u64, Vec<PlannedRoute>)>,
) -> Vec<Entry<'a>> {
    snapshot
        .live
        .iter()
        .map(|record| {
            let planned = plans
                .get(&record.request_id)
                .filter(|(revision, _)| *revision == record.revision)
                .map(|(_, routes)| routes.as_slice());
            Entry::new(record, false, false, now, planned)
        })
        .chain(
            history
                .iter()
                .map(|record| Entry::new(record, true, false, now, None)),
        )
        .chain(
            snapshot
                .legacy
                .iter()
                .map(|record| Entry::new(record, false, true, now, None)),
        )
        .collect()
}

#[derive(Default)]
pub(super) struct Summary<'a> {
    pub projects: BTreeSet<&'a str>,
    pub chats: BTreeSet<&'a str>,
    pub accounts: BTreeSet<&'a str>,
    pub running_requests: usize,
    pub running_tasks: usize,
    pub queued_tasks: usize,
    pub awaiting: usize,
    pub completed: usize,
    pub failed: usize,
    pub usage: UsageTotals,
    pub requests_without_attempts: usize,
}

impl<'a> Summary<'a> {
    pub fn collect(entries: &'a [Entry<'a>]) -> Self {
        let mut totals = Self::default();
        for entry in entries {
            totals.completed += usize::from(entry.status == ObservedStatus::Completed);
            totals.failed += usize::from(entry.status == ObservedStatus::Failed);
            if entry.live() {
                totals.projects.insert(&entry.project_key);
                totals.chats.extend(entry.chat_key.as_deref());
                totals.accounts.extend(entry.active_accounts());
                totals.running_requests += usize::from(running(entry.status));
                totals.running_tasks += entry.running;
                totals.queued_tasks += entry.queued;
                totals.awaiting += entry.awaiting;
                let usage = entry.record.usage();
                if usage.actual.is_none()
                    && usage.estimated.is_none()
                    && usage.unknown_attempts == 0
                {
                    totals.requests_without_attempts += 1;
                }
                if let Some(actual) = usage.actual {
                    totals.usage.actual = Some(
                        totals
                            .usage
                            .actual
                            .unwrap_or_default()
                            .saturating_add(actual),
                    );
                }
                if let Some(estimated) = usage.estimated {
                    totals.usage.estimated = Some(
                        totals
                            .usage
                            .estimated
                            .unwrap_or_default()
                            .saturating_add(estimated),
                    );
                }
                totals.usage.unknown_attempts += usage.unknown_attempts;
            }
        }
        totals
    }
}
