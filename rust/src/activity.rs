//! Versioned router activity, independent of dashboard selection.
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

mod legacy;
mod router;
mod storage;
pub(crate) use router::{RouterUpdate, seal_task_ids, tracks};
pub use storage::{
    ActivityStore, DashboardFilters, DashboardMetric, DashboardPreferences, DashboardRequestState,
    DashboardSort, DashboardSource, DashboardTimeRange, DashboardView, LoadIssue, Snapshot, file,
    requests,
};

pub(crate) const VERSION: u32 = 2;

pub fn valid_external_id(s: &str) -> bool {
    (1..=220).contains(&s.len())
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b":._-%".contains(&c))
}

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);
        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
        impl std::str::FromStr for $name {
            type Err = anyhow::Error;
            fn from_str(s: &str) -> anyhow::Result<Self> {
                anyhow::ensure!(valid_external_id(s), "Invalid activity identifier");
                Ok(Self(s.into()))
            }
        }
    };
}
id!(RequestId);
id!(TaskId);
id!(AttemptId);
id!(EventId);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum IdentitySource {
    TrustedT3,
    #[default]
    LocalOnly,
    Legacy,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    pub environment_id: Option<String>,
    pub project_id: Option<String>,
    pub workspace: String,
    pub thread_id: Option<String>,
    pub identity_source: IdentitySource,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum ObservedStatus {
    Queued,
    Analyzing,
    ImprovingPrompt,
    Planning,
    SelectingAccount,
    SelectingModel,
    Thinking,
    WaitingForConfirmation,
    WaitingForUserInput,
    Executing,
    Delegating,
    Verifying,
    Reviewing,
    SwitchingAccounts,
    Retrying,
    Paused,
    Completed,
    Failed,
    Canceled,
    Blocked,
    Disconnected,
    #[default]
    Unknown,
    Stale,
}

impl ObservedStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Canceled)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum UsageKind {
    Actual,
    Estimated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub tokens: u64,
    pub kind: UsageKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub attempt_id: AttemptId,
    pub worker_thread_id: Option<String>,
    pub run_id: Option<String>,
    pub account: Option<String>,
    pub provider: Option<String>,
    pub provider_instance_id: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    #[serde(default)]
    pub delegate_target: Value,
    pub status: ObservedStatus,
    pub started_at: DateTime<Utc>,
    pub usage: Option<Usage>,
    #[serde(default)]
    pub result_recorded: bool,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub result_action: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskRecord {
    pub task_id: TaskId,
    pub parent_task_id: Option<TaskId>,
    pub dependencies: Vec<TaskId>,
    pub description: Option<String>,
    pub result: Option<String>,
    pub status: ObservedStatus,
    pub attempts: Vec<AttemptRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FallbackDecision {
    pub task_id: TaskId,
    #[serde(default)]
    pub attempt_id: Option<AttemptId>,
    pub next_account: String,
    pub requires_confirmation: bool,
    pub observed_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum EventSource {
    Router,
    DesktopSubmission,
    T3,
    Legacy,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub event_id: EventId,
    pub request_id: RequestId,
    pub task_id: Option<TaskId>,
    pub attempt_id: Option<AttemptId>,
    pub source: EventSource,
    /// Monotonic within the source and request/task/attempt stream, when available.
    pub source_sequence: Option<u64>,
    pub at: DateTime<Utc>,
    pub status: ObservedStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RequestRecord {
    pub version: u32,
    pub request_id: RequestId,
    pub scope: Scope,
    pub parent_thread_id: Option<String>,
    pub chat_title: Option<String>,
    pub status: ObservedStatus,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Most recent positive observation of a matching active T3 run.
    #[serde(default)]
    pub last_seen_at: Option<DateTime<Utc>>,
    pub revision: u64,
    pub keep_history_at_creation: bool,
    pub history_eligible: bool,
    pub prompt: Option<String>,
    pub improved_prompt: Option<String>,
    pub routing_mode: Option<String>,
    #[serde(default)]
    pub thinking_threads: Vec<String>,
    pub tasks: Vec<TaskRecord>,
    #[serde(default)]
    pub fallbacks: Vec<FallbackDecision>,
    pub events: Vec<ActivityEvent>,
    /// Native engine state for displaying the execution map and resuming a request.
    pub mission: Value,
    #[serde(default)]
    pub(crate) choice_revision: Option<String>,
    #[serde(default)]
    pub(crate) planning_parent: Option<RequestId>,
    #[serde(default)]
    pub(crate) planning_legacy: bool,
    #[serde(default)]
    pub(crate) sealed: bool,
    #[serde(default)]
    pub(crate) status_at: Option<DateTime<Utc>>,
    /// Original routing scope when a local mission is explicitly attached to a T3 chat.
    #[serde(default)]
    pub(crate) routing_scope: Option<Scope>,
    /// Settings and session counters needed to plan the next local request.
    #[serde(default)]
    pub(crate) routing_context: Value,
}

impl RequestRecord {
    pub fn effective_status(&self, now: DateTime<Utc>, stale_after: TimeDelta) -> ObservedStatus {
        use ObservedStatus::*;
        if matches!(
            self.status,
            Queued
                | Analyzing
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
                | Unknown
        ) && now.signed_duration_since(
            self.last_seen_at
                .unwrap_or(self.updated_at)
                .max(self.updated_at),
        ) >= stale_after
        {
            Stale
        } else {
            self.status
        }
    }

    /// Totals grouped by provenance. Missing values are counted separately.
    pub fn usage(&self) -> UsageTotals {
        let mut totals = UsageTotals::default();
        for attempt in self.tasks.iter().flat_map(|task| &task.attempts) {
            match attempt.usage {
                Some(Usage {
                    tokens,
                    kind: UsageKind::Actual,
                }) => {
                    totals.actual = Some(totals.actual.unwrap_or_default().saturating_add(tokens));
                }
                Some(Usage {
                    tokens,
                    kind: UsageKind::Estimated,
                }) => {
                    totals.estimated =
                        Some(totals.estimated.unwrap_or_default().saturating_add(tokens));
                }
                None => totals.unknown_attempts += 1,
            }
        }
        totals
    }

    pub(crate) fn new(request_id: RequestId, scope: Scope, keep_history: bool) -> Self {
        let now = Utc::now();
        Self {
            version: VERSION,
            request_id,
            scope,
            parent_thread_id: None,
            chat_title: None,
            status: ObservedStatus::Unknown,
            started_at: now,
            updated_at: now,
            last_seen_at: None,
            revision: 0,
            keep_history_at_creation: keep_history,
            history_eligible: keep_history,
            prompt: None,
            improved_prompt: None,
            routing_mode: None,
            thinking_threads: vec![],
            tasks: vec![],
            fallbacks: vec![],
            events: vec![],
            mission: Value::Null,
            choice_revision: None,
            planning_parent: None,
            planning_legacy: false,
            sealed: false,
            status_at: None,
            routing_scope: None,
            routing_context: Value::Null,
        }
    }

    pub(crate) fn scrub(&mut self) {
        if self.mission.is_object() {
            self.routing_context = crate::engine::routing_context(&self.mission);
        }
        self.restrict();
        self.mission = Value::Null;
        self.choice_revision = None;
        self.planning_parent = None;
        self.planning_legacy = false;
        self.tasks.clear();
        self.thinking_threads.clear();
        self.fallbacks.clear();
        self.events.clear();
    }

    pub(crate) fn restrict(&mut self) {
        self.history_eligible = false;
        self.prompt = None;
        self.improved_prompt = None;
        self.chat_title = None;
        for task in &mut self.tasks {
            task.description = None;
            task.result = None;
        }
    }

    pub fn source_sequences(&self) -> BTreeMap<EventSource, u64> {
        let mut sequences = BTreeMap::<EventSource, u64>::new();
        for event in &self.events {
            if let Some(seq) = event.source_sequence {
                sequences
                    .entry(event.source)
                    .and_modify(|n| *n = (*n).max(seq))
                    .or_insert(seq);
            }
        }
        sequences
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UsageTotals {
    pub actual: Option<u64>,
    pub estimated: Option<u64>,
    pub unknown_attempts: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventWrite {
    Applied,
    Duplicate,
    Ignored,
}

#[cfg(test)]
mod tests;
