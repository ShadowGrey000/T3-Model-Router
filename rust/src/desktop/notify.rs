//! Windows notifications. They are decided on the monitor's thread, because a
//! window that is hidden in the tray is not drawn and would notice nothing.
use crate::{GENERAL, Store, USAGE, dashboard_state::AccountLabels, rows};
use chrono::{DateTime, Utc};
use router::{
    activity::{ObservedStatus, RequestRecord},
    availability, tray,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const LIMITS_EVERY: Duration = Duration::from_secs(20);

/// What the user wants to hear about. The App settings page sets these.
pub static WAITING: AtomicBool = AtomicBool::new(false);
pub static DONE: AtomicBool = AtomicBool::new(false);
pub static ACCOUNTS: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
struct Notice {
    about: &'static AtomicBool,
    title: String,
    text: String,
    page: usize,
}

/// What was seen last, so each change is told once.
pub struct Watch {
    since: DateTime<Utc>,
    seen: BTreeMap<String, (ObservedStatus, usize)>,
    started: bool,
    limited: Option<BTreeSet<String>>,
    limits_at: Option<Instant>,
}

impl Watch {
    pub fn new(since: DateTime<Utc>) -> Self {
        Self { since, seen: BTreeMap::new(), started: false, limited: None, limits_at: None }
    }

    pub fn requests<'a>(&mut self, db: &Store, records: impl Iterator<Item = &'a RequestRecord>) {
        let labels = db.config().map(|(b, _)| AccountLabels::new(&b)).unwrap_or_else(|_| AccountLabels::new(&serde_json::Value::Null));
        send(self.changes(records, &labels));
    }

    fn changes<'a>(&mut self, records: impl Iterator<Item = &'a RequestRecord>, labels: &AccountLabels) -> Vec<Notice> {
        let mut list = vec![];
        let mut now = BTreeMap::new();
        for record in records {
            let id = record.request_id.as_str();
            let state = (record.status, record.fallbacks.len());
            now.insert(id.to_owned(), state);
            let before = match self.seen.get(id) {
                Some(before) => *before,
                // The requests found at the start are old news.
                None if !self.started || record.updated_at < self.since => continue,
                None => (ObservedStatus::Unknown, 0),
            };
            let text = name(record);
            let mut tell = |about, title: String| {
                list.push(Notice { about, title, text: text.clone(), page: GENERAL });
            };
            if state.1 > before.1
                && let Some(switch) = record.fallbacks.last().filter(|switch| !switch.requires_confirmation)
            {
                tell(&ACCOUNTS, format!("Switched to {}", labels.name(&switch.next_account)));
            }
            if state.0 == before.0 {
                continue;
            }
            match state.0 {
                ObservedStatus::WaitingForConfirmation => tell(&WAITING, "Waiting for your approval".into()),
                ObservedStatus::WaitingForUserInput => tell(&WAITING, "Waiting for your answer".into()),
                ObservedStatus::Failed => tell(&WAITING, "A request failed".into()),
                ObservedStatus::Blocked => tell(&WAITING, "A request needs your help".into()),
                ObservedStatus::Completed => tell(&DONE, "Request finished".into()),
                _ => (),
            }
        }
        self.seen = now;
        self.started = true;
        list
    }

    /// Tell when an account has quota again. Reads the last saved limits only.
    pub fn limits(&mut self, db: &Store) {
        if self.limits_at.is_some_and(|at| at.elapsed() < LIMITS_EVERY) {
            return;
        }
        self.limits_at = Some(Instant::now());
        let Ok((b, _)) = db.config() else { return };
        let limited = availability::limited(&db.root, &b).into_iter().collect();
        // An account that was removed has no limit that could reset.
        if let Some(seen) = &mut self.limited {
            seen.retain(|alias| rows(&b["Accounts"]).iter().any(|a| a["Alias"] == alias.as_str()));
        }
        // Turning rerouting off ends every limit without a reset.
        let list = if availability::rerouting(&b) { self.freed(&limited, &AccountLabels::new(&b)) } else { vec![] };
        self.limited = Some(limited);
        send(list);
    }

    fn freed(&self, limited: &BTreeSet<String>, labels: &AccountLabels) -> Vec<Notice> {
        let back: Vec<&str> = self.limited.iter().flatten().filter(|a| !limited.contains(*a)).map(|a| labels.name(a)).collect();
        if back.is_empty() {
            return vec![];
        }
        vec![Notice {
            about: &ACCOUNTS,
            title: "Limit reset".into(),
            text: format!("{} can be used again.", back.join(", ")),
            page: USAGE,
        }]
    }
}

/// The chat or the first line of the prompt.
fn name(record: &RequestRecord) -> String {
    let prompt = || record.prompt.as_deref().and_then(|p| p.lines().map(str::trim).find(|line| !line.is_empty()));
    match record.chat_title.as_deref().filter(|title| !title.is_empty()).or_else(prompt) {
        Some(text) => text.to_owned(),
        None => "Open the app to see it.".into(),
    }
}

fn send(list: Vec<Notice>) {
    for notice in list.iter().filter(|notice| notice.about.load(Ordering::Relaxed)) {
        tray::notify(&notice.title, &notice.text, notice.page);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(id: &str, status: &str, at: DateTime<Utc>) -> RequestRecord {
        serde_json::from_value(json!({
            "version": 2, "request_id": id, "scope": {"workspace": "P", "identity_source": "LocalOnly"},
            "status": status, "started_at": at, "updated_at": at, "revision": 1, "keep_history_at_creation": true,
            "history_eligible": true, "prompt": "\n Fix it.\nNow", "tasks": [], "events": [], "mission": null
        })).unwrap()
    }

    #[test]
    fn each_change_is_told_once_and_old_requests_never() {
        let now = Utc::now();
        let labels = AccountLabels::new(&json!({"Accounts":[{"Alias":"b","Label":"Second"}]}));
        let mut watch = Watch::new(now);
        let mut look = |records: &[RequestRecord]| -> Vec<String> {
            watch.changes(records.iter(), &labels).into_iter().map(|n| format!("{}: {}", n.title, n.text)).collect()
        };
        let old = request("old", "Completed", now - chrono::TimeDelta::hours(1));
        assert!(look(&[old.clone(), request("a", "Executing", now)]).is_empty());
        assert_eq!(look(&[request("a", "WaitingForConfirmation", now)]), ["Waiting for your approval: Fix it."]);
        assert!(look(&[request("a", "WaitingForConfirmation", now)]).is_empty());
        // A request can start and end between two looks. An old one can come back from the archive.
        assert_eq!(look(&[old, request("a", "Executing", now), request("b", "Completed", now)]), ["Request finished: Fix it."]);
        let mut switched = request("a", "Executing", now);
        switched.fallbacks = serde_json::from_value(json!([{"task_id":"t","next_account":"b","requires_confirmation":false,"observed_at":now}])).unwrap();
        assert_eq!(look(&[switched]), ["Switched to Second: Fix it."]);
    }

    #[test]
    fn an_account_that_leaves_its_limit_is_named() {
        let mut watch = Watch::new(Utc::now());
        let labels = AccountLabels::new(&json!({}));
        let set = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<BTreeSet<_>>();
        assert!(watch.freed(&set(&[]), &labels).is_empty());
        watch.limited = Some(set(&["a", "b"]));
        assert_eq!(watch.freed(&set(&["b"]), &labels)[0].text, "a can be used again.");
        assert!(watch.freed(&set(&["a", "b", "c"]), &labels).is_empty());
    }
}
