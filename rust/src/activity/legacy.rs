//! Read-only import of activity saved before v2.
//!
//! One old request was spread over three files: its prompt and phase in
//! `live.local.json`, its plan in a mission file and its receipts in
//! `history.local.json`. They are joined only when every recorded fact agrees
//! and exactly one record fits. The files are never rewritten.
use super::{storage::tag, *};
use crate::store::{self, read, rows, s};
use std::path::{Path, PathBuf};

/// Nothing writes these files any more, so an old question cannot be answered.
const WAITING_EXPIRES: TimeDelta = TimeDelta::hours(24);

struct Import {
    record: RequestRecord,
    /// When the last write to this record was made.
    until: DateTime<Utc>,
    /// From the activity file, so it can own a separately saved plan.
    activity: bool,
}

pub(super) fn load(root: &Path, mut unreadable: impl FnMut(PathBuf)) -> Vec<RequestRecord> {
    let missions = root.join("missions");
    let (activity, archive, receipts) = (
        super::file(root),
        missions.join("requests.local.json"),
        missions.join("history.local.json"),
    );
    let mut paths = vec![
        activity.clone(),
        root.join("mission.local.json"),
        archive.clone(),
    ];
    paths.extend(
        std::fs::read_dir(&missions)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "json")
                    && ![&activity, &archive, &receipts].contains(&path)
            }),
    );
    let mut open = |path: &Path| {
        if !path.exists() {
            return Value::Null;
        }
        read(path).unwrap_or_else(|_| {
            unreadable(path.to_owned());
            Value::Null
        })
    };

    let mut found = Vec::new();
    for path in &paths {
        let value = open(path);
        let values = if value.is_array() {
            rows(&value)
        } else if *path == activity {
            rows(&value["requests"])
        } else {
            std::slice::from_ref(&value)
        };
        found.extend(
            values
                .iter()
                .enumerate()
                .filter_map(|(index, v)| import(path, index, v, *path == activity)),
        );
    }
    join_plans(&mut found);
    // A receipt is a result of a request, never a request of its own. The
    // History page lists the ones whose request is gone.
    for receipt in rows(&open(&receipts)) {
        add_receipt(&mut found, receipt);
    }
    let now = Utc::now();
    found
        .into_iter()
        .map(|item| {
            let mut record = item.record;
            if record.status == ObservedStatus::WaitingForConfirmation
                && now - record.updated_at >= WAITING_EXPIRES
            {
                record.status = ObservedStatus::Unknown;
            }
            record
        })
        .collect()
}

/// Remove what the old files hold about finished requests. A plan with work
/// left can still be resumed, so it stays. Caller holds the root lock.
pub(super) fn clear(root: &Path) -> anyhow::Result<()> {
    let missions = root.join("missions");
    let activity = super::file(root);
    if let Ok(mut value) = read(&activity) {
        let now = Utc::now();
        let kept: Vec<_> = rows(&value["requests"])
            .iter()
            .filter(|v| {
                !matches!(s(&v["phase"]), "done" | "refused" | "stopped")
                    && date(&v["updated"]).is_some_and(|at| now - at < WAITING_EXPIRES)
            })
            .cloned()
            .collect();
        if kept.is_empty() {
            remove(&activity)?;
        } else if kept.len() < rows(&value["requests"]).len() {
            value["requests"] = kept.into();
            store::atomic(&activity, &value)?;
        }
    }
    let mut plans = vec![root.join("mission.local.json")];
    if missions.try_exists()? {
        for entry in std::fs::read_dir(&missions)? {
            plans.push(entry?.path());
        }
    }
    for path in plans {
        if path.extension().is_some_and(|ext| ext == "json")
            && read(&path).is_ok_and(|plan| finished(&plan))
        {
            remove(&path)?;
        }
    }
    Ok(())
}

fn finished(plan: &Value) -> bool {
    let tasks = rows(&plan["Tasks"]);
    !tasks.is_empty()
        && plan["NativeReservation"].is_null()
        && tasks
            .iter()
            .all(|task| matches!(s(&task["State"]), "Done" | "Skipped"))
}

fn remove(path: &Path) -> anyhow::Result<()> {
    store::plain(path)?;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn date(v: &Value) -> Option<DateTime<Utc>> {
    s(v).parse().ok()
}

fn import(path: &Path, index: usize, v: &Value, activity: bool) -> Option<Import> {
    if v["NoHistory"] == true {
        return None;
    }
    let plan = v["Tasks"].is_array();
    let prompt = v["prompt"]
        .as_str()
        .or(v["objective"].as_str())
        .or_else(|| store::prompt(v).as_str());
    if !plan && prompt.is_none() {
        return None;
    }
    let key = tag(format!("{}:{index}", path.display()));
    let text = |keys: [&str; 2]| {
        keys.iter()
            .find_map(|key| v[*key].as_str())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let scope = Scope {
        workspace: text(["WorkspaceKey", "workspace"]).unwrap_or_default(),
        thread_id: text(["ThreadId", "thread"]),
        identity_source: IdentitySource::Legacy,
        ..Scope::default()
    };
    let mut r = RequestRecord::new(RequestId(format!("legacy-{key}")), scope, true);
    let modified = path
        .metadata()
        .ok()
        .and_then(|meta| meta.modified().ok())
        .map(DateTime::<Utc>::from);
    let first = |keys: &[&str]| keys.iter().find_map(|key| date(&v[*key]));
    r.started_at = first(&["started", "PlannedAt", "at"])
        .or(modified)
        .unwrap_or_default();
    r.updated_at = first(&["updated", "at"]).unwrap_or(r.started_at);
    r.prompt = prompt.map(str::to_owned);
    r.improved_prompt = v["improved"]
        .as_str()
        .or_else(|| v["OriginalPrompt"].as_str().and(v["Objective"].as_str()))
        .map(str::to_owned);
    r.routing_mode = text(["RoutingMode", "mode"]);
    let tasks = rows(&v[if plan { "Tasks" } else { "tasks" }]);
    r.tasks = tasks
        .iter()
        .enumerate()
        .map(|(i, task)| {
            let mut t = router::task_from(task, TaskId(format!("task-{}", i + 1)));
            t.description = t.description.or_else(|| router::field(&task["goal"]));
            t.result = t.result.or_else(|| router::field(&task["handoff"]));
            t
        })
        .collect();
    r.status = phase(v, &r.tasks);
    r.events = events(&key, v, &r);
    if plan {
        r.mission = v.clone();
    }
    let until = if plan {
        modified.unwrap_or(r.updated_at).max(r.updated_at)
    } else {
        r.updated_at
    };
    if activity {
        start_attempts(&key, v, &mut r);
    }
    Some(Import {
        record: r,
        until,
        activity,
    })
}

fn phase(v: &Value, tasks: &[TaskRecord]) -> ObservedStatus {
    use ObservedStatus::*;
    match s(&v["phase"]) {
        "choosing" => Planning,
        "approval" => WaitingForConfirmation,
        "running" => Executing,
        "switching" => SwitchingAccounts,
        "done" => Completed,
        "refused" => Failed,
        // The old writer used one word for a failed task, a blocked task and a
        // request the user stopped. Its last event tells them apart.
        "stopped" => match rows(&v["events"]).last() {
            Some(last) if last["kind"] == "error" => Failed,
            Some(last) if s(&last["text"]).contains("is blocked") => Blocked,
            _ => Canceled,
        },
        "" if !tasks.is_empty() && tasks.iter().all(|task| task.status == Completed) => Completed,
        _ => Unknown,
    }
}

fn events(key: &str, v: &Value, r: &RequestRecord) -> Vec<ActivityEvent> {
    use ObservedStatus::*;
    rows(&v["events"])
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            let text = s(&event["text"]);
            let step = event["step"].as_u64();
            let status = match s(&event["kind"]) {
                "ai" if text.contains("improv") => ImprovingPrompt,
                "ai" => Planning,
                "plan" if text.contains("next account") => SwitchingAccounts,
                "plan" if text.contains("approval") => WaitingForConfirmation,
                "plan" => Queued,
                "run" => Executing,
                "done" => Completed,
                "error" => Failed,
                "warn" if text.contains("is blocked") => Blocked,
                "warn" if step.is_some() => Failed,
                "warn" if r.status.is_terminal() => r.status,
                _ => return None,
            };
            Some(ActivityEvent {
                event_id: EventId(format!("legacy-{key}-{index}")),
                request_id: r.request_id.clone(),
                task_id: step.map(|step| TaskId(format!("task-{step}"))),
                attempt_id: None,
                source: EventSource::Legacy,
                source_sequence: Some(index as u64),
                at: date(&event["at"])?,
                status,
            })
        })
        .collect()
}

/// Account and model of each start the old activity file recorded. The tasks
/// themselves arrive with the plan.
fn start_attempts(key: &str, v: &Value, r: &mut RequestRecord) {
    for (index, event) in rows(&v["events"]).iter().enumerate() {
        let Some(step) = event["step"].as_u64().filter(|step| (1..=64).contains(step)) else {
            continue;
        };
        if event["kind"] != "run" {
            continue;
        }
        while (r.tasks.len() as u64) < step {
            let id = TaskId(format!("task-{}", r.tasks.len() + 1));
            r.tasks.push(router::task_from(&Value::Null, id));
        }
        let started = date(&event["at"]).unwrap_or(r.started_at);
        let mut attempt = attempt(format!("legacy-{key}-{index}"), &event["account"], started);
        attempt.model = router::field(&event["model"]);
        let task = &mut r.tasks[step as usize - 1];
        // A later end of the same step closes this start.
        attempt.status = rows(&v["events"])[index + 1..]
            .iter()
            .find(|next| {
                next["step"] == step && matches!(s(&next["kind"]), "done" | "warn" | "error")
            })
            .map_or(ObservedStatus::Unknown, |next| match s(&next["kind"]) {
                "done" => ObservedStatus::Completed,
                "warn" if s(&next["text"]).contains("is blocked") => ObservedStatus::Blocked,
                _ => ObservedStatus::Failed,
            });
        task.status = attempt.status;
        task.attempts.push(attempt);
    }
}

fn attempt(id: String, account: &Value, started_at: DateTime<Utc>) -> AttemptRecord {
    AttemptRecord {
        attempt_id: AttemptId(id),
        worker_thread_id: None,
        run_id: None,
        account: router::field(account),
        provider: None,
        provider_instance_id: None,
        model: None,
        effort: None,
        delegate_target: Value::Null,
        status: ObservedStatus::Unknown,
        started_at,
        usage: None,
        result_recorded: false,
        outcome: None,
        result_action: None,
    }
}

/// The plan was written while its request was active, for the same prompt,
/// workspace and chat.
fn owns(request: &Import, plan: &Import) -> bool {
    let (r, p) = (&request.record, &plan.record);
    let chats = (&r.scope.thread_id, &p.scope.thread_id);
    request.activity
        && !plan.activity
        && p.mission.is_object()
        && r.scope.workspace == p.scope.workspace
        && r.prompt.is_some()
        && r.prompt == p.prompt
        && (r.started_at..=request.until).contains(&p.started_at)
        && !matches!(chats, (Some(a), Some(b)) if a != b)
}

fn join_plans(found: &mut Vec<Import>) {
    let mut at = 0;
    while at < found.len() {
        let mut owners = (0..found.len()).filter(|&i| owns(&found[i], &found[at]));
        let only = owners.next().filter(|_| owners.next().is_none());
        let Some(owner) = only
            .filter(|&owner| found.iter().filter(|p| owns(&found[owner], p)).count() == 1)
        else {
            at += 1;
            continue;
        };
        let plan = found.remove(at);
        let owner = &mut found[owner - usize::from(owner > at)].record;
        let started = std::mem::replace(&mut owner.tasks, plan.record.tasks);
        for (task, old) in owner.tasks.iter_mut().zip(started) {
            task.attempts = old.attempts;
            if task.status == ObservedStatus::Unknown {
                task.status = old.status;
            }
        }
        owner.mission = plan.record.mission;
        owner.scope.thread_id = owner.scope.thread_id.take().or(plan.record.scope.thread_id);
        owner.improved_prompt = owner.improved_prompt.take().or(plan.record.improved_prompt);
        owner.routing_mode = owner.routing_mode.take().or(plan.record.routing_mode);
        for index in 0..owner.tasks.len() {
            let task = &owner.mission["Tasks"][index];
            for attempt in &mut owner.tasks[index].attempts {
                fill_route(attempt, task);
            }
        }
    }
}

/// Model and effort the plan recorded for this same account.
fn fill_route(attempt: &mut AttemptRecord, task: &Value) {
    for route in [&task["RanOn"], &task["AiRoute"]] {
        let model = router::field(&route["model"]);
        if attempt.account.is_none()
            || attempt.account.as_deref() != route["account"].as_str()
            || attempt.model.is_some() && attempt.model != model
        {
            continue;
        }
        attempt.model = model;
        attempt.effort = attempt
            .effort
            .take()
            .or_else(|| router::field(&route["effort"]));
    }
}

fn add_receipt(found: &mut [Import], receipt: &Value) {
    let (Some(at), Some(step)) = (date(&receipt["at"]), receipt["step"].as_u64()) else {
        return;
    };
    let Some(index) = step.checked_sub(1).map(|index| index as usize) else {
        return;
    };
    let mut fits = found.iter_mut().filter(|item| {
        item.record.scope.workspace == s(&receipt["workspace"])
            && index < item.record.tasks.len()
            && (item.record.started_at..=item.until).contains(&at)
    });
    let (Some(item), None) = (fits.next(), fits.next()) else {
        return;
    };
    let r = &mut item.record;
    let account = router::field(&receipt["account"]);
    let outcome = s(&receipt["outcome"]).to_ascii_lowercase();
    let task = &mut r.tasks[index];
    let open = task
        .attempts
        .iter()
        .position(|a| !a.result_recorded && a.account == account && a.started_at <= at);
    let position = open.unwrap_or_else(|| {
        let id = format!("{}-receipt-{}-{step}", r.request_id, at.timestamp_micros());
        let mut new = attempt(id, &receipt["account"], at);
        fill_route(&mut new, &r.mission["Tasks"][index]);
        task.attempts.push(new);
        task.attempts.len() - 1
    });
    let attempt = &mut task.attempts[position];
    attempt.status = match outcome.as_str() {
        "done" => ObservedStatus::Completed,
        "blocked" => ObservedStatus::Blocked,
        _ => ObservedStatus::Failed,
    };
    attempt.result_recorded = true;
    attempt.outcome = Some(outcome).filter(|outcome| !outcome.is_empty());
    attempt.result_action = router::field(&receipt["action"]);
    attempt.usage = [
        ("reportedTokens", UsageKind::Actual),
        ("estimatedTokens", UsageKind::Estimated),
    ]
    .into_iter()
    .find_map(|(key, kind)| receipt[key].as_u64().map(|tokens| Usage { tokens, kind }));
    let attempt_id = attempt.attempt_id.clone();
    if let Some(next_account) = router::field(&receipt["next"]) {
        r.fallbacks.push(FallbackDecision {
            task_id: task.task_id.clone(),
            attempt_id: Some(attempt_id),
            next_account,
            requires_confirmation: receipt["action"] == "ask_user",
            observed_at: at,
        });
    }
}
