//! Pure routing and MCP operations. The caller owns workspace normalization, locks and persistence.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

macro_rules! pattern {
    ($expression:expr) => {{
        static PATTERN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new($expression).expect("valid static routing pattern")
        });
        &*PATTERN
    }};
}

mod domain;
mod planner;
mod routing;
#[cfg(test)]
mod tests;

use domain::{Mission, Policy, Settings, truncate_utf16, utf16_len, valid_workspace_key};
use planner::Planner;
use routing::{dispatch, mission_view, options, remaining, usage_limit};

/// Validate compatibility and structure of the shared bindings and routing policy.
pub fn validate(bindings: &Value, routes: &Value) -> Result<()> {
    Settings::parse(bindings, routes).map(|_| ())
}

/// Execute a tool call. Update supplied documents only when the operation succeeds.
pub fn call(
    name: &str,
    args: &Value,
    bindings: &mut Value,
    routes: &Value,
    mission: &mut Value,
) -> Result<Value> {
    ensure!(
        args.is_object() || args.is_null(),
        "Tool arguments must be an object."
    );
    let args = Args(args);
    let mut settings = Settings::parse(bindings, routes)?;
    match name {
        "router_accounts" => return Ok(accounts_view(&settings)),
        "router_mode" => {
            let patch = PolicyPatch::parse(&args)?;
            let overrides = args.get("profileOverrides");
            if patch.changed() || overrides.is_some() {
                let mut candidate = bindings.clone();
                if let Some(changes) = overrides {
                    patch_overrides(&settings, &mut candidate, changes)?;
                }
                let (order, policy) = patch.apply(
                    settings.local.account_order.clone(),
                    settings.local.policy.clone(),
                );
                let updated =
                    update_bindings(&candidate, routes, &order, &policy, patch.budgets.as_ref())?;
                settings = updated.0;
                *bindings = updated.1;
            }
            return Ok(mode_view(&settings));
        }
        "router_plan"
        | "router_show"
        | "router_override"
        | "router_task_edit"
        | "router_policy"
        | "router_next_dispatch"
        | "router_record_result" => {}
        _ => bail!("Unknown tool: {name}"),
    }

    let workspace = args.string("workspace")?.unwrap_or_default();
    ensure!(valid_workspace_key(workspace), "Invalid workspace key.");
    if name == "router_plan" {
        let objective = args.required("mission")?;
        Mission::check_workspace(mission, workspace)?;
        let preserve = args.boolean("preservePolicy")?.unwrap_or(true);
        let mut planned =
            Planner::new(&settings)?.split(objective.to_owned(), workspace.to_owned())?;
        if !mission.is_null() && preserve {
            planned.preserve_policy(Mission::parse(mission, &settings, workspace)?);
        }
        if let Some(notes) = args.string("notes")? {
            planned.notes = notes.to_owned();
        }
        return save_mission(&settings, &planned, mission, None);
    }

    if name == "router_policy" {
        return mission_policy(&args, &settings, bindings, routes, mission, workspace);
    }

    ensure!(
        !mission.is_null(),
        "No saved mission found for this workspace. Call router_plan first."
    );
    let mut saved = Mission::parse(mission, &settings, workspace)?;
    match name {
        "router_show" => mission_view(&settings, &saved),
        "router_override" => {
            override_task(&args, &mut saved)?;
            save_mission(&settings, &saved, mission, None)
        }
        "router_task_edit" => {
            edit_tasks(&args, &settings, &mut saved)?;
            save_mission(&settings, &saved, mission, None)
        }
        "router_next_dispatch" => {
            let next = match args.int("step")? {
                Some(step) => Some(step_index(step, saved.tasks.len(), "Step")?),
                None => saved.next(),
            };
            match next {
                Some(index) => dispatch(&settings, &saved, index),
                None => Ok(json!({
                    "finished": true,
                    "message": "All tasks in this mission are already finished."
                })),
            }
        }
        "router_record_result" => {
            let result = record_result(&args, &settings, &mut saved)?;
            save_mission(&settings, &saved, mission, Some(result))
        }
        _ => unreachable!("tool name was checked"),
    }
}

struct Args<'a>(&'a Value);

impl<'a> Args<'a> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    fn string(&self, key: &str) -> Result<Option<&'a str>> {
        self.get(key)
            .map(|value| {
                value
                    .as_str()
                    .with_context(|| format!("Parameter '{key}' must be a string."))
            })
            .transpose()
    }

    fn required(&self, key: &str) -> Result<&'a str> {
        self.string(key)?
            .filter(|value| !value.trim().is_empty())
            .with_context(|| format!("Missing '{key}'."))
    }

    fn boolean(&self, key: &str) -> Result<Option<bool>> {
        self.get(key)
            .map(|value| {
                value
                    .as_bool()
                    .or_else(
                        || match value.as_str()?.trim().to_ascii_lowercase().as_str() {
                            "true" => Some(true),
                            "false" => Some(false),
                            _ => None,
                        },
                    )
                    .with_context(|| format!("Parameter '{key}' must be a boolean."))
            })
            .transpose()
    }

    fn int(&self, key: &str) -> Result<Option<i32>> {
        self.get(key)
            .map(|value| {
                integer(value).with_context(|| format!("Parameter '{key}' must be an integer."))
            })
            .transpose()
    }

    fn step(&self, key: &str) -> Result<i32> {
        self.int(key)?.with_context(|| format!("Missing '{key}'."))
    }

    fn order(&self) -> Result<Option<Vec<String>>> {
        let Some(value) = self.get("order") else {
            return Ok(None);
        };
        let items = value
            .as_array()
            .context("Parameter 'order' must be an array of strings.")?;
        let mut order = Vec::new();
        for item in items.iter().filter(|item| !item.is_null()) {
            let alias = item
                .as_str()
                .context("Parameter 'order' must be an array of strings.")?
                .trim();
            if !alias.is_empty() {
                order.push(alias.to_owned());
            }
        }
        Ok(Some(order))
    }

    fn budgets(&self) -> Result<Option<Budgets>> {
        let Some(value) = self.get("softTokenBudgets") else {
            return Ok(None);
        };
        let items = value.as_object().context(
            "Parameter 'softTokenBudgets' must be an object mapping account alias to integer token budget or null."
        )?;
        let mut seen = HashSet::new();
        let mut budgets = Budgets::new();
        for (alias, value) in items {
            ensure!(
                seen.insert(alias.to_ascii_lowercase()),
                "Duplicate SoftTokenBudget alias."
            );
            let is_unlimited = value.is_null()
                || value.as_i64() == Some(0)
                || value.as_str().is_some_and(|text| {
                    text.is_empty()
                        || text == "0"
                        || text.eq_ignore_ascii_case("unlimited")
                        || text.eq_ignore_ascii_case("null")
                });
            let budget = if is_unlimited {
                None
            } else {
                Some(integer(value).with_context(|| {
                    format!("SoftTokenBudget for '{alias}' must be an integer or null.")
                })?)
            };
            budgets.insert(alias.clone(), budget);
        }
        Ok(Some(budgets))
    }
}

type Budgets = BTreeMap<String, Option<i32>>;

fn integer(value: &Value) -> Option<i32> {
    value
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .or_else(|| value.as_str()?.trim().parse().ok())
}

struct PolicyPatch<'a> {
    order: Option<Vec<String>>,
    fallback: Option<&'a str>,
    allow_provider_change: Option<bool>,
    auto_route: Option<bool>,
    auto_execute: Option<&'a str>,
    budgets: Option<Budgets>,
}

impl<'a> PolicyPatch<'a> {
    fn parse(args: &Args<'a>) -> Result<Self> {
        Ok(Self {
            order: args.order()?,
            fallback: args.string("fallback")?,
            allow_provider_change: args.boolean("allowProviderChange")?,
            auto_route: args.boolean("autoRoute")?,
            auto_execute: args.string("autoExecute")?,
            budgets: args.budgets()?,
        })
    }

    fn changed(&self) -> bool {
        self.order.is_some()
            || self.fallback.is_some()
            || self.allow_provider_change.is_some()
            || self.auto_route.is_some()
            || self.auto_execute.is_some()
            || self.budgets.is_some()
    }

    fn apply(&self, order: Vec<String>, mut policy: Policy) -> (Vec<String>, Policy) {
        if let Some(fallback) = self.fallback {
            policy.fallback = fallback.to_owned();
        }
        if let Some(allow) = self.allow_provider_change {
            policy.allow_provider_change = allow;
        }
        if let Some(auto_route) = self.auto_route {
            policy.auto_route = auto_route;
        }
        if let Some(auto_execute) = self.auto_execute {
            policy.auto_execute = auto_execute.to_owned();
        }
        (self.order.clone().unwrap_or(order), policy)
    }
}

/// Update one entry without disturbing the other profiles or legacy account fields.
pub fn set_profile_override(account: &mut Value, profile: &str, choice: Option<(&str, &str)>) {
    if let Some((model, effort)) = choice {
        account["ProfileOverrides"][profile] = json!({"Model":model,"Effort":effort});
    } else if let Some(map) = account
        .get_mut("ProfileOverrides")
        .and_then(Value::as_object_mut)
    {
        map.remove(profile);
        if map.is_empty() {
            account.as_object_mut().unwrap().remove("ProfileOverrides");
        }
    }
}

fn patch_overrides(settings: &Settings, candidate: &mut Value, changes: &Value) -> Result<()> {
    for (alias, profiles) in changes
        .as_object()
        .context("Expected a map of account aliases")?
    {
        let account = candidate["Accounts"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| a["Alias"] == alias.as_str())
            .with_context(|| format!("Unknown account: {alias}"))?;
        for (profile, entry) in profiles
            .as_object()
            .context("Expected a map of profile names")?
        {
            settings.profile(profile)?;
            let choice = if entry.is_null() {
                None
            } else {
                let fields = entry
                    .as_object()
                    .context("Expected model and effort, or null to reset")?;
                ensure!(
                    fields.len() == 2,
                    "Each override must contain only model and effort"
                );
                Some((
                    entry["model"].as_str().context("Missing model")?,
                    entry["effort"].as_str().context("Missing effort")?,
                ))
            };
            set_profile_override(account, profile, choice);
        }
    }
    Ok(())
}

fn update_bindings(
    source: &Value,
    routes: &Value,
    order: &[String],
    policy: &Policy,
    budgets: Option<&Budgets>,
) -> Result<(Settings, Value)> {
    let mut value = source.clone();
    value["AccountOrder"] = json!(order);
    value["Fallback"] = json!(policy.fallback);
    value["AllowProviderChange"] = json!(policy.allow_provider_change);
    value["AutoRoute"] = json!(policy.auto_route);
    if !policy.auto_execute.is_empty() {
        value["AutoExecute"] = json!(policy.auto_execute);
    }
    if let Some(budgets) = budgets {
        let accounts = value["Accounts"]
            .as_array_mut()
            .expect("validated account array");
        for (alias, budget) in budgets {
            let account = accounts
                .iter_mut()
                .find(|account| account["Alias"].as_str() == Some(alias))
                .with_context(|| format!("Unknown account alias for SoftTokenBudget: {alias}"))?;
            account["SoftTokenBudget"] = json!(budget);
        }
    }
    let settings = Settings::parse(&value, routes)?;
    value["AutoExecute"] = json!(settings.local.policy.auto_execute);
    Ok((settings, value))
}

fn mode_view(settings: &Settings) -> Value {
    let local = &settings.local;
    let budgets: BTreeMap<_, _> = local
        .accounts
        .iter()
        .map(|account| (&account.alias, account.soft_token_budget))
        .collect();
    json!({
        "autoRoute": local.policy.auto_route,
        "autoExecute": local.policy.auto_execute,
        "fallback": local.policy.fallback,
        "allowProviderChange": local.policy.allow_provider_change,
        "order": local.account_order,
        "softTokenBudgets": budgets,
        "profileOverrides":local.accounts.iter().filter(|a|!a.profile_overrides.is_empty())
            .map(|a|(&a.alias,&a.profile_overrides)).collect::<BTreeMap<_,_>>(),
        "note": "SoftTokenBudget values are optional local heuristics (null = unlimited). T3 Code does not expose live provider quota balances; reactive fallback triggers on confirmed provider limit errors."
    })
}

fn accounts_view(settings: &Settings) -> Value {
    let local = &settings.local;
    let accounts: Vec<_> = local
        .accounts
        .iter()
        .map(|account| {
            json!({
                "alias": account.alias,
                "label": account.label,
                "driver": account.driver,
                "instance": account.instance,
                "option": account.option(),
                "softTokenBudget": account.soft_token_budget,
                "profileOverrides": account.profile_overrides,
                "models": account.models
            })
        })
        .collect();
    json!({
        "projectId": local.project_id,
        "workspace": local.workspace,
        "defaultAutoRoute": local.policy.auto_route,
        "defaultAutoExecute": local.policy.auto_execute,
        "defaultOrder": local.account_order,
        "defaultFallback": local.policy.fallback,
        "defaultAllowProviderChange": local.policy.allow_provider_change,
        "profiles": settings.routes.profiles,
        "accounts": accounts
    })
}

fn save_mission(
    settings: &Settings,
    saved: &Mission,
    mission: &mut Value,
    result: Option<Value>,
) -> Result<Value> {
    saved.validate(settings)?;
    let result = match result {
        Some(result) => result,
        None => mission_view(settings, saved)?,
    };
    *mission = serde_json::to_value(saved)?;
    Ok(result)
}

fn mission_policy(
    args: &Args<'_>,
    settings: &Settings,
    bindings: &mut Value,
    routes: &Value,
    mission: &mut Value,
    workspace: &str,
) -> Result<Value> {
    let patch = PolicyPatch::parse(args)?;
    let save_default = args
        .boolean("saveAsDefault")?
        .unwrap_or(patch.budgets.is_some());
    let reset = args.boolean("resetTokens")?.unwrap_or(false);
    let clear = args.boolean("clearLimited")?.unwrap_or(false);
    let limit = args
        .string("markLimited")?
        .filter(|alias| !alias.is_empty());
    let notes = args.string("notes")?;
    if mission.is_null() {
        ensure!(
            save_default,
            "No saved mission found for this workspace. Call router_plan first, or pass saveAsDefault=true (or use router_mode)."
        );
        let (order, policy) = patch.apply(
            settings.local.account_order.clone(),
            settings.local.policy.clone(),
        );
        let (new_settings, new_bindings) =
            update_bindings(bindings, routes, &order, &policy, patch.budgets.as_ref())?;
        *bindings = new_bindings;
        return Ok(mode_view(&new_settings));
    }

    let mut saved = Mission::parse(mission, settings, workspace)?;
    (saved.order, saved.policy) = patch.apply(saved.order, saved.policy);
    if saved.policy.auto_execute.is_empty() {
        saved
            .policy
            .auto_execute
            .clone_from(&settings.local.policy.auto_execute);
    }
    if reset {
        saved.session_tokens.clear();
    }
    if clear {
        saved.limited.clear();
    }
    if let Some(alias) = limit {
        settings.account(alias)?;
        if !saved.limited.iter().any(|entry| entry == alias) {
            saved.limited.push(alias.to_owned());
        }
    }
    if let Some(notes) = notes {
        saved.notes = notes.to_owned();
    }

    if save_default {
        let (new_settings, new_bindings) = update_bindings(
            bindings,
            routes,
            &saved.order,
            &saved.policy,
            patch.budgets.as_ref(),
        )?;
        let result = save_mission(&new_settings, &saved, mission, None)?;
        *bindings = new_bindings;
        Ok(result)
    } else {
        save_mission(settings, &saved, mission, None)
    }
}

fn step_index(step: i32, max: usize, label: &str) -> Result<usize> {
    ensure!(
        step > 0 && step as usize <= max,
        "{label} must be between 1 and {max}."
    );
    Ok(step as usize - 1)
}

fn override_task(args: &Args<'_>, mission: &mut Mission) -> Result<()> {
    let index = step_index(args.step("step")?, mission.tasks.len(), "Step")?;
    let task = &mut mission.tasks[index];
    for (key, field) in [
        ("goal", &mut task.goal),
        ("kind", &mut task.kind),
        ("profile", &mut task.profile),
        ("pin", &mut task.pin),
        ("model", &mut task.model),
        ("effort", &mut task.effort),
        ("state", &mut task.state),
    ] {
        if let Some(value) = args.string(key)? {
            let is_override = matches!(key, "pin" | "model" | "effort");
            let value = if is_override && (value.eq_ignore_ascii_case("auto") || value == "-") {
                ""
            } else {
                value
            };
            *field = value.to_owned();
        }
    }
    Ok(())
}

fn edit_tasks(args: &Args<'_>, settings: &Settings, mission: &mut Mission) -> Result<()> {
    let len = mission.tasks.len();
    match args
        .string("action")?
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "add" => {
            let goal = args.required("goal")?.to_owned();
            let at = match args.int("step")? {
                Some(step) => step_index(step, len + 1, "Insert step")?,
                None => len,
            };
            let task = Planner::new(settings)?.manual(goal, args.string("kind")?)?;
            mission.tasks.insert(at, task);
        }
        "remove" => {
            ensure!(len > 1, "A mission must keep at least one task.");
            let index = step_index(args.step("step")?, len, "Step")?;
            mission.tasks.remove(index);
        }
        "move" => {
            let from = step_index(args.step("step")?, len, "Step")?;
            let to = step_index(args.step("toStep")?, len, "toStep")?;
            let task = mission.tasks.remove(from);
            mission.tasks.insert(to, task);
        }
        _ => bail!("Action must be 'add', 'remove', or 'move'."),
    }
    Ok(())
}

fn record_result(args: &Args<'_>, settings: &Settings, mission: &mut Mission) -> Result<Value> {
    let index = step_index(args.step("step")?, mission.tasks.len(), "Step")?;
    let step = index + 1;
    let outcome = args
        .string("outcome")?
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(outcome.as_str(), "done" | "blocked" | "limit" | "error"),
        "Outcome must be 'done', 'blocked', 'limit', or 'error'."
    );
    let alias = args.required("account")?;
    let account = settings.account(alias)?;
    let handoff = args.string("handoff")?.unwrap_or_default();
    let run_id = args.string("runId")?.unwrap_or_default();
    let provided_tokens = args.int("tokensUsed")?;
    let task = &mission.tasks[index];
    ensure!(
        task.state == "Ready",
        "Step {step} is in state '{}'. Set it to Ready before recording another result.",
        task.state
    );
    let estimated = options(settings, mission, index)?.into_iter()
        .find(|choice| choice.account.alias == alias)
        .with_context(|| format!("Account '{alias}' is not an eligible route for step {step}. Check order, limits, pin, model and effort."))?
        .tokens;

    let receipt_prefix = if run_id.is_empty() {
        alias.to_owned()
    } else {
        format!("{alias} / {run_id}")
    };
    if outcome == "limit" {
        ensure!(
            usage_limit(handoff),
            "Error text does not match a confirmed provider usage limit. Record as outcome='error' and stop instead of switching accounts."
        );
        mission.tasks[index].attempted = true;
        mission.tasks[index].receipt = clip(&format!("{receipt_prefix} / usage limit"), 500);
        mission.limited.push(alias.to_owned());
        return limit_result(settings, mission, index, alias);
    }

    let tokens = provided_tokens
        .filter(|tokens| *tokens > 0)
        .unwrap_or(estimated);
    let task = &mut mission.tasks[index];
    task.attempted = true;
    task.handoff = clip(handoff, 1200);
    task.receipt = clip(&format!("{receipt_prefix} / {outcome}"), 500);
    task.state = if outcome == "done" { "Done" } else { "Review" }.into();
    if outcome != "error" {
        mission.record_tokens(alias, tokens);
    }
    if outcome != "done" {
        let message = if outcome == "blocked" {
            format!("Step {step} reported blocked. Marked Review; ask the user before continuing.")
        } else {
            format!(
                "Step {step} failed without a confirmed usage limit. Marked Review; do NOT auto-retry or switch accounts."
            )
        };
        return Ok(
            json!({ "action": "stop", "step": step, "state": "Review", "message": message }),
        );
    }

    let next = mission.next().map(|i| i + 1);
    let (action, message) = match next {
        Some(next) => (
            "continue",
            format!("Step {step} completed. Call router_next_dispatch for step {next}."),
        ),
        None => (
            "mission_complete",
            format!("Step {step} completed. All mission tasks are finished."),
        ),
    };
    Ok(json!({
        "action": action,
        "step": step,
        "nextStep": next,
        "recordedTokens": tokens,
        "remainingLocalBudget": remaining(account, mission),
        "message": message
    }))
}

fn limit_result(
    settings: &Settings,
    mission: &Mission,
    index: usize,
    alias: &str,
) -> Result<Value> {
    let step = index + 1;
    let options = options(settings, mission, index)?;
    if let Some(next) = options.first() {
        let next_alias = &next.account.alias;
        let model = next.model;
        let effort = next.effort;
        let (action, message) = if mission.policy.fallback == "Ask" {
            (
                "ask_user",
                format!(
                    "Account '{alias}' hit its usage limit. Ask the user for approval before retrying step {step} on '{next_alias}' ({model}, {effort})."
                ),
            )
        } else {
            (
                "retry_with_fallback",
                format!(
                    "Account '{alias}' hit its usage limit. Automatic fallback selected '{next_alias}' ({model}, {effort}). Retry step {step} using nextTarget."
                ),
            )
        };
        return Ok(json!({
            "action": action,
            "step": step,
            "limitedAccount": alias,
            "limited": mission.limited,
            "nextAccount": next_alias,
            "nextTarget": next.target(),
            "budgetNote": next.budget_note,
            "message": message
        }));
    }

    let pin = &mission.tasks[index].pin;
    let reason = if mission.policy.fallback == "Off" {
        "Fallback is Off.".into()
    } else if !pin.is_empty() {
        format!("Task is pinned to '{pin}'.")
    } else {
        "No compatible remaining account in AccountOrder.".into()
    };
    Ok(json!({
        "action": "stop",
        "step": step,
        "limitedAccount": alias,
        "limited": mission.limited,
        "message": format!("Account '{alias}' reached its usage limit. {reason}")
    }))
}

fn clip(text: &str, max: usize) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean = normalized.trim();
    if utf16_len(clean) <= max {
        clean.to_owned()
    } else {
        format!("{}...", truncate_utf16(clean, max - 3))
    }
}
