use super::domain::{KINDS, Mission, Rule, Settings, Task, truncate_utf16, utf16_len, valid_text};
use anyhow::{Result, ensure};
use regex::RegexSet;
use std::collections::HashSet;

const GUARD: &str = r"(?i)^(?:never|no\b|don't|do not|avoid|without|must not|cannot|should not|only use|use only|keep\b|preserve\b|constraints?\b|limits?\b|requirements?\s*:|important\b|make sure|ensure\b|unless\b|if\b|do nothing|skip\b|except\b)";
const READ_ONLY: &str = r"(?i)\b(?:read[- ]only|review only|analysis only|plan only|planning only|no (?:code |file )?(?:edits?|changes?|implementation)|(?:do not|don't|never|without) (?:edit(?:ing)?|modif(?:y|ying)|chang(?:e|ing)|implement(?:ing)?|writ(?:e|ing) (?:code|files)|touch(?:ing)? files))\b";
const NO_TESTS: &str = r"(?i)\b(?:skip (?:the )?tests?|no tests?|no testing|(?:don't|do not|never|without) (?:run(?:ning)? (?:any |the )?(?:commands?|tests?)|test(?:ing)?))\b";

pub(super) struct Planner<'a> {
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
            valid_text(&goal, 2400) && KINDS.contains(&kind),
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
                (rule.profile.as_str(), format!("{kind} rule"))
            };

        Ok(Task {
            goal,
            kind: kind.to_owned(),
            profile: profile.to_owned(),
            reason: format!("{source} / {reason}"),
            ..Task::default()
        })
    }

    pub fn manual(&self, goal: String, kind: Option<&str>) -> Result<Task> {
        let kind = kind.filter(|kind| !kind.is_empty()).unwrap_or_else(|| {
            self.classify(clean(&goal))
                .map_or("Explain", |rule| rule.kind.as_str())
        });
        self.item(goal, kind, false, "User task")
    }

    pub fn split(&self, objective: String, workspace: String) -> Result<Mission> {
        let mut mission = Mission::create(self.settings, objective, workspace)?;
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
                    mission.tasks.push(self.item(goal, kind, false, "Mission")?);
                    ensure!(
                        mission.tasks.len() <= routes.max_tasks,
                        "Too many tasks. Split this mission into smaller requests."
                    );
                }
                if guarded {
                    break;
                }
            }
        }

        if mission.tasks.is_empty() {
            mission.tasks.push(self.item(
                "Interpret the mission, answer it within its constraints and identify any missing decisions. Do not edit files.".into(),
                "Explain", self.risk(&prose).is_some(), "Unrecognized request",
            )?);
        }
        self.add_companion_tasks(&mut mission.tasks, self.risk(&prose), no_tests)?;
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
        let minor = risk.is_none()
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
            let (goal, kind) = if bug {
                (
                    "Locate the root cause and identify a minimal fix. Inspect only.",
                    "Diagnose",
                )
            } else {
                (
                    "Inspect the relevant project files and identify constraints and integration points. Make no changes.",
                    "Inspect",
                )
            };
            tasks.insert(
                first_change,
                self.item(goal.into(), kind, false, "Before changes")?,
            );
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
                "Verify the requested changes against the mission using only permitted local checks. Report gaps and evidence.".into(),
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
                format!("Review the result for {risk} risks, regressions and unverified assumptions. Report findings without further edits."),
                "Review", true, "Risk review",
            )?);
        }
        Ok(())
    }
}

fn clean(raw: &str) -> &str {
    let list = pattern!(r"^(?:[-*+]\s+|\d+[.)]\s+|\[\s?\]\s*)+");
    let join = pattern!(r"(?i)^(?:and|then)\s+");
    let prefix = pattern!(
        r"(?i)^(?:(?:first|next|also|finally|then|after that|please|can you|could you|would you|i want you to|i need you to|help me|let's)[,\s]+)+"
    );
    let mut phrase = raw.trim();
    for re in [list, join, prefix] {
        if let Some(start) = re.find(phrase) {
            phrase = &phrase[start.end()..];
        }
    }
    phrase.trim().trim_end_matches([',', ';']).trim()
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
