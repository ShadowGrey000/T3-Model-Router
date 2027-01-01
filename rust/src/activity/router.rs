use super::{
    storage::{apply, fresh},
    *,
};
use crate::store::{prompt, rows, s};
use anyhow::Result;
use serde_json::{Value as V, json};

pub(crate) fn tracks(name: &str) -> bool {
    matches!(
        name,
        "router_plan"
            | "router_next_dispatch"
            | "router_record_result"
            | "router_override"
            | "router_task_edit"
            | "submission_stopped"
            | "submission_thinking"
            | "submission_approved"
            | "submission_queued"
            | "submission_issued"
            | "submission_review"
    )
}

pub(crate) struct RouterUpdate<'a> {
    pub name: &'a str,
    pub args: &'a V,
    pub result: &'a Result<V>,
    pub source: EventSource,
}

pub(crate) fn field(v: &V) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

pub(crate) fn seal_task_ids(mission: &mut V) {
    for task in mission["Tasks"].as_array_mut().into_iter().flatten() {
        if field(&task["TaskId"])
            .and_then(|id| id.parse::<TaskId>().ok())
            .is_none()
        {
            task["TaskId"] = json!(TaskId(fresh("task")));
        }
    }
}

pub(crate) fn task_from(v: &V, task_id: TaskId) -> TaskRecord {
    let parse = |value: &V| value.as_str().and_then(|id| id.parse::<TaskId>().ok());
    TaskRecord {
        task_id,
        parent_task_id: parse(&v["ParentTaskId"]),
        dependencies: rows(&v["Dependencies"]).iter().filter_map(parse).collect(),
        description: field(&v["Goal"]),
        result: field(&v["Handoff"]),
        status: match v["State"].as_str().or(v["state"].as_str()) {
            Some("Ready") => ObservedStatus::Queued,
            Some("Done" | "Skipped") => ObservedStatus::Completed,
            Some("Review") => ObservedStatus::Reviewing,
            _ => ObservedStatus::Unknown,
        },
        attempts: vec![],
    }
}

impl RequestRecord {
    pub(crate) fn sync_mission(&mut self, mission: V) {
        if !mission.is_object() {
            return;
        }
        if mission["NoHistory"] == true {
            self.history_eligible = false;
        }
        let mut old = std::mem::take(&mut self.tasks);
        self.tasks = rows(&mission["Tasks"])
            .iter()
            .enumerate()
            .map(|(index, v)| {
                let id = s(&v["TaskId"])
                    .parse()
                    .unwrap_or_else(|_| TaskId(format!("task-{}", index + 1)));
                let prior = old
                    .iter()
                    .position(|t| t.task_id == id)
                    .map(|i| old.swap_remove(i));
                let mut task = task_from(v, id);
                if let Some(prior) = prior {
                    if task.status == ObservedStatus::Queued
                        && prior
                            .attempts
                            .iter()
                            .any(|a| !a.status.is_terminal() && a.status != ObservedStatus::Blocked)
                    {
                        task.status = prior.status;
                    }
                    task.attempts = prior.attempts;
                }
                task
            })
            .collect();
        if mission["Scripted"] == true {
            for index in 1..self.tasks.len() {
                let previous = self.tasks[index - 1].task_id.clone();
                if self.tasks[index].dependencies.is_empty() {
                    self.tasks[index].dependencies.push(previous);
                }
            }
        }
        self.prompt = field(prompt(&mission));
        self.improved_prompt = mission["OriginalPrompt"]
            .as_str()
            .and_then(|_| field(&mission["Objective"]));
        self.routing_mode = field(&mission["RoutingMode"]);
        self.mission = mission;
    }

    pub(crate) fn record(&mut self, update: RouterUpdate<'_>) -> Result<()> {
        use ObservedStatus::*;
        let RouterUpdate {
            name,
            args,
            result,
            source,
        } = update;
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                if name == "router_plan" && self.choice_revision.is_none() {
                    self.prompt = field(&args["mission"]);
                    self.emit(source, Failed, None, None)?;
                }
                return Ok(());
            }
        };
        let request_status = match name {
            "submission_queued" => Queued,
            "submission_issued" => Queued,
            "submission_stopped" => Canceled,
            "submission_approved" => Queued,
            "submission_review" => Reviewing,
            "submission_thinking" => {
                if let Some(thread) = field(&result["threadId"]).filter(|id| valid_external_id(id))
                    && !self.thinking_threads.contains(&thread)
                {
                    self.thinking_threads.push(thread);
                }
                Thinking
            }
            "router_plan" => {
                if result["action"] == "choose_routes" {
                    self.prompt = field(&args["mission"]);
                    self.routing_mode = field(&result["routingMode"]);
                    self.choice_revision = field(&result["revision"]);
                    if result["improvePrompt"].is_string() {
                        ImprovingPrompt
                    } else {
                        Planning
                    }
                } else {
                    self.choice_revision = None;
                    if result["autoExecute"] == "ConfirmFirst" {
                        WaitingForConfirmation
                    } else {
                        Queued
                    }
                }
            }
            "router_next_dispatch" if result["finished"] == true => Completed,
            // Every account is out of quota. A later check continues this request.
            "router_next_dispatch" if result["action"] == "wait_and_retry" => {
                if self.status == Paused {
                    return Ok(());
                }
                Paused
            }
            "router_next_dispatch" => {
                if !self.dispatch(result, source)? {
                    return Ok(());
                }
                if !result["runId"].is_string() {
                    // The dispatch names a route. No worker has acknowledged execution yet.
                    Queued
                } else {
                    Executing
                }
            }
            "router_record_result" => {
                let step = args["step"].as_u64().unwrap_or_default();
                if let Some(task) = self.tasks.get_mut(step.saturating_sub(1) as usize) {
                    let account = field(&args["account"]);
                    let run = field(&args["runId"]);
                    let attempt_status = match s(&args["receiptStatus"]) {
                        "cancelled" | "interrupted" | "rolled_back" => Canceled,
                        _ => match s(&args["outcome"]).to_ascii_lowercase().as_str() {
                            "done" => Completed,
                            "blocked" => Blocked,
                            _ => Failed,
                        },
                    };
                    let pos = task.attempts.iter().rposition(|attempt| {
                        if let Some(run) = &run {
                            attempt.run_id.as_ref() == Some(run)
                                || (attempt.run_id.is_none()
                                    && !attempt.status.is_terminal()
                                    && attempt.account == account)
                        } else {
                            !attempt.status.is_terminal() && attempt.account == account
                        }
                    });
                    let pos = pos.unwrap_or_else(|| {
                        let target =
                            &self.mission["Tasks"][step.saturating_sub(1) as usize]["RanOn"];
                        task.attempts.push(AttemptRecord {
                            attempt_id: AttemptId(fresh("attempt")),
                            worker_thread_id: None,
                            run_id: run.clone(),
                            account,
                            model: field(&target["model"]),
                            effort: field(&target["effort"]),
                            provider: None,
                            provider_instance_id: None,
                            delegate_target: V::Null,
                            status: Unknown,
                            started_at: Utc::now(),
                            usage: None,
                            result_recorded: false,
                            outcome: None,
                            result_action: None,
                        });
                        task.attempts.len() - 1
                    });
                    let attempt = &mut task.attempts[pos];
                    if run.is_some() {
                        attempt.run_id = run;
                    }
                    attempt.result_recorded = true;
                    attempt.outcome =
                        field(&args["outcome"]).map(|outcome| outcome.to_ascii_lowercase());
                    attempt.result_action = field(&result["action"]);
                    if let Some(tokens) = args["tokensUsed"].as_u64().filter(|n| *n > 0) {
                        attempt.usage = Some(Usage {
                            tokens,
                            kind: UsageKind::Actual,
                        });
                    } else if let Some(tokens) = result["estimatedTokens"].as_u64() {
                        attempt.usage = Some(Usage {
                            tokens,
                            kind: UsageKind::Estimated,
                        });
                    }
                    let task_id = task.task_id.clone();
                    let attempt_id = attempt.attempt_id.clone();
                    if let Some(next_account) = field(&result["nextAccount"]) {
                        self.fallbacks.push(FallbackDecision {
                            task_id: task_id.clone(),
                            attempt_id: Some(attempt_id.clone()),
                            next_account,
                            requires_confirmation: result["action"] == "ask_user",
                            observed_at: Utc::now(),
                        });
                    }
                    self.emit(source, attempt_status, Some(task_id), Some(attempt_id))?;
                }
                match s(&result["action"]) {
                    "mission_complete" => Completed,
                    "retry_with_fallback" => SwitchingAccounts,
                    "wait_and_retry" => Paused,
                    "ask_user" if result["nextAccount"].is_string() || result["escalated"] == true => WaitingForConfirmation,
                    "ask_user" => WaitingForUserInput,
                    "continue" => {
                        if self
                            .tasks
                            .iter()
                            .flat_map(|t| &t.attempts)
                            .any(|a| a.status == Executing)
                        {
                            Executing
                        } else {
                            Queued
                        }
                    }
                    _ if source == EventSource::DesktopSubmission => {
                        match s(&args["receiptStatus"]) {
                            "cancelled" | "interrupted" | "rolled_back" => Canceled,
                            _ if args["outcome"] == "blocked" => Blocked,
                            _ => Failed,
                        }
                    }
                    _ if args["outcome"] == "blocked" => Blocked,
                    _ => Reviewing,
                }
            }
            "router_override" | "router_task_edit" => {
                // A manual edit refreshes the map without replacing the last observed run state.
                self.revision += 1;
                self.updated_at = Utc::now();
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.emit(source, request_status, None, None)?;
        Ok(())
    }

    fn emit(
        &mut self,
        source: EventSource,
        status: ObservedStatus,
        task_id: Option<TaskId>,
        attempt_id: Option<AttemptId>,
    ) -> Result<()> {
        let event = ActivityEvent {
            event_id: EventId(fresh("event")),
            request_id: self.request_id.clone(),
            task_id,
            attempt_id,
            source,
            source_sequence: Some(self.revision + 1),
            at: Utc::now(),
            status,
        };
        apply(self, event)?;
        Ok(())
    }

    fn dispatch(&mut self, result: &V, source: EventSource) -> Result<bool> {
        use ObservedStatus::*;
        let Some(index) = result["step"].as_u64().and_then(|n| n.checked_sub(1)) else {
            return Ok(false);
        };
        let Some(task) = self.tasks.get_mut(index as usize) else {
            return Ok(false);
        };
        let target = &result["delegateTarget"];
        let instance = field(&target["providerInstanceId"]);
        let model = field(&target["model"]);
        let effort = target["options"]
            .as_object()
            .and_then(|v| v.values().find_map(field))
            .or_else(|| field(&result["effort"]));
        let run = field(&result["runId"]);
        let worker = field(&result["workerThreadId"]);
        let account = field(&result["account"]);
        let status = if run.is_some() { Executing } else { Queued };
        let task_id = task.task_id.clone();
        let same_target = |a: &AttemptRecord| {
            a.account == account
                && a.provider_instance_id == instance
                && a.model == model
                && a.effort == effort
        };
        let previous = task.attempts.iter_mut().rev().find(|a| {
            if run.is_some() && a.run_id == run {
                return true;
            }
            a.run_id.is_none() && a.status == Queued && same_target(a)
        });
        let attempt_id = if let Some(attempt) = previous {
            if attempt.status.is_terminal() || (attempt.status == status && attempt.run_id == run) {
                return Ok(false);
            }
            attempt.run_id = run;
            attempt.worker_thread_id = worker;
            attempt.attempt_id.clone()
        } else {
            let id = AttemptId(fresh("attempt"));
            task.attempts.push(AttemptRecord {
                attempt_id: id.clone(),
                worker_thread_id: worker,
                run_id: run,
                account,
                provider: field(&result["driver"]),
                provider_instance_id: instance,
                model,
                effort,
                delegate_target: target.clone(),
                status: Unknown,
                started_at: Utc::now(),
                usage: result["estimatedTokens"].as_u64().map(|tokens| Usage {
                    tokens,
                    kind: UsageKind::Estimated,
                }),
                result_recorded: false,
                outcome: None,
                result_action: None,
            });
            id
        };
        self.emit(source, status, Some(task_id.clone()), Some(attempt_id))?;
        self.emit(source, status, Some(task_id), None)?;
        Ok(true)
    }
}

pub(crate) fn compat(r: &RequestRecord) -> V {
    use ObservedStatus::*;
    let phase = match r.status {
        ImprovingPrompt | Thinking => "choosing",
        WaitingForConfirmation | WaitingForUserInput => "approval",
        Executing | Delegating => "running",
        SwitchingAccounts | Retrying => "switching",
        Completed => "done",
        Failed => "refused",
        Blocked | Canceled => "stopped",
        Paused => "switching",
        _ => "planned",
    };
    let run = r.tasks.iter().enumerate().flat_map(|(i, t)| t.attempts.iter().map(move |a| (i, a)))
        .filter(|(_, a)| a.status == Executing)
        .max_by_key(|(_, a)| a.started_at)
        .map_or(V::Null, |(step, a)| json!({
            "step": step+1, "id": a.run_id, "account": a.account,
            "since": a.started_at, "thread": a.worker_thread_id.as_deref().or(r.scope.thread_id.as_deref()).or_else(|| r.mission["ThreadId"].as_str()),
            "target": a.delegate_target,
        }));
    let events: Vec<_> = r
        .events
        .iter()
        .map(|e| {
            let step = e
                .task_id
                .as_ref()
                .and_then(|id| r.tasks.iter().position(|t| &t.task_id == id))
                .map(|i| i + 1);
            let (kind, label) = match e.status {
                Completed => ("done", "Completed"),
                Failed => ("error", "Failed"),
                Canceled => ("warn", "Canceled"),
                Blocked => ("warn", "Blocked"),
                ImprovingPrompt => ("ai", "Improving prompt"),
                Executing => ("run", "Executing"),
                Planning => ("plan", "Planning"),
                WaitingForConfirmation => ("plan", "Waiting for confirmation"),
                SwitchingAccounts => ("warn", "Switching accounts"),
                Thinking => ("ai", "Thinking"),
                Paused => ("warn", "Waiting for an account to reset"),
                _ => ("plan", "Activity updated"),
            };
            json!({"at":e.at,"kind":kind,"text":label,"step":step})
        })
        .collect();
    json!({
        "requestId": r.request_id, "workspace":r.scope.workspace, "scope":r.request_id,
        "projectId":r.scope.project_id, "thread":r.scope.thread_id, "phase":phase,
        "prompt":r.prompt.as_deref().or_else(|| prompt(&r.mission).as_str()),
        "improved":r.improved_prompt.as_deref().or_else(|| r.mission["OriginalPrompt"].as_str().and(r.mission["Objective"].as_str())),
        "mode":r.routing_mode,
        "started":r.started_at, "updated":r.updated_at, "run":run, "events":events,
        "improving":r.status == ImprovingPrompt,
    })
}
