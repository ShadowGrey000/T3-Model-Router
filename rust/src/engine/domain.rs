use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

pub(super) const KINDS: [&str; 8] = [
    "Inspect", "Diagnose", "Design", "Change", "Verify", "Review", "Write", "Explain",
];
pub(super) const STATES: [&str; 4] = ["Ready", "Review", "Done", "Skipped"];

type Extra = Map<String, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Bindings {
    pub project_id: String,
    pub workspace: String,
    pub account_order: Vec<String>,
    #[serde(flatten)]
    pub policy: Policy,
    pub accounts: Vec<Account>,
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

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Account {
    pub alias: String,
    pub label: String,
    pub driver: String,
    pub instance: String,
    pub soft_token_budget: Option<i64>,
    pub models: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub profile_overrides: BTreeMap<String, ProfileOverride>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase", serialize = "camelCase"))]
pub(super) struct ProfileOverride {
    pub model: String,
    pub effort: String,
}

impl Account {
    pub fn option(&self) -> &'static str {
        if self.driver == "codex" {
            "reasoningEffort"
        } else {
            "thought_level"
        }
    }

    pub fn supports(&self, model: &str, effort: &str) -> bool {
        self.models
            .get(model)
            .is_some_and(|levels| levels.iter().any(|level| level == effort))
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
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase", serialize = "camelCase"))]
pub(super) struct Profile {
    pub name: String,
    pub codex: String,
    pub antigravity: String,
    pub effort: String,
}

impl Profile {
    pub fn selection<'a>(&'a self, account: &'a Account) -> (&'a str, &'a str) {
        if let Some(custom) = account.profile_overrides.get(&self.name) {
            return (&custom.model, &custom.effort);
        }
        let model = if account.driver == "codex" {
            &self.codex
        } else {
            &self.antigravity
        };
        (model, &self.effort)
    }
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
}

impl Settings {
    pub fn parse(bindings: &Value, routes: &Value) -> Result<Self> {
        let local = serde_json::from_value(bindings.clone()).context("Invalid bindings")?;
        let routes = serde_json::from_value(routes.clone()).context("Invalid routes")?;
        let mut settings = Self { local, routes };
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
        for account in &local.accounts {
            ensure!(
                ["codex", "antigravity"].contains(&account.driver.as_str())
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
            unique(account.models.keys().map(String::as_str), "model")?;
            for levels in account.models.values() {
                ensure!(
                    !levels.is_empty(),
                    "No effort levels for a configured model."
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

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Mission {
    pub objective: String,
    pub notes: String,
    #[serde(deserialize_with = "null_default")]
    pub workspace_key: String,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    #[serde(flatten)]
    pub policy: Policy,
    pub limited: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub session_tokens: BTreeMap<String, i32>,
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
    pub fn create(settings: &Settings, objective: String, workspace_key: String) -> Result<Self> {
        ensure!(
            valid_text(&objective, 24_000),
            "Enter a mission of 1 to 24,000 characters."
        );
        Ok(Self {
            objective,
            workspace_key,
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
        self.order = previous.order;
        self.policy = previous.policy;
        self.limited = previous.limited;
        self.session_tokens = previous.session_tokens;
        self.thread_id = previous.thread_id;
        self.last_run = previous.last_run;
        self.notes = previous.notes;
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
                && (1..=settings.routes.max_tasks).contains(&self.tasks.len()),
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
                    && valid_text(&task.goal, 2400)
                    && valid_text(&task.reason, 600)
                    && utf16_len(&task.handoff) <= 1200
                    && utf16_len(&task.receipt) <= 500,
                "Invalid task or task state."
            );
            settings.profile(&task.profile)?;
            if !task.pin.is_empty() {
                settings.account(&task.pin)?;
            }
            for value in [&task.model, &task.effort] {
                if !value.is_empty() {
                    identifier(value)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Task {
    pub goal: String,
    pub kind: String,
    pub profile: String,
    pub reason: String,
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
