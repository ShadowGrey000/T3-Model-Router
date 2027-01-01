//! Where a provider limit is heading, judged by how fast it was used so far.
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// Quota that resets within this time and stays unused counts as expiring.
const SOON: i64 = DAY;
const WORTH: f64 = 10.;

/// One reading of a limit. Times are in milliseconds.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Reading {
    pub left: f64,
    pub reset: i64,
    pub minutes: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outlook {
    /// Empty at this time, and how long that is before the reset.
    RunsOut { at: i64, early: i64 },
    /// About this share is left at the reset.
    Unused(f64),
}

/// How long a limit's window lasts. Older T3 versions only name it.
pub fn minutes(window: &Value) -> Option<i64> {
    window["windowDurationMins"].as_i64().filter(|n| *n > 0).or_else(|| {
        let name = format!("{} {}", window["kind"].as_str().unwrap_or(""), window["label"].as_str().unwrap_or("")).to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        Some(match () {
            _ if has(&["week", "7d", "7-day", "7 day"]) => 7 * 24 * 60,
            _ if has(&["month"]) => 30 * 24 * 60,
            _ if has(&["5h", "5-hour", "5 hour"]) => 5 * 60,
            _ if has(&["daily", "24h"]) => 24 * 60,
            _ => return None,
        })
    })
}

impl Reading {
    /// None while the window is too young to tell, or already over.
    pub fn outlook(&self, now: i64) -> Option<Outlook> {
        let length = self.minutes.checked_mul(MINUTE).filter(|n| *n > 0)?;
        let remaining = self.reset - now;
        let elapsed = length - remaining;
        // The first tenth of a window says little about the rest of it.
        if remaining <= 0 || elapsed < length / 10 || !(0.0..=100.).contains(&self.left) || self.left == 0. {
            return None;
        }
        let rate = (100. - self.left) / elapsed as f64;
        let at_reset = self.left - rate * remaining as f64;
        Some(if at_reset >= 0. {
            Outlook::Unused(at_reset)
        } else {
            let until = (self.left / rate) as i64;
            Outlook::RunsOut { at: now + until, early: remaining - until }
        })
    }

    /// Whether a weekly or longer limit resets soon with quota to spare.
    pub fn expiring(&self, now: i64) -> bool {
        self.minutes >= 7 * 24 * 60
            && self.reset - now <= SOON
            && matches!(self.outlook(now), Some(Outlook::Unused(left)) if left >= WORTH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WEEK: i64 = 7 * 24 * 60;

    #[test]
    fn a_limit_used_too_fast_runs_out_before_its_reset() {
        // Two days into a week, 50% is gone: empty after two more days.
        let reading = Reading { left: 50., reset: 5 * DAY, minutes: WEEK };
        assert_eq!(reading.outlook(0), Some(Outlook::RunsOut { at: 2 * DAY, early: 3 * DAY }));
        assert!(!reading.expiring(0));
    }

    #[test]
    fn quota_that_resets_soon_and_stays_unused_is_expiring() {
        let reading = Reading { left: 40., reset: DAY, minutes: WEEK };
        assert_eq!(reading.outlook(0), Some(Outlook::Unused(30.)));
        assert!(reading.expiring(0));
        assert!(!Reading { reset: 2 * DAY, ..reading }.expiring(0));
        assert!(!Reading { left: 12., ..reading }.expiring(0));
        // A session limit refills by itself all day.
        assert!(!Reading { left: 90., reset: 60 * MINUTE, minutes: 300 }.expiring(0));
    }

    #[test]
    fn young_finished_and_empty_windows_have_no_forecast() {
        for (left, reset) in [(99., 7 * DAY - MINUTE), (50., 0), (0., DAY)] {
            assert_eq!(Reading { left, reset, minutes: WEEK }.outlook(0), None);
        }
    }

    #[test]
    fn the_length_of_a_window_comes_from_t3_or_its_name() {
        assert_eq!(minutes(&json!({"label":"Weekly","windowDurationMins":300})), Some(300));
        assert_eq!(minutes(&json!({"label":"Gemini Weekly"})), Some(WEEK));
        assert_eq!(minutes(&json!({"label":"Opus"})), None);
    }
}
