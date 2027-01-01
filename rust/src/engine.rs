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

mod ai;
pub(crate) use ai::decision_schema;
mod assist;
pub use assist::{Favor, Style, enhance_instruction};
mod domain;
mod flow;
mod languages;
pub use flow::{AiParts, Flow, FlowRun, FlowTask, flow};
mod planner;
pub use planner::{StepPrompt, step_prompts};
mod preset;
pub use preset::{EffortPreset, ModelPreset, class_choices, nearest_effort, preset_preview, preset_table, split_presets, split_routing};
pub use domain::{AccountRouting, default_model, provider_family};
pub(crate) use domain::model_id;
mod routing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod newer_tests;
mod thinking;

use domain::{
    Mission, OWN_POLICY, Policy, RoutingMode, Settings, truncate_utf16, utf16_len, valid_workspace_key,
};
use planner::Planner;
pub(crate) use routing::usage_limit;
use routing::{dispatch, mission_view, options, remaining};

/// On and off settings that router_mode reads and changes by name, with the key
/// they are saved under and the value they have until the user decides.
const SWITCHES: [(&str, &str, bool); 5] = [
    ("learnFromResults", "LearnFromResults", true),
    ("escalateOnFailure", "EscalateOnFailure", false),
    ("parallelReadOnly", "ParallelReadOnly", false),
    ("askAiWhenUnsure", "AskAiWhenUnsure", false),
    ("useExpiringQuota", "UseExpiringQuota", false),
];

/// Whether saved settings hand part of the planning to the chat's AI.
pub fn uses_ai(bindings: &Value) -> bool {
    serde_json::from_value::<domain::Bindings>(bindings.clone()).is_ok_and(|b| b.uses_ai())
}

/// Validate compatibility and structure of the shared bindings and routing policy.
pub fn validate(bindings: &Value, routes: &Value) -> Result<()> {
    let settings = Settings::parse(bindings, routes)?;
    thinking::validate(&settings, &bindings["ToolThinking"])
}

/// Only replace an untouched local plan. Preserve thread, policy and usage data.
pub(crate) fn update_workflow(
    old: &(Value, Value),
    bindings: &Value,
    routes: &Value,
    mission: &mut Value,
    workspace: &str,
) -> Result<bool> {
    if mission["AiRouting"] == true
        || mission["Scripted"] == true
        || mission["RoutingMode"].as_str().unwrap_or("Mission") != "Mission"
        || bindings["RoutingMode"].as_str().unwrap_or("Mission") != "Mission"
        || crate::mission_profiles::steps(bindings).is_some()
    {
        return Ok(false);
    }
    let objective = mission["Objective"]
        .as_str()
        .context("Missing mission objective")?;
    let previous = Settings::parse(&old.0, &old.1)?;
    let Ok(original) = Planner::new(&previous)?.split(objective.into(), workspace.into()) else {
        return Ok(false);
    };
    let prior_tasks = mission["Tasks"].clone();
    let mut untagged = prior_tasks.clone();
    for task in untagged.as_array_mut().into_iter().flatten() {
        if let Some(fields) = task.as_object_mut() {
            fields.remove("TaskId");
        }
    }
    if untagged != json!(original.tasks) {
        return Ok(false);
    }
    let settings = Settings::parse(bindings, routes)?;
    let plan = Planner::new(&settings)?.split(objective.into(), workspace.into())?;
    let mut tasks = json!(plan.tasks);
    for task in tasks.as_array_mut().into_iter().flatten() {
        if let Some(index) = untagged.as_array().and_then(|previous| previous.iter().position(|v| v == task))
            && let Some(id) = prior_tasks[index]["TaskId"].as_str()
        {
            task["TaskId"] = json!(id);
            untagged[index] = Value::Null;
        }
    }
    mission["Tasks"] = tasks;
    mission["MissionProfile"] = json!(crate::mission_profiles::Kind::Mission.active(bindings));
    Mission::parse(mission, &settings, workspace)?;
    Ok(true)
}

/// Carry forward only routing state after a request's content was discarded.
pub(crate) fn routing_context(mission: &Value) -> Value {
    let mut context = json!({"RoutingContextOnly": true});
    for key in ["WorkspaceKey", "Order", "Fallback", "AllowProviderChange", "AutoRoute",
        "AutoExecute", "OwnPolicy", "Limited", "QuotaLimited", "SessionTokens",
        "Calibration", "ThreadId", "LastRun"] {
        if let Some(value) = mission.get(key) {
            context[key] = value.clone();
        }
    }
    context
}

/// Preview a saved step without changing its state or fabricating earlier handoffs.
pub(crate) fn preview_step(
    bindings: &Value,
    routes: &Value,
    raw: &Value,
    workspace: &str,
    index: usize,
) -> Result<Value> {
    let settings = Settings::parse(bindings, routes)?;
    let mut mission = Mission::parse(raw, &settings, workspace)?;
    mission.tasks.get_mut(index).context("Invalid step")?.state = "Ready".into();
    dispatch(&settings, &mission, index)
}

/// Execute a tool call. Update supplied documents only when the operation succeeds.
pub fn call(
    name: &str,
    args: &Value,
    bindings: &mut Value,
    routes: &Value,
    mission: &mut Value,
) -> Result<Value> {
    call_with_project(name, args, bindings, routes, mission, None)
}

pub(crate) fn call_with_project(
    name: &str,
    args: &Value,
    bindings: &mut Value,
    routes: &Value,
    mission: &mut Value,
    project: Option<crate::project::Project>,
) -> Result<Value> {
    call_available(name,args,bindings,routes,mission,project,None)
}

pub(crate) fn call_available(
    name: &str,
    args: &Value,
    bindings: &mut Value,
    routes: &Value,
    mission: &mut Value,
    project: Option<crate::project::Project>,
    blocked: Option<&[String]>,
) -> Result<Value> {
    ensure!(
        args.is_object() || args.is_null(),
        "Tool arguments must be an object."
    );
    let args = Args(args);
    let mut settings = Settings::parse(bindings, routes)?;
    match name {
        "router_thinking" => {
            thinking::validate(&settings, &bindings["ToolThinking"])?;
            return thinking::view(&settings, bindings, args.0, blocked.unwrap_or_default());
        }
        "router_accounts" => return Ok(accounts_view(&settings)),
        "router_mode" => {
            let patch = PolicyPatch::parse(&args)?;
            let priorities = args.get("priorities");
            let overrides = args.get("profileOverrides");
            let mode = args
                .string("routingMode")?
                .map(RoutingMode::parse)
                .transpose()?;
            let ai = args.boolean("aiRouting")?;
            let model_routing = args.boolean("modelRouting")?;
            let quota_rerouting = args.boolean("quotaRerouting")?;
            let improve = args.boolean("improvePrompts")?;
            let auto_accept_enhanced = args.boolean("autoAcceptEnhanced")?;
            let rotation_loop = args.boolean("rotationLoop")?;
            let rotation_check_seconds = args.int("rotationCheckSeconds")?;
            let excluded_accounts = args.get("excludedAccounts");
            let fallback_at_one_percent = args.boolean("fallbackAtOnePercent")?;
            let switch_at = args.int("switchAtPercent")?;
            let custom_levels = args.boolean("customSwitchLevels")?;
            let switch_levels = args.get("switchLevels");
            let history = args.boolean("keepHistory")?;
            let preset = args.string("modelPreset")?.map(|name| {
                ModelPreset::ALL.into_iter().find(|p| p.label() == name).context("Unknown model preset.")
            }).transpose()?;
            let effort_preset = args.string("effortPreset")?.map(|name| {
                EffortPreset::ALL.into_iter().find(|p| p.label() == name).context("Unknown effort preset.")
            }).transpose()?;
            let account_routing = args.string("accountRouting")?.map(|name| {
                AccountRouting::ALL.into_iter().find(|p| p.label() == name).context("Choose Off, Ai or Custom for accountRouting.")
            }).transpose()?;
            let class_order = args.get("classOrder");
            let mut switches = Vec::new();
            for (name, key, _) in SWITCHES {
                switches.extend(args.boolean(name)?.map(|on| (key, on)));
            }
            if !switches.is_empty() || patch.changed() || account_routing.is_some() || class_order.is_some() || effort_preset.is_some() || priorities.is_some() || overrides.is_some() || mode.is_some() || ai.is_some() || preset.is_some()
                || model_routing.is_some() || quota_rerouting.is_some() || improve.is_some() || auto_accept_enhanced.is_some()
                || rotation_loop.is_some() || rotation_check_seconds.is_some() || excluded_accounts.is_some() || fallback_at_one_percent.is_some()
                || switch_at.is_some() || custom_levels.is_some() || switch_levels.is_some() || history.is_some() {
                let mut candidate = bindings.clone();
                if let Some(changes) = priorities {
                    let accounts = candidate["Accounts"].as_array_mut().context("Missing accounts")?;
                    for (alias, value) in changes.as_object().context("Expected an account priority map.")? {
                        let account = accounts.iter_mut().find(|a| a["Alias"] == *alias)
                            .with_context(|| format!("Unknown account: {alias}"))?;
                        let tier: domain::Priority = serde_json::from_value(value.clone())
                            .context("Choose High, Medium or Low for account priority.")?;
                        account["Priority"] = json!(tier);
                    }
                }
                // Account routing brings the current preset rules with it.
                if account_routing.is_some() || class_order.is_some() {
                    split_routing(&mut candidate);
                }
                if let Some(value) = account_routing {
                    candidate["AccountRouting"] = json!(value);
                }
                if let Some(changes) = class_order {
                    patch_class_order(&settings, &mut candidate, changes)?;
                }
                if let Some(value) = preset {
                    candidate["ModelPreset"] = json!(value);
                }
                if let Some(value) = effort_preset {
                    candidate["EffortPreset"] = json!(value);
                }
                if let Some(enabled) = ai {
                    candidate["AiRouting"] = json!(enabled);
                }
                if let Some(on) = improve {
                    candidate["Enhance"]["On"] = json!(on);
                    if on { candidate["Enhance"]["Manual"] = json!(false); }
                }
                if let Some(auto_accept) = auto_accept_enhanced {
                    candidate["Enhance"]["AutoAccept"] = json!(auto_accept);
                }
                if let Some(loop_on) = rotation_loop {
                    candidate["RotationLoop"] = json!(loop_on);
                }
                if let Some(secs) = rotation_check_seconds {
                    ensure!((5..=3600).contains(&secs), "rotationCheckSeconds must be between 5 and 3600.");
                    candidate["RotationCheckSeconds"] = json!(secs as u64);
                }
                if let Some(excluded) = excluded_accounts {
                    let list: Vec<String> = serde_json::from_value(excluded.clone())
                        .context("Parameter 'excludedAccounts' must be an array of account aliases.")?;
                    for alias in &list {
                        settings.account(alias)?;
                    }
                    candidate["ExcludedAccounts"] = json!(list);
                }
                if quota_rerouting.is_some() || switch_at.is_some() || custom_levels.is_some() || switch_levels.is_some() {
                    crate::availability::migrate(&mut candidate);
                }
                if let Some(changes) = switch_levels {
                    patch_switch_levels(&mut candidate, changes)?;
                }
                if let Some(on) = custom_levels {
                    candidate["CustomSwitchLevels"] = json!(on);
                }
                if let Some(percent) = switch_at {
                    ensure!((0..=99).contains(&percent), "switchAtPercent must be between 0 and 99.");
                    candidate["FallbackAtOnePercent"] = json!(percent > 0);
                    if percent > 0 {
                        candidate["SwitchAtPercent"] = json!(percent);
                    }
                }
                if let Some(one_pct) = fallback_at_one_percent {
                    candidate["FallbackAtOnePercent"] = json!(one_pct);
                }
                for (key, value) in [("ModelRouting", model_routing), ("QuotaRerouting", quota_rerouting), ("KeepHistory", history)] {
                    if let Some(enabled) = value {
                        candidate[key] = json!(enabled);
                    }
                }
                for (key, on) in switches {
                    candidate[key] = json!(on);
                }
                if let Some(mode) = mode {
                    candidate["RoutingMode"] = json!(mode);
                }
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
            return Ok(mode_view(&settings, bindings));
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
        let mode = args
            .string("routingMode")?
            .map(RoutingMode::parse)
            .transpose()?
            .unwrap_or(settings.local.routing_mode);
        let use_ai = args
            .boolean("aiRouting")?
            .unwrap_or(settings.local.uses_ai());
        ensure!(
            use_ai || settings.local.ask_ai_when_unsure || args.get("aiDecision").is_none(),
            "AI routing is disabled. Request a fresh plan."
        );
        let script =
            mode == RoutingMode::Mission && crate::mission_profiles::steps(bindings).is_some();
        // No local rule fits. The user lets the AI read such a prompt.
        let use_ai = use_ai
            || args.get("aiRouting").is_none()
                && !script
                && mode != RoutingMode::Prompt
                && settings.local.ask_ai_when_unsure
                && Planner::new(&settings)?.unsure(objective);
        let mut planned = if use_ai && !script {
            let mut plan = Mission::create(&settings, objective.into(), workspace.into())?;
            plan.routing_mode = mode;
            if mode == RoutingMode::Mission {
                plan.extra.insert(
                    "MissionProfile".into(),
                    json!(crate::mission_profiles::Kind::Mission.active(bindings)),
                );
            }
            plan
        } else {
            Planner::new(&settings)?.plan(mode, bindings, objective, workspace)?
        };
        planned.project = project.unwrap_or_default();
        if let Some(targets) = args.get("hostTargets") {
            let hosts = targets.as_object().context("Expected host model catalog")?;
            ensure!(hosts.len() <= 150 && hosts.values().all(|models| {
                models.as_array().is_some_and(|models| {
                    models.len() <= 600 && models.iter().all(Value::is_string)
                })
            }), "Invalid host model catalog");
            planned.extra.insert("HostTargets".into(), targets.clone());
            if let Some(driver) = args.string("hostDriver")?.filter(|driver| !driver.is_empty()) {
                planned.extra.insert("HostDriver".into(), json!(driver));
            }
        }
        planned.calibration =
            serde_json::from_value(mission["Calibration"].clone()).unwrap_or_default();
        if !mission.is_null() && preserve {
            let previous = if mission["RoutingContextOnly"] == true {
                let context: Mission = serde_json::from_value(mission.clone()).context("Invalid saved routing context")?;
                settings.validate_policy(&context.policy, &context.order)?;
                context
            } else {
                Mission::parse(mission, &settings, workspace)?
            };
            planned.preserve_policy(previous);
        }
        if let Some(blocked) = blocked {
            planned.sync_quota(blocked);
        }
        if mode == RoutingMode::Prompt {
            ensure!(
                args.string("notes")?.unwrap_or_default().is_empty(),
                "Include all instructions in the prompt for Prompt mode."
            );
        }
        if planned.scripted && !use_ai {
            for (i, task) in planned.tasks.iter().enumerate() {
                ensure!(
                    task.pin.is_empty() || planned.order.contains(&task.pin),
                    "Step {} requires an account outside this workspace's order.",
                    i + 1
                );
                ensure!(
                    !options(&settings, &planned, i)?.is_empty(),
                    "No eligible assignment for script step {}. Check limits, account, model and effort.",
                    i + 1
                );
            }
        }
        if let Some(notes) = args.string("notes")? {
            planned.notes = notes.to_owned();
        }
        if use_ai
            && let Some(request) =
                ai::route(&settings, &mut planned, mission, args.get("aiDecision"))?
        {
            return Ok(request);
        }
        // The AI chose its accounts already. Its plan keeps them.
        if !use_ai && settings.local.use_expiring_quota
            && let Some(expiring) = args.get("expiringQuota").filter(|list| !crate::store::rows(list).is_empty())
        {
            planned.extra.insert(domain::EXPIRING.into(), expiring.clone());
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
            ensure!(
                saved.routing_mode != RoutingMode::Prompt,
                "Prompt mode sends one request. Choose Auto or Mission for multiple tasks."
            );
            edit_tasks(&args, &settings, &mut saved)?;
            save_mission(&settings, &saved, mission, None)
        }
        "router_next_dispatch" => {
            let next = match args.int("step")? {
                Some(step) => Some(step_index(step, saved.tasks.len(), "Step")?),
                None => saved.next(),
            };
            match next {
                Some(index) => {
                    ensure!(
                        !saved.scripted || saved.next() == Some(index),
                        "Run script steps in order."
                    );
                    if let Some(blocked) = blocked {
                        let old = (saved.limited.clone(), saved.quota_limited.clone());
                        saved.sync_quota(blocked);
                        let result = next_dispatch(&settings, &saved, index)?;
                        if old != (saved.limited.clone(), saved.quota_limited.clone()) {
                            *mission = serde_json::to_value(&saved)?;
                        }
                        return Ok(result);
                    }
                    next_dispatch(&settings, &saved, index)
                }
                None => Ok(json!({
                    "finished": true,
                    "message": "All tasks in this mission are already finished."
                })),
            }
        }
        "router_record_result" => {
            let result = record_result(&args, &settings, &mut saved)?;
            if let Some(project) = project {
                saved.project = project;
            }
            save_mission(&settings, &saved, mission, Some(result))
        }
        _ => unreachable!("tool name was checked"),
    }
}

fn next_dispatch(settings: &Settings, mission: &Mission, index: usize) -> Result<Value> {
    let mut result = dispatch(settings, mission, index)?;
    let steps = alongside(settings, mission, index);
    if !steps.is_empty() && result["delegateTarget"].is_object() {
        result["parallelSteps"] = json!(steps);
    }
    if escalation(settings, mission, index).is_some() {
        result["canFail"] = json!(true);
    }
    Ok(result)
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

    /// Remember which settings now differ from the defaults, so the project's next
    /// request keeps them. Choosing the default value again releases a setting.
    fn record_own(&self, saved: &mut Mission, defaults: &Settings) {
        let mut own: Vec<String> = saved
            .extra
            .get(OWN_POLICY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let (now, base) = (&saved.policy, &defaults.local.policy);
        for (key, set, differs) in [
            ("order", self.order.is_some(), saved.order != defaults.local.account_order),
            ("fallback", self.fallback.is_some(), now.fallback != base.fallback),
            (
                "allowProviderChange",
                self.allow_provider_change.is_some(),
                now.allow_provider_change != base.allow_provider_change,
            ),
            ("autoRoute", self.auto_route.is_some(), now.auto_route != base.auto_route),
            ("autoExecute", self.auto_execute.is_some(), now.auto_execute != base.auto_execute),
        ] {
            if set {
                own.retain(|k| k != key);
                if differs {
                    own.push(key.into());
                }
            }
        }
        if own.is_empty() {
            saved.extra.remove(OWN_POLICY);
        } else {
            saved.extra.insert(OWN_POLICY.into(), json!(own));
        }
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

/// Set the account order of single task classes. Null returns a class to the
/// usual order.
fn patch_class_order(settings: &Settings, candidate: &mut Value, changes: &Value) -> Result<()> {
    for (class, order) in changes.as_object().context("Expected a map of class names")? {
        settings.profile(class)?;
        if order.is_null() {
            if let Some(saved) = candidate.get_mut("ClassOrder").and_then(Value::as_object_mut) {
                saved.remove(class);
            }
            continue;
        }
        let order: Vec<String> = serde_json::from_value(order.clone())
            .context("Expected a list of account aliases for each class")?;
        let mut seen = HashSet::new();
        for alias in &order {
            settings.account(alias)?;
            ensure!(seen.insert(alias), "Account {alias} appears twice for {class}.");
        }
        candidate["ClassOrder"][class] = json!(order);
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
    if let Some(alias) = value["ToolThinking"]["Account"].as_str()
        && !order.iter().any(|entry| entry == alias)
    {
        value
            .as_object_mut()
            .expect("validated bindings")
            .remove("ToolThinking");
    }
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

fn mode_view(settings: &Settings, bindings: &Value) -> Value {
    let local = &settings.local;
    let budgets: BTreeMap<_, _> = local
        .accounts
        .iter()
        .map(|account| (&account.alias, account.soft_token_budget))
        .collect();
    let mut view = json!({
        "routingMode": local.routing_mode,
        "aiRouting": local.uses_ai(),
        "accountRouting": local.account_routing,
        "classOrder": local.class_order,
        "modelRouting": local.model_routing,
        "quotaRerouting": crate::availability::rerouting(bindings),
        "improvePrompts": local.enhance.on,
        "manualEnhance": local.enhance.manual,
        "autoAcceptEnhanced": local.enhance.auto_accept,
        "rotationLoop": local.rotation_loop,
        "rotationCheckSeconds": local.rotation_check_seconds.clamp(5, 3600),
        "excludedAccounts": local.excluded_accounts,
        "fallbackAtOnePercent": local.fallback_at_one_percent,
        "switchAtPercent": crate::availability::fallback_threshold(bindings) as i64,
        "customSwitchLevels": local.custom_switch_levels,
        "switchLevels": local.accounts.iter().filter(|a| !a.switch_levels.is_empty())
            .map(|a| (&a.alias, &a.switch_levels)).collect::<BTreeMap<_,_>>(),
        "aiPicker": {"favor":local.ai_picker.favor,"notes":local.ai_picker.notes,"skip":local.ai_picker.skip},
        "keepHistory": crate::store::keeps_history(bindings),
        "modelPreset": local.model_preset,
        "modelPresets": ModelPreset::ALL.map(|p| json!({"name":p,"hint":p.hint(local.effort_preset.is_some())})),
        "effortPreset": local.effort_preset,
        "effortPresets": EffortPreset::ALL.map(|p| json!({"name":p,"hint":p.hint()})),
        "priorities": local.accounts.iter().map(|a|(&a.alias,a.priority)).collect::<BTreeMap<_,_>>(),
        "preferredAccounts": local.preferred_accounts,
        "autoRoute": local.policy.auto_route,
        "autoExecute": local.policy.auto_execute,
        "fallback": local.policy.fallback,
        "allowProviderChange": local.policy.allow_provider_change,
        "order": local.account_order,
        "softTokenBudgets": budgets,
        "profileOverrides":local.accounts.iter().filter(|a|!a.profile_overrides.is_empty())
            .map(|a|(&a.alias,&a.profile_overrides)).collect::<BTreeMap<_,_>>(),
        "note": "SoftTokenBudget values are optional local heuristics (null = unlimited). Tiered routing checks cached T3 limits before planning and dispatch. Unknown quota is not exhaustion."
    });
    for (name, key, default) in SWITCHES {
        view[name] = json!(bindings[key].as_bool().unwrap_or(default));
    }
    view
}

/// Set or, with null, drop the level of single limits: `{alias: {window: percent}}`.
fn patch_switch_levels(bindings: &mut Value, changes: &Value) -> Result<()> {
    let accounts = bindings["Accounts"].as_array_mut().context("Missing accounts")?;
    for (alias, levels) in changes.as_object().context("Expected switch levels by account.")? {
        let account = accounts
            .iter_mut()
            .find(|a| a["Alias"] == *alias)
            .with_context(|| format!("Unknown account: {alias}"))?;
        for (window, level) in levels.as_object().context("Expected a percentage for each limit.")? {
            ensure!(
                level.is_null() || level.as_i64().is_some_and(|n| (0..=99).contains(&n)),
                "Switch levels must be whole numbers between 0 and 99, or null."
            );
            crate::availability::set_level(account, window, level.as_i64());
        }
    }
    Ok(())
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
                "priority": account.priority,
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
        return Ok(mode_view(&new_settings, bindings));
    }

    let mut saved = Mission::parse(mission, settings, workspace)?;
    (saved.order, saved.policy) = patch.apply(saved.order, saved.policy);
    if saved.policy.auto_execute.is_empty() {
        saved
            .policy
            .auto_execute
            .clone_from(&settings.local.policy.auto_execute);
    }
    if save_default {
        saved.extra.remove(OWN_POLICY);
    } else {
        patch.record_own(&mut saved, settings);
    }
    if reset {
        saved.session_tokens.clear();
    }
    if clear {
        saved.limited.clear();
        saved.quota_limited.clear();
    }
    if let Some(alias) = limit {
        settings.account(alias)?;
        saved.quota_limited.retain(|a| a != alias);
        if !saved.limited.iter().any(|entry| entry == alias) {
            saved.limited.push(alias.to_owned());
        }
    }
    if let Some(notes) = notes {
        ensure!(
            saved.routing_mode != RoutingMode::Prompt || notes.is_empty(),
            "Include all instructions in the prompt for Prompt mode."
        );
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
    if mission.routing_mode == RoutingMode::Prompt
        && let Some(goal) = args.string("goal")?
    {
        mission.objective = goal.to_owned();
    }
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
            if *field != value && key != "state" && task.ai_route.take().is_some() {
                task.reason = "Manual reassignment".into();
            }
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
            if mission.routing_mode == RoutingMode::Mission && !mission.scripted {
                ensure!(
                    len < settings.routes.max_tasks,
                    "This workflow has reached its task limit."
                );
            }
            let goal = args.required("goal")?.to_owned();
            let at = match args.int("step")? {
                Some(step) => step_index(step, len + 1, "Insert step")?,
                None => len,
            };
            let task =
                Planner::new(settings)?.manual(goal, args.string("kind")?, mission.routing_mode)?;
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
    ensure!(
        !mission.scripted || mission.next() == Some(index),
        "Record script steps in order."
    );
    let step = index + 1;
    let mut outcome = args
        .string("outcome")?
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(outcome.as_str(), "done" | "blocked" | "failed" | "limit" | "error"),
        "Outcome must be 'done', 'blocked', 'failed', 'limit', or 'error'."
    );
    // Only a check can find problems in earlier work.
    if outcome == "failed" && mission.tasks[index].kind != "Verify" {
        outcome = "blocked".into();
    }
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
    let choice = options(settings, mission, index)?.into_iter()
        .find(|choice| choice.account.alias == alias)
        .with_context(|| format!("Account '{alias}' is not an eligible route for step {step}. Check order, limits, pin, model and effort."))?;
    let estimated = choice.tokens;
    let baseline = choice.baseline;
    let key = format!("{}:{}", task.kind, choice.model);
    let ran_on = json!({"account":alias,"model":choice.model,"effort":choice.effort});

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
    let reported = provided_tokens.filter(|n| *n > 0);
    if outcome == "done"
        && let Some(actual) = reported
    {
        let samples = mission.calibration.entry(key).or_default();
        samples.push((actual as f64 / baseline as f64).clamp(0.25, 4.0));
        samples.drain(..samples.len().saturating_sub(20));
    }
    let task = &mut mission.tasks[index];
    task.extra
        .insert("EstimatedTokens".into(), json!(estimated));
    task.extra.insert("ReportedTokens".into(), json!(reported));
    task.extra.insert("RanOn".into(), ran_on);
    task.attempted = true;
    task.handoff = clip(handoff, 1200);
    task.receipt = clip(&format!("{receipt_prefix} / {outcome}"), 500);
    task.state = if outcome == "done" { "Done" } else { "Review" }.into();
    if outcome != "error" {
        mission.record_tokens(alias, tokens);
    }
    if outcome == "failed"
        && let Some(result) = escalate(settings, mission, index)?
    {
        return Ok(result);
    }
    if outcome != "done" {
        let message = if outcome == "blocked" {
            format!("Step {step} reported blocked. Marked Review; ask the user before continuing.")
        } else if outcome == "failed" {
            format!("Step {step} found problems in the earlier work. Marked Review; ask the user before continuing.")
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
        "estimatedTokens": estimated, "reportedTokens":reported,
        "remainingLocalBudget": remaining(account, mission),
        "message": message
    }))
}

/// The finished change that a failed check at `index` would send back, when the
/// user lets the router retry it. Each request escalates once.
fn escalation(settings: &Settings, mission: &Mission, index: usize) -> Option<usize> {
    let open = settings.local.escalate_on_failure
        && mission.routing_mode != RoutingMode::Prompt
        && mission.tasks[index].kind == "Verify"
        && mission.tasks.len() + 2 <= 18
        && !mission.tasks.iter().any(|task| task.extra.contains_key(domain::ESCALATED));
    open.then(|| mission.tasks[..index].iter().rposition(|task| task.kind == "Change" && task.state == "Done"))
        .flatten()
}

/// Follow a failed check with a fix in the strongest class and a repeat of the
/// check. Returns None when the router may not, or no account can run the fix.
fn escalate(settings: &Settings, mission: &mut Mission, index: usize) -> Result<Option<Value>> {
    let Some(changed) = escalation(settings, mission, index) else {
        return Ok(None);
    };
    let step = index + 1;
    let (fix, check) = (index + 1, index + 2);
    let marked = || domain::Task { extra: serde_json::Map::from_iter([(domain::ESCALATED.into(), json!(true))]), ..Default::default() };
    let before = mission.tasks[changed].extra.get("RanOn").cloned().unwrap_or_default();
    mission.tasks.insert(fix, domain::Task {
        goal: format!("Fix the problems that step {step} found in the earlier changes. Find the root cause before editing and change nothing else."),
        kind: "Change".into(),
        profile: "Critical".into(),
        pin: mission.tasks[changed].pin.clone(),
        reason: format!("Stronger retry after failed check {step}"),
        ..marked()
    });
    let again = domain::Task {
        goal: mission.tasks[index].goal.clone(),
        kind: "Verify".into(),
        profile: mission.tasks[index].profile.clone(),
        pin: mission.tasks[index].pin.clone(),
        reason: format!("Repeat of failed check {step}"),
        ..marked()
    };
    mission.tasks.insert(check, again);
    // The same model at the same effort would most likely fail again.
    let deeper = options(settings, mission, fix)?.first().and_then(|first| {
        let same = before["account"] == first.account.alias && before["model"] == first.model && before["effort"] == first.effort;
        same.then(|| preset::deeper(first.account, first.model, first.effort)).flatten()
    });
    if let Some(effort) = deeper {
        mission.tasks[fix].effort = effort;
    }
    if options(settings, mission, fix)?.is_empty() {
        mission.tasks.drain(fix..=check);
        return Ok(None);
    }
    mission.tasks[index].state = "Done".into();
    mission.tasks[index].extra.insert("FoundProblems".into(), json!(true));
    let ask = mission.policy.auto_execute == "ConfirmFirst";
    let (action, message) = if ask {
        ("ask_user", format!("Step {step} found problems. Ask the user before running step {} to fix them with a stronger model.", fix + 1))
    } else {
        ("continue", format!("Step {step} found problems. Call router_next_dispatch for step {}, which fixes them with a stronger model.", fix + 1))
    };
    Ok(Some(json!({
        "action": action, "escalated": true, "step": step, "nextStep": fix + 1, "message": message
    })))
}

/// Ready steps right after `index` that only read and do not build on its result.
fn alongside(settings: &Settings, mission: &Mission, index: usize) -> Vec<usize> {
    let reads = |task: &domain::Task| {
        task.state == "Ready" && matches!(task.kind.as_str(), "Inspect" | "Explain" | "Review") && !task.reason.starts_with("Before changes")
            && !task.reason.starts_with("Risk review")
    };
    let open = settings.local.parallel_read_only && !mission.scripted && mission.next() == Some(index) && reads(&mission.tasks[index]);
    if !open {
        return vec![];
    }
    let rest = mission.tasks.iter().enumerate().skip(index + 1);
    rest.take_while(|(_, task)| reads(task)).map(|(i, _)| i + 1).collect()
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
    if let Some(mut wait) = routing::waiting(settings, mission, index)? {
        wait["limitedAccount"] = json!(alias);
        return Ok(wait);
    }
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
