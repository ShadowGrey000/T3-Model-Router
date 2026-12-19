use super::domain::{Account, Mission, Settings, Task, utf16_len};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fmt::Write as _;

pub(super) struct Choice<'a> {
    pub account: &'a Account,
    pub model: &'a str,
    pub effort: &'a str,
    pub tokens: i32,
    pub budget_note: String,
}

impl Choice<'_> {
    pub fn target(&self) -> Value {
        json!({
            "providerInstanceId": self.account.instance,
            "model": self.model,
            "options": { (self.account.option()): self.effort }
        })
    }

    fn view(&self, primary: bool) -> Value {
        let mut view = json!({
            "account": self.account.alias,
            "estimatedTokens": self.tokens,
            "budgetTier": tier(self.tokens),
            "delegateTarget": self.target()
        });
        if primary {
            view["budgetNote"] = json!(self.budget_note);
        }
        view
    }
}

pub(super) fn estimate(mission: &Mission, step: usize, effort: &str) -> i32 {
    let task = &mission.tasks[step];
    let other_handoffs: usize = mission
        .tasks
        .iter()
        .enumerate()
        .filter(|(index, other)| *index != step && !other.handoff.is_empty())
        .map(|(_, other)| utf16_len(&other.handoff) + 80)
        .sum();
    let context = utf16_len(&mission.objective)
        + utf16_len(&mission.notes)
        + utf16_len(&task.goal)
        + other_handoffs
        + 600;
    let base = match task.kind.as_str() {
        "Explain" => 2200,
        "Write" => 2800,
        "Inspect" => 3000,
        "Verify" => 4800,
        "Review" => 5200,
        "Diagnose" => 5800,
        "Design" => 6000,
        "Change" => 7500,
        _ => 4000,
    };
    let tenths = match effort {
        "low" => 10,
        "high" => 25,
        "xhigh" => 40,
        "max" => 55,
        "ultra" => 70,
        "persistent" => 85,
        _ => 16,
    };
    (context as i32 / 4).max(300) + base * tenths / 10
}

pub(super) fn remaining(account: &Account, mission: &Mission) -> Option<i64> {
    account
        .soft_token_budget
        .map(|budget| (budget - i64::from(mission.used_tokens(&account.alias))).max(0))
}

fn tier(tokens: i32) -> &'static str {
    match tokens {
        ..6000 => "Light",
        6000..18000 => "Medium",
        18000..40000 => "Heavy",
        _ => "VeryHeavy",
    }
}

fn grouped(value: i32) -> String {
    if value < 1000 {
        return value.to_string();
    }
    format!("{},{:03}", grouped(value / 1000), value % 1000)
}

pub(super) fn options<'a>(
    settings: &'a Settings,
    mission: &'a Mission,
    step: usize,
) -> Result<Vec<Choice<'a>>> {
    let task = &mission.tasks[step];
    let profile = settings.profile(&task.profile)?;
    let pinned = !task.pin.is_empty();
    let can_fallback = !pinned && mission.policy.fallback != "Off";
    let mut order = mission
        .order
        .iter()
        .filter(|alias| !pinned || *alias == &task.pin)
        .peekable();
    let Some(first) = order.peek() else {
        return Ok(Vec::new());
    };
    let first = settings.account(first)?;
    let mut choices = Vec::new();
    for alias in order {
        let account = settings.account(alias)?;
        if account.driver != first.driver && !mission.policy.allow_provider_change {
            continue;
        }
        if mission.limited.contains(alias) {
            if !can_fallback {
                break;
            }
            continue;
        }
        let (account_model, account_effort) = profile.selection(account);
        let model = if task.model.is_empty() {
            account_model
        } else {
            &task.model
        };
        let effort = if task.effort.is_empty() {
            account_effort
        } else {
            &task.effort
        };
        if !account.supports(model, effort) {
            if account.alias == first.alias {
                break;
            }
            continue;
        }
        let tokens = estimate(mission, step, effort);
        let budget_note = match (account.soft_token_budget, remaining(account, mission)) {
            (Some(budget), Some(left)) if i64::from(tokens) > left => format!(
                "Local soft budget warning: ~{} est. tokens exceeds {} remaining ({} / {})",
                grouped(tokens),
                account.alias,
                grouped(left as i32),
                grouped(budget as i32)
            ),
            _ => String::new(),
        };
        choices.push(Choice {
            account,
            model,
            effort,
            tokens,
            budget_note,
        });
        if !can_fallback {
            break;
        }
    }

    if let Some(primary) = choices.first().filter(|_| choices.len() > 1)
        && let Some(left) = remaining(primary.account, mission)
        && i64::from(primary.tokens) > left
    {
        let fits = |choice: &Choice<'_>| {
            remaining(choice.account, mission).is_none_or(|left| i64::from(choice.tokens) <= left)
        };
        if choices.iter().any(fits) {
            let note = format!(
                "Proactively routed from {} (~{} est. tokens > {} remaining local soft budget)",
                primary.account.alias,
                grouped(primary.tokens),
                grouped(left as i32)
            );
            choices.sort_by_key(|choice| !fits(choice));
            choices[0].budget_note = note;
        }
    }
    Ok(choices)
}

pub(super) fn mission_view(settings: &Settings, mission: &Mission) -> Result<Value> {
    let cross_provider = if mission.policy.allow_provider_change {
        "True"
    } else {
        "False"
    };
    let auto_route = if mission.policy.auto_route {
        "ON"
    } else {
        "OFF"
    };
    let mut summary = format!(
        "AutoRoute: {auto_route} | AutoExecute: {} | Fallback: {} | CrossProvider: {cross_provider}\nOrder: {}",
        mission.policy.auto_execute,
        mission.policy.fallback,
        mission.order.join(" -> ")
    );
    if !mission.limited.is_empty() {
        write!(summary, " | Limited: {}", mission.limited.join(", ")).unwrap();
    }
    if !mission.workspace_key.is_empty() {
        write!(summary, " | Workspace: {}", mission.workspace_key).unwrap();
    }
    summary.push('\n');
    if !mission.notes.trim().is_empty() {
        writeln!(summary, "Notes: {}", mission.notes.trim()).unwrap();
    }
    summary.push_str(
        "\n| # | State | Kind | Account | Model | Effort | Est. Tokens | Reason | Goal |\n",
    );
    summary.push_str("|---|---|---|---|---|---|---|---|---|---|\n");

    let mut tasks = Vec::with_capacity(mission.tasks.len());
    for (index, task) in mission.tasks.iter().enumerate() {
        let options = options(settings, mission, index)?;
        let primary = options.first();
        add_summary_row(&mut summary, index + 1, task, primary);
        tasks.push(json!({
            "step": index + 1,
            "state": task.state,
            "kind": task.kind,
            "profile": task.profile,
            "goal": task.goal,
            "reason": task.reason,
            "overrides": { "pin": task.pin, "model": task.model, "effort": task.effort },
            "primary": primary.map(|choice| choice.view(true)),
            "fallbacks": fallback_views(&options),
            "receipt": task.receipt,
            "handoff": task.handoff
        }));
    }

    let budgets = mission
        .order
        .iter()
        .map(|alias| {
            let account = settings.account(alias)?;
            Ok(json!({
                "account": alias,
                "limited": mission.limited.contains(alias),
                "softTokenBudget": account.soft_token_budget,
                "sessionEstimatedUsed": mission.used_tokens(alias),
                "remainingLocalBudget": remaining(account, mission)
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "summaryMarkdown": summary,
        "workspace": mission.workspace_key,
        "objective": mission.objective,
        "notes": mission.notes,
        "autoRoute": mission.policy.auto_route,
        "autoExecute": mission.policy.auto_execute,
        "order": mission.order,
        "fallback": mission.policy.fallback,
        "allowProviderChange": mission.policy.allow_provider_change,
        "limited": mission.limited,
        "accountBudgets": budgets,
        "tasks": tasks
    }))
}

fn add_summary_row(summary: &mut String, step: usize, task: &Task, primary: Option<&Choice<'_>>) {
    let (account, model, effort, tokens) = match primary {
        Some(choice) => (
            choice.account.alias.as_str(),
            choice.model,
            format!("{}={}", choice.account.option(), choice.effort),
            format!("~{} ({})", grouped(choice.tokens), tier(choice.tokens)),
        ),
        None => ("(none)", "(incompatible)", "-".into(), "-".into()),
    };
    let mut reason = task.reason.clone();
    if let Some(choice) = primary.filter(|choice| !choice.budget_note.is_empty()) {
        write!(reason, " [{}]", choice.budget_note).unwrap();
    }
    let kind = &task.kind;
    let state = &task.state;
    let goal = task.goal.replace('|', "/").replace(['\r', '\n'], " ");
    let reason = reason.replace('|', "/").replace(['\r', '\n'], " ");
    writeln!(summary, "| {step} | {state} | {kind} | {account} | {model} | {effort} | {tokens} | {reason} | {goal} |").unwrap();
}

fn fallback_views(options: &[Choice<'_>]) -> Vec<Value> {
    options
        .iter()
        .skip(1)
        .map(|choice| choice.view(false))
        .collect()
}

pub(super) fn dispatch(settings: &Settings, mission: &Mission, index: usize) -> Result<Value> {
    let step = index + 1;
    let task = &mission.tasks[index];
    let kind = &task.kind;
    ensure!(
        task.state == "Ready",
        "Step {step} is in state '{}'. Review it with the user and call router_override to set state='Ready', 'Done', or 'Skipped' first.",
        task.state
    );
    let options = options(settings, mission, index)?;
    let primary = options.first().with_context(|| format!(
        "No compatible authorized account for step {step} [{kind}]. Check account order, limits, pin, model and effort."
    ))?;
    let account = primary.account;
    let thread = if mission.thread_id.is_empty() {
        "<THREAD_ID>"
    } else {
        &mission.thread_id
    };
    Ok(json!({
        "finished": false,
        "workspace": mission.workspace_key,
        "step": step,
        "totalSteps": mission.tasks.len(),
        "kind": kind,
        "profile": task.profile,
        "goal": task.goal,
        "account": account.alias,
        "estimatedTokens": primary.tokens,
        "budgetTier": tier(primary.tokens),
        "budgetNote": primary.budget_note,
        "delegateTarget": primary.target(),
        "fallbacks": fallback_views(&options),
        "prompt": prompt(mission, index),
        "cliCommands": {
            "configure": format!("t3 thread configure {thread} --provider {} --model {} --option {}={} --json",
                account.instance, primary.model, account.option(), primary.effort),
            "send": format!(r"t3 thread send {thread} - --wait --json --output-schema schemas\handoff.json")
        }
    }))
}

fn prompt(mission: &Mission, index: usize) -> String {
    let task = &mission.tasks[index];
    let mut prompt = format!(
        "You are executing one step of a multi-task mission routed by T3 Model Router.\n\
         Stay strictly within the mission constraints and this task's scope.\n\n\
         ## Mission Objective\n{}\n",
        mission.objective.trim()
    );
    if !mission.notes.trim().is_empty() {
        writeln!(
            prompt,
            "\n## User Notes & Constraints\n{}",
            mission.notes.trim()
        )
        .unwrap();
    }
    let mut prior = mission
        .tasks
        .iter()
        .enumerate()
        .filter(|(i, task)| *i != index && (task.finished() || !task.handoff.trim().is_empty()))
        .peekable();
    if prior.peek().is_some() {
        prompt.push_str("\n## Context From Previous Tasks\n");
        for (i, task) in prior {
            let handoff = task.handoff.trim();
            let handoff = if handoff.is_empty() {
                "(no handoff note)"
            } else {
                handoff
            };
            writeln!(
                prompt,
                "{}. [{} | {}] {}\n   Handoff: {handoff}",
                i + 1,
                task.kind,
                task.state,
                task.goal.trim()
            )
            .unwrap();
        }
    }
    let mut upcoming = mission
        .tasks
        .iter()
        .enumerate()
        .skip(index + 1)
        .filter(|(_, task)| !task.finished())
        .peekable();
    if upcoming.peek().is_some() {
        prompt.push_str("\n## Upcoming Tasks (Leave For Later Steps)\n");
        for (i, task) in upcoming {
            writeln!(prompt, "{}. [{}] {}", i + 1, task.kind, task.goal.trim()).unwrap();
        }
    }
    writeln!(
        prompt,
        "\n## Current Task (Step {} of {})\nKind: {}\nGoal: {}",
        index + 1,
        mission.tasks.len(),
        task.kind,
        task.goal.trim()
    )
    .unwrap();
    prompt.push_str(
        "\n## Required Structured Output\n\
         Return JSON matching schemas\\handoff.json with:\n\
         - outcome: \"done\" if this step is complete, or \"blocked\" if user input, missing access, or an unresolved error prevents completion.\n\
         - handoff: concise factual context (<= 1200 chars) for the next task covering key findings, files changed, checks run, and any remaining caveats.\n"
    );
    prompt
}

pub(super) fn usage_limit(error: &str) -> bool {
    if error.trim().is_empty() || utf16_len(error) > 3000 {
        return false;
    }
    let headline = pattern!(
        r"(?i)\A(?:(?:codex|antigravity)(?: error)?:\s*)?(?:usage_limit_reached|usageLimitExceeded|rate_limit_exceeded|your workspace is out of credits|you(?:'ve|’ve| have) (?:hit|reached) your (?:\d+[- ]hour |daily |weekly |monthly )?(?:usage|token|rate) limit|(?:account |subscription |daily |weekly |monthly |5[- ]hour )?(?:usage|token|rate) limit (?:reached|exceeded)|(?:account|subscription|token) quota (?:exhausted|exceeded))(?:$|[.!:,](?:\s|$))"
    );
    let exclusions = pattern!(
        r"(?i)\b(?:permission|policy|unauthorized|unauthenticated|authentication|authorization|access denied|forbidden|disabled|suspended|api key|invalid token|billing|payment required|not signed in|login failed|insufficient_quota|401|402|403)\b"
    );
    headline.is_match(error.trim()) && !exclusions.is_match(error)
}
