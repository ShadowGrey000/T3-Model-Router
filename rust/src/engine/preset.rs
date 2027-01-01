use super::domain::{Account, AccountRouting, Bindings, LADDER, Mission, Priority, Profile, Settings};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Effort levels from lowest to highest. Persistent and Claude's ultrathink are
/// opt-in, and provider-specific levels have no place on this scale.
pub(super) const LEVELS: [&str; 6] = ["low", "medium", "high", "xhigh", "max", "ultra"];

/// The next deeper effort level the model offers.
pub(super) fn deeper(account: &super::domain::Account, model: &str, effort: &str) -> Option<String> {
    let rank = |level: &str| LEVELS.iter().position(|l| *l == level);
    let now = rank(effort)?;
    let levels = account.models.get(model)?;
    levels.iter().filter(|level| rank(level).is_some_and(|n| n > now)).min_by_key(|level| rank(level)).cloned()
}

/// The settings that decide what a task runs on. A saved plan keeps its own copy,
/// so later changes apply to new requests only.
#[derive(Clone, Copy)]
pub(super) struct Rules {
    pub accounts: Option<AccountRouting>,
    pub model: ModelPreset,
    pub effort: Option<EffortPreset>,
    /// Model routing is off: one model per account for every task.
    pub fixed: bool,
}

impl From<&Bindings> for Rules {
    fn from(b: &Bindings) -> Self {
        Self {
            accounts: b.account_routing,
            model: b.model_preset,
            effort: b.effort_preset,
            fixed: !b.model_routing,
        }
    }
}

impl From<&Mission> for Rules {
    fn from(m: &Mission) -> Self {
        Self {
            accounts: m.account_routing,
            model: m.model_preset,
            effort: m.effort_preset,
            fixed: m.fixed_model,
        }
    }
}

impl Rules {
    pub fn ai_account(self) -> bool {
        self.accounts == Some(AccountRouting::Ai)
    }

    pub fn ai_model(self) -> bool {
        !self.fixed && self.model == ModelPreset::Auto
    }

    pub fn ai_effort(self) -> bool {
        !self.fixed && self.effort == Some(EffortPreset::Auto)
    }

    /// The class's starting model and effort on an account, before presets move it.
    /// Saved choices belong to the Custom presets. With Auto they are what the AI
    /// starts from, and what runs when a task moves to another account.
    pub fn pick<'a>(self, class: &'a Profile, account: &'a Account) -> (&'a str, &'a str) {
        let always = self.accounts.is_none() || self.fixed;
        let saved = account.profile_overrides.get(&class.name);
        let model = saved.filter(|_| {
            always || matches!(self.model, ModelPreset::Custom | ModelPreset::Auto)
        });
        let effort = saved.filter(|_| {
            always || matches!(self.effort, Some(EffortPreset::Custom | EffortPreset::Auto))
        });
        if let (Some(model), Some(effort)) = (model, effort) {
            return (&model.model, &effort.effort);
        }
        let builtin = class.builtin(account);
        if model.is_none() && effort.is_none() {
            return builtin;
        }
        let model = model.map_or(builtin.0, |c| c.model.as_str());
        let effort = effort.map_or(builtin.1, |c| c.effort.as_str());
        (model, account.fit(model, effort))
    }

    /// Apply the presets to a starting model and effort.
    pub fn adjust<'a>(
        self,
        settings: &'a Settings,
        account: &'a Account,
        model: &'a str,
        effort: &'a str,
        keep_model: bool,
    ) -> (&'a str, &'a str) {
        if self.fixed {
            return (model, effort);
        }
        self.shift(settings, account, model, effort, keep_model)
    }

    /// `effort_preset` is absent in settings saved before it existed. The model
    /// preset then moves effort too, as it did in those versions.
    fn shift<'a>(
        self,
        settings: &'a Settings,
        account: &'a Account,
        model: &'a str,
        effort: &'a str,
        keep_model: bool,
    ) -> (&'a str, &'a str) {
        let (models, linked) = match self.model {
            ModelPreset::Default | ModelPreset::Auto | ModelPreset::Custom => (0, 0),
            ModelPreset::Light => (-1, -1),
            ModelPreset::Medium => (0, 1),
            ModelPreset::High => (1, 2),
            ModelPreset::Ultra => (2, 3),
            ModelPreset::Max => (6, 4),
        };
        let steps = self.effort.map_or(linked, EffortPreset::steps);
        if models == 0 && steps == 0 {
            return (model, effort);
        }
        // Rank by the user's task defaults, never by provider ID or catalog order.
        // An AI-selected specialist outside this ladder keeps its model.
        let mut tiers = Vec::new();
        if !keep_model && models != 0 {
            for name in LADDER {
                if let Ok(profile) = settings.profile(name) {
                    let (id, _) = self.pick(profile, account);
                    if account.models.contains_key(id) {
                        // When classes share a model, its highest class wins.
                        tiers.retain(|&other| other != id);
                        tiers.push(id);
                    }
                }
            }
        }
        let target = tiers
            .iter()
            .position(|&id| id == model)
            .map(|i| tiers[i.saturating_add_signed(models).min(tiers.len() - 1)])
            .unwrap_or(model);
        let levels = LEVELS;
        if steps == 0 && account.supports(target, effort) {
            return (target, effort);
        }
        // `default` sends no option, so shift from the level T3 itself would use.
        let from = if effort == "default" && account.option() == "effort" {
            crate::claude::usual(model)
        } else {
            effort
        };
        let Some(base) = levels.iter().position(|&e| e == from) else {
            return if account.supports(target, effort) {
                (target, effort)
            } else {
                (model, effort)
            };
        };
        let desired = base.saturating_add_signed(steps).min(levels.len() - 1);
        let choose = |id: &str| {
            levels
                .iter()
                .enumerate()
                .filter(|(i, e)| {
                    (steps == 0 || if steps < 0 { *i <= base } else { *i >= base })
                        && account.supports(id, e)
                })
                .min_by_key(|(i, _)| i.abs_diff(desired))
                .map(|(_, e)| *e)
        };
        if let Some(level) = choose(target) {
            (target, level)
        } else {
            (model, choose(model).unwrap_or(effort))
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum ModelPreset {
    #[default]
    Default,
    Auto,
    /// The user's own model for each class and account.
    Custom,
    Light,
    Medium,
    High,
    #[serde(alias = "Extra High")]
    Ultra,
    #[serde(alias = "Super High")]
    Max,
}

impl ModelPreset {
    pub const ALL: [Self; 8] = [
        Self::Default,
        Self::Auto,
        Self::Custom,
        Self::Light,
        Self::Medium,
        Self::High,
        Self::Ultra,
        Self::Max,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Auto => "Auto",
            Self::Custom => "Custom",
            Self::Light => "Light",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
            Self::Max => "Max",
        }
    }

    /// `effort_split` is true once an effort preset is saved. The model preset
    /// then leaves effort alone.
    pub fn hint(self, effort_split: bool) -> &'static str {
        if effort_split {
            return match self {
                Self::Default => "Use the models set for each task class.",
                Self::Auto => "Chat AI picks the model for each task.",
                Self::Custom => "Use the models you set in the Custom tab.",
                Self::Light => "Use a model one tier lower.",
                Self::Medium => "Keep the models set for each task class.",
                Self::High => "Use a model one tier higher.",
                Self::Ultra => "Use a model two tiers higher.",
                Self::Max => "Use each account's top model.",
            };
        }
        match self {
            Self::Auto => "Chat AI chooses the account, model and effort for each task. Your Models settings guide it and cover fallback accounts.",
            Self::Default => "Use your usual model and effort for each task.",
            Self::Custom => "Use the models you saved for each account and class.",
            Self::Light => "Lower the model and effort by one level where available.",
            Self::Medium => "Keep the model and raise effort by one level.",
            Self::High => "Raise the model by one level and effort by two.",
            Self::Ultra => "Raise the model by two levels and effort by three.",
            Self::Max => "Use the top configured model tier and raise effort by four levels.",
        }
    }
}

/// Moves reasoning effort without changing the model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum EffortPreset {
    Lower,
    #[default]
    Default,
    /// The chat's AI picks the effort for each task.
    Auto,
    /// The user's own effort for each class and account.
    Custom,
    Higher,
    Extra,
    Ultra,
    Max,
}

impl EffortPreset {
    pub const ALL: [Self; 8] = [
        Self::Default,
        Self::Auto,
        Self::Custom,
        Self::Lower,
        Self::Higher,
        Self::Extra,
        Self::Ultra,
        Self::Max,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lower => "Lower",
            Self::Default => "Default",
            Self::Auto => "Auto",
            Self::Custom => "Custom",
            Self::Higher => "Higher",
            Self::Extra => "Extra",
            Self::Ultra => "Ultra",
            Self::Max => "Max",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Lower => "Lower effort by one level.",
            Self::Default => "Keep each task's own effort.",
            Self::Auto => "Chat AI picks the effort for each task.",
            Self::Custom => "Use the effort you set in the Custom tab.",
            Self::Higher => "Raise effort by one level.",
            Self::Extra => "Raise effort by two levels.",
            Self::Ultra => "Raise effort by three levels.",
            Self::Max => "Raise effort by four levels, up to the highest the model supports.",
        }
    }

    fn steps(self) -> isize {
        match self {
            Self::Lower => -1,
            Self::Default | Self::Auto | Self::Custom => 0,
            Self::Higher => 1,
            Self::Extra => 2,
            Self::Ultra => 3,
            Self::Max => 4,
        }
    }
}

/// Split a combined preset into separate model and effort presets with the same
/// result. Returns false when they are already separate.
pub fn split_presets(bindings: &mut Value) -> bool {
    if bindings.get("EffortPreset").is_some() {
        return false;
    }
    let model: ModelPreset =
        serde_json::from_value(bindings["ModelPreset"].clone()).unwrap_or_default();
    let effort = match model {
        ModelPreset::Default | ModelPreset::Auto | ModelPreset::Custom => EffortPreset::Default,
        ModelPreset::Light => EffortPreset::Lower,
        ModelPreset::Medium => EffortPreset::Higher,
        ModelPreset::High => EffortPreset::Extra,
        ModelPreset::Ultra => EffortPreset::Ultra,
        ModelPreset::Max => EffortPreset::Max,
    };
    // Medium only ever raised effort.
    if model == ModelPreset::Medium {
        bindings["ModelPreset"] = serde_json::json!(ModelPreset::Default);
    }
    bindings["EffortPreset"] = serde_json::json!(effort);
    true
}

/// Move settings saved before account routing existed to the separate account,
/// model and effort choices, keeping what they did. Returns false when they
/// already are.
pub fn split_routing(bindings: &mut Value) -> bool {
    if bindings.get("AccountRouting").is_some_and(|v| !v.is_null()) {
        return false;
    }
    split_presets(bindings);
    let ai = bindings["AiRouting"] == true || bindings["ModelPreset"] == "Auto";
    let order: Vec<Value> = bindings["AccountOrder"].as_array().cloned().unwrap_or_default();
    let mut classes = serde_json::Map::new();
    for (class, first) in bindings["PreferredAccounts"].as_object().into_iter().flatten() {
        if order.contains(first) {
            // A preferred account only ever led the accounts of its own priority.
            let tier = |alias: &Value| {
                bindings["Accounts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|a| a["Alias"] == *alias)
                    .and_then(|a| serde_json::from_value::<Priority>(a["Priority"].clone()).ok())
                    .unwrap_or_default()
            };
            let mut list = order.clone();
            list.sort_by_key(|a| (tier(a), a != first));
            classes.insert(class.clone(), Value::Array(list));
        }
    }
    let custom = bindings["Accounts"].as_array().into_iter().flatten().any(|a| {
        a["ProfileOverrides"].as_object().is_some_and(|map| !map.is_empty())
    });
    let routing = if ai {
        AccountRouting::Ai
    } else if classes.is_empty() {
        AccountRouting::Off
    } else {
        AccountRouting::Custom
    };
    // Default now means the built-in choice for each class. What the AI picked, or
    // what was saved for single accounts, moves to the preset with that meaning.
    let default = if ai { "Auto" } else { "Custom" };
    if ai || custom {
        for key in ["ModelPreset", "EffortPreset"] {
            if bindings[key].is_null() || bindings[key] == "Default" {
                bindings[key] = default.into();
            }
        }
    }
    if !classes.is_empty() {
        bindings["ClassOrder"] = Value::Object(classes);
    }
    bindings["AccountRouting"] = serde_json::json!(routing);
    true
}

/// A model and effort after presets, and which of them a preset changed.
#[derive(Debug, PartialEq)]
pub struct PresetTarget {
    pub model: String,
    pub effort: String,
    pub model_changed: bool,
    pub effort_changed: bool,
}
/// What each account runs, by task class, then account alias.
pub type PresetTable = Vec<(String, BTreeMap<String, PresetTarget>)>;
pub fn preset_table(bindings: &Value, routes: &Value) -> Result<PresetTable> {
    let settings = Settings::parse(bindings, routes)?;
    let rules = Rules::from(&settings.local);
    let mut table = Vec::new();
    for class in &settings.routes.profiles {
        let profile = settings.routed_profile(&class.name, rules.fixed)?;
        let mut row = BTreeMap::new();
        for account in &settings.local.accounts {
            let (model, effort) = rules.pick(profile, account);
            if !account.supports(model, effort) {
                continue;
            }
            let (id, level) = rules.adjust(&settings, account, model, effort, false);
            row.insert(
                account.alias.clone(),
                PresetTarget {
                    model: id.to_owned(),
                    effort: level.to_owned(),
                    model_changed: id != model,
                    effort_changed: level != effort,
                },
            );
        }
        table.push((class.name.clone(), row));
    }
    Ok(table)
}

/// The level closest to `effort` among those a model has.
pub fn nearest_effort(levels: &[Value], effort: &str) -> Value {
    let rank = |level: &str| LEVELS.iter().position(|l| *l == level);
    let wanted = rank(effort);
    levels
        .iter()
        .filter_map(|l| Some((rank(l.as_str()?)?.abs_diff(wanted?), l)))
        .min_by_key(|(distance, _)| *distance)
        .map_or_else(|| levels.first().cloned().unwrap_or_default(), |(_, level)| level.clone())
}

/// The saved or built-in model and effort of one class on every account, before presets.
pub fn class_choices(
    bindings: &Value,
    routes: &Value,
    class: &str,
) -> Result<BTreeMap<String, (String, String)>> {
    let settings = Settings::parse(bindings, routes)?;
    let class = settings.profile(class)?;
    Ok(settings
        .local
        .accounts
        .iter()
        .map(|account| {
            let (model, effort) = class.selection(account);
            (account.alias.clone(), (model.to_owned(), effort.to_owned()))
        })
        .collect())
}

/// Preview unsaved desktop choices using the same calculation as dispatch.
pub fn preset_preview(
    bindings: &Value,
    routes: &Value,
    profile: &str,
) -> Result<BTreeMap<String, String>> {
    let settings = Settings::parse(bindings, routes)?;
    let rules = Rules::from(&settings.local);
    let profile = settings.routed_profile(profile, rules.fixed)?;
    let mut result = BTreeMap::new();
    for account in &settings.local.accounts {
        let (model, effort) = rules.pick(profile, account);
        if account.supports(model, effort) {
            let (id, level) = rules.adjust(&settings, account, model, effort, false);
            result.insert(account.alias.clone(), format!("{id} · {level}"));
        }
    }
    Ok(result)
}
