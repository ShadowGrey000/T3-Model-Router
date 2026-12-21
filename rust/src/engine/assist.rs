//! What the user asks of the chat's AI: how it picks models, and whether it
//! improves each prompt before the router uses it.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// What the AI weighs most when several models fit a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Favor {
    #[default]
    Balanced,
    Quality,
    Speed,
    Quota,
}

impl Favor {
    pub const ALL: [Self; 4] = [Self::Balanced, Self::Quality, Self::Speed, Self::Quota];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Quality => "Best quality",
            Self::Speed => "Fastest",
            Self::Quota => "Save quota",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Balanced => "Match the model to how hard each task is.",
            Self::Quality => "Lean to stronger models and deeper reasoning.",
            Self::Speed => "Lean to light models and low effort.",
            Self::Quota => "Use the lightest model that fits, on the account with the most quota left.",
        }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Balanced => "Match model strength and effort to the difficulty and risk of each task.",
            Self::Quality => "The user prefers quality. When two choices fit, take the stronger model and the deeper effort.",
            Self::Speed => "The user prefers speed. Take the lightest model and lowest effort that can do the task well.",
            Self::Quota => "The user wants to save quota. Take the lightest model that can do the task, on the account with the most quota left. Keep strong models for tasks that need them.",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct AiPicker {
    pub favor: Favor,
    /// The user's own guidance, such as "use Fable for UI work".
    pub notes: String,
    /// Models the AI must not pick, by account alias.
    pub skip: BTreeMap<String, Vec<String>>,
}

impl AiPicker {
    /// Skipping every model of an account would leave the AI nothing to pick, so
    /// such a list does not apply.
    pub fn allows(&self, account: &super::domain::Account, model: &str) -> bool {
        let Some(skip) = self.skip.get(&account.alias) else {
            return true;
        };
        !skip.iter().any(|id| id == model) || account.models.keys().all(|id| skip.contains(id))
    }

    pub fn instruction(&self) -> String {
        let mut text = self.favor.instruction().to_owned();
        if !self.notes.trim().is_empty() {
            text.push_str(" Also follow the user's guidance: ");
            text.push_str(self.notes.trim());
        }
        text
    }
}

/// One way to improve a prompt. The user can combine them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Style {
    Clear,
    Detail,
    Steps,
    Checks,
    Short,
}

impl Style {
    pub const ALL: [Self; 5] = [Self::Clear, Self::Detail, Self::Steps, Self::Checks, Self::Short];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clearer",
            Self::Detail => "More detail",
            Self::Steps => "Step by step",
            Self::Checks => "Add checks",
            Self::Short => "Shorter",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Clear => "Fix typos and vague wording.",
            Self::Detail => "Spell out what the request and the chat already imply.",
            Self::Steps => "Put the work in order.",
            Self::Checks => "Say how to tell that the work is done.",
            Self::Short => "Cut everything that does not change the result.",
        }
    }

    /// More detail and Shorter pull in opposite directions.
    pub fn excludes(self, other: Self) -> bool {
        matches!((self, other), (Self::Detail, Self::Short) | (Self::Short, Self::Detail))
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Clear => "Fix spelling and grammar, and replace vague wording with specific wording.",
            Self::Detail => "Spell out details that the request, this chat or the project already make certain.",
            Self::Steps => "Lay the work out as short numbered steps in a sensible order.",
            Self::Checks => "End with how to check that each requested result is done.",
            Self::Short => "Keep it as short as possible without losing a requirement.",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Enhance {
    pub on: bool,
    pub manual: bool,
    pub auto_accept: bool,
    pub account: String,
    pub model: String,
    pub effort: String,
    pub styles: Vec<Style>,
    pub notes: String,
}

impl Enhance {
    pub fn instruction(&self) -> String {
        let mut text = String::from(
            "Rewrite the user's request as a better prompt for a coding agent. Keep its language, meaning, scope and every restriction, name, path, number and quoted text. Never add features, files or requirements the user did not ask for. If something is unknown, leave it open and do not guess.",
        );
        // With no style chosen, clearer wording is the least invasive change.
        let styles = if self.styles.is_empty() { &[Style::Clear][..] } else { &self.styles };
        for style in styles {
            text.push(' ');
            text.push_str(style.instruction());
        }
        if !self.notes.trim().is_empty() {
            text.push_str(" Also follow the user's guidance: ");
            text.push_str(self.notes.trim());
        }
        text
    }
}

/// How the saved settings ask for a prompt to be improved.
pub fn enhance_instruction(bindings: &Value) -> String {
    serde_json::from_value::<Enhance>(bindings["Enhance"].clone()).unwrap_or_default().instruction()
}
