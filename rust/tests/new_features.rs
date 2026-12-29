use router::{availability, engine};
use serde_json::{Value as V, json};

fn sample_config() -> (V, V) {
    let bindings = json!({
        "ProjectId": "proj-1",
        "Workspace": "Z:\\Projects\\Demo",
        "AutoRoute": true,
        "AutoExecute": "Automatic",
        "Fallback": "Automatic",
        "AllowProviderChange": true,
        "RoutingMode": "Prompt",
        "AccountOrder": ["acct_a", "acct_b"],
        "Accounts": [
            {
                "Alias": "acct_a",
                "Label": "Account A",
                "Driver": "codex",
                "Instance": "codex",
                "Priority": "Medium",
                "Models": { "gpt-6.2-sol": ["low", "medium", "high"] }
            },
            {
                "Alias": "acct_b",
                "Label": "Account B",
                "Driver": "codex",
                "Instance": "codex_2",
                "Priority": "Medium",
                "Models": { "gpt-6.2-sol": ["low", "medium", "high"] }
            }
        ]
    });
    let routes: V = serde_json::from_str(include_str!("../../routes.json")).unwrap();
    (bindings, routes)
}

#[test]
fn auto_accept_enhanced_flag_roundtrips_via_router_mode() {
    let (mut bindings, routes) = sample_config();
    let mut mission = V::Null;
    let initial = engine::call("router_mode", &json!({}), &mut bindings, &routes, &mut mission).unwrap();
    assert_eq!(initial["autoAcceptEnhanced"], false);

    let updated = engine::call(
        "router_mode",
        &json!({ "improvePrompts": true, "autoAcceptEnhanced": true }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(updated["improvePrompts"], true);
    assert_eq!(updated["autoAcceptEnhanced"], true);
    assert_eq!(bindings["Enhance"]["AutoAccept"], true);
}

#[test]
fn excluded_accounts_are_skipped_in_routing_while_staying_configured() {
    let (mut bindings, routes) = sample_config();
    let mut mission = V::Null;
    let mode = engine::call(
        "router_mode",
        &json!({ "excludedAccounts": ["acct_a"] }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(mode["excludedAccounts"], json!(["acct_a"]));

    engine::call(
        "router_plan",
        &json!({ "mission": "Fix the button", "workspace": "Z:\\Projects\\Demo" }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    let dispatch = engine::call(
        "router_next_dispatch",
        &json!({ "workspace": "Z:\\Projects\\Demo" }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(dispatch["account"], "acct_b");
}

#[test]
fn an_excluded_first_account_does_not_decide_the_provider() {
    let (mut bindings, routes) = sample_config();
    bindings["AllowProviderChange"] = json!(false);
    bindings["Accounts"][0]["Driver"] = json!("claudeAgent");
    bindings["Accounts"][0]["Models"] = json!({ "claude-opus-5-6": ["low", "medium", "high"] });
    bindings["ExcludedAccounts"] = json!(["acct_a"]);
    let mut mission = V::Null;
    for (name, args) in [
        ("router_plan", json!({ "mission": "Fix the button", "workspace": "Z:\\Projects\\Demo" })),
        ("router_next_dispatch", json!({ "workspace": "Z:\\Projects\\Demo" })),
    ] {
        let reply = engine::call(name, &args, &mut bindings, &routes, &mut mission).unwrap();
        if name == "router_next_dispatch" {
            assert_eq!(reply["account"], "acct_b");
        }
    }
}

#[test]
fn unlimited_rotation_loop_returns_wait_and_retry_when_all_accounts_limited() {
    let (mut bindings, routes) = sample_config();
    let mut mission = V::Null;
    let mode = engine::call(
        "router_mode",
        &json!({ "rotationLoop": true, "rotationCheckSeconds": 25 }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(mode["rotationLoop"], true);
    assert_eq!(mode["rotationCheckSeconds"], 25);
    assert_eq!(availability::poll_interval_ms(&bindings), 25_000);

    engine::call(
        "router_plan",
        &json!({ "mission": "Fix the button", "workspace": "Z:\\Projects\\Demo" }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    let r1 = engine::call(
        "router_record_result",
        &json!({
            "workspace": "Z:\\Projects\\Demo",
            "step": 1,
            "account": "acct_a",
            "outcome": "limit",
            "handoff": "usage_limit_reached"
        }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(r1["action"], "retry_with_fallback");
    assert_eq!(r1["nextAccount"], "acct_b");

    let r2 = engine::call(
        "router_record_result",
        &json!({
            "workspace": "Z:\\Projects\\Demo",
            "step": 1,
            "account": "acct_b",
            "outcome": "limit",
            "handoff": "usage_limit_reached"
        }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(r2["action"], "wait_and_retry");
    assert_eq!(r2["rotationLoop"], true);
    assert_eq!(r2["retryAfterSeconds"], 25);
}

#[test]
fn fallback_at_one_percent_raises_threshold_and_enables_rerouting() {
    let (mut bindings, routes) = sample_config();
    let mut mission = V::Null;
    bindings["QuotaRerouting"] = json!(false);
    assert_eq!(availability::fallback_threshold(&bindings), 0.0);
    assert!(!availability::rerouting(&bindings));

    let mode = engine::call(
        "router_mode",
        &json!({ "fallbackAtOnePercent": true }),
        &mut bindings,
        &routes,
        &mut mission,
    )
    .unwrap();
    assert_eq!(mode["fallbackAtOnePercent"], true);
    assert_eq!(availability::fallback_threshold(&bindings), 1.0);
    assert!(availability::rerouting(&bindings));
}

#[test]
fn any_switch_level_can_be_set_for_all_limits_or_one() {
    let (mut bindings, routes) = sample_config();
    let mut mission = V::Null;
    let mut mode = |args: V| engine::call("router_mode", &args, &mut bindings, &routes, &mut mission);
    let alias = mode(json!({})).unwrap()["order"][0].as_str().unwrap().to_owned();
    let set = mode(json!({"switchAtPercent":20,"quotaRerouting":true,"customSwitchLevels":true,
        "switchLevels":{&alias:{"primary":10,"secondary":0}}})).unwrap();
    assert_eq!((&set["switchAtPercent"], &set["fallbackAtOnePercent"]), (&json!(20), &json!(true)));
    assert_eq!(set["switchLevels"][&alias], json!({"primary":10,"secondary":0}));
    let cleared = mode(json!({"switchLevels":{&alias:{"primary":null}}})).unwrap();
    assert_eq!(cleared["switchLevels"][&alias], json!({"secondary":0}));
    assert_eq!(mode(json!({"switchAtPercent":0})).unwrap()["switchAtPercent"], 0);
    // The level is remembered while the switch is off.
    assert_eq!(mode(json!({"fallbackAtOnePercent":true})).unwrap()["switchAtPercent"], 20);
    for bad in [json!({"switchAtPercent":100}), json!({"switchLevels":{&alias:{"primary":-1}}}),
        json!({"switchLevels":{&alias:{"primary":2.5}}}), json!({"switchLevels":{"nobody":{"primary":1}}})] {
        assert!(mode(bad).is_err());
    }
}
