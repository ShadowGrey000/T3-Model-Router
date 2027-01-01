//! What a request would do under some settings, without saving anything. The
//! desktop app draws its process map from this, unsaved edits included.
use super::domain::{RoutingMode, Settings};
use super::planner::Planner;
use super::preset::Rules;
use super::{ai, options};
use anyhow::Result;
use serde_json::Value;

/// The parts the chat's AI decides. The user's settings decide the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiParts {
    pub tasks: bool,
    pub account: bool,
    pub model: bool,
    pub effort: bool,
}

pub struct FlowRun {
    pub account: String,
    pub model: String,
    pub effort: String,
}

/// One task and the accounts it can run on, in the order they are tried.
pub struct FlowTask {
    pub kind: String,
    pub class: String,
    pub goal: String,
    pub pinned: bool,
    pub runs: Vec<FlowRun>,
}

pub struct Flow {
    pub ai: AiParts,
    /// A saved script sets the tasks.
    pub scripted: bool,
    /// The accounts the AI can start a task on.
    pub pickable: Vec<String>,
    pub tasks: Vec<FlowTask>,
}

/// Plan `prompt` with local rules. With AI routing on, the AI makes the final
/// choice for every part in `Flow::ai`.
pub fn flow(bindings: &Value, routes: &Value, prompt: &str, limited: &[String]) -> Result<Flow> {
    let settings = Settings::parse(bindings, routes)?;
    let mode = settings.local.routing_mode;
    let mut plan = Planner::new(&settings)?.plan(mode, bindings, prompt, "")?;
    plan.sync_quota(limited);
    let rules = Rules::from(&settings.local);
    let uses_ai = settings.local.uses_ai()
        || settings.local.ask_ai_when_unsure && mode != RoutingMode::Prompt && Planner::new(&settings)?.unsure(prompt);
    let mut tasks = Vec::new();
    for (i, task) in plan.tasks.iter().enumerate() {
        tasks.push(FlowTask {
            kind: task.kind.clone(),
            class: task.profile.clone(),
            goal: task.goal.clone(),
            pinned: !task.pin.is_empty(),
            runs: options(&settings, &plan, i)?
                .iter()
                .map(|choice| FlowRun {
                    account: choice.account.alias.clone(),
                    model: choice.model.into(),
                    effort: choice.effort.into(),
                })
                .collect(),
        });
    }
    // Older settings hand account, model and effort to the AI together.
    let whole = uses_ai && rules.accounts.is_none();
    Ok(Flow {
        ai: AiParts {
            tasks: uses_ai && !plan.scripted && mode != RoutingMode::Prompt,
            account: whole || rules.ai_account(),
            model: !rules.fixed && (whole || rules.ai_model()),
            effort: !rules.fixed && (whole || rules.ai_effort()),
        },
        scripted: plan.scripted,
        pickable: ai::pickable(&settings, &plan)?.into_iter().map(Into::into).collect(),
        tasks,
    })
}
