//! Reasoning levels T3 accepts for Claude's `effort` option.
use crate::store::s;
use serde_json::{Value as V, json};

/// Gateways such as OpenRouter run on the same driver with "vendor/model" IDs.
/// T3 offers them no effort option.
pub fn gateway<'a>(mut models: impl Iterator<Item = &'a str>) -> bool {
    models.any(|id| id.contains('/'))
}

/// `default` comes first and sends no option. Follows the levels in T3's catalog.
pub fn levels(model: &str) -> Vec<&'static str> {
    let has = |names: &[&str]| names.iter().any(|n| model.starts_with(n));
    let mut out = vec!["default"];
    if !model.starts_with("claude-") || has(&["claude-haiku-4"]) {
        return out;
    }
    out.extend(["low", "medium", "high"]);
    if !has(&["claude-opus-4-5", "claude-opus-4-6", "claude-sonnet-4"]) {
        out.push("xhigh");
    }
    out.push("max");
    if !has(&["claude-opus-4-5"]) {
        out.push("ultrathink");
    }
    out
}

/// The level T3 applies when no option is sent.
pub fn usual(model: &str) -> &'static str {
    if ["claude-fable-5", "claude-haiku-5", "claude-opus-5-5", "claude-opus-5-6", "claude-sonnet-5-6"]
        .iter()
        .any(|n| model.starts_with(n))
    {
        "medium"
    } else if model.starts_with("claude-opus-4-7") {
        "xhigh"
    } else {
        "high"
    }
}

/// Earlier versions saved every Claude model as default only. Add the missing
/// levels on each read, and keep gateways on default.
pub fn upgrade(account: &mut V) {
    if account["Driver"] != "claudeAgent" {
        return;
    }
    let Some(models) = account.get_mut("Models").and_then(V::as_object_mut) else {
        return;
    };
    let gateway = gateway(models.keys().map(String::as_str));
    for (id, list) in models.iter_mut() {
        if gateway {
            *list = json!(["default"]);
        } else if *list == json!(["default"]) {
            *list = json!(levels(id));
        }
    }
    if gateway && let Some(custom) = account.get_mut("ProfileOverrides").and_then(V::as_object_mut) {
        for pair in custom.values_mut().filter(|p| s(&p["Effort"]) != "default") {
            pair["Effort"] = json!("default");
        }
    }
}

pub fn upgrade_all(bindings: &mut V) {
    for account in bindings.get_mut("Accounts").and_then(V::as_array_mut).into_iter().flatten() {
        upgrade(account);
    }
}

#[test]
fn saved_accounts_gain_levels_and_gateways_stay_default() {
    let mut b = json!({"Accounts":[
        {"Driver":"claudeAgent","Models":{"claude-opus-5-5":["default"],"claude-haiku-4-5":["default"],"claude-sonnet-5-5":["default","low"]}},
        {"Driver":"claudeAgent","Models":{"vendor/model:free":["default"],"claude-opus-5-5":["default","high"]},
            "ProfileOverrides":{"Build":{"Model":"claude-opus-5-5","Effort":"high"}}},
        {"Driver":"future","Models":{"claude-opus-5-5":["default"]}}
    ]});
    upgrade_all(&mut b);
    let all = ["default", "low", "medium", "high", "xhigh", "max", "ultrathink"];
    assert_eq!(b["Accounts"][0]["Models"]["claude-opus-5-5"], json!(all));
    assert_eq!(b["Accounts"][0]["Models"]["claude-haiku-4-5"], json!(["default"]));
    assert_eq!(b["Accounts"][0]["Models"]["claude-sonnet-5-5"], json!(["default", "low"]));
    assert_eq!(b["Accounts"][1]["Models"]["claude-opus-5-5"], json!(["default"]));
    assert_eq!(b["Accounts"][1]["ProfileOverrides"]["Build"]["Effort"], "default");
    assert_eq!(b["Accounts"][2]["Models"]["claude-opus-5-5"], json!(["default"]));
    let once = b.clone();
    upgrade_all(&mut b);
    assert_eq!(b, once);
}
