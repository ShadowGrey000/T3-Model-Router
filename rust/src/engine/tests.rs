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
fn thinking_prefers_prompt_sender_and_respects_provider_permission() {
    let mut h = Harness::new();
    h.defaults("Ask", false);
    h.bindings["ActiveMissionProfile"] = json!("Focused");
    let accounts = h.bindings["Accounts"].as_array().unwrap();
    let sender = json!({"providerInstanceId":accounts[0]["Instance"],"model":"selected-in-chat"});
    let model = accounts[2]["Models"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    h.bindings["ToolThinking"] = json!({"Account":"backup_antigravity","Model":model});
    let initial = h.call("router_thinking", json!({"sender":sender})).unwrap();
    assert_eq!(initial["missionProfile"], "Focused");
    assert_eq!(initial["candidates"][0]["source"], "sender");
    assert_eq!(
        initial["candidates"][0]["delegateTarget"]["model"],
        "selected-in-chat"
    );
    assert!(
        !initial["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["account"] == "backup_antigravity")
    );
    let tool = h
        .call("router_thinking", json!({"purpose":"tool","sender":sender}))
        .unwrap();
    assert_eq!(tool["candidates"][0]["account"], "backup_antigravity");
    assert_eq!(tool["candidates"][0]["delegateTarget"]["model"], model);
    h.defaults("Ask", true);
    let initial = h.call("router_thinking", json!({"sender":sender})).unwrap();
    assert_eq!(initial["candidates"][1]["account"], "backup_antigravity");
    assert!(h.mission.is_null());
}

#[test]
fn an_account_without_the_class_model_uses_one_it_has() {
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
    // Check is the closest class whose model the second account offers.
    assert_eq!(d["delegateTarget"]["model"], "gemini-4-neon");
    assert_eq!(d["fallbacks"][0]["delegateTarget"]["model"], "gemini-helium");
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
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["delegateTarget"]["model"], "gemini-helium");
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
    // This test checks the default workflow, even in a checkout used by the app.
    h.routes["WorkflowStyle"] = json!("Default");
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
    // Nothing marks this policy as a choice for the project, so the defaults apply.
    assert_eq!(h.mission["Fallback"], h.bindings["Fallback"]);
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
        // Wording used by T3's Claude and Antigravity drivers.
        ("You've hit your limit · resets 3pm (Europe/Paris)", true),
        ("You’ve hit your session limit · resets 10:30am", true),
        ("You've hit your weekly limit", true),
        ("You're out of extra usage · resets 5pm", true),
        ("Claude usage limit reached. Send the message again once the limit resets.", true),
        ("You have reached your Antigravity quota for this period.", true),
        ("You've hit your limit of open files", false),
        ("Claude usage limit reached maybe", false),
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

#[test]
fn receipts_calibrate_future_plans_without_learning_from_guesses() {
    let mut h = Harness::new();
    h.bindings["Accounts"][0]["SoftTokenBudget"] = json!(100000);
    let first = h.plan("Explain routing");
    let estimate = first["tasks"][0]["primary"]["estimatedTokens"]
        .as_i64()
        .unwrap();
    let b = &first["accountBudgets"][0];
    assert_eq!(b["pendingTasks"], 1);
    assert_eq!(b["averageTaskTokens"], estimate);
    assert_eq!(
        b["averageTaskPercent"],
        (estimate as f64 / 10.).round() / 100.
    );
    let result = h
        .call(
            "router_record_result",
            json!({"step":1,"account":"personal","outcome":"done","tokensUsed":estimate*2}),
        )
        .unwrap();
    assert_eq!(result["estimatedTokens"], estimate);
    assert_eq!(result["reportedTokens"], estimate * 2);
    let show = h.call("router_show", json!({})).unwrap();
    assert_eq!(show["accountBudgets"][0]["pendingTasks"], 0);
    assert_eq!(show["tasks"][0]["reportedTokens"], estimate * 2);
    let second = h.plan("Explain routing");
    assert!(
        second["tasks"][0]["primary"]["estimatedTokens"]
            .as_i64()
            .unwrap()
            > estimate
    );
    h.call(
        "router_record_result",
        json!({"step":1,"account":"personal","outcome":"done"}),
    )
    .unwrap();
    let third = h.plan("Explain routing");
    assert_eq!(third["projectAnalysis"]["reportedSamples"], 1);
    assert_eq!(
        second["tasks"][0]["primary"]["estimatedTokens"],
        third["tasks"][0]["primary"]["estimatedTokens"]
    );
}

#[test]
fn openrouter_priority_dispatch_and_fallback() {
    let mut h = Harness::new();
    let p = json!({"Instance":"claudeAgent_openrouter","Driver":"claudeAgent","Label":"Openrouter","CustomModels":["a/b:free","openrouter/free"]});
    for _ in 0..2 {
        crate::providers::add_priority(&mut h.bindings, &h.routes, &p).unwrap();
    }
    let alias = "claudeAgent_openrouter";
    assert_eq!(
        h.bindings["AccountOrder"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| *v == alias)
            .count(),
        1
    );
    h.bindings["AccountOrder"] = json!(["personal", alias]);
    h.bindings["AllowProviderChange"] = json!(true);
    h.bindings["Fallback"] = json!("Automatic");
    h.plan("Explain the project");
    let fallback = h.limit("personal").unwrap();
    assert_eq!(fallback["nextTarget"]["model"], "openrouter/free");
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["delegateTarget"]["providerInstanceId"], alias);
    assert_eq!(d["delegateTarget"]["options"], json!({}));
    assert!(
        !d["cliCommands"]["configure"]
            .as_str()
            .unwrap()
            .contains("--option")
    );
    let v = h
        .call(
            "router_override",
            json!({"step":1,"pin":alias,"model":"a/b:free"}),
        )
        .unwrap();
    assert_eq!(
        v["tasks"][0]["primary"]["delegateTarget"]["model"],
        "a/b:free"
    );
}

#[test]
fn claude_accounts_need_no_typed_model_and_follow_the_task_class() {
    let mut h = Harness::new();
    let p = json!({"Instance":"claudeAgent","Driver":"claudeAgent","Label":"Claude","CustomModels":[],
        "KnownModels":["claude-fable-5-2","claude-opus-5-5","claude-sonnet-5-5","claude-haiku-5-5"]});
    crate::providers::add_priority(&mut h.bindings, &h.routes, &p).unwrap();
    h.bindings["AccountOrder"] = json!(["claudeAgent"]);
    for (goal, model) in [
        ("Explain the project", "claude-haiku-5-5"),
        ("Implement search", "claude-sonnet-5-5"),
    ] {
        h.mission = Value::Null;
        h.plan(goal);
        let tasks = h.call("router_show", json!({})).unwrap()["tasks"].clone();
        assert!(
            tasks
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["primary"]["model"] == model),
            "{goal}: {tasks}"
        );
    }
    let ids = ["claude-fable-5-2", "claude-opus-5", "claude-opus-5-5"];
    let pick = |class| super::default_model(class, ids.into_iter());
    assert_eq!(pick("Critical"), Some("claude-opus-5-5"));
    assert_eq!(pick("Quick"), Some("claude-opus-5-5"));
    assert_eq!(super::default_model("Quick", ["b/x", "a/y"].into_iter()), Some("b/x"));
}

#[test]
fn new_model_only_accounts_do_not_inherit_other_endpoints() {
    let mut h = Harness::new();
    for (id, model) in [("alpha", "org/name"), ("beta", "different/model:free")] {
        let p = json!({"Instance":id,"Driver":"future","Label":id,"CustomModels":[model]});
        crate::providers::add_priority(&mut h.bindings, &h.routes, &p).unwrap();
        let a = h.bindings["Accounts"].as_array().unwrap().last().unwrap();
        assert_eq!(a["Models"], json!({(model):["default"]}));
    }
    let old = h.bindings.clone();
    for model in ["../bad", "bad & id", "bad//empty", "-option"] {
        let p =
            json!({"Instance":"third","Driver":"future","Label":"Third","CustomModels":[model]});
        assert!(crate::providers::add_priority(&mut h.bindings, &h.routes, &p).is_err());
        assert_eq!(h.bindings, old);
    }
}

#[test]
fn prompt_is_verbatim_and_mode_is_saved_per_request() {
    let mut h = Harness::new();
    h.plan("Inspect the repository");
    h.call("router_policy", json!({"notes":"old context"}))
        .unwrap();
    let original = h.bindings.clone();
    assert!(
        h.call(
            "router_mode",
            json!({"routingMode":"Unknown","autoRoute":true})
        )
        .is_err()
    );
    assert_eq!(h.bindings, original);
    let text = format!(
        "  Implement the parser and test it.\r\n{}  ",
        "🔧".repeat(2200)
    );
    h.call("router_mode", json!({"routingMode":"Prompt"}))
        .unwrap();
    let view = h.plan(&text);
    assert_eq!(view["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(view["tasks"][0]["profile"], "Reason");
    assert_eq!(view["notes"], "");
    assert!(view["missionProfile"].is_null());
    h.call("router_mode", json!({"routingMode":"Mission"}))
        .unwrap();
    assert!(
        h.call("router_task_edit", json!({"action":"add","goal":"extra"}))
            .is_err()
    );
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["routingMode"], "Prompt");
    assert_eq!(d["prompt"], text);
    assert!(
        !d["cliCommands"]["send"]
            .as_str()
            .unwrap()
            .contains("schema")
    );
    h.call("router_override", json!({"step":1,"goal":"Updated text"}))
        .unwrap();
    assert_eq!(
        h.call("router_next_dispatch", json!({})).unwrap()["prompt"],
        "Updated text"
    );
}

#[test]
fn auto_uses_model_preferences_without_workflow_checks_or_script() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.bindings["Accounts"][1]["ProfileOverrides"]["Build"] =
        json!({"Model":"gpt-6.3-astra","Effort":"high"});
    h.bindings["PreferredAccounts"] = json!({"Build":"backup_codex","Check":"backup_antigravity"});
    h.bindings["MissionProfiles"]["Default"]["steps"] = crate::mission_profiles::starter_script();
    h.routes["MaxTasks"] = json!(1);
    for rule in h.routes["RulesByKind"].as_array_mut().unwrap() {
        rule["Profile"] = json!("Quick");
    }
    h.call("router_mode", json!({"routingMode":"Auto"}))
        .unwrap();
    let single = h.plan("Implement a parser");
    assert_eq!(single["tasks"].as_array().unwrap().len(), 1);
    let view = h.plan("I want to implement a parser and test error cases");
    assert_eq!(view["routingMode"], "Auto");
    assert!(view["missionProfile"].is_null());
    let tasks = view["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["primary"]["account"], "backup_codex");
    assert_eq!(tasks[0]["profile"], "Build");
    assert_eq!(tasks[1]["primary"]["account"], "personal");
    assert_eq!(tasks[1]["profile"], "Check");
    assert_ne!(
        tasks[0]["primary"]["delegateTarget"]["model"],
        tasks[1]["primary"]["delegateTarget"]["model"]
    );
    assert_eq!(h.limit("backup_codex").unwrap()["nextAccount"], "personal");
}

#[test]
fn script_is_ordered_pinned_and_snapshot_is_independent() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Design","Profile":"Reason","Goal":"Write acceptance criteria","Pin":"backup_codex","Model":"gpt-6-luna","Effort":"low"},
        {"Kind":"Change","Profile":"Build","Goal":"Implement against the criteria","Pin":"personal"}
    ]);
    let view = h.plan("Inspect the parser, refactor it and add tests");
    assert_eq!(view["scripted"], true);
    assert_eq!(view["tasks"].as_array().unwrap().len(), 2);
    let first = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(first["account"], "backup_codex");
    assert_eq!(first["delegateTarget"]["model"], "gpt-6-luna");
    assert_eq!(first["delegateTarget"]["options"]["reasoningEffort"], "low");
    assert!(h.call("router_next_dispatch", json!({"step":2})).is_err());
    assert!(
        h.call(
            "router_record_result",
            json!({"step":2,"account":"personal","outcome":"done"})
        )
        .is_err()
    );
    let before = h.mission.clone();
    assert!(
        h.call(
            "router_plan",
            json!({"mission":"Read only. Explain the parser."})
        )
        .is_err()
    );
    assert_eq!(h.mission, before);
    h.bindings["MissionProfiles"]["Default"]["steps"][0]["Model"] = json!("unknown");
    assert!(
        h.call("router_plan", json!({"mission":"Another request"}))
            .is_err()
    );
    assert_eq!(h.mission, before);
    h.call(
        "router_record_result",
        json!({"step":1,"account":"backup_codex","outcome":"done","handoff":"Criteria ready"}),
    )
    .unwrap();
    let second = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(second["account"], "personal");
    assert!(
        second["prompt"]
            .as_str()
            .unwrap()
            .contains("Criteria ready")
    );
    assert_eq!(second["goal"], "Implement against the criteria");
}

fn selection(account: &str) -> Value {
    json!({"kind":"Diagnose","profile":"Reason","account":account,"model":"gpt-6.3-astra",
        "effort":"high","reason":"Intermittent failures need causal analysis."})
}

#[test]
fn ai_prompt_chooses_exact_target_without_keywords_and_retains_fallback() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.call(
        "router_mode",
        json!({"aiRouting":true,"routingMode":"Prompt"}),
    )
    .unwrap();
    let text = "  It sometimes freezes after resuming from sleep.\r\nWhy?  ";
    let req = h.plan(text);
    assert_eq!(req["action"], "choose_routes");
    assert_eq!(req["accounts"].as_array().unwrap().len(), 2);
    assert!(h.mission.is_null());
    let view=h.call("router_plan",json!({"mission":text,"aiDecision":{"revision":req["revision"],"tasks":[selection("backup_codex")]}})).unwrap();
    assert_eq!(view["aiRouting"], true);
    assert_eq!(view["tasks"][0]["primary"]["account"], "backup_codex");
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["prompt"], text);
    assert_eq!(d["delegateTarget"]["model"], "gpt-6.3-astra");
    assert_eq!(d["delegateTarget"]["options"]["reasoningEffort"], "high");
    assert_eq!(h.limit("backup_codex").unwrap()["nextAccount"], "personal");
    let fallback = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(fallback["delegateTarget"]["model"], "gpt-6.1-terra");
    assert_eq!(fallback["prompt"], text);
}

#[test]
fn ai_rejects_stale_unauthorized_and_invalid_routes_before_writing() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.plan("Inspect the project");
    h.call(
        "router_mode",
        json!({"aiRouting":true,"routingMode":"Prompt"}),
    )
    .unwrap();
    let original = h.mission.clone();
    let req = h.plan("New task");
    let mut args = json!({"mission":"New task","aiDecision":{"revision":req["revision"],"tasks":[selection("personal")]}});
    for (field, val) in [
        ("account", "unknown"),
        ("account", "backup_antigravity"),
        ("effort", "invalid"),
        ("model", "unknown"),
        ("goal", "Rewrite it"),
        ("pin", "personal"),
        ("kind", "Fake"),
    ] {
        let mut bad = args.clone();
        bad["aiDecision"]["tasks"][0][field] = json!(val);
        assert!(h.call("router_plan", bad).is_err(), "{field}");
        assert_eq!(h.mission, original);
    }
    let mut changed = args.clone();
    changed["mission"] = json!("Changed prompt");
    assert!(h.call("router_plan", changed).is_err());
    let mut split = args.clone();
    split["aiDecision"]["tasks"]
        .as_array_mut()
        .unwrap()
        .push(selection("personal"));
    assert!(h.call("router_plan", split).is_err());
    assert_eq!(h.mission, original);
    h.call("router_policy", json!({"markLimited":"personal"}))
        .unwrap();
    assert!(h.call("router_plan", args.clone()).is_err());
    args["aiDecision"]["revision"] = h.plan("New task")["revision"].clone();
    assert!(h.call("router_plan", args).is_err());
    assert_eq!(h.mission["Objective"], "Inspect the project");
}

#[test]
fn ai_auto_routes_semantic_steps_and_manual_override_wins() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.call(
        "router_mode",
        json!({"aiRouting":true,"routingMode":"Auto"}),
    )
    .unwrap();
    let text = "My app freezes on wake. I'd like that fixed.";
    let mut first = selection("backup_codex");
    first["goal"] = json!("Investigate the wake failure.");
    let second = json!({"kind":"Change","profile":"Build","account":"backup_antigravity","model":"gemini-4-neon","effort":"low","goal":"Correct resume behavior.","reason":"A bounded lifecycle edit."});
    let req = h.plan(text);
    let view=h.call("router_plan",json!({"mission":text,"aiDecision":{"revision":req["revision"],"tasks":[first,second]}})).unwrap();
    assert_eq!(view["tasks"][1]["primary"]["account"], "backup_antigravity");
    assert_eq!(
        view["tasks"][1]["primary"]["delegateTarget"]["options"]["thought_level"],
        "low"
    );
    let edited = h
        .call(
            "router_override",
            json!({"step":1,"pin":"personal","model":"gpt-6-luna"}),
        )
        .unwrap();
    assert!(edited["tasks"][0]["aiRoute"].is_null());
    assert_eq!(edited["tasks"][0]["primary"]["account"], "personal");
    assert_eq!(
        edited["tasks"][0]["primary"]["delegateTarget"]["model"],
        "gpt-6-luna"
    );
    assert_eq!(edited["tasks"][1]["aiRoute"]["model"], "gemini-4-neon");
}

#[test]
fn ai_goal_schema_matches_each_mode_and_invalid_goals_never_save() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    for mode in ["Auto", "Mission", "Prompt"] {
        h.call("router_mode", json!({"aiRouting":true,"routingMode":mode})).unwrap();
        let text = "Build an interactive visual map.";
        let req = h.plan(text);
        let schema = super::decision_schema(&req).unwrap();
        assert!(!schema.to_string().contains(r#""pattern":"#));
        let item = &schema["properties"]["tasks"]["items"];
        assert!(item["required"].as_array().unwrap().contains(&json!("goal")));
        if mode == "Prompt" {
            assert!(item["properties"]["goal"]["minLength"].is_null());
            continue;
        }
        assert_eq!(item["properties"]["goal"]["minLength"], 1);
        let before = h.mission.clone();
        for goal in [None, Some(""), Some("   "), Some("\0")] {
            let mut task = selection("backup_codex");
            if let Some(goal) = goal { task["goal"] = json!(goal); }
            let error = h.call("router_plan", json!({"mission":text,"aiDecision":{
                "revision":req["revision"],"tasks":[task]
            }})).unwrap_err();
            assert!(error.to_string().contains("AI goal"), "{error}");
            assert_eq!(h.mission, before);
        }
    }
    let schema = super::decision_schema(&json!({"routingMode":"Mission","maxTasks":2,
        "fixedSteps":[{},{}], "improvePrompt":"Rewrite"})).unwrap();
    assert!(schema["properties"]["prompt"].get("pattern").is_none());
    assert_eq!(schema["properties"]["prompt"]["minLength"], 1);
    assert_eq!(schema["properties"]["tasks"]["minItems"], 2);
    assert_eq!(schema["properties"]["tasks"]["maxItems"], 2);
    assert!(schema["properties"]["tasks"]["items"]["properties"]["goal"]["minLength"].is_null());
    assert!(schema["required"].as_array().unwrap().contains(&json!("prompt")));
}

#[test]
fn ai_preserves_ordered_script_and_pins() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.bindings["AiRouting"] = json!(true);
    h.bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Diagnose","Profile":"Reason","Goal":"Find the root cause.","Pin":"backup_codex","Model":"gpt-6.3-astra","Effort":"high"},
        {"Kind":"Diagnose","Profile":"Reason","Goal":"Reproduce independently."}
    ]);
    let req = h.plan("Freezes on wake");
    let mut args = json!({"mission":"Freezes on wake","aiDecision":{"revision":req["revision"],"tasks":[selection("personal"),selection("personal")]}});
    assert!(h.call("router_plan", args.clone()).is_err());
    args["aiDecision"]["tasks"][0] = selection("backup_codex");
    let view = h.call("router_plan", args).unwrap();
    assert_eq!(view["tasks"][0]["goal"], "Find the root cause.");
    assert_eq!(view["tasks"][0]["overrides"]["pin"], "backup_codex");
    assert_eq!(view["tasks"][1]["goal"], "Reproduce independently.");
    assert_eq!(h.limit("backup_codex").unwrap()["action"], "stop");
}

#[test]
fn ai_decision_rechecks_bindings_and_preserves_budget_policy() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.call(
        "router_mode",
        json!({"aiRouting":true,"routingMode":"Prompt","softTokenBudgets":{"backup_codex":1000}}),
    )
    .unwrap();
    let req = h.plan("My app sometimes freezes.");
    let mut args = json!({"mission":"My app sometimes freezes.","aiDecision":{"revision":req["revision"],"tasks":[selection("backup_codex")]}});
    h.bindings["Accounts"][1]["Instance"] = json!("changed_instance");
    assert!(h.call("router_plan", args.clone()).is_err());
    assert!(h.mission.is_null());
    args["aiDecision"]["revision"] = h.plan("My app sometimes freezes.")["revision"].clone();
    let plan = h.call("router_plan", args).unwrap();
    assert_eq!(plan["tasks"][0]["aiRoute"]["account"], "backup_codex");
    assert_eq!(plan["tasks"][0]["primary"]["account"], "personal");
    assert!(
        plan["tasks"][0]["primary"]["budgetNote"]
            .as_str()
            .unwrap()
            .contains("Proactively routed")
    );
}

#[test]
fn presets_shift_local_routes_without_rewriting_profiles_or_saved_plans() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Diagnose","Profile":"Reason","Goal":"Identify the cause."},
        {"Kind":"Change","Profile":"Build","Goal":"Implement the fix.","Pin":"personal","Model":"gpt-6-luna","Effort":"low"}
    ]);
    let original = h.bindings.clone();
    let mode = h.call("router_mode", json!({})).unwrap();
    assert_eq!(mode["modelPreset"], "Default");
    assert_eq!(mode["modelPresets"].as_array().unwrap().len(), 8);
    for (name, model, effort) in [
        ("Light", "gpt-6-luna", "medium"),
        ("Medium", "gpt-6.1-terra", "xhigh"),
        ("High", "gpt-6.2-sol", "max"),
        ("Ultra", "gpt-6.3-astra", "ultra"),
        ("Max", "gpt-6.3-astra", "ultra"),
        ("Default", "gpt-6.1-terra", "high"),
    ] {
        h.call("router_mode", json!({"modelPreset":name})).unwrap();
        let view = h.plan("Fix the parser");
        let preview = super::preset_preview(&h.bindings, &h.routes, "Reason").unwrap();
        assert_eq!(preview["personal"], format!("{model} · {effort}"));
        let target = &view["tasks"][1]["primary"]["delegateTarget"];
        assert_eq!(target["model"], "gpt-6-luna");
        assert_eq!(target["options"]["reasoningEffort"], "low");
        h.call("router_mode", json!({"modelPreset":"Default"}))
            .unwrap();
        let d = h.call("router_next_dispatch", json!({})).unwrap();
        assert_eq!(d["modelPreset"], name);
        assert_eq!(d["delegateTarget"]["model"], model);
        assert_eq!(d["delegateTarget"]["options"]["reasoningEffort"], effort);
    }
    assert!(
        h.call(
            "router_mode",
            json!({"modelPreset":"unknown","autoRoute":true})
        )
        .is_err()
    );
    h.bindings.as_object_mut().unwrap().remove("ModelPreset");
    assert_eq!(h.bindings, original);
}

#[test]
fn presets_cover_ai_stale_choices_fallback_thinking_and_account_caps() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.call(
        "router_mode",
        json!({"routingMode":"Prompt","aiRouting":true}),
    )
    .unwrap();
    let req = h.plan("Why?");
    h.call("router_mode", json!({"modelPreset":"High"}))
        .unwrap();
    let mut args = json!({"mission":"Why?","aiDecision":{"revision":req["revision"],"tasks":[selection("backup_codex")]}});
    assert!(h.call("router_plan", args.clone()).is_err());
    let req = h.plan("Why?");
    assert_eq!(req["modelPreset"], "High");
    args["aiDecision"]["revision"] = req["revision"].clone();
    let view = h.call("router_plan", args).unwrap();
    let task = &view["tasks"][0];
    assert_eq!(
        task["primary"]["delegateTarget"]["options"]["reasoningEffort"],
        "max"
    );
    assert_eq!(
        task["fallbacks"][0]["delegateTarget"]["model"],
        "gpt-6.2-sol"
    );
    assert_eq!(
        task["fallbacks"][1]["delegateTarget"]["options"]["thought_level"],
        "xhigh"
    );
    assert_eq!(
        h.call("router_next_dispatch", json!({})).unwrap()["prompt"],
        "Why?"
    );
    let thinking = h
        .call("router_thinking", json!({"purpose":"tool"}))
        .unwrap();
    assert_eq!(
        thinking["candidates"][0]["delegateTarget"]["model"],
        "gpt-6.2-sol"
    );
    h.bindings["ToolThinking"] = json!({"Account":"personal","Model":"gpt-6-luna"});
    let tool = h
        .call("router_thinking", json!({"purpose":"tool"}))
        .unwrap();
    assert_eq!(
        tool["candidates"][0]["delegateTarget"]["model"],
        "gpt-6-luna"
    );
    assert_eq!(
        tool["candidates"][0]["delegateTarget"]["options"]["reasoningEffort"],
        "max"
    );
}

#[test]
fn presets_apply_once_to_ai_script_pins_and_preserve_unranked_models() {
    let mut h = Harness::new();
    h.bindings["Accounts"][0]["Models"]["specialist"] = json!(["low", "medium", "high"]);
    h.bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Diagnose","Profile":"Reason","Goal":"Identify the cause.","Pin":"personal"},
        {"Kind":"Diagnose","Profile":"Reason","Goal":"Reproduce independently."}
    ]);
    h.call(
        "router_mode",
        json!({"modelPreset":"High","aiRouting":true}),
    )
    .unwrap();
    let req = h.plan("Why?");
    let mut pin = selection("personal");
    pin["model"] = req["fixedSteps"][0]["pinned"]["model"].clone();
    pin["effort"] = req["fixedSteps"][0]["pinned"]["effort"].clone();
    assert_eq!(pin["model"], "gpt-6.2-sol");
    let mut other = selection("personal");
    other["model"] = json!("specialist");
    other["effort"] = json!("low");
    let view = h
        .call(
            "router_plan",
            json!({"mission":"Why?","aiDecision":{"revision":req["revision"],"tasks":[pin,other]}}),
        )
        .unwrap();
    assert_eq!(
        view["tasks"][0]["primary"]["delegateTarget"]["model"],
        "gpt-6.2-sol"
    );
    assert_eq!(
        view["tasks"][0]["primary"]["delegateTarget"]["options"]["reasoningEffort"],
        "max"
    );
    assert_eq!(
        view["tasks"][1]["primary"]["delegateTarget"]["model"],
        "specialist"
    );
    assert_eq!(
        view["tasks"][1]["primary"]["delegateTarget"]["options"]["reasoningEffort"],
        "high"
    );
}

#[test]
fn tiers_precede_ai_and_profile_preferences_and_recover_each_step() {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.bindings["PreferredAccounts"] = json!({"Reason":"personal"});
    h.call(
        "router_mode",
        json!({"aiRouting":true,"routingMode":"Auto","priorities":{
            "personal":"Low","backup_codex":"Medium","backup_antigravity":"High"
        }}),
    )
    .unwrap();
    let req = h.plan("Diagnose both problems.");
    assert_eq!(req["accounts"][0]["priority"], "High");
    assert_eq!(req["accounts"][0]["account"], "backup_antigravity");
    let mut task = selection("personal");
    task["goal"] = json!("Find the cause.");
    let view = h
        .call(
            "router_plan",
            json!({"mission":"Diagnose both problems.","aiDecision":{
                "revision":req["revision"],"tasks":[task,task]
            }}),
        )
        .unwrap();
    assert_eq!(view["tasks"][0]["primary"]["account"], "backup_antigravity");
    let mut dispatch = |blocked: &[&str], step| {
        super::call_available(
            "router_next_dispatch",
            &json!({"step":step}),
            &mut h.bindings,
            &h.routes,
            &mut h.mission,
            None,
            Some(&blocked.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
        )
    };
    assert_eq!(
        dispatch(&["backup_antigravity"], 1).unwrap()["account"],
        "backup_codex"
    );
    assert_eq!(
        dispatch(&["backup_antigravity", "backup_codex"], 1).unwrap()["account"],
        "personal"
    );
    assert!(dispatch(&["backup_antigravity", "backup_codex", "personal"], 1).is_err());
    assert_eq!(dispatch(&[], 2).unwrap()["account"], "backup_antigravity");
    assert_eq!(h.mission["Limited"], json!([]));
}

#[test]
fn tiers_preserve_peers_manual_limits_pins_and_provider_permissions() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    let before = h.bindings.clone();
    assert!(
        h.call(
            "router_mode",
            json!({"priorities":{"personal":"High","backup_codex":"bad"}})
        )
        .is_err()
    );
    assert!(
        h.call("router_mode", json!({"priorities":{"missing":"Low"}}))
            .is_err()
    );
    assert_eq!(before, h.bindings);
    h.call("router_mode",json!({"priorities":{"personal":"Medium","backup_codex":"Medium","backup_antigravity":"High"}})).unwrap();
    h.plan("Explain the parser");
    assert_eq!(
        h.call("router_next_dispatch", json!({})).unwrap()["account"],
        "personal"
    );
    h.call("router_policy", json!({"markLimited":"personal"}))
        .unwrap();
    let d = super::call_available(
        "router_next_dispatch",
        &json!({}),
        &mut h.bindings,
        &h.routes,
        &mut h.mission,
        None,
        Some(&[]),
    )
    .unwrap();
    assert_eq!(d["account"], "backup_codex");
    assert_eq!(d["fallbacks"], json!([]));
    h.call(
        "router_policy",
        json!({"allowProviderChange":true,"clearLimited":true}),
    )
    .unwrap();
    h.call("router_override", json!({"step":1,"pin":"personal"}))
        .unwrap();
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["account"], "personal");
    assert!(
        super::call_available(
            "router_next_dispatch",
            &json!({}),
            &mut h.bindings,
            &h.routes,
            &mut h.mission,
            None,
            Some(&["personal".into()])
        )
        .is_err()
    );
}

#[test]
fn auto_preset_uses_chat_and_restores_local_rules() {
    let mut h = Harness::new();
    for (old,new) in [("Extra High","Ultra"),("Super High","Max")] {
        h.bindings["ModelPreset"]=json!(old);
        assert_eq!(h.call("router_mode",json!({})).unwrap()["modelPreset"],new);
    }
    h.call("router_mode",json!({"modelPreset":"Auto","routingMode":"Auto","aiRouting":false})).unwrap();
    let req=h.plan("Fix and review");
    assert_eq!(req["action"],"choose_routes");
    let mut first=selection("personal");
    first["goal"]=json!("Inspect");
    first["effort"]=json!("low");
    let mut second=selection("personal");
    second["goal"]=json!("Review");
    let view=h.call("router_plan",json!({"mission":"Fix and review","aiDecision":{"revision":req["revision"],"tasks":[first,second]}})).unwrap();
    for (i,e) in ["low","high"].iter().enumerate(){
        assert_eq!(view["tasks"][i]["primary"]["delegateTarget"]["options"]["reasoningEffort"],*e);
    }
    assert_eq!(h.call("router_mode",json!({"modelPreset":"Default"})).unwrap()["aiRouting"],false);
}

/// A Claude account alone in the order, as Add account saves it.
fn claude() -> Harness {
    let mut h = Harness::new();
    let p = json!({"Instance":"claudeAgent","Driver":"claudeAgent","Label":"Claude","CustomModels":[],
        "KnownModels":["claude-opus-5-5","claude-sonnet-5-5","claude-haiku-4-5"]});
    crate::providers::add_priority(&mut h.bindings, &h.routes, &p).unwrap();
    h.bindings["AccountOrder"] = json!(["claudeAgent"]);
    h.call("router_mode", json!({"routingMode":"Prompt"})).unwrap();
    h
}

fn class(h: &mut Harness, class: &str, model: &str, effort: &str) {
    let account = h.bindings["Accounts"].as_array_mut().unwrap().last_mut().unwrap();
    account["ProfileOverrides"][class] = json!({"Model":model,"Effort":effort});
}

#[test]
fn claude_effort_is_sent_and_default_sends_no_option() {
    let mut h = claude();
    h.plan("Explain the cache");
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["delegateTarget"]["options"], json!({}));
    for level in ["low", "medium", "high", "xhigh", "max", "ultrathink"] {
        h.call(
            "router_override",
            json!({"step":1,"model":"claude-opus-5-5","effort":level}),
        )
        .unwrap();
        let d = h.call("router_next_dispatch", json!({})).unwrap();
        assert_eq!(d["delegateTarget"]["options"], json!({"effort":level}));
        let configure = d["cliCommands"]["configure"].as_str().unwrap();
        assert!(configure.contains(&format!("effort={level}")), "{configure}");
    }
    for (model, effort) in [("claude-opus-5-5", "ultra"), ("claude-haiku-4-5", "high")] {
        let args = json!({"step":1,"model":model,"effort":effort});
        let rejected = h.call("router_override", args).is_err()
            || h.call("router_next_dispatch", json!({})).is_err();
        assert!(rejected, "{model} {effort}");
    }
}

#[test]
fn presets_follow_claude_levels_and_leave_ultrathink_to_the_user() {
    let mut h = claude();
    for name in ["Quick", "Survey", "Build", "Reason", "Check", "Critical"] {
        class(&mut h, name, "claude-opus-5-5", "default");
    }
    // T3 runs this model on medium when no effort is sent.
    for (preset, effort) in [
        ("Default", "default"),
        ("Light", "low"),
        ("Medium", "high"),
        ("High", "xhigh"),
        ("Ultra", "max"),
        ("Max", "max"),
    ] {
        h.call("router_mode", json!({"modelPreset":preset})).unwrap();
        let shown = super::preset_preview(&h.bindings, &h.routes, "Build").unwrap();
        assert_eq!(shown["claudeAgent"], format!("claude-opus-5-5 · {effort}"), "{preset}");
    }
    class(&mut h, "Build", "claude-opus-5-5", "ultrathink");
    for preset in ["Light", "Max"] {
        h.call("router_mode", json!({"modelPreset":preset})).unwrap();
        let shown = super::preset_preview(&h.bindings, &h.routes, "Build").unwrap();
        assert_eq!(shown["claudeAgent"], "claude-opus-5-5 · ultrathink", "{preset}");
    }
}

#[test]
fn model_routing_off_keeps_one_pair_per_account() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    let mode = h.call("router_mode", json!({})).unwrap();
    assert_eq!(mode["modelRouting"], true);
    h.bindings["Accounts"][0]["ProfileOverrides"] = json!({
        "Build":{"Model":"gpt-6-luna","Effort":"low"},"Reason":{"Model":"gpt-6.3-astra","Effort":"high"}});
    h.call("router_mode", json!({"modelRouting":false,"modelPreset":"Max","routingMode":"Prompt"}))
        .unwrap();
    let view = h.plan("Explain why the cache fails");
    assert_eq!(view["modelRouting"], false);
    assert_ne!(view["tasks"][0]["profile"], "Build");
    let pair = |h: &mut Harness| {
        let d = h.call("router_next_dispatch", json!({})).unwrap();
        let t = &d["delegateTarget"];
        format!("{} {}", t["model"].as_str().unwrap(), t["options"]["reasoningEffort"].as_str().unwrap())
    };
    assert_eq!(pair(&mut h), "gpt-6-luna low");
    // The saved request keeps the rule it was planned with.
    h.call("router_mode", json!({"modelRouting":true})).unwrap();
    assert_eq!(pair(&mut h), "gpt-6-luna low");
    h.call("router_override", json!({"step":1,"model":"gpt-6.3-astra","effort":"high"}))
        .unwrap();
    assert_eq!(pair(&mut h), "gpt-6.3-astra high");
    h.plan("Explain why the cache fails");
    assert_ne!(pair(&mut h), "gpt-6-luna low");
}

#[test]
fn model_routing_off_lets_chat_ai_choose_only_the_account() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.bindings["Accounts"][1]["ProfileOverrides"]["Build"] = json!({"Model":"gpt-6-luna","Effort":"low"});
    h.call("router_mode", json!({"modelRouting":false,"aiRouting":true,"routingMode":"Prompt"}))
        .unwrap();
    let req = h.plan("Find the cause");
    assert_eq!(req["modelRouting"], false);
    let plan = |h: &mut Harness, task: Value| {
        h.call("router_plan", json!({"mission":"Find the cause",
            "aiDecision":{"revision":req["revision"],"tasks":[task]}}))
    };
    let mut task = selection("backup_codex");
    let error = plan(&mut h, task.clone()).unwrap_err().to_string();
    assert!(error.contains("Model routing is off"), "{error}");
    task["model"] = json!("gpt-6-luna");
    task["effort"] = json!("low");
    plan(&mut h, task).unwrap();
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(d["account"], "backup_codex");
    assert_eq!(d["delegateTarget"]["model"], "gpt-6-luna");
}

#[test]
fn results_remember_the_account_model_and_effort_that_ran() {
    let mut h = Harness::new();
    h.defaults("Automatic", false);
    h.plan("Explain the cache");
    let d = h.call("router_next_dispatch", json!({})).unwrap();
    h.call("router_record_result", json!({"step":1,"outcome":"done","account":"personal","handoff":"ok"}))
        .unwrap();
    h.bindings["Accounts"][0]["ProfileOverrides"] = json!({});
    let ran = h.call("router_show", json!({})).unwrap()["tasks"][0]["ranOn"].clone();
    assert_eq!(ran["account"], "personal");
    assert_eq!(ran["model"], d["delegateTarget"]["model"]);
    assert_eq!(ran["effort"], d["delegateTarget"]["options"]["reasoningEffort"]);
}

#[test]
fn new_requests_follow_the_defaults_unless_the_project_changed_them() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"fallback":"Automatic","allowProviderChange":true}))
        .unwrap();
    h.plan("Fix a typo");
    h.call("router_mode", json!({"fallback":"Off","allowProviderChange":false}))
        .unwrap();
    assert_ne!(h.mission["Fallback"], "Off");
    h.plan("Fix another typo");
    assert_eq!(h.mission["Fallback"], "Off");
    assert_eq!(h.mission["AllowProviderChange"], false);

    // A choice made for this project survives later plans and default changes.
    h.call("router_policy", json!({"fallback":"Ask"})).unwrap();
    h.call("router_mode", json!({"fallback":"Automatic","allowProviderChange":true}))
        .unwrap();
    h.plan("Fix a third typo");
    h.plan("Fix a fourth typo");
    assert_eq!(h.mission["Fallback"], "Ask");
    assert_eq!(h.mission["AllowProviderChange"], true);

    // Going back to the default value releases it.
    h.call("router_policy", json!({"fallback":"Automatic"})).unwrap();
    h.call("router_mode", json!({"fallback":"Off"})).unwrap();
    h.plan("Fix a fifth typo");
    assert_eq!(h.mission["Fallback"], "Off");
}

#[test]
fn workflow_step_prompts_replace_built_in_goals_per_style() {
    let mut h = Harness::new();
    h.routes["WorkflowStyle"] = json!("Advanced");
    h.routes["AddInspection"] = json!(true);
    h.routes["AddVerification"] = json!(true);
    h.routes["StepPrompts"] = json!({
        "Advanced": {"Plan": "Write a short plan first.", "Verify": "", "Inspect": "  Read the code.  "},
        "Debugging": {"Inspect": "Not used by Advanced."}
    });
    let plan = h.plan("Add a cache to the loader");
    let goals: Vec<_> = plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["kind"].as_str().unwrap(), t["goal"].as_str().unwrap()))
        .collect();
    assert!(goals.contains(&("Inspect", "Read the code.")), "{goals:?}");
    assert!(goals.contains(&("Design", "Write a short plan first.")), "{goals:?}");
    // An empty custom goal keeps the built-in text.
    assert!(goals.iter().any(|(kind, goal)| *kind == "Verify" && goal.starts_with("Check acceptance criteria")), "{goals:?}");

    h.routes["StepPrompts"] = json!({"Advanced": {"Unknown": "x"}});
    h.mission = Value::Null;
    assert!(h.call("router_plan", json!({"mission": "Add a cache"})).is_err());
}

#[test]
fn every_workflow_lists_defaults_for_the_steps_it_adds() {
    for style in ["Default", "Advanced", "Debugging", "Design", "Fast", "Custom name"] {
        let slots: Vec<_> = super::step_prompts(style).iter().map(|p| p.slot).collect();
        assert!(slots.contains(&"Inspect") && slots.contains(&"Verify") && slots.contains(&"Review"));
        assert_eq!(slots.contains(&"Plan"), style == "Advanced");
        assert_eq!(slots.contains(&"Fix"), !matches!(style, "Debugging" | "Design"));
        assert!(super::step_prompts(style).iter().all(|p| !p.default.is_empty()));
    }
}

#[test]
fn effort_preset_is_separate_from_the_model_preset() {
    let mut h = Harness::new();
    h.defaults("Off", false);
    let mut pick = |model: &str, effort: Option<&str>| {
        h.bindings["ModelPreset"] = json!(model);
        match effort {
            Some(effort) => h.bindings["EffortPreset"] = json!(effort),
            None => {
                h.bindings.as_object_mut().unwrap().remove("EffortPreset");
            }
        }
        super::preset_preview(&h.bindings, &h.routes, "Build").unwrap()["personal"].clone()
    };
    assert_eq!(pick("Default", None), "gpt-6.2-sol · medium");
    // Without an effort preset the model preset moves both, as before.
    assert_eq!(pick("Light", None), "gpt-6.1-terra · low");
    assert_eq!(pick("Light", Some("Default")), "gpt-6.1-terra · medium");
    assert_eq!(pick("Default", Some("Higher")), "gpt-6.2-sol · high");
    assert_eq!(pick("Default", Some("Lower")), "gpt-6.2-sol · low");
    assert_eq!(pick("Auto", Some("Extra")), "gpt-6.2-sol · xhigh");
    assert_eq!(pick("Max", Some("Default")), "gpt-6.3-astra · medium");
    assert_eq!(pick("Default", Some("Max")), "gpt-6.2-sol · ultra");

    // Splitting a saved combined preset keeps every result.
    for name in ["Default", "Auto", "Light", "Medium", "High", "Ultra", "Max"] {
        h.bindings["ModelPreset"] = json!(name);
        h.bindings.as_object_mut().unwrap().remove("EffortPreset");
        let before = super::preset_table(&h.bindings, &h.routes).unwrap();
        assert!(super::split_presets(&mut h.bindings));
        assert_eq!(super::preset_table(&h.bindings, &h.routes).unwrap(), before, "{name}");
        assert!(!super::split_presets(&mut h.bindings));
    }

    h.call("router_mode", json!({"modelPreset":"Default","effortPreset":"Higher"})).unwrap();
    assert!(h.call("router_mode", json!({"effortPreset":"Huge"})).is_err());
    h.plan("Implement a cache");
    let step = h.mission["Tasks"].as_array().unwrap().iter()
        .position(|t| t["Kind"] == "Change").unwrap() + 1;
    // The plan keeps the preset it was made with.
    h.call("router_mode", json!({"effortPreset":"Default"})).unwrap();
    let d = h.call("router_next_dispatch", json!({"step":step})).unwrap();
    assert_eq!(d["effortPreset"], "Higher");
    assert_eq!(d["delegateTarget"]["options"]["reasoningEffort"], "high");
}

#[test]
fn shared_defaults_cover_claude_and_other_providers() {
    let mut h = Harness::new();
    let account = |alias: &str, driver: &str, models: Value| {
        json!({"Alias":alias,"Label":alias,"Instance":alias,"Driver":driver,
            "SoftTokenBudget":null,"Models":models})
    };
    h.bindings["Accounts"].as_array_mut().unwrap().extend([
        account("claude", "claudeAgent", json!({
            "claude-opus-5-5":["default","low","high"],"claude-sonnet-5-5":["default","low"]})),
        account("small", "claudeAgent", json!({"claude-sonnet-5-5":["default"]})),
        account("router", "claudeAgent", json!({"a/x":["default"],"b/y":["default"]})),
        account("other", "newAgent", json!({"m1":["default"],"m2":["default"]})),
    ]);
    let build = h.routes["Profiles"].as_array_mut().unwrap().iter_mut()
        .find(|p| p["Name"] == "Build").unwrap();
    build["Providers"] = json!({
        "claude":{"Model":"claude-opus-5-5","Effort":"high"},
        "gateway":{"Model":"b/y","Effort":"default"},
        "newAgent":{"Model":"m2","Effort":"default"}
    });
    let row = super::preset_preview(&h.bindings, &h.routes, "Build").unwrap();
    assert_eq!(row["claude"], "claude-opus-5-5 · high");
    // An account without the shared model keeps its automatic choice.
    assert_eq!(row["small"], "claude-sonnet-5-5 · default");
    assert_eq!(row["router"], "b/y · default");
    assert_eq!(row["other"], "m2 · default");
    let quick = super::preset_preview(&h.bindings, &h.routes, "Quick").unwrap();
    assert_eq!(quick["claude"], "claude-sonnet-5-5 · default");
}

/// Settings with separate account, model and effort choices.
fn separate(routing: &str, model: &str, effort: &str) -> Harness {
    let mut h = Harness::new();
    h.defaults("Automatic", true);
    for (key, value) in [("AccountRouting", routing), ("ModelPreset", model), ("EffortPreset", effort), ("RoutingMode", "Prompt")] {
        h.bindings[key] = json!(value);
    }
    h
}

fn first(h: &mut Harness, prompt: &str) -> (String, String, String) {
    let plan = h.plan(prompt);
    let p = &plan["tasks"][0]["primary"];
    let target = &p["delegateTarget"];
    let effort = target["options"].as_object().unwrap().values().next().cloned().unwrap_or_default();
    (
        p["account"].as_str().unwrap().into(),
        p["model"].as_str().unwrap().into(),
        effort.as_str().unwrap_or("default").into(),
    )
}

#[test]
fn custom_order_picks_the_top_account_for_each_class() {
    let mut h = separate("Custom", "Default", "Default");
    // The class order wins over account priorities, for its own class only.
    h.bindings["Accounts"][0]["Priority"] = json!("High");
    h.call("router_mode", json!({"classOrder":{"Build":["backup_codex","personal"]}})).unwrap();
    assert_eq!(first(&mut h, "Implement a cache").0, "backup_codex");
    assert_eq!(first(&mut h, "Explain the cache").0, "personal");
    // The next account in the list follows a limit, then the ones left out of it.
    h.plan("Implement a cache");
    let next = h.limit("backup_codex").unwrap();
    assert_eq!(next["nextAccount"], "personal");
    // With routing off the list is kept but not used.
    h.call("router_mode", json!({"accountRouting":"Off"})).unwrap();
    h.mission = Value::Null;
    assert_eq!(first(&mut h, "Implement a cache").0, "personal");
    // Provider changes off: a task stays with the provider of its first account.
    h.call("router_mode", json!({"accountRouting":"Custom","allowProviderChange":false,
        "classOrder":{"Build":["backup_antigravity","personal"]}})).unwrap();
    let plan = h.plan("Implement a cache");
    assert_eq!(plan["tasks"][0]["primary"]["account"], "backup_antigravity");
    assert_eq!(plan["tasks"][0]["fallbacks"], json!([]));
    for bad in [json!({"Nope":["personal"]}), json!({"Build":["nobody"]}), json!({"Build":["personal","personal"]})] {
        assert!(h.call("router_mode", json!({"classOrder":bad})).is_err());
    }
    h.call("router_mode", json!({"classOrder":{"Build":null}})).unwrap();
    assert_eq!(h.bindings["ClassOrder"], json!({}));
}

#[test]
fn saved_choices_apply_with_their_custom_preset_only() {
    let mut h = separate("Off", "Default", "Default");
    h.bindings["Accounts"][0]["ProfileOverrides"] = json!({"Build":{"Model":"gpt-6-luna","Effort":"high"}});
    let mut run = |model: &str, effort: &str| {
        h.bindings["ModelPreset"] = json!(model);
        h.bindings["EffortPreset"] = json!(effort);
        h.mission = Value::Null;
        let (_, model, effort) = first(&mut h, "Implement a cache");
        format!("{model} {effort}")
    };
    assert_eq!(run("Default", "Default"), "gpt-6.2-sol medium");
    assert_eq!(run("Custom", "Default"), "gpt-6-luna medium");
    assert_eq!(run("Default", "Custom"), "gpt-6.2-sol high");
    assert_eq!(run("Custom", "Custom"), "gpt-6-luna high");
    assert_eq!(run("Custom", "Higher"), "gpt-6-luna high");
    // One model for everything uses the saved choice, whatever the presets say.
    h.bindings["ModelRouting"] = json!(false);
    h.bindings["ModelPreset"] = json!("Max");
    h.mission = Value::Null;
    assert_eq!(first(&mut h, "Explain the cache").1, "gpt-6-luna");
}

#[test]
fn ai_chooses_only_the_parts_set_to_auto() {
    let answer = |req: &Value, account: &str, model: &str, effort: &str| {
        json!({"mission":"Implement a cache","aiDecision":{"revision":req["revision"],"tasks":[{
            "kind":"Change","profile":"Build","account":account,"model":model,"effort":effort,"reason":"Fits the work."}]}})
    };
    // Account only. The settings fill in the model and effort.
    let mut h = separate("Ai", "Default", "Higher");
    let req = h.plan("Implement a cache");
    assert_eq!(req["choose"], json!({"tasks":false,"account":true,"model":false,"effort":false}));
    assert!(!req["instructions"].as_str().unwrap().contains("{choices}"));
    assert!(h.call("router_plan", answer(&req, "preset", "preset", "preset")).is_err());
    let wrong = h.call("router_plan", answer(&req, "backup_codex", "gpt-6-luna", "preset")).unwrap_err();
    assert!(wrong.to_string().contains("choose the model"), "{wrong}");
    let plan = h.call("router_plan", answer(&req, "backup_codex", "preset", "preset")).unwrap();
    let ran = &plan["tasks"][0]["primary"];
    assert_eq!((&ran["account"], &ran["model"]), (&json!("backup_codex"), &json!("gpt-6.2-sol")));
    assert_eq!(ran["delegateTarget"]["options"]["reasoningEffort"], "high");

    // Model and effort only. The class order sets the account.
    let mut h = separate("Custom", "Auto", "Auto");
    h.bindings["ClassOrder"] = json!({"Build":["backup_codex","personal"]});
    let req = h.plan("Implement a cache");
    assert_eq!(req["classAccounts"]["Build"], "backup_codex");
    assert!(h.call("router_plan", answer(&req, "personal", "gpt-6-luna", "low")).is_err());
    assert!(h.call("router_plan", answer(&req, "preset", "preset", "low")).is_err());
    let plan = h.call("router_plan", answer(&req, "preset", "gpt-6-luna", "low")).unwrap();
    let ran = &plan["tasks"][0]["primary"];
    assert_eq!((&ran["account"], &ran["model"]), (&json!("backup_codex"), &json!("gpt-6-luna")));
    assert_eq!(ran["delegateTarget"]["options"]["reasoningEffort"], "low");

    // Effort only, on a model the preset raised.
    let mut h = separate("Off", "High", "Auto");
    let req = h.plan("Implement a cache");
    let raised = req["accounts"][0]["profileDefaults"]["Build"][0].clone();
    let plan = h.call("router_plan", answer(&req, "preset", "preset", "low")).unwrap();
    let ran = &plan["tasks"][0]["primary"];
    assert_eq!(ran["model"], raised);
    assert_ne!(raised, "gpt-6.2-sol");
    assert_eq!(ran["delegateTarget"]["options"]["reasoningEffort"], "low");

    // One model per account leaves nothing for Auto presets to choose.
    let mut h = separate("Off", "Auto", "Auto");
    h.bindings["ModelRouting"] = json!(false);
    assert!(h.plan("Implement a cache")["tasks"].is_array());
}

#[test]
fn ai_accounts_stay_in_the_highest_priority_with_quota() {
    let mut h = separate("Ai", "Auto", "Auto");
    h.call("router_mode", json!({"priorities":{"personal":"High","backup_codex":"High","backup_antigravity":"Low"}})).unwrap();
    let names = |req: &Value| {
        req["accounts"].as_array().unwrap().iter().map(|a| a["account"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    let req = h.plan("Implement a cache");
    assert_eq!(names(&req), ["personal", "backup_codex"]);
    let mut blocked = |list: &[&str]| {
        let list: Vec<String> = list.iter().map(|a| (*a).into()).collect();
        super::call_available("router_plan", &json!({"mission":"Implement a cache"}), &mut h.bindings,
            &h.routes, &mut Value::Null, None, Some(&list)).unwrap()
    };
    assert_eq!(names(&blocked(&["personal"])), ["backup_codex"]);
    assert_eq!(names(&blocked(&["personal", "backup_codex"])), ["backup_antigravity"]);
}

#[test]
fn older_settings_move_to_separate_choices_once() {
    let mut h = Harness::new();
    h.bindings["AiRouting"] = json!(true);
    assert!(super::split_routing(&mut h.bindings));
    assert_eq!(h.bindings["AccountRouting"], "Ai");
    assert_eq!(h.bindings["ModelPreset"], "Auto");
    assert_eq!(h.bindings["EffortPreset"], "Auto");
    assert!(!super::split_routing(&mut h.bindings));

    let mut h = Harness::new();
    assert!(super::split_routing(&mut h.bindings));
    assert_eq!(h.bindings["AccountRouting"], "Off");
    assert_eq!(h.bindings["EffortPreset"], "Default");
    assert!(!super::uses_ai(&h.bindings));

    let mut h = Harness::new();
    h.defaults("Automatic", true);
    h.bindings["PreferredAccounts"] = json!({"Build":"backup_codex"});
    h.bindings["Accounts"][0]["ProfileOverrides"] = json!({"Build":{"Model":"gpt-6-luna","Effort":"high"}});
    let before = super::preset_table(&h.bindings, &h.routes).unwrap();
    let account = first(&mut h, "Implement a cache").0;
    h.mission = Value::Null;
    assert!(super::split_routing(&mut h.bindings));
    assert_eq!(h.bindings["AccountRouting"], "Custom");
    assert_eq!(h.bindings["ModelPreset"], "Custom");
    assert_eq!(super::preset_table(&h.bindings, &h.routes).unwrap(), before);
    assert_eq!(first(&mut h, "Implement a cache").0, account);
}

#[test]
fn flow_shows_what_a_request_would_do() {
    let mut h = separate("Custom", "Default", "Default");
    h.bindings["RoutingMode"] = json!("Auto");
    h.bindings["ClassOrder"] = json!({"Build":["backup_codex","personal"]});
    let show = |h: &Harness, limited: &[&str]| {
        let limited: Vec<String> = limited.iter().map(|a| (*a).into()).collect();
        super::flow(&h.bindings, &h.routes, "Implement a cache. Then update the README.", &limited).unwrap()
    };
    let map = show(&h, &[]);
    assert_eq!(map.ai, super::AiParts::default());
    assert!(map.tasks.len() > 1);
    let build = map.tasks.iter().find(|t| t.class == "Build").unwrap();
    assert_eq!(build.runs[0].account, "backup_codex");
    // The map and a real plan agree.
    let plan = h.plan("Implement a cache. Then update the README.");
    for (task, real) in map.tasks.iter().zip(plan["tasks"].as_array().unwrap()) {
        assert_eq!(real["primary"]["account"], task.runs[0].account);
        assert_eq!(real["primary"]["model"], task.runs[0].model);
    }
    let map = show(&h, &["backup_codex"]);
    assert_eq!(map.tasks.iter().find(|t| t.class == "Build").unwrap().runs[0].account, "personal");
    h.bindings["AccountRouting"] = json!("Ai");
    h.bindings["ModelPreset"] = json!("Auto");
    let map = show(&h, &[]);
    assert_eq!(map.ai, super::AiParts { tasks: true, account: true, model: true, effort: false });
    assert_eq!(map.pickable.len(), 3);
}

#[test]
fn every_class_has_a_model_on_accounts_with_other_lists() {
    let mut h = Harness::new();
    let mut models = |list: Value, first: Value| {
        h.bindings["Accounts"][0]["Models"] = list;
        h.bindings["Accounts"][0]["DefaultModel"] = first;
        let table = super::preset_table(&h.bindings, &h.routes).unwrap();
        let pick = |class: &str| {
            let row = &table.iter().find(|(name, _)| name == class).unwrap().1;
            let target = row.get("personal").unwrap_or_else(|| panic!("{class} has no model"));
            format!("{} {}", target.model, target.effort)
        };
        ["Quick", "Build", "Critical"].map(pick)
    };
    // A newer version of the same model comes first, then the closest class.
    assert_eq!(
        models(json!({"gpt-6-luna":["low"],"gpt-6.4-sol":["low","medium"],"gpt-6.10-sol":["low","medium"]}), json!(null)),
        ["gpt-6-luna low", "gpt-6.10-sol medium", "gpt-6.10-sol medium"]
    );
    // Nothing familiar: the model T3 starts with, at the closest effort it has.
    assert_eq!(
        models(json!({"alpha":["high"],"nova":["low","high"]}), json!("nova")),
        ["nova low", "nova low", "nova high"]
    );
}

#[test]
fn a_script_step_runs_at_the_closest_level_its_model_still_has() {
    let mut h = Harness::new();
    h.bindings["RoutingMode"] = json!("Mission");
    h.bindings["MissionProfiles"]["Default"]["steps"] = json!([
        {"Kind":"Change","Profile":"Build","Goal":"Do it","Pin":"personal","Model":"gpt-6.3-astra","Effort":"max"}
    ]);
    h.bindings["Accounts"][0]["Models"]["gpt-6.3-astra"] = json!(["low","medium","high"]);
    let view = h.plan("Do it");
    let options = &view["tasks"][0]["primary"]["delegateTarget"]["options"];
    assert_eq!(options["reasoningEffort"], "high");
}

#[test]
fn an_improved_prompt_replaces_the_text_but_keeps_the_original() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"routingMode":"Prompt","aiRouting":false,"improvePrompts":true})).unwrap();
    h.bindings["Enhance"]["Styles"] = json!(["Checks"]);
    let text = "fix teh login";
    let req = h.plan(text);
    assert_eq!(req["action"], "choose_routes");
    let ask = req["improvePrompt"].as_str().unwrap();
    assert!(ask.contains("how to check") && !ask.contains("numbered steps"), "{ask}");
    let mut args = json!({"mission":text,"aiDecision":{"revision":req["revision"],"tasks":[selection("personal")]}});
    let error = h.call("router_plan", args.clone()).unwrap_err().to_string();
    assert!(error.contains("improved prompt"), "{error}");
    args["aiDecision"]["prompt"] = json!("Fix the login.");
    let view = h.call("router_plan", args).unwrap();
    assert_eq!((&view["objective"], &view["originalPrompt"]), (&json!("Fix the login."), &json!(text)));
    // Prompt mode sends one prompt and nothing else.
    assert_eq!(h.call("router_next_dispatch", json!({})).unwrap()["prompt"], "Fix the login.");
    // Several tasks also get the user's own words.
    let req = h.call("router_plan", json!({"mission":text,"routingMode":"Auto"})).unwrap();
    let mut task = selection("personal");
    task["goal"] = json!("Fix it");
    h.call("router_plan", json!({"mission":text,"routingMode":"Auto","aiDecision":{"revision":req["revision"],"tasks":[task],"prompt":"Fix the login."}})).unwrap();
    let prompt = h.call("router_next_dispatch", json!({})).unwrap()["prompt"].to_string();
    assert!(prompt.contains("Fix the login.") && prompt.contains(text), "{prompt}");
    h.call("router_mode", json!({"improvePrompts":false})).unwrap();
    assert!(h.plan(text)["tasks"].is_array());
}

#[test]
fn manual_enhancement_keeps_presets_without_rewriting_sends() {
    let mut h = Harness::new();
    h.bindings["Enhance"] = json!({
        "On":false,"Manual":true,"Styles":["Checks"],"Notes":"Mention the files",
        "Account":"personal","Model":"gpt-6.3-astra","Effort":"high"
    });
    let mode = h.call("router_mode", json!({})).unwrap();
    assert_eq!(mode["manualEnhance"], true);
    assert_eq!(mode["improvePrompts"], false);
    assert!(h.plan("Fix login")["tasks"].is_array());
    let instruction = super::enhance_instruction(&h.bindings);
    assert!(instruction.contains("how to check") && instruction.contains("Mention the files"));
    h.call("router_mode", json!({"improvePrompts":true})).unwrap();
    assert_eq!(h.bindings["Enhance"]["Manual"], false);
}

#[test]
fn the_ai_picks_only_models_left_on_and_hears_the_users_preference() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"accountRouting":"Ai","modelPreset":"Auto","effortPreset":"Auto","routingMode":"Prompt"})).unwrap();
    let chosen = selection("personal");
    let model = chosen["model"].as_str().unwrap().to_owned();
    h.bindings["AiPicker"] = json!({"Favor":"Quota","Notes":"Use Luna for docs.","Skip":{"personal":[model]}});
    let req = h.plan("Do it");
    let account = req["accounts"].as_array().unwrap().iter().find(|a| a["account"] == "personal").unwrap();
    assert!(account["models"].get(&model).is_none());
    assert!(!account["lightToStrong"].to_string().contains(&model));
    assert!(!account["profileDefaults"].to_string().contains(&model));
    let text = req["instructions"].as_str().unwrap();
    assert!(text.contains("save quota") && text.contains("Use Luna for docs.") && !text.contains("{favor}"), "{text}");
    let args = json!({"mission":"Do it","aiDecision":{"revision":req["revision"],"tasks":[chosen]}});
    let error = h.call("router_plan", args).unwrap_err().to_string();
    assert!(error.contains("off for AI picks"), "{error}");
    // Turning everything off would leave no choice, so the list is ignored.
    let all: Vec<_> = h.bindings["Accounts"][0]["Models"].as_object().unwrap().keys().cloned().collect();
    h.bindings["AiPicker"]["Skip"]["personal"] = json!(all);
    let req = h.plan("Do it");
    let args = json!({"mission":"Do it","aiDecision":{"revision":req["revision"],"tasks":[selection("personal")]}});
    h.call("router_plan", args).unwrap();
}
