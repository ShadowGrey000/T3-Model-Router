use super::domain::{
    KINDS, Mission, RoutingMode, Rule, Settings, Task, truncate_utf16, utf16_len, valid_text,
};
use anyhow::{Context, Result, ensure};
use regex::RegexSet;
use serde_json::{Value, json};
use std::collections::HashSet;

const GUARD: &str = r"(?i)^(?:never|no\b|don't|do not|avoid|without|must not|cannot|should not|only use|use only|keep\b|preserve\b|constraints?\b|limits?\b|requirements?\s*:|important\b|make sure|ensure\b|unless\b|if\b|do nothing|skip\b|except\b)";
const READ_ONLY: &str = r"(?im)\b(?:read[- ]only|review only|analysis only|plan only|planning only|no (?:code |file )?(?:edits?|changes?|implementation)(?:\s*[,.;]|\s*$)|(?:do not|don't|never|without) (?:edit(?:ing)?|modif(?:y|ying)|chang(?:e|ing)|implement(?:ing)?|writ(?:e|ing)|touch(?:ing)?)(?:\s+(?:any(?:thing)?|the|existing|project|source|code|files))*(?:[ \t]*(?:[,;]|\.(?:[ \t]|$)|\band\b|\bor\b|$)))";
const NO_TESTS: &str = r"(?i)\b(?:skip (?:the )?tests?|no tests?|no testing|(?:don't|do not|never|without) (?:run(?:ning)? (?:any |the )?(?:commands?|tests?)|test(?:ing)?))\b";

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ScriptStep {
    goal: String,
    kind: String,
    profile: String,
    #[serde(default)]
    pin: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    effort: String,
}

pub(super) struct Planner<'a> {
    mode: RoutingMode,
    settings: &'a Settings,
    classifications: RegexSet,
    high_risk: RegexSet,
    small_change: RegexSet,
}

impl<'a> Planner<'a> {
    pub fn new(settings: &'a Settings) -> Result<Self> {
        let routes = &settings.routes;
        let classifications = RegexSet::new(routes.rules_by_kind.iter().map(|rule| {
            let alternatives = rule
                .triggers
                .iter()
                .map(|trigger| regex::escape(trigger))
                .collect::<Vec<_>>()
                .join("|");
            format!(r"(?i)^(?:{alternatives})(?:$|[^\p{{L}}\d_])")
        }))?;
        let high_risk = phrase_set(&routes.high_risk)?;
        let small_change = phrase_set(&routes.small_change)?;
        Ok(Self {
            mode: RoutingMode::Mission,
            settings,
            classifications,
            high_risk,
            small_change,
        })
    }

    fn classify(&self, goal: &str) -> Option<&Rule> {
        // "Rewrite" also matches prose editing. A language target or software
        // object makes a port a code change even when Write precedes Change.
        if pattern!(r"(?i)^rewrite\b.{0,220}\b(?:(?:in|into|using|to) (?:rust|go|python|typescript|javascript|c\+\+|c#)|(?:app|application|codebase|library|module|function|backend|frontend|software|server)\b)").is_match(goal){
            return self.settings.routes.rules_by_kind.iter().find(|r|r.kind=="Change");
        }
        self.classifications
            .matches(goal)
            .into_iter()
            .next()
            .map(|index| &self.settings.routes.rules_by_kind[index])
    }

    fn risk(&self, goal: &str) -> Option<&str> {
        self.high_risk
            .matches(goal)
            .into_iter()
            .next()
            .map(|idx| self.settings.routes.high_risk[idx].as_str())
    }

    fn item(&self, goal: String, kind: &str, critical: bool, source: &str) -> Result<Task> {
        ensure!(
            valid_text(
                &goal,
                if self.mode == RoutingMode::Prompt {
                    24_000
                } else {
                    2400
                }
            ) && KINDS.contains(&kind),
            "Check the task kind and goal (1-2,400 characters)."
        );
        let rule = self
            .settings
            .routes
            .rules_by_kind
            .iter()
            .find(|rule| rule.kind == kind)
            .expect("validated task kind");
        let risk = self.risk(&goal);
        let small = self
            .small_change
            .matches(&goal)
            .into_iter()
            .next()
            .map(|idx| &self.settings.routes.small_change[idx]);

        // Prompt and Auto share model classes, independent of the selected workflow's mappings.
        let standard = match kind {
            "Inspect" | "Explain" => "Survey",
            "Write" => "Quick",
            "Change" => "Build",
            "Verify" => "Check",
            _ => "Reason",
        };
        let (profile, reason) =
            if critical || (risk.is_some() && !matches!(kind, "Write" | "Inspect")) {
                (
                    "Critical",
                    risk.map_or_else(
                        || "Critical complexity".into(),
                        |risk| format!("Risk signal '{risk}'"),
                    ),
                )
            } else if let Some(small) =
                small.filter(|_| !matches!(kind, "Review" | "Diagnose" | "Design"))
            {
                ("Quick", format!("Small change '{small}'"))
            } else if utf16_len(&goal) > 360 && matches!(kind, "Change" | "Explain") {
                ("Reason", "Long, multi-part request".into())
            } else {
                (
                    if self.mode != RoutingMode::Mission {
                        standard
                    } else {
                        rule.profile.as_str()
                    },
                    format!("{kind} rule"),
                )
            };

        Ok(Task {
            goal,
            kind: kind.to_owned(),
            profile: profile.to_owned(),
            reason: format!("{source} / {reason}"),
            ..Task::default()
        })
    }

    pub fn manual(mut self, goal: String, kind: Option<&str>, mode: RoutingMode) -> Result<Task> {
        self.mode = mode;
        let kind = kind.filter(|kind| !kind.is_empty()).unwrap_or_else(|| {
            self.classify(clean(&goal))
                .map_or("Explain", |rule| rule.kind.as_str())
        });
        self.item(goal, kind, false, "User task")
    }

    pub fn plan(
        mut self,
        mode: RoutingMode,
        bindings: &Value,
        objective: &str,
        workspace: &str,
    ) -> Result<Mission> {
        self.mode = mode;
        let script = if mode == RoutingMode::Mission {
            crate::mission_profiles::steps(bindings)
        } else {
            None
        };
        let mut mission = match (mode, script) {
            (RoutingMode::Prompt, _) => {
                let mut m = Mission::create(self.settings, objective.into(), workspace.into())?;
                let text = prose(objective);
                let kind = self
                    .classify(clean(&text))
                    .map_or("Explain", |r| r.kind.as_str());
                m.tasks.push(self.item(
                    objective.into(),
                    kind,
                    self.risk(&text).is_some(),
                    "Whole prompt",
                )?);
                m
            }
            (RoutingMode::Mission, Some(script)) => {
                let mut m = Mission::create(self.settings, objective.into(), workspace.into())?;
                let steps: Vec<ScriptStep> =
                    serde_json::from_value(script.clone()).context("Invalid mission script")?;
                ensure!((1..=18).contains(&steps.len()), "Use 1–18 script steps.");
                let text = prose(objective);
                let read_only = pattern!(READ_ONLY).is_match(&text);
                let no_tests = pattern!(NO_TESTS).is_match(&text);
                m.scripted = true;
                for (i, step) in steps.into_iter().enumerate() {
                    ensure!(
                        valid_text(&step.goal, 2400),
                        "Enter a goal for step {} (1–2,400 characters).",
                        i + 1
                    );
                    ensure!(
                        !(read_only && step.kind == "Change" || no_tests && step.kind == "Verify"),
                        "Script step {} conflicts with the prompt's restrictions. Choose a compatible script or Auto.",
                        i + 1
                    );
                    // T3 can drop a level after the script was saved.
                    let effort = match self.settings.account(&step.pin) {
                        Ok(account) if !step.effort.is_empty() => {
                            account.fit(&step.model, &step.effort).to_owned()
                        }
                        _ => step.effort,
                    };
                    m.tasks.push(Task {
                        goal: step.goal,
                        kind: step.kind,
                        profile: step.profile,
                        pin: step.pin,
                        model: step.model,
                        effort,
                        reason: format!("Script step {}", i + 1),
                        ..Task::default()
                    });
                }
                m
            }
            _ => self.split(objective.into(), workspace.into())?,
        };
        mission.routing_mode = mode;
        if mode == RoutingMode::Mission {
            mission.extra.insert(
                "MissionProfile".into(),
                json!(crate::mission_profiles::Kind::Mission.active(bindings)),
            );
        }
        mission.validate(self.settings)?;
        Ok(mission)
    }

    pub fn split(&self, objective: String, workspace: String) -> Result<Mission> {
        let mut mission = Mission::create(self.settings, objective, workspace)?;
        let automatic = self.mode == RoutingMode::Auto;
        let prose = prose(&mission.objective);
        let read_only = pattern!(READ_ONLY).is_match(&prose);
        let no_tests = pattern!(NO_TESTS).is_match(&prose);
        let mut seen = HashSet::new();
        let routes = &self.settings.routes;

        for sentence in sentences(&prose) {
            let phrase = clean(sentence);
            if phrase.is_empty() || pattern!(GUARD).is_match(phrase) {
                continue;
            }
            let opening = self.classify(phrase);
            let question =
                opening.map_or_else(|| phrase.ends_with('?'), |rule| rule.kind == "Explain");
            let fragments = if question {
                vec![phrase]
            } else {
                self.fragments(phrase)
            };
            for raw in fragments {
                let goal = clean(raw);
                if utf16_len(goal) < 2 {
                    continue;
                }
                if pattern!(GUARD).is_match(goal) {
                    break;
                }
                let guarded =
                    pattern!(r"(?i)\b(?:don't|do not|never|without|avoid)\b").is_match(goal);
                let kind = if question {
                    "Explain"
                } else if let Some(rule) = self.classify(goal) {
                    &rule.kind
                } else if guarded {
                    break;
                } else {
                    continue;
                };

                if kind == "Verify"
                    && no_tests
                    && pattern!(r"(?i)^(?:run|test|benchmark|profile)\b").is_match(goal)
                {
                    continue;
                }
                let (kind, goal) = if read_only && matches!(kind, "Change" | "Verify") {
                    (
                        "Design",
                        format!(
                            "Read only. Describe the approach without making changes or executing it: {goal}"
                        ),
                    )
                } else {
                    (kind, goal.to_owned())
                };
                let goal = if utf16_len(&goal) > 2300 {
                    format!("{} ... (see the full mission)", truncate_utf16(&goal, 2250))
                } else {
                    goal
                };
                if seen.insert(goal.to_lowercase()) {
                    mission.tasks.push(self.item(
                        goal,
                        kind,
                        false,
                        if automatic {
                            "Requested task"
                        } else {
                            "Mission"
                        },
                    )?);
                    ensure!(
                        mission.tasks.len() <= if automatic { 18 } else { routes.max_tasks },
                        "Too many tasks. Split this mission into smaller requests."
                    );
                }
                if guarded {
                    break;
                }
            }
        }

        if mission.tasks.is_empty() && automatic {
            mission.tasks.push(self.item(
                "Handle the full request within its constraints.".into(),
                "Explain",
                self.risk(&prose).is_some(),
                "Whole request",
            )?);
        } else if mission.tasks.is_empty() {
            mission.tasks.push(self.item(
                "Interpret the mission, answer it within its constraints and identify any missing decisions. Do not edit files.".into(),
                "Explain", self.risk(&prose).is_some(), "Unrecognized request",
            )?);
        }
        if !automatic {
            self.add_companion_tasks(&mut mission.tasks, self.risk(&prose), no_tests)?;
        }
        mission.validate(self.settings)?;
        Ok(mission)
    }

    fn fragments<'b>(&self, phrase: &'b str) -> Vec<&'b str> {
        let mut result = Vec::new();
        let mut start = 0;
        for separator in
            pattern!(r"(?i),\s*|\s+(?:and\s+then|then|and|&|plus)\s+").find_iter(phrase)
        {
            let right = &phrase[separator.end()..];
            let right_prefix = pattern!(r"(?i)^(?:(?:and|then|finally|please|also)\s+)*")
                .find(right)
                .expect("prefix may be empty");
            if self.classify(&right[right_prefix.end()..]).is_some() {
                result.push(&phrase[start..separator.start()]);
                start = separator.end();
            }
        }
        result.push(&phrase[start..]);
        result
    }

    fn add_companion_tasks(
        &self,
        tasks: &mut Vec<Task>,
        risk: Option<&str>,
        no_tests: bool,
    ) -> Result<()> {
        let Some(first_change) = tasks.iter().position(|task| task.kind == "Change") else {
            return Ok(());
        };
        let routes = &self.settings.routes;
        let workflow = self.settings.workflow.as_str();
        let explicit_checks = matches!(workflow, "Advanced" | "Debugging" | "Design" | "Fast");
        let minor = !explicit_checks
            && risk.is_none()
            && tasks
                .iter()
                .filter(|task| task.kind == "Change")
                .all(|task| task.profile == "Quick");
        if !minor
            && routes.add_inspection
            && tasks.len() < routes.max_tasks
            && !tasks[..first_change].iter().any(|task| {
                matches!(
                    task.kind.as_str(),
                    "Inspect" | "Design" | "Diagnose" | "Review"
                )
            })
        {
            let bug = pattern!(r"(?i)^(?:fix|repair|resolve|patch|correct)\b")
                .is_match(&tasks[first_change].goal);
            let (slot, kind) = match workflow {
                "Debugging" => ("Inspect", "Diagnose"),
                "Design" => ("Inspect", "Design"),
                _ if bug => ("Fix", "Diagnose"),
                _ => ("Inspect", "Inspect"),
            };
            tasks.insert(
                first_change,
                self.item(step_goal(self.settings, slot), kind, false, "Before changes")?,
            );
        }
        if workflow == "Advanced" && routes.add_inspection && tasks.len() < routes.max_tasks {
            let at = tasks.iter().position(|t| t.kind == "Change").unwrap();
            if !tasks[..at].iter().any(|t| t.kind == "Design") {
                tasks.insert(at, self.item(step_goal(self.settings, "Plan"), "Design", false, "Before changes")?);
            }
        }
        let after = tasks
            .iter()
            .rposition(|task| task.kind == "Change")
            .expect("change task exists")
            + 1;
        if !minor
            && !no_tests
            && routes.add_verification
            && tasks.len() < routes.max_tasks
            && !tasks[after..].iter().any(|task| task.kind == "Verify")
        {
            tasks.insert(after, self.item(
                step_goal(self.settings, "Verify"),
                "Verify", false, "After changes",
            )?);
        }
        if let Some(risk) = risk.filter(|_| {
            routes.add_risk_review
                && tasks.len() < routes.max_tasks
                && !tasks[after..].iter().any(|task| task.kind == "Review")
        }) {
            let last = tasks
                .iter()
                .rposition(|task| matches!(task.kind.as_str(), "Change" | "Verify"))
                .expect("change task exists");
            tasks.insert(last + 1, self.item(
                step_goal(self.settings, "Review").replace("{risk}", risk),
                "Review", true, "Risk review",
            )?);
        }
        Ok(())
    }
}

/// Slots for steps the planner adds around changes. Each workflow uses a subset.
pub(crate) const STEP_SLOTS: [&str; 5] = ["Inspect", "Fix", "Plan", "Verify", "Review"];

/// A planner-added step whose goal the user can replace for one workflow.
pub struct StepPrompt {
    pub slot: &'static str,
    /// The task kind the planner gives this step.
    pub kind: &'static str,
    pub label: &'static str,
    /// The routes switch that adds this step.
    pub switch: &'static str,
    pub help: &'static str,
    pub default: &'static str,
}

/// The steps a workflow style can add, in plan order, with their built-in goals.
/// Unknown styles plan like Default.
pub fn step_prompts(workflow: &str) -> Vec<StepPrompt> {
    let step = |slot, label, switch, help, default| StepPrompt {
        slot,
        kind: match (slot, workflow) {
            ("Inspect", "Debugging") | ("Fix", _) => "Diagnose",
            ("Inspect", "Design") | ("Plan", _) => "Design",
            ("Inspect", _) => "Inspect",
            ("Verify", _) => "Verify",
            _ => "Review",
        },
        label,
        switch,
        help,
        default,
    };
    let inspect = match workflow {
        "Debugging" => step("Inspect", "Diagnose", "AddInspection",
            "Runs before the first change.",
            "Trace the failing path, compare expected and actual behavior and isolate the root cause. Inspect only."),
        "Design" => step("Inspect", "Design", "AddInspection",
            "Runs before the first change.",
            "Map the relevant user flows, layout, interaction states and accessibility requirements before editing."),
        _ => step("Inspect", "Inspect", "AddInspection",
            "Runs before the first change.",
            "Inspect the relevant project files and identify constraints and integration points. Make no changes."),
    };
    let mut list = vec![inspect];
    if !matches!(workflow, "Debugging" | "Design") {
        list.push(step("Fix", "Diagnose a fix", "AddInspection",
            "Replaces Inspect when the first change starts with fix, repair, resolve, patch or correct.",
            "Locate the root cause and identify a minimal fix. Inspect only."));
    }
    if workflow == "Advanced" {
        list.push(step("Plan", "Plan", "AddInspection",
            "Runs after inspection, before the first change.",
            "Plan the implementation, affected interfaces, edge cases and acceptance criteria. Make no changes."));
    }
    list.push(match workflow {
        "Debugging" => step("Verify", "Regression check", "AddVerification", "Runs after the last change.",
            "Check the original failure case and nearby regression cases using permitted local checks. Report evidence."),
        "Design" => step("Verify", "Design check", "AddVerification", "Runs after the last change.",
            "Check the result against the intended design, including layout, interaction states and accessibility where applicable. Use permitted local checks."),
        "Advanced" => step("Verify", "Integration checks", "AddVerification", "Runs after the last change.",
            "Check acceptance criteria, edge cases and integrations using permitted local checks. Report evidence and gaps."),
        _ => step("Verify", "Verify", "AddVerification", "Runs after the last change.",
            "Verify the requested changes against the mission using only permitted local checks. Report gaps and evidence."),
    });
    list.push(step("Review", "Review if high risk", "AddRiskReview",
        "Runs when the request contains a high-risk term. {risk} becomes that term.",
        "Review the result for {risk} risks, regressions and unverified assumptions. Report findings without further edits."));
    list
}

/// The goal for a planner-added step: the workflow's custom text, else the built-in one.
pub(super) fn step_goal(settings: &Settings, slot: &str) -> String {
    let workflow = settings.workflow.as_str();
    settings
        .routes
        .step_prompts
        .get(workflow)
        .and_then(|prompts| prompts.get(slot))
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .map_or_else(
            || {
                step_prompts(workflow)
                    .into_iter()
                    .find(|p| p.slot == slot)
                    .map_or("", |p| p.default)
                    .to_owned()
            },
            str::to_owned,
        )
}

fn clean(raw: &str) -> &str {
    let list = pattern!(r"^(?:[-*+]\s+|\d+[.)]\s+|\[\s?\]\s*)+");
    let join = pattern!(r"(?i)^(?:and|then)\s+");
    let prefix = pattern!(
        r"(?i)^(?:(?:first|next|also|finally|then|after that|please|can you|could you|would you|i want you to|i need you to|i want to|i need to|i would like to|i'd like to|help me|let's)[,\s]+)+"
    );
    let mut phrase = raw.trim();
    for re in [list, join, prefix] {
        if let Some(start) = re.find(phrase) {
            phrase = &phrase[start.end()..];
        }
    }
    phrase.trim().trim_end_matches([',', ';']).trim()
}

// These guards only reject conflicting steps. They never assign an AI route.
pub(super) fn restrictions(text: &str) -> (bool, bool) {
    let source = prose(text);
    (pattern!(READ_ONLY).is_match(&source), pattern!(NO_TESTS).is_match(&source))
}

fn prose(text: &str) -> String {
    let mut result = String::new();
    let mut fenced = false;
    for line in text.lines() {
        let start = line.trim_start();
        if start.starts_with("~~~") || start.starts_with("```") {
            fenced = !fenced;
        } else if !fenced && !start.starts_with('>') {
            result.push_str(line);
            result.push('\n');
        }
    }
    pattern!(r"`[^`\r\n]*`")
        .replace_all(&result, " [inline code] ")
        .into_owned()
}

fn sentences(prose: &str) -> Vec<&str> {
    let mut start = 0;
    let mut result = Vec::new();
    for separator in pattern!(r"\n+|;\s*|[.!?]\s+").find_iter(prose) {
        let first = prose.as_bytes()[separator.start()];
        let end = separator.start() + usize::from(b".!?".contains(&first));
        result.push(&prose[start..end]);
        start = separator.end();
    }
    result.push(&prose[start..]);
    result
}

fn phrase_set(phrases: &[String]) -> Result<RegexSet> {
    Ok(RegexSet::new(phrases.iter().map(|phrase| {
        format!(
            r"(?i)(?:^|[^\p{{L}}\d_]){}(?:$|[^\p{{L}}\d_])",
            regex::escape(phrase)
        )
    }))?)
}
