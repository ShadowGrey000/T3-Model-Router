//! How each run ended, kept so routing and the Insights page can learn from it.
//! It holds no prompt, reply or file name. It follows the history setting.
use crate::{
    activity::{ActivityStore, ObservedStatus, RequestRecord, UsageKind},
    store::{self, Store, rows, s},
};
use anyhow::{Result, ensure};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const FILE: &str = "outcomes.local.json";
const MOST: usize = 2000;
const LIMIT: usize = 4 * 1024 * 1024;
/// Fewer results than this say too little about a model.
const ENOUGH: usize = 3;
/// Models change, so older results stop counting for routing.
const RECENT_DAYS: i64 = 90;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum End {
    Done,
    /// The run finished, but a later check found problems in its work.
    Failed,
    Blocked,
    Error,
    /// The account ran out of quota. This says nothing about the model.
    Limit,
    Canceled,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Run {
    pub id: String,
    pub request: String,
    pub step: usize,
    pub at: DateTime<Utc>,
    #[serde(default)]
    pub project: String,
    pub kind: String,
    pub class: String,
    pub account: String,
    #[serde(default)]
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub effort: String,
    pub end: End,
    /// Tokens the provider reported for this run. Estimates are left out.
    #[serde(default)]
    pub tokens: Option<u64>,
    /// The user's own verdict. It outranks how the run ended.
    #[serde(default)]
    pub good: Option<bool>,
}

impl Run {
    /// Whether the work was good, or None when the run cannot tell.
    pub fn success(&self) -> Option<bool> {
        self.good.or(match self.end {
            End::Done => Some(true),
            End::Failed | End::Blocked | End::Error => Some(false),
            End::Limit | End::Canceled => None,
        })
    }
}

/// Results that share a name, such as one model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub name: String,
    pub runs: usize,
    pub good: usize,
    /// Runs that say whether the work was good.
    pub judged: usize,
    pub switches: usize,
    pub tokens: u64,
}

impl Tally {
    pub fn success(&self) -> Option<f32> {
        (self.judged > 0).then(|| 100. * self.good as f32 / self.judged as f32)
    }

    pub fn add(&mut self, run: &Run) {
        self.runs += 1;
        self.switches += usize::from(run.end == End::Limit);
        self.tokens += run.tokens.unwrap_or_default();
        if let Some(good) = run.success() {
            self.judged += 1;
            self.good += usize::from(good);
        }
    }
}

/// Group runs by name, the most used first.
pub fn tally<'a>(runs: impl IntoIterator<Item = &'a Run>, name: impl Fn(&Run) -> String) -> Vec<Tally> {
    let mut groups = BTreeMap::<String, Tally>::new();
    for run in runs {
        groups.entry(name(run)).or_default().add(run);
    }
    let mut list: Vec<_> = groups.into_iter().map(|(name, group)| Tally { name, ..group }).collect();
    list.sort_by_key(|group| std::cmp::Reverse(group.runs));
    list
}

/// Every finished run of a request that can be told apart by task and model.
fn runs_of(record: &RequestRecord) -> Vec<Run> {
    let tasks = rows(&record.mission["Tasks"]);
    let mut list: Vec<Run> = Vec::new();
    for (index, (task, saved)) in record.tasks.iter().zip(tasks).enumerate() {
        for attempt in task.attempts.iter().filter(|a| a.result_recorded) {
            let (Some(account), Some(model)) = (&attempt.account, &attempt.model) else { continue };
            let end = match attempt.outcome.as_deref() {
                _ if attempt.status == ObservedStatus::Canceled => End::Canceled,
                Some("done") => End::Done,
                // The check did its job. The work that it checked did not hold up.
                Some("failed") => {
                    let change = list.iter_mut().rev().find(|run| run.kind == "Change" && run.end == End::Done);
                    if let Some(change) = change {
                        change.end = End::Failed;
                    }
                    End::Done
                }
                Some("blocked") => End::Blocked,
                Some("limit") => End::Limit,
                Some(_) => End::Error,
                None => continue,
            };
            list.push(Run {
                id: attempt.attempt_id.as_str().to_owned(),
                request: record.request_id.as_str().to_owned(),
                step: index + 1,
                at: attempt.started_at,
                project: record.scope.workspace.clone(),
                kind: s(&saved["Kind"]).to_owned(),
                class: s(&saved["Profile"]).to_owned(),
                account: account.clone(),
                provider: attempt.provider.clone().unwrap_or_default(),
                model: model.clone(),
                effort: attempt.effort.clone().unwrap_or_default(),
                end,
                tokens: attempt.usage.filter(|u| u.kind == UsageKind::Actual).map(|u| u.tokens),
                good: None,
            });
        }
    }
    list
}

fn file(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// The saved results, oldest first. Before the first save they come from History.
pub fn load(root: &Path) -> Result<Vec<Run>> {
    let path = file(root);
    if path.try_exists()? {
        let saved = store::read_with_limit(&path, LIMIT)?;
        ensure!(saved["version"] == 1, "Unsupported results file");
        return Ok(serde_json::from_value(saved["runs"].clone())?);
    }
    let history = ActivityStore::new(root).snapshot().history;
    let mut runs: Vec<_> = history.iter().filter(|r| r.history_eligible).flat_map(runs_of).collect();
    runs.sort_by_key(|run| run.at);
    Ok(runs)
}

fn save(root: &Path, mut runs: Vec<Run>) -> Result<()> {
    runs.drain(..runs.len().saturating_sub(MOST));
    store::atomic_with_limit(&file(root), &json!({"version":1,"runs":runs}), LIMIT)
}

/// Add the results of a request, keeping earlier verdicts. Caller holds the root lock.
pub(crate) fn record(root: &Path, request: &RequestRecord) -> Result<()> {
    let found = runs_of(request);
    if !request.history_eligible || found.is_empty() {
        return Ok(());
    }
    let mut runs = load(root)?;
    for mut run in found {
        if let Some(old) = runs.iter_mut().find(|old| old.id == run.id) {
            run.good = old.good;
            *old = run;
        } else {
            runs.push(run);
        }
    }
    save(root, runs)
}

/// Save the user's verdict on a request, or on one step of it. `None` takes it back.
/// Returns how many runs it applies to.
pub fn rate(db: &Store, request: &str, step: Option<usize>, good: Option<bool>) -> Result<usize> {
    let _root = db.global_lock()?;
    let mut runs = load(&db.root)?;
    let mut last = BTreeMap::new();
    for (i, run) in runs.iter().enumerate() {
        // Only the run that finished a step made the result the user saw.
        if run.request == request && step.is_none_or(|n| n == run.step) && !matches!(run.end, End::Limit | End::Canceled) {
            last.insert(run.step, i);
        }
    }
    ensure!(!last.is_empty(), "No saved result to rate. Results are kept while Save history is on.");
    // Work that a check rejected stays bad when a later fix made the whole request good.
    let fixed = step.is_none() && good == Some(true) && last.len() > 1;
    for i in last.values() {
        runs[*i].good = if fixed && runs[*i].end == End::Failed { None } else { good };
    }
    save(&db.root, runs)?;
    Ok(last.len())
}

/// Forget every result. Caller holds the root lock.
pub(crate) fn clear(root: &Path) -> Result<()> {
    let path = file(root);
    store::plain(&path)?;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// How often each model did well at each kind of task, for the AI that picks models.
pub(crate) fn track_record(runs: &[Run], models: &[&str], now: DateTime<Utc>) -> Vec<V> {
    let recent = runs.iter().filter(|run| {
        now - run.at < TimeDelta::days(RECENT_DAYS) && run.success().is_some() && models.contains(&run.model.as_str())
    });
    let mut groups = BTreeMap::<(&str, &str), Tally>::new();
    for run in recent {
        groups.entry((&run.kind, &run.model)).or_default().add(run);
    }
    groups
        .into_iter()
        .filter(|(_, group)| group.judged >= ENOUGH)
        .map(|((kind, model), group)| {
            json!({"kind":kind,"model":model,"runs":group.judged,
                "successPercent":group.success().unwrap_or_default().round() as i64})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, kind: &str, model: &str, end: End) -> Run {
        Run {
            id: id.into(), request: "r1".into(), step: 1, at: Utc::now(), project: "A".into(), kind: kind.into(),
            class: "Build".into(), account: "one".into(), provider: "codex".into(), model: model.into(),
            effort: "high".into(), end, tokens: Some(10), good: None,
        }
    }

    #[test]
    fn a_limit_does_not_count_against_a_model_and_a_verdict_outranks_the_end() {
        let mut runs = vec![
            run("1", "Change", "m", End::Done),
            run("2", "Change", "m", End::Error),
            run("3", "Change", "m", End::Limit),
            run("4", "Change", "m", End::Done),
        ];
        let all = |runs: &[Run]| tally(runs, |r| r.model.clone()).remove(0);
        let group = all(&runs);
        assert_eq!((group.runs, group.judged, group.good, group.switches, group.tokens), (4, 3, 2, 1, 40));
        runs[0].good = Some(false);
        assert_eq!(all(&runs).good, 1);
    }

    #[test]
    fn the_track_record_needs_enough_recent_results_of_offered_models() {
        let mut runs: Vec<_> = (0..3).map(|i| run(&i.to_string(), "Change", "m", End::Done)).collect();
        assert_eq!(track_record(&runs, &["m"], Utc::now()), [json!({"kind":"Change","model":"m","runs":3,"successPercent":100})]);
        assert!(track_record(&runs, &["other"], Utc::now()).is_empty());
        runs[0].at = Utc::now() - TimeDelta::days(RECENT_DAYS + 1);
        assert!(track_record(&runs, &["m"], Utc::now()).is_empty());
    }

    #[test]
    fn a_good_request_does_not_excuse_work_that_a_check_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let db = Store::new(dir.path(), "").unwrap();
        let mut runs: Vec<_> = [("1", End::Failed), ("2", End::Done), ("3", End::Done)]
            .map(|(id, end)| run(id, "Change", "m", end)).into();
        for (i, run) in runs.iter_mut().enumerate() {
            (run.request, run.step) = ("r".into(), i + 1);
        }
        save(dir.path(), runs).unwrap();
        let marks = || load(dir.path()).unwrap().iter().map(|run| run.good).collect::<Vec<_>>();
        rate(&db, "r", None, Some(false)).unwrap();
        assert_eq!(marks(), [Some(false); 3]);
        rate(&db, "r", None, Some(true)).unwrap();
        assert_eq!(marks(), [None, Some(true), Some(true)]);
        // Rating that one step still counts.
        rate(&db, "r", Some(1), Some(true)).unwrap();
        assert_eq!(marks(), [Some(true); 3]);
    }

    #[test]
    fn saved_results_stay_within_their_limit_and_keep_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let mut runs: Vec<_> = (0..MOST + 5).map(|i| run(&i.to_string(), "Change", &"m".repeat(60), End::Done)).collect();
        runs[0].project = "P".repeat(200);
        save(dir.path(), runs).unwrap();
        let saved = load(dir.path()).unwrap();
        assert_eq!((saved.len(), saved[0].id.as_str()), (MOST, "5"));
    }
}
