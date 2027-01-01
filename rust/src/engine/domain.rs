use crate::claude;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};

pub(super) const KINDS: [&str; 8] = [
    "Inspect", "Diagnose", "Design", "Change", "Verify", "Review", "Write", "Explain",
];
pub(super) const STATES: [&str; 4] = ["Ready", "Review", "Done", "Skipped"];
/// Task classes from the lightest work to the hardest.
pub(super) const LADDER: [&str; 6] = ["Quick", "Survey", "Reason", "Build", "Check", "Critical"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum RoutingMode {
    Prompt,
    Auto,
    #[default]
    Mission,
}

impl RoutingMode {
    pub fn parse(value: &str) -> Result<Self> {
        serde_json::from_value(Value::String(value.into()))
            .context("Choose Prompt, Auto or Mission for routingMode.")
    }
}

/// Who picks the account for a task. Settings saved before this existed have no
/// value. They keep the older rules: account order with preferred accounts, and
/// saved class choices under every preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum AccountRouting {
    /// Every task starts at the first account in the order.
    Off,
    /// The chat's AI picks between accounts with the same priority.
    Ai,
    /// Each task class follows its own account order.
    Custom,
}

impl AccountRouting {
    pub const ALL: [Self; 3] = [Self::Off, Self::Ai, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Ai => "Ai",
            Self::Custom => "Custom",
        }
    }
}

type Extra = Map<String, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Bindings {
    #[serde(default)]
    pub routing_mode: RoutingMode,
    #[serde(default)]
    pub model_preset: super::ModelPreset,
    #[serde(default)]
    pub effort_preset: Option<super::EffortPreset>,
    #[serde(default)]
    pub ai_routing: bool,
    #[serde(default = "on")]
    pub model_routing: bool,
    #[serde(default)]
    pub preferred_accounts: BTreeMap<String, String>,
    #[serde(default)]
    pub account_routing: Option<AccountRouting>,
    /// Account order by task class, used by `AccountRouting::Custom`. The first
    /// has the most priority. Accounts missing here follow in the usual order.
    #[serde(default)]
    pub class_order: BTreeMap<String, Vec<String>>,
    pub project_id: String,
    pub workspace: String,
    pub account_order: Vec<String>,
    #[serde(default)]
    pub ai_picker: super::assist::AiPicker,
    #[serde(default)]
    pub enhance: super::assist::Enhance,
    #[serde(default)]
    pub rotation_loop: bool,
    #[serde(default = "default_rotation_check_seconds")]
    pub rotation_check_seconds: u64,
    #[serde(default)]
    pub excluded_accounts: Vec<String>,
    #[serde(default)]
    pub fallback_at_one_percent: bool,
    /// Missing in settings from before the level could be chosen, which used 1.
    #[serde(default)]
    pub switch_at_percent: Option<i64>,
    #[serde(default)]
    pub custom_switch_levels: bool,
    /// Retry the work once with the Critical class when a check finds problems.
    #[serde(default)]
    pub escalate_on_failure: bool,
    /// Name read-only steps that an agent may run at the same time.
    #[serde(default)]
    pub parallel_read_only: bool,
    /// Let the chat's AI plan a request that no local rule recognizes.
    #[serde(default)]
    pub ask_ai_when_unsure: bool,
    /// Start on an account whose quota would otherwise reset unused.
    #[serde(default)]
    pub use_expiring_quota: bool,
    #[serde(flatten)]
    pub policy: Policy,
    pub accounts: Vec<Account>,
}

fn default_rotation_check_seconds() -> u64 {
    15
}

impl Bindings {
    /// Whether the chat's AI takes part in planning a request.
    pub fn uses_ai(&self) -> bool {
        // Only the chat's AI can rewrite a prompt.
        if self.enhance.on {
            return true;
        }
        if self.account_routing.is_none() {
            return self.ai_routing || self.model_preset == super::ModelPreset::Auto;
        }
        self.ai_routing
            || self.account_routing == Some(AccountRouting::Ai)
            || self.model_routing
                && (self.model_preset == super::ModelPreset::Auto
                    || self.effort_preset == Some(super::EffortPreset::Auto))
    }
}

fn on() -> bool {
    true
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Policy {
    pub fallback: String,
    #[serde(default)]
    pub allow_provider_change: bool,
    #[serde(default)]
    pub auto_route: bool,
    #[serde(default, deserialize_with = "null_default")]
    pub auto_execute: String,
}

#[derive(Debug, Default, PartialEq, Eq, PartialOrd, Ord, Clone, Copy, Deserialize, Serialize)]
pub(super) enum Priority {
    High,
    #[default]
    Medium,
    Low,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Account {
    #[serde(default)]
    pub priority: Priority,
    pub alias: String,
    pub label: String,
    pub driver: String,
    pub instance: String,
    pub soft_token_budget: Option<i64>,
    /// Percent left at which each limit moves work on, by T3 window ID.
    #[serde(default)]
    pub switch_levels: BTreeMap<String, i64>,
    pub models: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub profile_overrides: BTreeMap<String, ProfileOverride>,
    /// The model T3 starts new chats with on this account.
    #[serde(default)]
    pub default_model: Option<String>,
    /// By task class, the model to use where the account lacks the shared default.
    #[serde(skip)]
    pub stand_ins: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase", serialize = "camelCase"))]
pub(super) struct ProfileOverride {
    pub model: String,
    pub effort: String,
}

impl Account {
    pub fn option(&self) -> &'static str {
        match self.driver.as_str() {
            "codex" => "reasoningEffort",
            "antigravity" => "thought_level",
            // Gateways share T3's Claude driver and reject this option.
            "claudeAgent" if !claude::gateway(self.models.keys().map(String::as_str)) => "effort",
            _ => "",
        }
    }

    /// T3 option id and value. `default` sends nothing, so T3 applies its own level.
    pub fn choice<'a>(&self, effort: &'a str) -> Option<(&'static str, &'a str)> {
        let option = self.option();
        (!option.is_empty() && effort != "default").then_some((option, effort))
    }

    pub fn target(&self, model: &str, effort: &str) -> Value {
        json!({
            "providerInstanceId": self.instance,
            "model": model,
            "options": self.choice(effort).map_or_else(|| json!({}), |(id, value)| json!({ (id): value }))
        })
    }

    /// Only these providers have columns in the shared profile table.
    fn shared_defaults(&self) -> bool {
        matches!(self.driver.as_str(), "codex" | "antigravity")
    }

    pub fn supports(&self, model: &str, effort: &str) -> bool {
        self.models
            .get(model)
            .is_some_and(|levels| levels.iter().any(|level| level == effort))
    }

    /// The closest effort level the model supports.
    pub fn fit<'a>(&'a self, model: &str, effort: &'a str) -> &'a str {
        let Some(levels) = self.models.get(model) else {
            return effort;
        };
        if levels.iter().any(|level| level == effort) {
            return effort;
        }
        let rank = |level: &str| super::preset::LEVELS.iter().position(|l| *l == level);
        rank(effort)
            .and_then(|wanted| {
                levels
                    .iter()
                    .filter_map(|level| Some((rank(level)?.abs_diff(wanted), level)))
                    .min_by_key(|(distance, _)| *distance)
            })
            .map_or(&levels[0], |(_, level)| level)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Routes {
    pub profiles: Vec<Profile>,
    pub rules_by_kind: Vec<Rule>,
    pub high_risk: Vec<String>,
    pub small_change: Vec<String>,
    pub max_tasks: usize,
    #[serde(default)]
    pub add_inspection: bool,
    #[serde(default)]
    pub add_verification: bool,
    #[serde(default)]
    pub add_risk_review: bool,
    /// Custom goals for planner-added steps, by workflow style, then slot.
    /// An empty or missing entry keeps the built-in goal.
    #[serde(default)]
    pub step_prompts: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase", serialize = "camelCase"))]
pub(super) struct Profile {
    pub name: String,
    pub codex: String,
    pub antigravity: String,
    pub effort: String,
    /// Shared defaults for the other providers, by `provider_family`. Accounts
    /// without the saved model keep the automatic choice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, ProfileOverride>,
}

/// Groups accounts that share a column of model defaults. Gateways run on T3's
/// Claude agent but serve other vendors' models.
pub fn provider_family<'a>(driver: &'a str, models: impl Iterator<Item = &'a str>) -> &'a str {
    match driver {
        "claudeAgent" if claude::gateway(models) => "gateway",
        "claudeAgent" => "claude",
        other => other,
    }
}

/// Pick the starting model for providers without shared profile defaults.
/// Claude accounts follow the task class. Gateways prefer their free router.
pub fn default_model<'a>(
    profile: &str,
    models: impl Iterator<Item = &'a str> + Clone,
) -> Option<&'a str> {
    let family = |name: &str| {
        models
            .clone()
            .filter(|id| id.starts_with("claude-") && id.contains(name))
            .max_by_key(|id| release(id))
    };
    let preferred = match profile {
        "Quick" | "Survey" => ["haiku", "sonnet", "opus"],
        "Reason" | "Critical" => ["opus", "sonnet", "haiku"],
        _ => ["sonnet", "opus", "haiku"],
    };
    models
        .clone()
        .find(|id| *id == "openrouter/free")
        .or_else(|| preferred.into_iter().find_map(family))
        .or_else(|| models.clone().next())
}

impl Profile {
    /// The saved choice for this account, or the built-in one.
    pub fn selection<'a>(&'a self, account: &'a Account) -> (&'a str, &'a str) {
        account
            .profile_overrides
            .get(&self.name)
            .map_or_else(|| self.builtin(account), |c| (&c.model, &c.effort))
    }

    pub fn builtin<'a>(&'a self, account: &'a Account) -> (&'a str, &'a str) {
        if !account.shared_defaults() {
            let family = provider_family(&account.driver, account.models.keys().map(String::as_str));
            if let Some(saved) = self.providers.get(family)
                && let Some(levels) = account.models.get(&saved.model)
            {
                let effort = if levels.contains(&saved.effort) { &saved.effort } else { &levels[0] };
                return (&saved.model, effort);
            }
            let model = default_model(&self.name, account.models.keys().map(String::as_str))
                .expect("validated catalog");
            return (model, &account.models[model][0]);
        }
        let shared = self.shared(&account.driver);
        let model = account.stand_ins.get(&self.name).map_or(shared, String::as_str);
        (model, account.fit(model, &self.effort))
    }

    fn shared(&self, driver: &str) -> &str {
        if driver == "codex" { &self.codex } else { &self.antigravity }
    }
}

/// Version numbers that compare by size, so 5-10 is newer than 5-9. A build date
/// such as 20260115 is left out, because it only marks a snapshot of a version.
fn release(id: &str) -> Vec<u32> {
    version(id).1.into_iter().filter(|n| *n < 10_000).collect()
}

/// A model ID without its version numbers, and those numbers.
fn version(id: &str) -> (Vec<&str>, Vec<u32>) {
    let (numbers, name): (Vec<_>, Vec<_>) = id
        .split('-')
        .partition(|part| part.split('.').all(|n| n.parse::<u32>().is_ok()));
    (name, numbers.iter().flat_map(|part| part.split('.')).filter_map(|n| n.parse().ok()).collect())
}

/// Accounts of one provider can offer different models. Where an account lacks
/// the shared default of a class, use another version of that model, then the
/// model of the closest class, then the one T3 itself starts with.
fn stand_in(account: &Account, class: &Profile, profiles: &[Profile]) -> Option<String> {
    let has = |id: &str| account.models.contains_key(id);
    // The shared default itself, or its newest version on this account.
    let known = |class: &Profile| {
        let shared = class.shared(&account.driver);
        if has(shared) {
            return Some(shared.to_owned());
        }
        let family = version(shared).0;
        let same = account.models.keys().filter(|id| version(id).0 == family);
        same.max_by_key(|id| version(id).1).cloned()
    };
    if has(class.shared(&account.driver)) {
        return None;
    }
    if let Some(id) = known(class) {
        return Some(id);
    }
    let place = |name: &str| LADDER.iter().position(|n| *n == name).unwrap_or(3);
    let own = place(&class.name);
    profiles
        .iter()
        .filter_map(|other| Some((place(&other.name), known(other)?)))
        // On a tie the harder class wins.
        .min_by_key(|(at, _)| (at.abs_diff(own), usize::MAX - at))
        .map(|(_, id)| id)
        .or_else(|| account.default_model.clone().filter(|id| has(id)))
        .or_else(|| account.models.keys().next().cloned())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Rule {
    pub kind: String,
    pub profile: String,
    pub triggers: Vec<String>,
}

pub(super) struct Settings {
    pub local: Bindings,
    pub routes: Routes,
    pub workflow: String,
}

impl Settings {
    pub fn parse(bindings: &Value, routes: &Value) -> Result<Self> {
        let local = serde_json::from_value(bindings.clone()).context("Invalid bindings")?;
        let workflow = crate::mission_profiles::style(bindings, routes).to_owned();
        let routes = serde_json::from_value(routes.clone()).context("Invalid routes")?;
        let mut settings = Self {
            local,
            routes,
            workflow,
        };
        for account in settings.local.accounts.iter_mut().filter(|a| a.shared_defaults()) {
            account.stand_ins = settings
                .routes
                .profiles
                .iter()
                .filter_map(|p| Some((p.name.clone(), stand_in(account, p, &settings.routes.profiles)?)))
                .collect();
        }
        if settings.local.policy.auto_execute.is_empty() {
            settings.local.policy.auto_execute = "ConfirmFirst".into();
        }
        settings.validate()?;
        Ok(settings)
    }

    pub fn account(&self, alias: &str) -> Result<&Account> {
        self.local
            .accounts
            .iter()
            .find(|account| account.alias == alias)
            .with_context(|| format!("Unknown account alias '{alias}'. Check bindings.local.json."))
    }

    pub fn profile(&self, name: &str) -> Result<&Profile> {
        self.routes
            .profiles
            .iter()
            .find(|profile| profile.name == name)
            .with_context(|| format!("Unknown routing profile '{name}'. Check routes.json."))
    }

    /// The task's own class, or one class for every task when model routing is off.
    pub fn routed_profile(&self, name: &str, fixed: bool) -> Result<&Profile> {
        if fixed {
            self.profile("Build").or_else(|_| self.profile("Reason"))
        } else {
            self.profile(name)
        }
    }

    pub fn validate_policy(&self, policy: &Policy, order: &[String]) -> Result<()> {
        ensure!(
            ["Off", "Ask", "Automatic"].contains(&policy.fallback.as_str()),
            "Choose Off, Ask or Automatic for fallback."
        );
        ensure!(
            ["ConfirmFirst", "Automatic"].contains(&policy.auto_execute.as_str()),
            "Choose ConfirmFirst or Automatic for AutoExecute."
        );
        ensure!(!order.is_empty(), "Select at least one authorized account.");
        unique(order.iter().map(String::as_str), "account in the order")?;
        for alias in order {
            self.account(alias)?;
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let local = &self.local;
        let routes = &self.routes;
        identifier(&local.project_id)?;
        ensure!(
            absolute_path(&local.workspace),
            "Missing absolute T3 project path."
        );
        ensure!(
            !local.accounts.is_empty(),
            "Configure accounts in bindings.local.json."
        );
        unique(
            local.accounts.iter().map(|account| account.alias.as_str()),
            "alias",
        )?;
        unique(
            local
                .accounts
                .iter()
                .map(|account| account.instance.as_str()),
            "provider instance",
        )?;
        ensure!(
            local.switch_at_percent.is_none_or(|n| (1..=99).contains(&n)),
            "SwitchAtPercent must be between 1 and 99."
        );
        for account in &local.accounts {
            ensure!(
                account.switch_levels.iter().all(|(id, n)| valid_text(id, 100) && (0..=99).contains(n)),
                "Switch levels for {} must be between 0 and 99.",
                account.alias
            );
            ensure!(
                identifier(&account.driver).is_ok()
                    && valid_text(&account.label, 100)
                    && !account.models.is_empty(),
                "Invalid driver, label or model list for {}.",
                account.alias
            );
            ensure!(
                account
                    .soft_token_budget
                    .is_none_or(|value| (1000..=50_000_000).contains(&value)),
                "SoftTokenBudget for {} must be between 1,000 and 50,000,000 tokens (or null).",
                account.alias
            );
            let mut ids = HashSet::new();
            for id in account.models.keys() {
                model_id(id)?;
                ensure!(
                    ids.insert(id.to_ascii_lowercase()),
                    "Duplicate model in configuration."
                );
            }
            for levels in account.models.values() {
                ensure!(
                    !levels.is_empty(),
                    "No effort levels for a configured model."
                );
                ensure!(
                    !account.option().is_empty() || levels == &["default"],
                    "Use default effort for model-only providers"
                );
                unique(levels.iter().map(String::as_str), "reasoning level")?;
            }
            for (name, custom) in &account.profile_overrides {
                self.profile(name)?;
                ensure!(
                    account.supports(&custom.model, &custom.effort),
                    "{} does not support {} at {} effort for {}.",
                    account.alias,
                    custom.model,
                    custom.effort,
                    name
                );
            }
        }
        self.validate_policy(&local.policy, &local.account_order)?;

        ensure!(
            (1..=18).contains(&routes.max_tasks),
            "MaxTasks must be between 1 and 18."
        );
        for (style, prompts) in &routes.step_prompts {
            for (slot, text) in prompts {
                ensure!(
                    super::planner::STEP_SLOTS.contains(&slot.as_str()),
                    "Unknown step prompt '{slot}' in workflow {style}."
                );
                ensure!(
                    utf16_len(text) <= 2300 && !text.contains('\0'),
                    "The {slot} step prompt for {style} must be at most 2,300 characters."
                );
            }
        }
        unique(
            routes.profiles.iter().map(|profile| profile.name.as_str()),
            "profile",
        )?;
        unique(
            routes.rules_by_kind.iter().map(|rule| rule.kind.as_str()),
            "task kind",
        )?;
        ensure!(
            routes.rules_by_kind.len() == KINDS.len()
                && routes
                    .rules_by_kind
                    .iter()
                    .all(|rule| KINDS.contains(&rule.kind.as_str())),
            "Keep one rule for each built-in task kind."
        );
        for profile in &routes.profiles {
            identifier(&profile.codex)?;
            identifier(&profile.antigravity)?;
            identifier(&profile.effort)?;
            ensure!(
                local.accounts.iter().any(|account| {
                    let (model, effort) = profile.selection(account);
                    account.supports(model, effort)
                }),
                "No configured account supports profile {}.",
                profile.name
            );
        }
        for name in ["Quick", "Critical", "Reason"] {
            self.profile(name)?;
        }
        for rule in &routes.rules_by_kind {
            self.profile(&rule.profile)?;
            phrases(&rule.triggers)?;
        }
        phrases(&routes.high_risk)?;
        phrases(&routes.small_change)?;
        Ok(())
    }
}

/// Saved mission key with the user's own text, when the AI improved the prompt.
pub(super) const ORIGINAL_PROMPT: &str = "OriginalPrompt";
/// Saved mission key listing the settings that were changed for its project only.
pub(super) const OWN_POLICY: &str = "OwnPolicy";
/// Saved mission key with the accounts whose quota was about to reset unused.
pub(super) const EXPIRING: &str = "ExpiringQuota";
/// Saved task key on the steps that a failed check added.
pub(super) const ESCALATED: &str = "Escalated";

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Mission {
    pub routing_mode: RoutingMode,
    #[serde(default)]
    pub model_preset: super::ModelPreset,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort_preset: Option<super::EffortPreset>,
    /// Absent in plans made before account routing existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_routing: Option<AccountRouting>,
    pub scripted: bool,
    /// Planned with model routing off. Absent in older plans.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fixed_model: bool,
    pub objective: String,
    pub notes: String,
    #[serde(deserialize_with = "null_default")]
    pub workspace_key: String,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    #[serde(flatten)]
    pub policy: Policy,
    pub limited: Vec<String>,
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub quota_limited: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub session_tokens: BTreeMap<String, i32>,
    pub project: crate::project::Project,
    pub calibration: BTreeMap<String, Vec<f64>>,
    pub thread_id: String,
    pub last_run: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            fallback: String::new(),
            allow_provider_change: false,
            auto_route: false,
            auto_execute: "ConfirmFirst".into(),
        }
    }
}

impl Mission {
    pub fn host_supports(&self, account: &Account, model: &str) -> bool {
        self.extra.get("HostTargets").is_none_or(|targets| {
            targets[&account.instance].as_array().is_some_and(|models| {
                models.iter().any(|entry| entry == model)
            })
        })
    }

    pub fn host_accepts(&self, account: &Account) -> bool {
        self.extra.get("HostTargets").is_none_or(|targets| {
            targets[&account.instance].as_array().is_some_and(|models| !models.is_empty())
        }) && (self.policy.allow_provider_change
            || self.extra.get("HostDriver").is_none_or(|driver| driver == &account.driver))
    }

    /// The account whose provider every task stays with when provider change is
    /// off. An excluded account cannot run a task, so it does not decide this.
    pub fn anchor<'a>(&self, settings: &'a Settings) -> Result<&'a Account> {
        let excluded = &settings.local.excluded_accounts;
        let alias = self
            .order
            .iter()
            .find(|alias| !excluded.contains(alias))
            .or(self.order.first())
            .context("Select at least one authorized account.")?;
        settings.account(alias)
    }

    pub fn create(settings: &Settings, objective: String, workspace_key: String) -> Result<Self> {
        ensure!(
            valid_text(&objective, 24_000),
            "Enter a mission of 1 to 24,000 characters."
        );
        Ok(Self {
            objective,
            workspace_key,
            model_preset: settings.local.model_preset,
            effort_preset: settings.local.effort_preset,
            account_routing: settings.local.account_routing,
            fixed_model: !settings.local.model_routing,
            order: settings.local.account_order.clone(),
            policy: settings.local.policy.clone(),
            ..Self::default()
        })
    }

    pub fn parse(raw: &Value, settings: &Settings, workspace: &str) -> Result<Self> {
        let mut mission: Self =
            serde_json::from_value(raw.clone()).context("Invalid saved mission")?;
        if raw.get("AutoExecute").is_none() {
            mission.policy.auto_execute = "ConfirmFirst".into();
        } else if mission.policy.auto_execute.is_empty() {
            mission
                .policy
                .auto_execute
                .clone_from(&settings.local.policy.auto_execute);
        }
        Self::check_workspace(raw, workspace)?;
        mission.workspace_key = workspace.to_owned();
        mission.validate(settings)?;
        Ok(mission)
    }

    pub fn check_workspace(raw: &Value, workspace: &str) -> Result<()> {
        if let Some(key) = raw.get("WorkspaceKey").filter(|key| !key.is_null()) {
            let key = key.as_str().context("Invalid saved workspace key.")?;
            ensure!(
                key.is_empty() || key.to_lowercase() == workspace.to_lowercase(),
                "Saved mission belongs to a different workspace."
            );
        }
        Ok(())
    }

    pub fn preserve_policy(&mut self, previous: Self) {
        // New requests follow the current defaults. Only settings changed for this
        // project with router_policy carry over.
        let own: Vec<String> = previous
            .extra
            .get(OWN_POLICY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        for key in &own {
            match key.as_str() {
                "order" => self.order.clone_from(&previous.order),
                "fallback" => self.policy.fallback.clone_from(&previous.policy.fallback),
                "allowProviderChange" => {
                    self.policy.allow_provider_change = previous.policy.allow_provider_change;
                }
                "autoRoute" => self.policy.auto_route = previous.policy.auto_route,
                "autoExecute" => {
                    self.policy.auto_execute.clone_from(&previous.policy.auto_execute);
                }
                _ => {}
            }
        }
        if !own.is_empty() {
            self.extra.insert(OWN_POLICY.into(), json!(own));
        }
        self.limited = previous.limited;
        self.quota_limited = previous.quota_limited;
        self.session_tokens = previous.session_tokens;
        self.thread_id = previous.thread_id;
        self.last_run = previous.last_run;
        if self.routing_mode == previous.routing_mode && self.routing_mode != RoutingMode::Prompt {
            self.notes = previous.notes;
        }
        if let Some(sender) = previous.extra.get("PlanningSender") {
            self.extra.insert("PlanningSender".into(), sender.clone());
        }
    }

    // Refresh only automatic limits. A manual exclusion is never cleared by a poll.
    pub fn sync_quota(&mut self, blocked: &[String]) {
        self.limited.retain(|a| !self.quota_limited.contains(a));
        self.quota_limited.clear();
        for alias in &self.order {
            if blocked.contains(alias) && !self.limited.contains(alias) {
                self.limited.push(alias.clone());
                self.quota_limited.push(alias.clone());
            }
        }
    }

    pub fn next(&self) -> Option<usize> {
        self.tasks.iter().position(|task| !task.finished())
    }

    pub fn used_tokens(&self, alias: &str) -> i32 {
        self.session_tokens.get(alias).copied().unwrap_or_default()
    }

    pub fn record_tokens(&mut self, alias: &str, used: i32) {
        let total = self.session_tokens.entry(alias.to_owned()).or_default();
        *total = total.saturating_add(used);
    }

    pub fn validate(&self, settings: &Settings) -> Result<()> {
        ensure!(
            valid_text(&self.objective, 24_000)
                && utf16_len(&self.notes) <= 4000
                && valid_workspace_key(&self.workspace_key)
                && (1..=18).contains(&self.tasks.len())
                && (!self.scripted || self.routing_mode == RoutingMode::Mission)
                && (self.routing_mode != RoutingMode::Prompt
                    || (self.tasks.len() == 1
                        && self.tasks[0].goal == self.objective
                        && self.notes.is_empty())),
            "Invalid mission or task count."
        );
        if !self.thread_id.is_empty() {
            identifier(&self.thread_id)?;
        }
        if !self.last_run.is_empty() {
            identifier(&self.last_run)?;
            identifier(&self.thread_id)?;
        }
        settings.validate_policy(&self.policy, &self.order)?;
        unique(self.limited.iter().map(String::as_str), "exhausted account")?;
        for alias in &self.limited {
            settings.account(alias)?;
        }
        for (alias, used) in &self.session_tokens {
            settings.account(alias)?;
            ensure!(*used >= 0, "Session token usage cannot be negative.");
        }
        for task in &self.tasks {
            ensure!(
                KINDS.contains(&task.kind.as_str())
                    && STATES.contains(&task.state.as_str())
                    && valid_text(
                        &task.goal,
                        if self.routing_mode == RoutingMode::Prompt {
                            24_000
                        } else {
                            2400
                        }
                    )
                    && valid_text(&task.reason, 600)
                    && utf16_len(&task.handoff) <= 1200
                    && utf16_len(&task.receipt) <= 500,
                "Invalid task or task state."
            );
            settings.profile(&task.profile)?;
            if let Some(route) = &task.ai_route {
                identifier(&route.account)?;
                model_id(&route.model)?;
                identifier(&route.effort)?;
            }
            if !task.pin.is_empty() {
                settings.account(&task.pin)?;
            }
            if !task.model.is_empty() {
                model_id(&task.model)?;
            }
            if !task.effort.is_empty() {
                identifier(&task.effort)?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct AiRoute {
    pub account: String,
    pub model: String,
    pub effort: String,
}

#[derive(Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Task {
    pub goal: String,
    pub kind: String,
    pub profile: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_route: Option<AiRoute>,
    #[serde(deserialize_with = "null_default")]
    pub pin: String,
    #[serde(deserialize_with = "null_default")]
    pub model: String,
    #[serde(deserialize_with = "null_default")]
    pub effort: String,
    pub state: String,
    pub handoff: String,
    pub receipt: String,
    pub attempted: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Task {
    fn default() -> Self {
        Self {
            goal: String::new(),
            kind: String::new(),
            profile: String::new(),
            reason: String::new(),
            ai_route: None,
            pin: String::new(),
            model: String::new(),
            effort: String::new(),
            state: "Ready".into(),
            handoff: String::new(),
            receipt: String::new(),
            attempted: false,
            extra: Extra::new(),
        }
    }
}

impl Task {
    pub fn finished(&self) -> bool {
        matches!(self.state.as_str(), "Done" | "Skipped")
    }
}

pub(super) fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

pub(super) fn truncate_utf16(value: &str, max: usize) -> &str {
    let mut remaining = max;
    for (index, ch) in value.char_indices() {
        let Some(next) = remaining.checked_sub(ch.len_utf16()) else {
            return &value[..index];
        };
        remaining = next;
    }
    value
}

pub(super) fn valid_workspace_key(value: &str) -> bool {
    utf16_len(value) <= 500 && !value.contains('\0')
}

pub(super) fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && utf16_len(value) <= max && !value.contains('\0')
}

fn identifier(value: &str) -> Result<()> {
    ensure!(
        (1..=180).contains(&value.len())
            && value.as_bytes()[0].is_ascii_alphanumeric()
            && value
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"_.:-".contains(&ch)),
        "Invalid or missing identifier. Use the exact ID from T3."
    );
    Ok(())
}

pub(crate) fn model_id(value: &str) -> Result<()> {
    ensure!(value.len() <= 180, "Model ID too long");
    value.split('/').try_for_each(identifier)
}

fn unique<'a>(values: impl IntoIterator<Item = &'a str>, description: &str) -> Result<()> {
    let mut seen = HashSet::new();
    for value in values {
        identifier(value)?;
        ensure!(
            seen.insert(value.to_ascii_lowercase()),
            "Duplicate {description} in configuration."
        );
    }
    Ok(())
}

fn phrases(values: &[String]) -> Result<()> {
    ensure!(
        (1..=200).contains(&values.len()) && values.iter().all(|value| valid_text(value, 100)),
        "A keyword list is empty or invalid."
    );
    Ok(())
}

fn absolute_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    !value.contains('\0')
        && (value.starts_with('/')
            || value.starts_with(r"\\")
            || (bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && b"/\\".contains(&bytes[2])))
}

fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
