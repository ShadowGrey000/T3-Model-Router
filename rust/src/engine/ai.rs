//! The caller's model makes a semantic selection. The engine supplies eligible
//! targets and validates the reply against a fresh snapshot before any write.
use super::domain::{Account, AiRoute, KINDS, LADDER, Mission, ORIGINAL_PROMPT, RoutingMode, Settings, Task, valid_text};
use super::preset::Rules;
use super::routing::{ranked, resolve};
use super::{options, planner, remaining};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    revision: String,
    tasks: Vec<Selection>,
    /// The improved prompt, when the user asked for one.
    #[serde(default)]
    prompt: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    kind: String,
    profile: String,
    account: String,
    model: String,
    effort: String,
    reason: String,
    #[serde(default)]
    goal: String,
}

fn allowed(settings: &Settings, plan: &Mission, alias: &str) -> Result<bool> {
    Ok(plan.order.iter().any(|a| a == alias)
        && !settings.local.excluded_accounts.iter().any(|e| e == alias)
        && !plan.limited.iter().any(|a| a == alias)
        && plan.host_accepts(settings.account(alias)?)
        && (plan.policy.allow_provider_change
            || settings.account(alias)?.driver == settings.account(&plan.order[0])?.driver))
}

/// How the AI chooses under settings with one combined preset.
const COMBINED: &str = "Select an account, exact model and supported effort for each task. Use only listed choices. \
For modelPreset Auto choose the most suitable available model and reasoning effort independently for each task. \
For other model presets, and for any effortPreset, choose the baseline model and effort before adjustment. The router applies the presets. \
When modelRouting is false each account lists one model and effort, so choose only the account. \
Use the highest eligible priority tier first (High, Medium, Low). Within that tier favor the preferred account for the profile, then account order when equally suitable. \
The router rechecks priority and available quota before dispatch.";

/// How the AI chooses once account, model and effort are separate settings.
const SEPARATE: &str = "The user decides which parts you choose. See choose. \
Choose every part marked true independently for each task and use only listed choices. Return the word preset for every part marked false. The router fills it in from the user's settings. \
When you choose the account, weigh how well its models fit the task, then account order when equally suitable. \
When you do not, classAccounts names the account each profile starts on, so choose from that account's models. \
The router rechecks limits before dispatch.";

/// What the AI returns for a part the user's settings decide.
const PRESET: &str = "preset";

/// Constrain the planning reply to the same fields that route() validates.
pub(crate) fn decision_schema(choice: &Value) -> Result<Value> {
    let mut schema: Value = serde_json::from_str(include_str!("../../../schemas/ai-route.json"))?;
    let tasks = &mut schema["properties"]["tasks"];
    tasks["maxItems"] = choice["maxTasks"].clone();
    let adaptive = choice["routingMode"] != "Prompt"
        && choice["fixedSteps"].as_array().is_none_or(|steps| steps.is_empty());
    if adaptive {
        tasks["items"]["properties"]["goal"]["minLength"] = json!(1);
        tasks["items"]["properties"]["goal"]["pattern"] = json!(r"\S");
    }
    if choice["routingMode"] == "Prompt" || !adaptive {
        tasks["minItems"] = choice["maxTasks"].clone();
    }
    if choice["improvePrompt"].is_string() {
        schema["required"].as_array_mut().unwrap().push(json!("prompt"));
        schema["properties"]["prompt"]["minLength"] = json!(1);
        schema["properties"]["prompt"]["pattern"] = json!(r"\S");
    }
    Ok(schema)
}

/// The accounts the AI may start a task on: those with the highest priority that
/// still have quota. A lower one would lose its place at dispatch.
pub(super) fn pickable<'a>(settings: &'a Settings, plan: &Mission) -> Result<Vec<&'a str>> {
    let accounts: Vec<_> = plan
        .order
        .iter()
        .map(|alias| Ok(allowed(settings, plan, alias)?.then_some(settings.account(alias)?)))
        .filter_map(Result::transpose)
        .collect::<Result<_>>()?;
    let top = accounts.iter().map(|a| a.priority).min();
    Ok(accounts
        .into_iter()
        .filter(|a| Some(a.priority) == top)
        .map(|a| a.alias.as_str())
        .collect())
}

/// The account a task of this class starts on when the AI does not pick it.
fn starting<'a>(settings: &'a Settings, plan: &Mission, class: &str) -> Result<Option<&'a str>> {
    let task = Task { profile: class.into(), ..Task::default() };
    let mut accounts = ranked(settings, plan, &task)?.into_iter();
    let free = |a: &&super::domain::Account| !plan.limited.contains(&a.alias);
    Ok(if plan.policy.fallback == "Off" {
        accounts.next().filter(free)
    } else {
        accounts.find(free)
    }
    .map(|a| a.alias.as_str()))
}

/// An account's models from lightest to strongest, as far as the task classes rank
/// them. Models that no class uses are not ranked.
fn ranking<'a>(settings: &'a Settings, account: &'a Account) -> Vec<&'a str> {
    let mut list: Vec<&str> = Vec::new();
    for class in LADDER.iter().filter_map(|name| settings.profile(name).ok()) {
        let model = class.builtin(account).0;
        if settings.local.ai_picker.allows(account, model) {
            list.retain(|id| *id != model);
            list.push(model);
        }
    }
    list
}

fn request(settings: &Settings, plan: &Mission, previous: &Value) -> Result<Value> {
    let rules = Rules::from(plan);
    let picker = &settings.local.ai_picker;
    let split = rules.accounts.is_some();
    // Only these accounts can start a task when the AI does not pick the account.
    let mut starts = BTreeMap::new();
    if split && !rules.ai_account() {
        for p in &settings.routes.profiles {
            if let Some(alias) = starting(settings, plan, &p.name)? {
                starts.insert(&p.name, alias);
            }
        }
    }
    let mut accounts = Vec::new();
    let mut order: Vec<_> = plan
        .order
        .iter()
        .map(|alias| settings.account(alias))
        .collect::<Result<_>>()?;
    order.sort_by_key(|account| account.priority);
    for a in order {
        let alias = &a.alias;
        let listed = if !split {
            allowed(settings, plan, alias)?
        } else if rules.ai_account() {
            pickable(settings, plan)?.contains(&alias.as_str())
        } else {
            starts.values().any(|start| start == alias)
        };
        if !listed {
            continue;
        }
        let mut pairs = BTreeMap::new();
        for p in &settings.routes.profiles {
            let class = settings.routed_profile(&p.name, rules.fixed)?;
            let (mut model, mut effort) = rules.pick(class, a);
            // With separate choices the AI sees the final pair. The router still
            // applies older combined presets after its answer.
            if split && a.supports(model, effort) {
                (model, effort) = rules.adjust(settings, a, model, effort, false);
            }
            // A model the AI may not pick is no guide for it.
            let open = split && !rules.ai_model() || plan.fixed_model || picker.allows(a, model);
            if open && a.supports(model, effort) && plan.host_supports(a, model) {
                pairs.insert(&p.name, json!([model, effort]));
            }
        }
        // With model routing off, the AI picks an account but not its model.
        let models = if split && !rules.ai_model() {
            let mut list = BTreeMap::new();
            for pair in pairs.values() {
                let model = pair[0].as_str().unwrap_or_default();
                if rules.ai_effort() {
                    list.insert(model, json!(a.models[model]));
                } else {
                    let levels = list.entry(model).or_insert_with(|| json!([]));
                    if !levels.as_array().unwrap().contains(&pair[1]) {
                        levels.as_array_mut().unwrap().push(pair[1].clone());
                    }
                }
            }
            json!(list)
        } else if plan.fixed_model {
            let Some(pair) = pairs.values().next() else {
                continue;
            };
            json!({ (pair[0].as_str().unwrap_or_default()): [pair[1]] })
        } else {
            json!(a.models.iter().filter(|(id, _)| picker.allows(a, id) && plan.host_supports(a, id)).collect::<BTreeMap<_, _>>())
        };
        let light_to_strong: Vec<_> = ranking(settings, a).into_iter()
            .filter(|model| models.get(*model).is_some()).collect();
        accounts.push(
            json!({"account":alias,"label":a.label,"priority":a.priority,"provider":a.driver,"models":models,
            "lightToStrong":light_to_strong,
            "profileDefaults":pairs,"remainingLocalTokens":remaining(a,plan)}),
        );
    }
    let mut fixed = Vec::new();
    for (i, t) in plan.tasks.iter().enumerate() {
        let eligible = options(settings, plan, i)?;
        let pinned = if t.pin.is_empty() {
            Value::Null
        } else {
            let target = eligible
                .first()
                .context("No eligible account for pinned script step.")?;
            json!({"account":t.pin,"model":target.model,"effort":target.effort})
        };
        fixed.push(
            json!({"kind":t.kind,"profile":t.profile,"goal":t.goal,"pinned":pinned,
            "modelOverride":t.model,"effortOverride":t.effort}),
        );
    }
    ensure!(
        !accounts.is_empty() || (!fixed.is_empty() && fixed.iter().all(|t| !t["pinned"].is_null())),
        "No eligible account remains for AI routing. Check order, provider permissions and limits."
    );
    let routes = &settings.routes;
    let max = match plan.routing_mode {
        RoutingMode::Prompt => 1,
        RoutingMode::Auto => 18,
        RoutingMode::Mission if plan.scripted => fixed.len(),
        RoutingMode::Mission => routes.max_tasks,
    };
    let workflow = (plan.routing_mode == RoutingMode::Mission && !plan.scripted).then(|| json!({
        "style":settings.workflow, "inspectFirst":routes.add_inspection, "verifyChanges":routes.add_verification,
        "reviewHighRisk":routes.add_risk_review,
        "stepPrompts":super::planner::step_prompts(&settings.workflow).iter().filter(|p| match p.switch {
            "AddInspection" => routes.add_inspection,
            "AddVerification" => routes.add_verification,
            _ => routes.add_risk_review,
        }).map(|p| (p.slot, super::planner::step_goal(settings, p.slot))).collect::<BTreeMap<_,_>>(),
        "classDefaults":routes.rules_by_kind.iter().map(|r|(&r.kind,&r.profile)).collect::<BTreeMap<_,_>>()
    }));
    let mut req = json!({
        "action":"choose_routes","aiRouting":true,"routingMode":plan.routing_mode,
        "modelPreset":plan.model_preset,"effortPreset":plan.effort_preset,"modelRouting":!plan.fixed_model,"maxTasks":max, "kinds":KINDS, "profiles":routes.profiles.iter().map(|p|&p.name).collect::<Vec<_>>(),
        "preferredAccounts":settings.local.preferred_accounts,"accounts":accounts,
        "workflow":workflow,"fixedSteps":fixed,"notes":plan.notes,
        "instructions":include_str!("../ai-routing.txt").trim()
            .replace("{choices}", if split { SEPARATE } else { COMBINED })
            .replace("{favor}", &picker.instruction())
    });
    if settings.local.enhance.on {
        req["improvePrompt"] = json!(settings.local.enhance.instruction());
    }
    if split {
        req["choose"] = json!({"tasks":!plan.scripted && plan.routing_mode != RoutingMode::Prompt,
            "account":rules.ai_account(),"model":rules.ai_model(),"effort":rules.ai_effort()});
        req["accountRouting"] = json!(rules.accounts);
        req.as_object_mut().unwrap().remove("preferredAccounts");
        if !rules.ai_account() {
            req["classAccounts"] = json!(starts);
        }
    }
    let digest = Sha256::digest(
        json!([
            req,
            // A provider can be rebound without changing its alias or model list.
            settings
                .local
                .accounts
                .iter()
                .map(|a| (&a.alias, &a.instance))
                .collect::<Vec<_>>(),
            settings.local.project_id,
            settings.local.workspace,
            previous,
            plan.objective,
            plan.workspace_key,
            plan.order,
            plan.policy,
            plan.extra
        ])
        .to_string(),
    );
    req["revision"] = json!(format!("{digest:x}"));
    Ok(req)
}

pub(super) fn route(
    settings: &Settings,
    plan: &mut Mission,
    previous: &Value,
    decision: Option<&Value>,
) -> Result<Option<Value>> {
    let req = request(settings, plan, previous)?;
    let Some(value) = decision else {
        return Ok(Some(req));
    };
    let decision: Decision = serde_json::from_value(value.clone())
        .context("Invalid aiDecision. Supply revision and a list of complete task choices.")?;
    ensure!(
        req["revision"] == decision.revision,
        "Request, settings or workspace changed. Call router_plan again without aiDecision."
    );
    let count = decision.tasks.len();
    ensure!(
        (1..=req["maxTasks"].as_u64().unwrap() as usize).contains(&count)
            && (!plan.scripted || count == plan.tasks.len()),
        "Wrong number of AI tasks for this route."
    );
    let (read_only, no_tests) =
        planner::restrictions(&format!("{}\n{}", plan.objective, plan.notes));
    if settings.local.enhance.on {
        ensure!(
            valid_text(&decision.prompt, 24_000),
            "Return the improved prompt as prompt, at most 24,000 characters."
        );
        // Keep the user's own words. They decide where the two differ.
        plan.extra.insert(ORIGINAL_PROMPT.into(), json!(plan.objective));
        plan.objective = decision.prompt.trim().to_owned();
    }
    let rules = Rules::from(&*plan);
    let split = rules.accounts.is_some();
    let picker = &settings.local.ai_picker;
    let picks_model = if split { rules.ai_model() } else { !rules.fixed };
    for (i, mut s) in decision.tasks.into_iter().enumerate() {
        let n = i + 1;
        ensure!(
            KINDS.contains(&s.kind.as_str())
                && valid_text(&s.reason, 300)
                && !s.reason.contains(['\n', '\r']),
            "Invalid kind or brief routing reason for step {n}."
        );
        settings.profile(&s.profile)?;
        let pinned = plan.scripted && !plan.tasks[i].pin.is_empty();
        if pinned {
            let pin = &req["fixedSteps"][i]["pinned"];
            ensure!(
                pin["account"] == s.account && pin["model"] == s.model && pin["effort"] == s.effort,
                "Keep the assigned target for script step {n}."
            );
        } else if !split {
            ensure!(
                allowed(settings, plan, &s.account)?,
                "Ineligible AI account at step {n}."
            );
        } else if rules.ai_account() {
            ensure!(
                pickable(settings, plan)?.contains(&s.account.as_str()),
                "Ineligible AI account at step {n}. Choose one of the listed accounts."
            );
        } else {
            let start = starting(settings, plan, &s.profile)?
                .with_context(|| format!("No account is left for step {n}. Check limits."))?;
            ensure!(
                s.account == PRESET || s.account == start,
                "The user's settings choose the account. Return \"{PRESET}\" at step {n}."
            );
            s.account = start.to_owned();
        }
        let account = settings.account(&s.account)?;
        ensure!(
            pinned
                || !picks_model
                || plan.scripted && !plan.tasks[i].model.is_empty()
                || picker.allows(account, &s.model),
            "The user turned {} off for AI picks. Choose a listed model at step {n}.",
            s.model
        );
        if split && !pinned {
            // Settings fill in every part they decide. Check the rest.
            if rules.ai_model() {
                ensure!(
                    account.models.contains_key(&s.model),
                    "Unsupported AI model or effort at step {n}."
                );
            }
            let mut probe = Task {
                profile: s.profile.clone(),
                ai_route: Some(AiRoute {
                    account: s.account.clone(),
                    model: s.model.clone(),
                    effort: s.effort.clone(),
                }),
                ..Task::default()
            };
            if plan.scripted {
                probe.model.clone_from(&plan.tasks[i].model);
                probe.effort.clone_from(&plan.tasks[i].effort);
            }
            let (model, effort) = resolve(settings, plan, &probe, account)?;
            for (own, said, set, part) in [
                (rules.ai_model(), &s.model, model, "model"),
                (rules.ai_effort(), &s.effort, effort, "effort"),
            ] {
                ensure!(
                    own || said == PRESET || said == set,
                    "The user's settings choose the {part}. Return \"{PRESET}\" at step {n}."
                );
            }
            (s.model, s.effort) = (model.to_owned(), effort.to_owned());
        }
        ensure!(
            account.supports(&s.model, &s.effort) && plan.host_supports(account, &s.model),
            "Unsupported AI model or effort at step {n}."
        );
        let overridden = plan.scripted
            && (!plan.tasks[i].model.is_empty() || !plan.tasks[i].effort.is_empty());
        if !split && plan.fixed_model && !pinned && !overridden {
            ensure!(
                settings.routed_profile(&s.profile, true)?.selection(account)
                    == (s.model.as_str(), s.effort.as_str()),
                "Model routing is off. Use the listed model and effort at step {n}."
            );
        }
        if plan.scripted {
            let t = &plan.tasks[i];
            ensure!(
                s.kind == t.kind
                    && s.profile == t.profile
                    && (s.goal.is_empty() || s.goal == t.goal)
                    && (t.model.is_empty() || t.model == s.model)
                    && (t.effort.is_empty() || t.effort == s.effort),
                "Keep script goals, classes, order and overrides at step {n}."
            );
        } else {
            let goal = if plan.routing_mode == RoutingMode::Prompt {
                ensure!(
                    s.goal.is_empty() || s.goal == plan.objective,
                    "Prompt mode sends one prompt. Leave goal empty."
                );
                plan.objective.clone()
            } else {
                ensure!(
                    valid_text(&s.goal, 2400),
                    "Missing or invalid AI goal at step {n}."
                );
                ensure!(
                    !(read_only && s.kind == "Change" || no_tests && s.kind == "Verify"),
                    "Step {n} conflicts with the user's restrictions."
                );
                s.goal
            };
            plan.tasks.push(Task {
                kind: s.kind,
                profile: s.profile,
                goal,
                ..Task::default()
            });
        }
        let task = &mut plan.tasks[i];
        task.reason = format!("AI / {}", s.reason.trim());
        task.ai_route = Some(AiRoute {
            account: s.account,
            model: s.model,
            effort: s.effort,
        });
    }
    plan.extra.insert("AiRouting".into(), json!(true));
    plan.validate(settings)?;
    for i in 0..count {
        ensure!(
            !options(settings, plan, i)?.is_empty(),
            "No eligible route for AI step {}.",
            i + 1
        );
    }
    Ok(None)
}
