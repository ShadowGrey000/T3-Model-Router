//! Shared, non-secret T3 quota observations. The caller holds the root lock.
use crate::{forecast::{self, Reading}, store::{atomic, read, rows, s}};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Default, Deserialize, Serialize)]
struct Cache {
    last_poll: i64,
    blocked: BTreeMap<String, Block>,
    /// Lowest remaining share T3 reported for each account, in percent.
    #[serde(default)]
    left: BTreeMap<String, f64>,
    /// The switch levels the last poll was judged by.
    #[serde(default)]
    levels: String,
    /// Limits with a known length and reset, for forecasts.
    #[serde(default)]
    windows: BTreeMap<String, Vec<Reading>>,
}

#[derive(Deserialize, Serialize)]
struct Block {
    since: i64,
    reset: Option<i64>,
    /// A run hit this limit. T3's polled readings alone leave it false.
    #[serde(default)]
    confirmed: bool,
}

/// Whether polled T3 limits move tasks to another account. Without a saved
/// choice this follows the older rule, which required account priorities.
pub fn rerouting(b: &Value) -> bool {
    one_percent_era(b)
        || b["QuotaRerouting"].as_bool().unwrap_or_else(|| tiered(b))
}

/// Settings from before the level could be chosen. Switching at 1% also turned
/// rerouting on then, whatever its own switch said.
fn one_percent_era(b: &Value) -> bool {
    b["FallbackAtOnePercent"] == true && b["SwitchAtPercent"].is_null()
}

/// Write out what older settings implied, so each switch can change on its own.
pub fn migrate(b: &mut Value) {
    if one_percent_era(b) {
        b["QuotaRerouting"] = true.into();
        b["SwitchAtPercent"] = 1.into();
    }
}

/// Remaining percentage at or below which an account counts as used up, for
/// every limit without a level of its own. 0 waits until a limit is empty.
pub fn fallback_threshold(b: &Value) -> f64 {
    if b["FallbackAtOnePercent"] == true {
        b["SwitchAtPercent"].as_f64().unwrap_or(1.).clamp(1., 99.)
    } else {
        0.
    }
}

/// The level at which one limit of an account moves work elsewhere.
pub fn level(b: &Value, account: &Value, window: &str) -> f64 {
    if !rerouting(b) || b["FallbackAtOnePercent"] != true {
        return 0.;
    }
    account["SwitchLevels"][window]
        .as_f64()
        .filter(|_| b["CustomSwitchLevels"] == true)
        .map_or_else(|| fallback_threshold(b), |n| n.clamp(0., 99.))
}

/// Give one limit a level of its own, or return it to the shared one.
pub fn set_level(account: &mut Value, window: &str, percent: Option<i64>) {
    match percent {
        Some(n) => account["SwitchLevels"][window] = n.into(),
        None => {
            if let Some(levels) = account["SwitchLevels"].as_object_mut() {
                levels.remove(window);
                if levels.is_empty() {
                    account.as_object_mut().expect("an account").remove("SwitchLevels");
                }
            }
        }
    }
}

/// What a limit is saved under. T3 names most of them.
pub(crate) fn window_id(window: &Value) -> &str {
    match s(&window["id"]) {
        "" => s(&window["label"]),
        id => id,
    }
}

/// Changes whenever a setting could change which accounts count as used up.
fn levels(b: &Value) -> String {
    let own: Vec<_> = rows(&b["Accounts"])
        .iter()
        .filter(|a| b["CustomSwitchLevels"] == true && a["SwitchLevels"].is_object())
        .map(|a| (key(a), &a["SwitchLevels"]))
        .collect();
    serde_json::json!([rerouting(b), fallback_threshold(b), own]).to_string()
}

/// How often (in milliseconds) to re-check provider quota and availability.
pub fn poll_interval_ms(b: &Value) -> i64 {
    b["RotationCheckSeconds"]
        .as_u64()
        .map_or(15_000, |secs| (secs.clamp(5, 3600) as i64) * 1000)
}

fn tiered(b: &Value) -> bool {
    rows(&b["Accounts"]).iter().any(|a| a.get("Priority").is_some())
}

fn timestamp(value: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s(value))
        .ok()
        .map(|t| t.timestamp_millis())
}

fn key(account: &Value) -> String {
    format!("{}:{}", s(&account["Driver"]), s(&account["Instance"]))
}

fn observe(
    cache: &mut Cache,
    account: &Value,
    report: &Value,
    now: i64,
    changed: bool,
    level: impl Fn(&str) -> f64,
) {
    let limits = &report["limits"];
    if limits["unavailable"] == true {
        return;
    }
    let id = key(account);
    let at = timestamp(&limits["checkedAt"]);
    // New levels judge the same reading again. Only a run's own limit outlasts them.
    if let Some(old) = cache.blocked.get(&id)
        && (old.confirmed || !changed)
        && at.is_none_or(|t| t <= old.since)
    {
        return;
    }
    let mut readings = Vec::new();
    let mut positive = false;
    let mut lowest: Option<f64> = None;
    let mut exhausted = false;
    let mut reset = Some(0);
    for window in rows(&limits["windows"]) {
        // Antigravity's third-party pool is independent of Gemini subscriptions.
        let pool = s(&window["id"]);
        if account["Driver"] == "antigravity" && pool.starts_with("3p-") {
            continue;
        }
        let until = timestamp(&window["resetsAt"]);
        if until.is_some_and(|t| t <= now) {
            continue;
        }
        let left = window["remainingPercent"]
            .as_f64()
            .or_else(|| window["usedPercent"].as_f64().map(|n| 100. - n));
        if let Some(n) = left {
            lowest = Some(lowest.map_or(n, |low| low.min(n)));
        }
        if let (Some(left), Some(reset), Some(minutes)) = (left, until, forecast::minutes(window)) {
            readings.push(Reading { left, reset, minutes });
        }
        match left {
            Some(n) if n <= level(window_id(window)) => {
                exhausted = true;
                reset = reset.zip(until).map(|(a, b)| a.max(b));
            }
            Some(_) => positive = true,
            None => (),
        }
    }
    match lowest {
        Some(n) => cache.left.insert(id.clone(), n.clamp(0., 100.)),
        None => cache.left.remove(&id),
    };
    cache.windows.insert(id.clone(), readings);
    if exhausted {
        let confirmed = cache.blocked.get(&id).is_some_and(|b| b.confirmed);
        cache.blocked.insert(
            id,
            Block {
                confirmed,
                since: at.unwrap_or(now),
                reset,
            },
        );
    } else if positive && at.is_some() {
        cache.blocked.remove(&id);
    }
}

fn update(
    root: &Path,
    b: &Value,
    report: Option<&Value>,
    confirm: Option<(&str, Option<i64>)>,
    clear: &[Value],
) -> Result<Option<Vec<String>>> {
    let accounts = rows(&b["Accounts"]);
    let rerouting = rerouting(b);
    if !rerouting && !tiered(b) {
        return Ok(None);
    }
    let path = root.join("availability.local.json");
    let mut cache: Cache = if path.try_exists()? {
        serde_json::from_value(read(&path)?)?
    } else {
        Cache::default()
    };
    let now = chrono::Utc::now().timestamp_millis();
    let mut dirty = false;
    let levels = levels(b);
    let changed = cache.levels != levels;
    let interval = poll_interval_ms(b);
    // With rerouting off, polls still end recorded limits. A limit without a
    // reported reset time would otherwise never clear.
    if let Some(report) = report
        && (rerouting || !cache.blocked.is_empty())
        && (changed || !(0..interval).contains(&(now - cache.last_poll)))
    {
        cache.last_poll = now;
        cache.levels = levels;
        dirty = true;
            for account in accounts {
                let mut matches = rows(&report["accounts"]).iter().filter(|row| {
                    let id = s(&row["id"]);
                    row["driver"] == account["Driver"]
                        && (id == s(&account["Instance"])
                            || id
                                .split_once(':')
                                .is_some_and(|(_, v)| v == s(&account["Instance"])))
                });
                if let Some(row) = matches.next()
                    && matches.next().is_none()
                    && (rerouting || cache.blocked.contains_key(&key(account))) {
                        observe(&mut cache, account, row, now, changed, |window| level(b, account, window));
                    }
            }
    }
    let mut blocked = Vec::new();
    for account in accounts {
        let id = key(account);
        let alias = s(&account["Alias"]);
        if clear.contains(&account["Alias"]) {
            cache.blocked.remove(&id);
            cache.last_poll = 0;
            dirty = true;
        }
        if let Some((source, until)) = confirm
            && source == alias
        {
            let reset = cache
                .blocked
                .get(&id)
                .and_then(|v| v.reset)
                .filter(|t| *t > now)
                .or_else(|| until.filter(|t| *t > now));
            cache
                .blocked
                .insert(id.clone(), Block { since: now, reset, confirmed: true });
            dirty = true;
        }
        if let Some(block) = cache
            .blocked
            .get(&id)
            .filter(|v| v.reset.is_none_or(|t| t > now))
        {
            // With rerouting off, only limits that stopped a run still count.
            // Otherwise fallback would return to the account that just failed.
            if rerouting || block.confirmed {
                blocked.push(alias.to_owned());
            }
        } else if cache.blocked.remove(&id).is_some() {
            dirty = true
        }
    }
    if dirty {
        atomic(&path, &serde_json::to_value(cache)?)?;
    }
    Ok(Some(blocked))
}

/// Forget limits without a known reset time once they are this old, so a waiting
/// request can try those accounts again. Returns None when no shared record is
/// kept, and otherwise whether anything changed. Caller holds the root lock.
pub(crate) fn probe(root: &Path, b: &Value, age_ms: i64) -> Result<Option<bool>> {
    if !rerouting(b) && !tiered(b) {
        return Ok(None);
    }
    let path = root.join("availability.local.json");
    if !path.try_exists()? {
        return Ok(Some(false));
    }
    let mut cache: Cache = serde_json::from_value(read(&path)?)?;
    let before = cache.blocked.len();
    let now = chrono::Utc::now().timestamp_millis();
    cache
        .blocked
        .retain(|_, block| block.reset.is_some() || now - block.since < age_ms);
    let changed = cache.blocked.len() != before;
    if changed {
        atomic(&path, &serde_json::to_value(cache)?)?;
    }
    Ok(Some(changed))
}

pub(crate) fn snapshot(root: &Path, b: &Value) -> Result<Option<Vec<String>>> {
    update(root, b, None, None, &[])
}

pub(crate) fn refresh(root: &Path, b: &Value) -> Result<()> {
    let path = root.join("availability.local.json");
    let cache: Cache = if path.try_exists()? {
        serde_json::from_value(read(&path)?)?
    } else {
        Cache::default()
    };
    let now = chrono::Utc::now().timestamp_millis();
    let interval = poll_interval_ms(b);
    if (!rerouting(b) && (!tiered(b) || cache.blocked.is_empty()))
        || cache.levels == levels(b) && (0..interval).contains(&(now - cache.last_poll))
    {
        return Ok(());
    }
    let report = match crate::live::command_in(root, &["usage", "limits"], None) {
        Ok((0, report)) => report,
        _ => Value::Null,
    };
    let _root = crate::store::wait_lock(&root.join(".router.lock"))?;
    // Use current bindings in case an account was changed during the poll.
    let mut bindings = read(&root.join("bindings.local.json"))?;
    crate::claude::upgrade_all(&mut bindings);
    update(root, &bindings, Some(&report), None, &[])?;
    Ok(())
}

/// Accounts with a recorded limit that has not reset. Reads without polling.
pub fn limited(root: &Path, b: &Value) -> Vec<String> {
    let cache: Cache = read(&root.join("availability.local.json"))
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();
    let rerouting = rerouting(b);
    rows(&b["Accounts"])
        .iter()
        .filter(|a| {
            cache.blocked.get(&key(a)).is_some_and(|block| {
                block.reset.is_none_or(|t| t > now) && (rerouting || block.confirmed)
            })
        })
        .map(|a| s(&a["Alias"]).to_owned())
        .collect()
}

/// The share of quota each account has left, by alias, from the last poll. Without
/// rerouting nothing is polled, so saved readings can be old and do not count.
pub(crate) fn left(root: &Path, b: &Value) -> BTreeMap<String, f64> {
    if !rerouting(b) {
        return BTreeMap::new();
    }
    let cache: Cache = read(&root.join("availability.local.json"))
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    rows(&b["Accounts"])
        .iter()
        .filter_map(|a| Some((s(&a["Alias"]).to_owned(), *cache.left.get(&key(a))?)))
        .collect()
}

/// Accounts whose weekly or monthly quota resets within a day, mostly unused.
pub(crate) fn expiring(root: &Path, b: &Value) -> Vec<String> {
    if !rerouting(b) {
        return vec![];
    }
    let cache: Cache = read(&root.join("availability.local.json"))
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();
    rows(&b["Accounts"])
        .iter()
        .filter(|a| cache.windows.get(&key(a)).is_some_and(|list| list.iter().any(|window| window.expiring(now))))
        .map(|a| s(&a["Alias"]).to_owned())
        .collect()
}

/// Bring a saved request's automatic limits up to date. Accounts set aside by
/// hand stay. Returns whether anything changed.
pub(crate) fn sync(m: &mut Value, blocked: &[String]) -> bool {
    let automatic = rows(&m["QuotaLimited"]).to_vec();
    let mut limited = rows(&m["Limited"]).to_vec();
    limited.retain(|a| !automatic.contains(a));
    let mut current = Vec::new();
    for alias in rows(&m["Order"]) {
        if blocked.iter().any(|a| alias == a.as_str()) && !limited.contains(alias) {
            limited.push(alias.clone());
            current.push(alias.clone());
        }
    }
    if rows(&m["Limited"]) == limited.as_slice() && automatic == current {
        return false;
    }
    m["Limited"] = limited.into();
    m["QuotaLimited"] = current.into();
    true
}

pub(crate) fn confirm(root: &Path, b: &Value, m: &mut Value, alias: &str) -> Result<()> {
    if update(root, b, None, Some((alias, None)), &[])?.is_some() {
        let mut automatic = rows(&m["QuotaLimited"]).to_vec();
        if !automatic.iter().any(|a| a == alias) {
            automatic.push(alias.into())
        }
        m["QuotaLimited"] = automatic.into();
    }
    Ok(())
}

pub(crate) fn clear(root: &Path, b: &Value, previous: &Value) -> Result<()> {
    update(root, b, None, None, rows(&previous["QuotaLimited"]))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn sessions_and_weekly_windows_recover_without_using_stale_samples() {
        let account = json!({"Instance":"one","Driver":"codex"});
        let mut cache = Cache::default();
        let k = key(&account);
        let sample = json!({"limits":{"checkedAt":"2025-01-01T10:00:00Z","windows":[
            {"remainingPercent":0,"resetsAt":"2025-01-01T11:00:00Z"},
            {"usedPercent":100,"resetsAt":"2025-01-03T11:00:00Z"}
        ]}});
        let now = timestamp(&sample["limits"]["checkedAt"]).unwrap();
        observe(&mut cache, &account, &sample, now, false, |_| 0.);
        assert_eq!(cache.blocked[&k].reset, Some(now + 49 * 3600000));
        let stale = json!({"limits":{"checkedAt":"2025-01-01T09:00:00Z","windows":[{"remainingPercent":100}]}});
        observe(&mut cache, &account, &stale, now, false, |_| 0.);
        assert!(cache.blocked.contains_key(&k));
        observe(
            &mut cache,
            &account,
            &json!({"limits":{"unavailable":true}}),
            now,
            false,
            |_| 0.,
        );
        assert!(cache.blocked.contains_key(&k));
        cache.blocked.clear();
        observe(&mut cache, &account, &sample, now + 49 * 3600000, false, |_| 0.);
        assert!(!cache.blocked.contains_key(&k));
    }

    #[test]
    fn one_percent_threshold_blocks_at_one_percent() {
        let account = json!({"Instance":"one","Driver":"codex"});
        let mut cache = Cache::default();
        let k = key(&account);
        let sample = json!({"limits":{"checkedAt":"2025-01-01T10:00:00Z","windows":[
            {"remainingPercent":1,"resetsAt":"2025-01-01T11:00:00Z"}
        ]}});
        let now = timestamp(&sample["limits"]["checkedAt"]).unwrap();
        observe(&mut cache, &account, &sample, now, false, |_| 0.);
        assert!(!cache.blocked.contains_key(&k));
        observe(&mut cache, &account, &sample, now, false, |_| 1.);
        assert!(cache.blocked.contains_key(&k));
    }

    #[test]
    fn each_limit_can_have_its_own_level() {
        let d = tempfile::tempdir().unwrap();
        let mut b = json!({"QuotaRerouting":true,"FallbackAtOnePercent":true,"SwitchAtPercent":20,
            "Accounts":[{"Alias":"a","Instance":"one","Driver":"codex","SwitchLevels":{"primary":10}}]});
        let report = json!({"accounts":[{"driver":"codex","id":"x:one","limits":{"checkedAt":"2025-01-01T10:00:00Z",
            "windows":[{"id":"primary","remainingPercent":17},{"id":"secondary","remainingPercent":87}]}}]});
        // The same reading, minutes apart or not, follows the levels in use now.
        let blocked = |b: &Value| update(d.path(), b, Some(&report), None, &[]).unwrap().unwrap();
        assert_eq!(blocked(&b), ["a"]);
        b["CustomSwitchLevels"] = json!(true);
        assert!(blocked(&b).is_empty());
        b["Accounts"][0]["SwitchLevels"]["secondary"] = json!(90);
        assert_eq!(blocked(&b), ["a"]);
        b["FallbackAtOnePercent"] = json!(false);
        assert!(blocked(&b).is_empty());
        // Levels do not release an account whose own run hit a limit.
        update(d.path(), &b, None, Some(("a", None)), &[]).unwrap();
        b["SwitchAtPercent"] = json!(5);
        b["FallbackAtOnePercent"] = json!(true);
        assert_eq!(blocked(&b), ["a"]);
    }

    #[test]
    fn older_settings_keep_their_effect_and_free_the_rerouting_switch() {
        let mut b = json!({"QuotaRerouting":false,"FallbackAtOnePercent":true,"Accounts":[]});
        assert!(rerouting(&b));
        migrate(&mut b);
        assert_eq!((rerouting(&b), fallback_threshold(&b)), (true, 1.));
        b["QuotaRerouting"] = json!(false);
        assert!(!rerouting(&b));
        assert_eq!(level(&b, &json!({}), "primary"), 0.);
    }

    #[test]
    fn accounts_with_weekly_quota_about_to_reset_unused_are_named() {
        let d = tempfile::tempdir().unwrap();
        let at = |hours: i64| (chrono::Utc::now() + chrono::TimeDelta::hours(hours)).to_rfc3339();
        let mut b = json!({"QuotaRerouting":true,"Accounts":[
            {"Alias":"a","Instance":"one","Driver":"codex"},{"Alias":"b","Instance":"two","Driver":"codex"}]});
        let account = |id: &str, hours: i64| json!({"driver":"codex","id":id,"limits":{"checkedAt":at(0),
            "windows":[{"id":"w","label":"Weekly","usedPercent":30,"resetsAt":at(hours)}]}});
        let report = json!({"accounts":[account("one", 10), account("two", 100)]});
        update(d.path(), &b, Some(&report), None, &[]).unwrap();
        assert_eq!(expiring(d.path(), &b), ["a"]);
        b["QuotaRerouting"] = json!(false);
        assert!(expiring(d.path(), &b).is_empty());
    }

    #[test]
    fn old_readings_do_not_count_without_rerouting() {
        let d = tempfile::tempdir().unwrap();
        let cache = json!({"last_poll":1,"blocked":{},"left":{"codex:one":3.0}});
        atomic(&d.path().join("availability.local.json"), &cache).unwrap();
        let mut b = json!({"QuotaRerouting":true,"Accounts":[{"Alias":"a","Instance":"one","Driver":"codex"}]});
        assert_eq!(left(d.path(), &b)["a"], 3.);
        b["QuotaRerouting"] = json!(false);
        assert!(left(d.path(), &b).is_empty());
    }

    #[test]
    fn only_old_limits_without_a_reset_time_are_tried_again() {
        let d = tempfile::tempdir().unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let b = json!({"QuotaRerouting":true,"Accounts":[]});
        assert_eq!(probe(d.path(), &b, 1000).unwrap(), Some(false));
        let block = |since: i64, reset: Value| json!({"since":since,"reset":reset,"confirmed":true});
        let cache = json!({"last_poll":now,"blocked":{
            "codex:old":block(now - 5000, Value::Null),
            "codex:new":block(now, Value::Null),
            "codex:known":block(now - 5000, json!(now + 60_000)),
        }});
        let path = d.path().join("availability.local.json");
        atomic(&path, &cache).unwrap();
        assert_eq!(probe(d.path(), &b, 1000).unwrap(), Some(true));
        let left = read(&path).unwrap();
        assert!(left["blocked"]["codex:old"].is_null());
        assert!(left["blocked"]["codex:new"].is_object() && left["blocked"]["codex:known"].is_object());
        assert_eq!(probe(d.path(), &json!({"Accounts":[]}), 1000).unwrap(), None);
    }

    #[test]
    fn a_reset_limit_leaves_the_saved_request_but_a_manual_one_stays() {
        let d = tempfile::tempdir().unwrap();
        let b = json!({"QuotaRerouting":true,"Accounts":[
            {"Alias":"one","Instance":"one","Driver":"codex"},
            {"Alias":"two","Instance":"two","Driver":"codex"}]});
        let now = chrono::Utc::now().timestamp_millis();
        let block = |reset: i64| json!({"since":now - 100,"reset":reset,"confirmed":true});
        let write = |reset| {
            let cache = json!({"last_poll":now,"blocked":{"codex:one":block(reset)}});
            atomic(&d.path().join("availability.local.json"), &cache).unwrap();
        };
        let mut m = json!({"Order":["one","two"],"Limited":["one","two"],"QuotaLimited":["one"]});
        write(now + 60_000);
        assert_eq!(limited(d.path(), &b), ["one"]);
        assert!(!sync(&mut json!({"Order":["one"],"Limited":["one"],"QuotaLimited":["one"]}), &limited(d.path(), &b)));
        write(now - 1);
        assert!(limited(d.path(), &b).is_empty());
        assert!(sync(&mut m, &limited(d.path(), &b)));
        assert_eq!(m["Limited"], json!(["two"]));
        assert_eq!(m["QuotaLimited"], json!([]));
    }
}
