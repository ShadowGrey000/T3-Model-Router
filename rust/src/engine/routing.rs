use super::domain::{Account, AccountRouting, EXPIRING, Mission, ORIGINAL_PROMPT, RoutingMode, Settings, Task, utf16_len};
use super::preset::Rules;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fmt::Write as _;

pub(super) struct Choice<'a> {
    pub account: &'a Account,
    pub model: &'a str,
    pub effort: &'a str,
    pub tokens: i32,
    pub baseline: i32,
    pub budget_note: String,
}

impl Choice<'_> {
    pub fn target(&self) -> Value {
        self.account.target(self.model, self.effort)
    }

    fn view(&self, primary: bool) -> Value {
        let mut view = json!({
            "account": self.account.alias,"priority":self.account.priority,"driver":self.account.driver,
            "model": self.model,
            "estimatedTokens": self.tokens,
            "budgetPercent":percent(self.tokens as f64,self.account.soft_token_budget),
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
    let context = if mission.routing_mode == RoutingMode::Prompt {
        utf16_len(&mission.objective)
    } else {
        utf16_len(&mission.objective)
            + utf16_len(&mission.notes)
            + utf16_len(&task.goal)
            + other_handoffs
            + 600
    };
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
        "ultra" | "ultrathink" => 70,
        "persistent" => 85,
        _ => 16,
    };
    (context as i32 / 4).max(300)
        + base * tenths / 10
        + mission.project.context(&task.goal, &task.kind)
}

pub(super) fn remaining(account: &Account, mission: &Mission) -> Option<i64> {
    account
        .soft_token_budget
        .map(|budget| (budget - i64::from(mission.used_tokens(&account.alias))).max(0))
}

fn percent(tokens: f64, budget: Option<i64>) -> Option<f64> {
    budget.map(|limit| (tokens * 10000.0 / limit as f64).round() / 100.0)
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

/// The accounts a task may use, in the order they are tried. Limits come later.
pub(super) fn ranked<'a>(
    settings: &'a Settings,
    mission: &Mission,
    task: &Task,
) -> Result<Vec<&'a Account>> {
    let rules = Rules::from(mission);
    let pinned = !task.pin.is_empty();
    let mut order: Vec<_> = mission
        .order
        .iter()
        .filter(|alias| {
            if pinned {
                *alias == &task.pin
            } else {
                !settings.local.excluded_accounts.iter().any(|e| e == *alias)
            }
        })
        .collect();
    let find = |alias: &String| settings.account(alias);
    if !pinned
        && rules.accounts == Some(AccountRouting::Custom)
        && let Some(list) = settings.local.class_order.get(&task.profile)
    {
        // The user's order for this class outranks the account priorities.
        let place = |alias: &str| list.iter().position(|a| a == alias).unwrap_or(usize::MAX);
        let mut accounts = order.into_iter().map(find).collect::<Result<Vec<_>>>()?;
        accounts.sort_by_key(|a| (place(&a.alias), a.priority));
        if !mission.policy.allow_provider_change
            && let Some(driver) = accounts.first().map(|a| a.driver.clone())
        {
            accounts.retain(|a| a.driver == driver);
        }
        accounts.retain(|account| mission.host_accepts(account));
        return Ok(accounts);
    }
    let chosen = task.ai_route.as_ref().map(|choice| &choice.account);
    let preferred = match rules.accounts {
        None => chosen.or_else(|| settings.local.preferred_accounts.get(&task.profile)),
        Some(AccountRouting::Ai) => chosen,
        Some(_) => None,
    };
    if !pinned
        && let Some(preferred) = preferred
        && let Some(i) = order.iter().position(|alias| *alias == preferred)
        && (mission.policy.allow_provider_change
            || find(order[i])?.driver == mission.anchor(settings)?.driver)
    {
        order[..=i].rotate_right(1);
    }
    // Keep the authorized provider anchored to the original order. AI and
    // profile preferences are tie breakers inside a tier, never above it.
    let mut accounts = order.into_iter().map(find).collect::<Result<Vec<_>>>()?;
    if !pinned && !mission.policy.allow_provider_change {
        let driver = &mission.anchor(settings)?.driver;
        accounts.retain(|a| a.driver == *driver);
    }
    // Quota that is about to reset unused goes first, but only between equals.
    let expiring = mission.extra.get(EXPIRING).filter(|_| chosen.is_none() && !pinned).map(crate::store::rows).unwrap_or_default();
    accounts.sort_by_key(|account| (account.priority, !expiring.iter().any(|alias| *alias == account.alias)));
    accounts.retain(|account| mission.host_accepts(account));
    Ok(accounts)
}

/// The model and effort a task runs on an account. The account may not support
/// them when the task names its own model or effort.
pub(super) fn resolve<'a>(
    settings: &'a Settings,
    mission: &'a Mission,
    task: &'a Task,
    account: &'a Account,
) -> Result<(&'a str, &'a str)> {
    let rules = Rules::from(mission);
    let class = settings.routed_profile(&task.profile, rules.fixed)?;
    let pinned = !task.pin.is_empty();
    let base = rules.pick(class, account);
    // The AI target is a preference, not a pin. Other accounts use their own
    // class pair after a confirmed limit or a local soft-budget switch.
    let ai = task
        .ai_route
        .as_ref()
        .filter(|a| a.account == account.alias && !rules.fixed);
    let mut shifted = false;
    let (account_model, account_effort) = match ai {
        Some(choice) if pinned || rules.accounts.is_none() => {
            (choice.model.as_str(), choice.effort.as_str())
        }
        // The AI decides only what is set to Auto. Its effort is for the final model.
        Some(choice) if rules.ai_effort() => {
            let model = if rules.ai_model() {
                choice.model.as_str()
            } else {
                rules.adjust(settings, account, base.0, base.1, false).0
            };
            shifted = true;
            (model, choice.effort.as_str())
        }
        Some(choice) if rules.ai_model() => (
            choice.model.as_str(),
            account.fit(&choice.model, base.1),
        ),
        Some(_) => base,
        None => base,
    };
    let model = if task.model.is_empty() {
        account_model
    } else {
        &task.model
    };
    let effort = if !task.model.is_empty()
        && task.effort.is_empty()
        && !account.supports(model, account_effort)
    {
        account
            .models
            .get(model)
            .and_then(|levels| levels.first())
            .map_or(account_effort, String::as_str)
    } else if task.effort.is_empty() {
        account_effort
    } else {
        &task.effort
    };
    // Script pins returned to the AI already contain the adjusted target.
    if !account.supports(model, effort)
        || !task.effort.is_empty()
        || shifted
        || pinned && task.ai_route.is_some()
    {
        return Ok((model, effort));
    }
    Ok(rules.adjust(settings, account, model, effort, !task.model.is_empty()))
}

pub(super) fn options<'a>(
    settings: &'a Settings,
    mission: &'a Mission,
    step: usize,
) -> Result<Vec<Choice<'a>>> {
    options_without(settings, mission, step, &mission.limited)
}

/// The usable accounts for a task, leaving out the ones in `limited`.
fn options_without<'a>(
    settings: &'a Settings,
    mission: &'a Mission,
    step: usize,
    limited: &[String],
) -> Result<Vec<Choice<'a>>> {
    let task = &mission.tasks[step];
    let can_fallback = task.pin.is_empty() && mission.policy.fallback != "Off";
    let mut choices = Vec::new();
    for (position, account) in ranked(settings, mission, task)?.into_iter().enumerate() {
        let alias = &account.alias;
        if limited.contains(alias) {
            if !can_fallback {
                break;
            }
            continue;
        }
        let (model, effort) = resolve(settings, mission, task, account)?;
        if !account.supports(model, effort) || !mission.host_supports(account, model) {
            if !can_fallback || (position == 0 && (!task.model.is_empty() || !task.effort.is_empty())) {
                break;
            }
            continue;
        }
        let baseline = estimate(mission, step, effort);
        let samples = mission
            .calibration
            .get(&format!("{}:{}", task.kind, model))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let factor = (2.0 + samples.iter().map(|n| n.clamp(0.25, 4.0)).sum::<f64>())
            / (2 + samples.len()) as f64;
        let tokens = (baseline as f64 * factor).round() as i32;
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
            baseline,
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
    writeln!(
        summary,
        "Routing: {:?}{}{}",
        mission.routing_mode,
        if mission.extra.get("AiRouting") == Some(&Value::Bool(true)) {
            " · AI"
        } else {
            ""
        },
        if mission.scripted {
            " (ordered script)"
        } else {
            ""
        }
    )
    .unwrap();
    if mission.model_preset != super::ModelPreset::Default {
        writeln!(summary, "Model preset: {}", mission.model_preset.label()).unwrap();
    }
    if let Some(preset) = mission.effort_preset.filter(|p| *p != super::EffortPreset::Default) {
        writeln!(summary, "Effort preset: {}", preset.label()).unwrap();
    }
    if mission.fixed_model {
        summary.push_str("Model routing: OFF (one model per account)\n");
    }
    summary.push_str(
        "\n| # | State | Kind | Account | Model | Effort | Est. Tokens | Reason | Goal |\n",
    );
    summary.push_str("|---|---|---|---|---|---|---|---|---|\n");

    let mut tasks = Vec::with_capacity(mission.tasks.len());
    for (index, task) in mission.tasks.iter().enumerate() {
        let mut options = options(settings, mission, index)?;
        if task.state != "Ready"
            && let Some(n) = task.extra.get("EstimatedTokens").and_then(Value::as_i64)
            && let Some(primary) = options.first_mut()
            && let Ok(tokens) = i32::try_from(n)
        {
            primary.tokens = tokens;
            primary.budget_note.clear();
        }
        let primary = options.first();
        add_summary_row(&mut summary, index + 1, task, primary);
        tasks.push(json!({
            "step": index + 1,
            "state": task.state,
            "kind": task.kind,
            "profile": task.profile,
            "goal": task.goal,
            "reason": task.reason,
            "aiRoute":task.ai_route,
            "overrides": { "pin": task.pin, "model": task.model, "effort": task.effort },
            "primary": primary.map(|choice| choice.view(true)),
            "fallbacks": fallback_views(&options),
            "estimatedAtCompletion":task.extra.get("EstimatedTokens"),
            "reportedTokens":task.extra.get("ReportedTokens"),
            "ranOn":task.extra.get("RanOn"),
            "receipt": task.receipt,
            "handoff": task.handoff
        }));
    }

    let budgets = mission
        .order
        .iter()
        .map(|alias| {
            let account = settings.account(alias)?;
            let pending=tasks.iter().filter(|t|t["state"]=="Ready" && t["primary"]["account"]==*alias);
            let count=pending.clone().count();
            let total:i64=pending.filter_map(|t|t["primary"]["estimatedTokens"].as_i64()).sum();
            let avg=total as f64/count.max(1) as f64;
            let share=percent(avg,account.soft_token_budget);
            if count>0 {
                let label=share.map(|v|format!("{v:.2}% of local budget per task")).unwrap_or_else(||"account limit unknown".into());
                writeln!(summary,"\n{alias} — {count} ready, ~{total} tokens, ~{avg:.0} average ({label})").unwrap();
            }
            Ok(json!({
                "pendingTasks":count,"pendingTokens":total,"averageTaskTokens":avg.round() as i64,
                "averageTaskPercent":share,"pendingPercent":percent(total as f64,account.soft_token_budget),
                "account": alias,
                "priority": account.priority,
                "limited": mission.limited.contains(alias),
                "softTokenBudget": account.soft_token_budget,
                "sessionEstimatedUsed": mission.used_tokens(alias),
                "remainingLocalBudget": remaining(account, mission)
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "projectAnalysis":{"files":mission.project.files,"bytes":mission.project.bytes,"partial":mission.project.partial,"reportedSamples":mission.calibration.values().map(Vec::len).sum::<usize>()},
        "summaryMarkdown": summary,
        "workspace": mission.workspace_key,
        "routingMode": mission.routing_mode,
        "modelPreset": mission.model_preset,
        "accountRouting": mission.account_routing,
        "modelRouting": !mission.fixed_model,
        "plannedAt": mission.extra.get("PlannedAt"),
        "aiRouting": mission.extra.get("AiRouting") == Some(&Value::Bool(true)),
        "scripted": mission.scripted,
        "missionProfile": mission.extra.get("MissionProfile"),
        "objective": mission.objective,
        "originalPrompt": mission.extra.get(ORIGINAL_PROMPT),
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
            choice.account.choice(choice.effort).map_or_else(
                || "Provider default".into(),
                |(id, value)| format!("{id}={value}"),
            ),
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

/// The reply while every account of a task is out of quota and the user asked to
/// keep trying. None when the task has another problem, such as a wrong model.
pub(super) fn waiting(settings: &Settings, mission: &Mission, index: usize) -> Result<Option<Value>> {
    let local = &settings.local;
    if !local.rotation_loop || mission.policy.fallback == "Off" || !mission.tasks[index].pin.is_empty() {
        return Ok(None);
    }
    if options_without(settings, mission, index, &[])?.is_empty() {
        return Ok(None);
    }
    let seconds = local.rotation_check_seconds.clamp(5, 3600);
    Ok(Some(json!({
        "action": "wait_and_retry",
        "finished": false,
        "step": index + 1,
        "limited": mission.limited,
        "rotationLoop": true,
        "retryAfterSeconds": seconds,
        "message": format!("Every account for this step has reached its limit. Wait {seconds} seconds, then call router_next_dispatch again.")
    })))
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
    if options.is_empty()
        && let Some(wait) = waiting(settings, mission, index)?
    {
        return Ok(wait);
    }
    let primary = options.first().with_context(|| format!(
        "No compatible authorized account for step {step} [{kind}]. Check account order, limits, pin, model and effort. Limited accounts: {:?}", mission.limited
    ))?;
    let account = primary.account;
    let thread = if mission.thread_id.is_empty() {
        "<THREAD_ID>"
    } else {
        &mission.thread_id
    };
    Ok(json!({
        "finished": false,
        "aiRoute":task.ai_route,
        "routingMode": mission.routing_mode,
        "modelPreset": mission.model_preset,
        "effortPreset": mission.effort_preset,
        "scripted": mission.scripted,
        "workspace": mission.workspace_key,
        "step": step,
        "totalSteps": mission.tasks.len(),
        "kind": kind,
        "profile": task.profile,
        "goal": task.goal,
        "account": account.alias,"priority":account.priority,"driver":account.driver,
        "estimatedTokens": primary.tokens,
        "budgetPercent":percent(primary.tokens as f64,account.soft_token_budget),
        "budgetTier": tier(primary.tokens),
        "budgetNote": primary.budget_note,
        "delegateTarget": primary.target(),
        "fallbacks": fallback_views(&options),
        "prompt": prompt(mission, index, super::escalation(settings, mission, index).is_some()),
        "cliCommands": {
            "configure": format!("t3 thread configure {thread} --provider {} --model {}{} --json",
                account.instance, primary.model, account.choice(primary.effort).map_or_else(String::new, |(id, value)| format!(" --option {id}={value}"))),
            "send": if mission.routing_mode == RoutingMode::Prompt {
                format!("t3 thread send {thread} - --wait --json")
            } else {
                format!(r"t3 thread send {thread} - --wait --json --output-schema schemas\handoff.json")
            }
        }
    }))
}

/// What a check may answer while the router can still send the work back.
const CHECK_FAILED: &str = "- Use outcome \"failed\" instead when this check ran and found problems in the earlier changes. Do not fix them. Name each problem and its evidence in the handoff.\n";

fn prompt(mission: &Mission, index: usize, can_fail: bool) -> String {
    if mission.routing_mode == RoutingMode::Prompt {
        return mission.objective.clone();
    }
    let task = &mission.tasks[index];
    let mut prompt = format!(
        "Follow the original request and its restrictions. Work only on the current task.\n\n\
         ## Mission Objective\n{}\n",
        mission.objective.trim()
    );
    if let Some(original) = mission.extra.get(ORIGINAL_PROMPT).and_then(Value::as_str) {
        writeln!(
            prompt,
            "\n## The User's Own Words\n{}\n(This decides wherever the objective above differs.)",
            original.trim()
        )
        .unwrap();
    }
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
         - outcome: \"done\" if this step is complete, or \"blocked\" if user input, missing access, or an unresolved error prevents completion.\n",
    );
    if can_fail {
        prompt.push_str(CHECK_FAILED);
    }
    prompt.push_str(
        "- handoff: concise factual context (<= 1200 chars) for the next task covering key findings, files changed, checks run, and any remaining caveats.\n"
    );
    prompt
}

pub(crate) fn usage_limit(error: &str) -> bool {
    if error.trim().is_empty() || utf16_len(error) > 3000 {
        return false;
    }
    let headline = pattern!(
        r"(?i)\A(?:(?:codex|antigravity|claude)(?: error)?:\s*)?(?:usage_limit_reached|usageLimitExceeded|rate_limit_exceeded|your workspace is out of credits|you(?:'ve|’ve| have) (?:hit|reached) your (?:\d+[- ]hour |daily |weekly |monthly )?(?:usage|token|rate) limit|you(?:'ve|’ve| have) (?:hit|reached) your (?:(?:\d+[- ]hour|session|weekly) )?limit|you(?:'re|’re| are) out of extra usage|claude (?:ai )?usage limit reached|you have reached your antigravity quota for this period|(?:account |subscription |daily |weekly |monthly |5[- ]hour )?(?:usage|token|rate) limit (?:reached|exceeded)|(?:account|subscription|token) quota (?:exhausted|exceeded))(?:$|[.!:,](?:\s|$)|\s·\sresets\s)"
    );
    let exclusions = pattern!(
        r"(?i)\b(?:permission|policy|unauthorized|unauthenticated|authentication|authorization|access denied|forbidden|disabled|suspended|api key|invalid token|billing|payment required|not signed in|login failed|insufficient_quota|401|402|403)\b"
    );
    headline.is_match(error.trim()) && !exclusions.is_match(error)
}
