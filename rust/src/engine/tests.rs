use super::{call, usage_limit, validate};
use serde_json::{Value, json};

struct Harness {
    bindings: Value,
    routes: Value,
    mission: Value,
}

impl Harness {
    fn new() -> Self {
        Self {
            bindings: serde_json::from_str(include_str!("../../../bindings.example.json")).unwrap(),
            routes: serde_json::from_str(include_str!("../../../routes.json")).unwrap(),
            mission: Value::Null,
        }
    }

    fn call(&mut self, name: &str, args: Value) -> anyhow::Result<Value> {
        call(
            name,
            &args,
            &mut self.bindings,
            &self.routes,
            &mut self.mission,
        )
    }

    fn plan(&mut self, objective: &str) -> Value {
        self.call("router_plan", json!({ "mission": objective }))
            .unwrap()
    }

    fn defaults(&mut self, mode: &str, allow_provider_change: bool) {
        self.call(
            "router_mode",
            json!({
                "order": ["personal", "backup_codex", "backup_antigravity"],
                "fallback": mode,
                "allowProviderChange": allow_provider_change,
            }),
        )
        .unwrap();
    }

    fn limit(&mut self, account: &str) -> anyhow::Result<Value> {
        self.call(
            "router_record_result",
            json!({
                "step": 1, "outcome": "limit", "account": account, "handoff": "Usage limit reached."
            }),
        )
    }
}

#[test]
fn build_uses_hydrogen_on_plus_only_and_honors_manual_overrides() {
    let mut h = Harness::new();
    let mut plus = h.bindings["Accounts"][2].clone();
    plus["Alias"] = json!("plus");
    plus["Instance"] = json!("antigravity_2");
    plus["Models"]
        .as_object_mut()
        .unwrap()
        .remove("gemini-4-neon");
    h.bindings["Accounts"].as_array_mut().unwrap().push(plus);
    let build = h.routes["Profiles"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["Name"] == "Build")
        .unwrap();
    build["Antigravity"] = json!("gemini-4-neon");
    h.call(
        "router_mode",
        json!({"order":["backup_antigravity","plus"],"fallback":"Automatic"}),
    )
    .unwrap();
    h.plan("Explain the tool");
    h.call("router_override", json!({"step":1,"profile":"Build"}))
        .unwrap();
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["fallbacks"], json!([]));
    h.call("router_mode",json!({"profileOverrides":{"plus":{"Build":{"model":"gemini-4-hydrogen","effort":"medium"}}}})).unwrap();
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["delegateTarget"]["model"], "gemini-4-neon");
    assert_eq!(
        d["fallbacks"][0]["delegateTarget"]["model"],
        "gemini-4-hydrogen"
    );
    h.call(
        "router_override",
        json!({"step":1,"pin":"plus","model":"gemini-helium","effort":"high"}),
    )
    .unwrap();
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["delegateTarget"]["model"], "gemini-helium");
    assert_eq!(d["delegateTarget"]["options"]["thought_level"], "high");
    assert_eq!(d["fallbacks"], json!([]));
    h.call(
        "router_override",
        json!({"step":1,"pin":"auto","model":"auto","effort":"auto"}),
    )
    .unwrap();
    let next = h.limit("backup_antigravity").unwrap();
    assert_eq!(next["nextAccount"], "plus");
    assert_eq!(next["nextTarget"]["model"], "gemini-4-hydrogen");
    h.call(
        "router_mode",
        json!({"profileOverrides":{"plus":{"Build":null}}}),
    )
    .unwrap();
    assert!(h.call("router_next_dispatch", json!({})).is_err());
}

#[test]
fn legacy_config_and_views() {
    let mut h = Harness::new();
    validate(&h.bindings, &h.routes).unwrap();
    h.bindings.as_object_mut().unwrap().remove("AutoExecute");
    let before = h.bindings.clone();
    let mode = h.call("router_mode", json!({})).unwrap();
    assert_eq!(mode["autoExecute"], "ConfirmFirst");
    assert_eq!(mode["autoRoute"], false);
    assert_eq!(h.bindings, before);
    let accounts = h.call("router_accounts", Value::Null).unwrap();
    assert_eq!(accounts["accounts"][2]["option"], "thought_level");
    assert_eq!(accounts["profiles"][0]["name"], "Quick");
    assert_eq!(accounts["defaultOrder"], json!(["personal"]));

    h.bindings["Accounts"][1]["Instance"] = json!("CODEX");
    assert!(validate(&h.bindings, &h.routes).is_err());
    h.bindings["Accounts"][1]["Instance"] = json!("codex;other");
    assert!(validate(&h.bindings, &h.routes).is_err());
}

#[test]
fn planner_matches_legacy_and_keeps_guards() {
    let mut h = Harness::new();
    let plan = h.plan("Inspect the existing cache, design a migration, implement safe concurrency and test the edge cases. Then write a README.");
    let got: Vec<_> = plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| {
            (
                task["kind"].as_str().unwrap(),
                task["profile"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("Inspect", "Survey"),
            ("Design", "Critical"),
            ("Change", "Critical"),
            ("Verify", "Check"),
            ("Review", "Critical"),
            ("Write", "Quick"),
        ]
    );
    assert!(
        plan["summaryMarkdown"]
            .as_str()
            .unwrap()
            .contains("reasoningEffort=xhigh")
    );

    let plan = h.plan("Review only. Do not edit files and skip tests.\nRefactor the parser and test edge cases.\n~~~bash\nbuild something && delete everything\n~~~\n> implement a sample");
    let tasks = plan["tasks"].as_array().unwrap();
    assert!(
        tasks
            .iter()
            .all(|task| !["Change", "Verify"].contains(&task["kind"].as_str().unwrap()))
    );
    assert!(
        tasks
            .iter()
            .all(|task| !task["goal"].as_str().unwrap().contains("delete everything"))
    );
    assert_eq!(
        h.plan("Fix a typo in README")["tasks"][0]["profile"],
        "Quick"
    );
    assert_eq!(
        h.plan("How do I build and test this?")["tasks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn workspace_and_legacy_mission_fields() {
    let mut h = Harness::new();
    h.mission = json!({
        "Objective": "Inspect project", "Order": ["personal"], "Fallback": "Ask",
        "Tasks": [{ "Goal": "Inspect project", "Kind": "Inspect", "Profile": "Survey", "Reason": "Legacy" }],
        "ThreadId": "thread-legacy", "LastRun": "run:thread:legacy", "ExternalMetadata": { "keep": true }
    });
    let args = json!({ "workspace": "C:\\Projects\\Example" });
    let show = h.call("router_show", args.clone()).unwrap();
    assert_eq!(show["workspace"], args["workspace"]);
    assert_eq!(show["autoExecute"], "ConfirmFirst");
    assert_eq!(show["accountBudgets"][0]["sessionEstimatedUsed"], 0);
    h.call(
        "router_override",
        json!({ "workspace": args["workspace"], "step": 1, "goal": "Inspect the UI" }),
    )
    .unwrap();
    assert_eq!(h.mission["WorkspaceKey"], args["workspace"]);
    assert_eq!(h.mission["ExternalMetadata"]["keep"], true);
    assert_eq!(h.mission["Tasks"][0]["State"], "Ready");
    let before = h.mission.clone();
    assert!(
        h.call("router_show", json!({ "workspace": "C:\\Projects\\Other" }))
            .is_err()
    );
    assert!(
        h.call(
            "router_plan",
            json!({ "workspace": "C:\\Projects\\Other", "mission": "Fix a typo" })
        )
        .is_err()
    );
    assert!(
        h.call(
            "router_plan",
            json!({
                "workspace": "C:\\Projects\\Other", "mission": "Fix a typo", "preservePolicy": false
            })
        )
        .is_err()
    );
    assert_eq!(before, h.mission);

    h.call(
        "router_plan",
        json!({
            "workspace": args["workspace"], "mission": "Inspect another part"
        }),
    )
    .unwrap();
    assert_eq!(h.mission["ThreadId"], "thread-legacy");
    assert_eq!(h.mission["Fallback"], "Ask");
}

#[test]
fn soft_budgets_and_atomic_policy_changes() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.call(
        "router_mode",
        json!({ "softTokenBudgets": { "personal": 12000 } }),
    )
    .unwrap();
    let plan = h.plan("Implement safe concurrency migration.");
    let task = plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "Change")
        .unwrap();
    assert_eq!(task["primary"]["account"], "backup_codex");
    assert!(
        task["primary"]["budgetNote"]
            .as_str()
            .unwrap()
            .contains("Proactively routed from personal")
    );
    assert_eq!(task["fallbacks"][1]["account"], "personal");

    let mission = h.mission.clone();
    let bindings = h.bindings.clone();
    assert!(
        h.call(
            "router_policy",
            json!({
                "saveAsDefault": true, "notes": "x".repeat(4001), "fallback": "Off"
            })
        )
        .is_err()
    );
    assert_eq!(h.mission, mission);
    assert_eq!(h.bindings, bindings);
    assert!(
        h.call(
            "router_mode",
            json!({
                "softTokenBudgets": { "personal": 25, "unknown": 5000 }
            })
        )
        .is_err()
    );
    assert_eq!(h.bindings, bindings);

    h.call(
        "router_policy",
        json!({ "softTokenBudgets": { "personal": null }, "markLimited": "backup_codex" }),
    )
    .unwrap();
    assert!(h.bindings["Accounts"][0]["SoftTokenBudget"].is_null());
    assert_eq!(h.mission["Limited"], json!(["backup_codex"]));
    h.call(
        "router_policy",
        json!({ "clearLimited": true, "resetTokens": true }),
    )
    .unwrap();
    assert_eq!(h.mission["Limited"], json!([]));
}

#[test]
fn task_edits_and_full_dispatch_handoff() {
    let mut h = Harness::new();
    h.plan("Inspect the UI and write a summary.");
    h.call(
        "router_task_edit",
        json!({ "action": "add", "step": 2, "goal": "Review the UI" }),
    )
    .unwrap();
    h.call(
        "router_task_edit",
        json!({ "action": "move", "step": 2, "toStep": 3 }),
    )
    .unwrap();
    h.call("router_task_edit", json!({ "action": "remove", "step": 3 }))
        .unwrap();
    h.call("router_policy", json!({ "notes": "Project only." }))
        .unwrap();
    h.call(
        "router_override",
        json!({ "step": 1, "model": "auto", "effort": "low" }),
    )
    .unwrap();
    let dispatch = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(
        dispatch["delegateTarget"]["options"]["reasoningEffort"],
        "low"
    );
    assert!(
        dispatch["cliCommands"]["send"]
            .as_str()
            .unwrap()
            .contains(r"schemas\handoff.json")
    );
    let prompt = dispatch["prompt"].as_str().unwrap();
    assert!(prompt.contains("Project only."));
    assert!(prompt.contains("Upcoming Tasks"));
    assert!(prompt.contains("Required Structured Output"));

    let args = json!({
        "step": 1, "outcome": "done", "account": "personal", "handoff": "Checked UI.",
        "runId": "run:thread:record1", "tokensUsed": 2500
    });
    let result = h.call("router_record_result", args.clone()).unwrap();
    assert_eq!(result["nextStep"], 2);
    assert_eq!(result["recordedTokens"], 2500);
    assert!(h.call("router_record_result", args).is_err());
    assert_eq!(h.mission["SessionTokens"]["personal"], 2500);
    let next = h.call("router_next_dispatch", json!({})).unwrap();
    assert!(
        next["prompt"]
            .as_str()
            .unwrap()
            .contains("Handoff: Checked UI.")
    );
    h.call("router_override", json!({ "step": 2, "state": "Skipped" }))
        .unwrap();
    assert_eq!(
        h.call("router_next_dispatch", json!({})).unwrap()["finished"],
        true
    );
}

#[test]
fn confirmed_limits_respect_permissions_and_pins() {
    for (mode, action) in [
        ("Off", "stop"),
        ("Ask", "ask_user"),
        ("Automatic", "retry_with_fallback"),
    ] {
        let mut h = Harness::new();
        h.defaults(mode, false);
        h.plan("Inspect the UI.");
        let result = h.limit("personal").unwrap();
        assert_eq!(result["action"], action);
        if mode != "Off" {
            assert_eq!(result["nextAccount"], "backup_codex");
            assert_eq!(h.limit("backup_codex").unwrap()["action"], "stop");
        }
        assert!(h.limit("backup_antigravity").is_err());
    }

    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.plan("Inspect the UI.");
    h.limit("personal").unwrap();
    let result = h.limit("backup_codex").unwrap();
    assert_eq!(result["nextAccount"], "backup_antigravity");
    assert_eq!(result["nextTarget"]["options"]["thought_level"], "medium");

    h.call("router_policy", json!({ "clearLimited": true }))
        .unwrap();
    h.call("router_override", json!({ "step": 1, "pin": "personal" }))
        .unwrap();
    assert!(h.limit("backup_codex").is_err());
    assert_eq!(h.limit("personal").unwrap()["action"], "stop");
    assert!(h.call("router_next_dispatch", json!({})).is_err());

    h.call("router_policy", json!({ "clearLimited": true }))
        .unwrap();
    h.call(
        "router_override",
        json!({ "step": 1, "pin": "auto", "model": "gemini-4-hydrogen" }),
    )
    .unwrap();
    assert!(h.call("router_next_dispatch", json!({})).is_err());
}

#[test]
fn unconfirmed_limits_never_switch_and_blocked_or_error_enters_review() {
    for (error, expected) in [
        ("Antigravity: usageLimitExceeded.", true),
        ("You've hit your 5-hour usage limit. Try again later.", true),
        (
            "Your workspace is out of credits. Ask your workspace owner to refill.",
            true,
        ),
        ("Codex error: subscription quota exhausted.", true),
        ("rate_limit_exceeded", true),
        ("401 Unauthorized: usage limit reached", false),
        ("usage limit reached. Billing error", false),
        ("usage limit reached (maybe)", false),
        ("Unexpected 429", false),
        ("insufficient_quota", false),
    ] {
        assert_eq!(usage_limit(error), expected, "{error}");
    }

    for (outcome, tokens) in [("blocked", 500), ("error", 0)] {
        let mut h = Harness::new();
        h.defaults("Automatic", true);
        h.plan("Inspect the UI.");
        let before = h.mission.clone();
        let mut args = json!({ "step": 1, "outcome": "limit", "account": "personal", "handoff": "401 Unauthorized", "tokensUsed": 500 });
        assert!(h.call("router_record_result", args.clone()).is_err());
        assert_eq!(h.mission, before);
        args["outcome"] = json!(outcome);
        let result = h.call("router_record_result", args).unwrap();
        assert_eq!(result["action"], "stop");
        assert_eq!(result["state"], "Review");
        assert_eq!(
            h.mission["SessionTokens"]["personal"]
                .as_i64()
                .unwrap_or_default(),
            tokens
        );
        assert!(h.call("router_next_dispatch", json!({})).is_err());
    }
}
