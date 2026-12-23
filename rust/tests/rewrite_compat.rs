use router::store::Store;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const MCP: &str = env!("CARGO_BIN_EXE_RouterMcp");
const CLI: &str = env!("CARGO_BIN_EXE_RouterCli");
const PREVIEW: &str = env!("CARGO_BIN_EXE_Preview");
const BINDINGS: &str = "bindings.local.json";
const LOCAL_MISSION: &str = "mission.local.json";
const WORKSPACE: &str = "Sample Workspace";
// C# MissionStore slug and first twelve hex digits of SHA-256 of the lowercase key.
const WORKSPACE_MISSION: &str = "missions/sample-workspace-6c825e0f01b1.json";

struct Fixture(TempDir);

impl Fixture {
    fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.write(BINDINGS, include_str!("../../bindings.example.json"));
        fixture.write("routes.json", include_str!("../../routes.json"));
        fixture
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn write(&self, relative: &str, data: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn bytes(&self, relative: &str) -> Vec<u8> {
        fs::read(self.path(relative)).unwrap()
    }

    fn json(&self, relative: &str) -> Value {
        serde_json::from_slice(&self.bytes(relative)).unwrap()
    }

    fn mission(&self, workspace: &str) -> Value {
        Store::new(self.0.path(), workspace).unwrap().mission().unwrap()
    }

    fn run(&self, exe: &str, args: &[&str], input: &str) -> Output {
        let mut command = Command::new(exe);
        command.env_remove("T3CODE_THREAD_ID").env_remove("T3CODE_ENVIRONMENT_ID").env_remove("T3CODE_PROJECT_ID");
        let fake = self.path("quota.cmd");
        if fake.exists() {
            command.env("T3_ROUTER_CLI", fake);
        }
        let mut child = command
            .arg("--root")
            .arg(self.0.path())
            .args(args)
            .current_dir(self.0.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn cli(&self, args: &[&str]) -> Value {
        output_json(self.run(CLI, args, ""))
    }

    fn mcp(&self, input: &str) -> Vec<Value> {
        let output = self.run(MCP, &[], input);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).expect("one JSON-RPC response per line"))
            .collect()
    }

    fn tool_result(&self, name: &str, arguments: Value) -> Value {
        let request = json!({
            "jsonrpc": "2.0", "id": "test", "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        let replies = self.mcp(&format!("{request}\n"));
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0]["id"], "test");
        let result = &replies[0]["result"];
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        assert_eq!(result["content"][0]["type"], "text");
        result.clone()
    }

    fn tool(&self, name: &str, arguments: Value) -> Value {
        let result = self.tool_result(name, arguments);
        assert_eq!(result["isError"], false, "{name}: {result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn tool_error(&self, name: &str, arguments: Value, detail: &str) {
        let result = self.tool_result(name, arguments);
        assert_eq!(result["isError"], true, "{name}: {result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("Error: ") && text.contains(detail),
            "{text}"
        );
    }
}

fn output_json(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(&output.stdout)))
}

#[test]
fn per_account_profiles_work_across_mcp_cli_and_desktop_saves() {
    let f = Fixture::new();
    let st = Store::new(f.0.path(), "").unwrap();
    let old = st.config().unwrap();
    let mut b = old.0.clone();
    router::engine::set_profile_override(
        &mut b["Accounts"][0],
        "Build",
        Some(("gpt-6-luna", "high")),
    );
    st.settings(&old, &b, &old.1).unwrap();
    f.cli(&[
        "mode",
        "--account-profile",
        "backup_codex/Build=gpt-6.1-terra,xhigh",
        "--json",
    ]);
    f.tool("router_mode",json!({
        "order":["personal","backup_codex","backup_antigravity"],
        "fallback":"Automatic","allowProviderChange":true,
        "profileOverrides":{"backup_antigravity":{"Build":{"model":"gemini-4-hydrogen","effort":"low"}}}
    }));
    let catalog = f.tool("router_accounts", json!({}));
    assert_eq!(
        catalog["accounts"][1]["profileOverrides"]["Build"]["model"],
        "gpt-6.1-terra"
    );
    f.tool("router_plan", json!({"mission":"Explain routing"}));
    f.tool("router_override", json!({"step":1,"profile":"Build"}));
    let d = f.tool("router_next_dispatch", json!({}));
    assert_eq!(d["delegateTarget"]["model"], "gpt-6-luna");
    assert_eq!(d["delegateTarget"]["options"]["reasoningEffort"], "high");
    let dry = f.cli(&["dry-run", "--json"]);
    assert_eq!(dry["steps"][0]["model"], "gpt-6-luna");
    for (i, account) in ["personal", "backup_codex"].into_iter().enumerate() {
        let next = f.tool(
            "router_record_result",
            json!({"account":account,"step":1,"outcome":"limit","handoff":"usage_limit_reached"}),
        );
        assert_eq!(next["action"], "retry_with_fallback");
        assert_eq!(next["nextTarget"], d["fallbacks"][i]["delegateTarget"]);
    }
    let next = f.tool("router_next_dispatch", json!({}));
    assert_eq!(next["delegateTarget"]["options"]["thought_level"], "low");
    let result = f.tool(
        "router_record_result",
        json!({"account":"backup_antigravity","step":1,"outcome":"done","handoff":"Done."}),
    );
    assert_eq!(next["estimatedTokens"], result["recordedTokens"]);
    let after = f.cli(&[
        "mode",
        "--account-profile",
        "backup_codex/Build=auto",
        "--json",
    ]);
    assert_eq!(after["profileOverrides"]["backup_codex"], Value::Null);
    assert_eq!(
        after["profileOverrides"]["personal"]["Build"]["effort"],
        "high"
    );
}

#[test]
fn mcp_rejects_bad_account_profiles_atomically() {
    let f = Fixture::new();
    let before = f.bytes(BINDINGS);
    for (account, profile, model, effort) in [
        ("ghost", "Build", "gpt-6-luna", "high"),
        ("personal", "Missing", "gpt-6-luna", "high"),
        ("personal", "Build", "gemini-helium", "low"),
        ("backup_antigravity", "Build", "gemini-4-hydrogen", "ultra"),
    ] {
        let output = f.tool_result(
            "router_mode",
            json!({"autoRoute":true,
                "profileOverrides":{(account):{(profile):{"model":model,"effort":effort}}}
            }),
        );
        assert_eq!(output["isError"], true);
        assert_eq!(f.bytes(BINDINGS), before);
    }
}

#[test]
fn mcp_stdio_discovery_ping_and_error_envelopes() {
    let fixture = Fixture::new();
    let replies = fixture.mcp(concat!(
        "\u{feff}{\"jsonrpc\":\"2.0\",\"id\":\"init\",\"method\":\"initialize\",",
        "\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
        "{malformed\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"unknown\"}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}\n",
    ));
    assert_eq!(replies.len(), 6, "{replies:?}");
    assert!(replies.iter().all(|reply| reply["jsonrpc"] == "2.0"));
    let init = &replies[0]["result"];
    assert_eq!(replies[0]["id"], "init");
    assert_eq!(init["protocolVersion"], "2025-03-26");
    assert_eq!(init["serverInfo"]["name"], "t3-model-router");
    assert_eq!(init["capabilities"]["tools"]["listChanged"], false);
    assert!(
        init["instructions"]
            .as_str()
            .unwrap()
            .contains("router_plan")
    );

    assert_eq!(replies[1]["id"], 2);
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    let definitions = [
        ("router_thinking", &[][..]),
        ("router_mode", &[][..]),
        ("router_accounts", &[][..]),
        ("router_plan", &["mission"][..]),
        ("router_show", &[][..]),
        ("router_override", &["step"][..]),
        ("router_task_edit", &["action"][..]),
        ("router_policy", &[][..]),
        ("router_next_dispatch", &[][..]),
        (
            "router_record_result",
            &["step", "outcome", "account", "handoff"][..],
        ),
    ];
    assert_eq!(tools.len(), definitions.len());
    for (name, required) in definitions {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        let actual: Vec<_> = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|value| value.as_str().unwrap())
            .collect();
        assert_eq!(actual, required, "{name}");
    }
    for (reply, id, code) in [
        (&replies[2], Value::Null, -32700),
        (&replies[3], json!(3), -32600),
        (&replies[4], json!(4), -32601),
    ] {
        assert_eq!(reply["id"], id);
        assert_eq!(reply["error"]["code"], code);
        assert!(reply.get("result").is_none());
    }
    assert_eq!(replies[5]["id"], 5);
    assert_eq!(replies[5]["result"], json!({}));

    fixture.tool_error("router_plan", json!({}), "mission");
    fixture.tool_error("router_plan", json!({"mission": 42}), "mission");
    fixture.tool_error("unknown", json!({}), "Unknown tool");
    assert!(!fixture.path(LOCAL_MISSION).exists());
}

#[test]
fn mcp_dispatch_fallback_and_handoff_survive_restart() {
    let f = Fixture::new();
    let accounts = f.tool("router_accounts", json!({}));
    assert_eq!(accounts["accounts"][2]["option"], "thought_level");
    assert_eq!(accounts["defaultOrder"], json!(["personal"]));
    let mode = f.tool(
        "router_mode",
        json!({
            "autoRoute": true, "autoExecute": "Automatic",
            "order": ["personal", "backup_codex", "backup_antigravity"],
            "fallback": "Automatic", "allowProviderChange": true,
            "softTokenBudgets": {"personal": 12000},
        }),
    );
    assert_eq!(mode["autoExecute"], "Automatic");
    assert_eq!(f.json(BINDINGS)["AutoRoute"], true);
    assert_eq!(f.json(BINDINGS)["Accounts"][0]["SoftTokenBudget"], 12000);

    let plan = f.tool("router_plan", json!({
        "workspace": WORKSPACE, "mission": "Inspect the UI and write a summary.", "notes": "Project only.",
    }));
    assert_eq!(plan["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(plan["tasks"][0]["kind"], "Inspect");
    assert_eq!(plan["tasks"][1]["kind"], "Write");
    f.tool(
        "router_task_edit",
        json!({
            "workspace": WORKSPACE, "action": "add", "goal": "Review the summary."
        }),
    );
    f.tool(
        "router_override",
        json!({"workspace": WORKSPACE, "step": 3, "state": "Skipped"}),
    );

    let dispatch = f.tool("router_next_dispatch", json!({"workspace": WORKSPACE}));
    assert_eq!(dispatch["step"], 1);
    assert_eq!(dispatch["delegateTarget"]["providerInstanceId"], "codex");
    assert_eq!(
        dispatch["delegateTarget"]["options"]["reasoningEffort"],
        "medium"
    );
    assert!(
        dispatch["prompt"]
            .as_str()
            .unwrap()
            .contains("Project only.")
    );
    let rejected = f.mission(WORKSPACE);
    f.tool_error(
        "router_record_result",
        json!({
            "workspace": WORKSPACE, "step": 1, "outcome": "limit",
            "account": "personal", "handoff": "401 Unauthorized"
        }),
        "confirmed provider usage limit",
    );
    assert_eq!(f.mission(WORKSPACE), rejected);

    let retry = f.tool(
        "router_record_result",
        json!({
            "workspace": WORKSPACE, "step": 1, "outcome": "limit",
            "account": "personal", "handoff": "Usage limit reached."
        }),
    );
    assert_eq!(retry["action"], "retry_with_fallback");
    assert_eq!(retry["nextAccount"], "backup_codex");
    let completed = f.tool(
        "router_record_result",
        json!({
            "workspace": WORKSPACE, "step": 1, "outcome": "done",
            "account": "backup_codex", "handoff": "Checked the settings panel.",
            "runId": "run:thread:fixture", "tokensUsed": 2500
        }),
    );
    assert_eq!(completed["action"], "continue");
    assert_eq!(completed["nextStep"], 2);
    assert_eq!(completed["recordedTokens"], 2500);
    let next = f.tool("router_next_dispatch", json!({"workspace": WORKSPACE}));
    assert_eq!(next["step"], 2);
    assert!(
        next["prompt"]
            .as_str()
            .unwrap()
            .contains("Checked the settings panel.")
    );

    let stored = f.mission(WORKSPACE);
    assert_eq!(stored["Limited"], json!(["personal"]));
    assert_eq!(stored["SessionTokens"]["backup_codex"], 2500);
    assert_eq!(stored["Tasks"][0]["State"], "Done");
    assert_eq!(stored["Tasks"][0]["Attempted"], true);
    assert_eq!(
        stored["Tasks"][0]["Receipt"],
        "backup_codex / run:thread:fixture / done"
    );
    assert!(stored.get("tasks").is_none());
    assert!(!f.path(LOCAL_MISSION).exists());
}

#[test]
fn workspace_policy_isolation_and_failed_changes_leave_both_files_intact() {
    let f = Fixture::new();
    f.tool(
        "router_plan",
        json!({"workspace": WORKSPACE, "mission": "Inspect the UI."}),
    );
    f.tool(
        "router_plan",
        json!({"workspace": "Other Workspace", "mission": "Write a summary."}),
    );
    f.cli(&["plan", "--json", "Fix a typo in README"]);
    assert_eq!(
        f.tool(
            "router_show",
            json!({"workspace": "  \"SAMPLE WORKSPACE\"  "})
        )["objective"],
        "Inspect the UI."
    );
    assert_eq!(f.mission(WORKSPACE)["WorkspaceKey"], WORKSPACE);
    assert_eq!(
        f.mission("Other Workspace")["Objective"],
        "Write a summary."
    );
    assert_eq!(f.mission("")["WorkspaceKey"], "");

    let prior_bindings = f.bytes(BINDINGS);
    let policy = f.tool(
        "router_policy",
        json!({
            "workspace": WORKSPACE, "fallback": "Ask", "order": ["personal", "backup_codex"],
            "notes": "This project only.", "markLimited": "backup_codex"
        }),
    );
    assert_eq!(policy["fallback"], "Ask");
    assert_eq!(policy["limited"], json!(["backup_codex"]));
    assert_eq!(f.bytes(BINDINGS), prior_bindings);
    let updated = f.tool(
        "router_policy",
        json!({
            "workspace": WORKSPACE, "fallback": "Automatic", "allowProviderChange": true,
            "clearLimited": true, "saveAsDefault": true
        }),
    );
    assert_eq!(updated["limited"], json!([]));
    assert_eq!(f.json(BINDINGS)["Fallback"], "Automatic");
    assert_eq!(f.json(BINDINGS)["AllowProviderChange"], true);
    assert_eq!(
        f.mission("Other Workspace")["Fallback"],
        "Off"
    );
    assert_eq!(f.mission("")["Fallback"], "Off");

    let mission = f.mission(WORKSPACE);
    let bindings = f.bytes(BINDINGS);
    f.tool_error("router_policy", json!({
        "workspace": WORKSPACE, "fallback": "Off", "saveAsDefault": true, "notes": "x".repeat(4001)
    }), "Invalid mission");
    f.tool_error(
        "router_mode",
        json!({"order": ["personal", "personal"]}),
        "Duplicate",
    );
    assert_eq!(f.mission(WORKSPACE), mission);
    assert_eq!(f.bytes(BINDINGS), bindings);
}

#[test]
fn cli_and_preview_keep_legacy_json_fields_and_preview_is_read_only() {
    let f = Fixture::new();
    let bindings = f.bytes(BINDINGS);
    let objective = "Inspect the résumé and write a summary.";
    let preview = output_json(f.run(PREVIEW, &["--json", "-"], objective));
    assert_eq!(preview["offline"], true);
    assert_eq!(preview["fallback"], "Off");
    let preview_task = &preview["tasks"][0];
    assert_eq!(preview_task["step"], 1);
    assert_eq!(preview_task["kind"], "Inspect");
    assert!(preview_task["goal"].as_str().unwrap().contains("résumé"));
    assert!(!preview_task["why"].as_str().unwrap().is_empty());
    assert_eq!(preview_task["choices"][0]["option"], "reasoningEffort");
    assert!(!f.path(LOCAL_MISSION).exists());

    let plan = output_json(f.run(CLI, &["plan", "--json", "-"], objective));
    assert_eq!(plan["objective"], objective);
    assert_eq!(
        plan["tasks"][0]["choices"][0]["model"],
        preview_task["choices"][0]["model"]
    );
    f.cli(&["task-add", "Review the summary.", "--at", "2", "--json"]);
    f.cli(&["task-move", "2", "3", "--json"]);
    f.cli(&["task-remove", "3", "--json"]);
    f.cli(&[
        "override", "1", "--pin", "personal", "--effort", "low", "--json",
    ]);
    let show = f.cli(&["show", "--json"]);
    assert_eq!(show["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(show["tasks"][0]["overrides"]["pin"], "personal");
    let route = &show["tasks"][0]["choices"][0];
    assert_eq!(route["driver"], "codex");
    assert_eq!(route["instance"], "codex");
    assert_eq!(route["effort"], "low");

    let mission = f.mission("");
    let dry = f.cli(&["dry-run", "--all", "--json"]);
    assert_eq!(dry["dryRun"], true);
    assert_eq!(dry["steps"].as_array().unwrap().len(), 2);
    assert_eq!(dry["steps"][0]["step"], 1);
    assert_eq!(dry["steps"][0]["account"], "personal");
    assert!(
        dry["steps"][0]["configureCommand"]
            .as_str()
            .unwrap()
            .contains("reasoningEffort=low")
    );
    assert!(
        dry["steps"][0]["sendCommand"]
            .as_str()
            .unwrap()
            .contains(r"schemas\handoff.json")
    );
    assert_eq!(
        f.cli(&["dry-run", "--step", "2", "--json"])["steps"][0]["step"],
        2
    );
    let bad_preview = f.run(PREVIEW, &["--json", "-"], "");
    assert_eq!(bad_preview.status.code(), Some(2));
    assert!(bad_preview.stdout.is_empty());
    assert!(!bad_preview.stderr.is_empty());
    assert_eq!(f.mission(""), mission);
    assert_eq!(f.bytes(BINDINGS), bindings);
}

#[test]
fn cli_reads_csharp_bom_and_pascal_case_mission_without_migration() {
    let f = Fixture::new();
    let mut bindings = f.json(BINDINGS);
    bindings.as_object_mut().unwrap().remove("AutoExecute");
    f.write(BINDINGS, &format!("\u{feff}{bindings}"));
    let legacy = json!({
        "Objective": "Inspect the legacy view.",
        "Notes": "Existing notes.",
        "Tasks": [{
            "Goal": "Inspect the legacy view.", "Kind": "Inspect", "Profile": "Survey",
            "Reason": "Legacy routing", "State": "Ready", "Model": "", "Pin": "", "Effort": "",
            "Handoff": "", "Receipt": "", "Attempted": false
        }],
        "Order": ["personal"], "Fallback": "Ask", "AllowProviderChange": false,
        "Limited": [], "SessionTokens": {"personal": 1000},
        "ThreadId": "fixture-thread", "LastRun": "run:thread:fixture",
    });
    f.write(WORKSPACE_MISSION, &format!("\u{feff}{legacy}"));
    let before = f.bytes(WORKSPACE_MISSION);
    let bindings_before = f.bytes(BINDINGS);
    let view = f.cli(&["--workspace", WORKSPACE, "show", "--json"]);
    assert_eq!(view["threadId"], "fixture-thread");
    assert_eq!(view["lastRun"], "run:thread:fixture");
    assert_eq!(view["fallback"], "Ask");
    assert_eq!(view["autoExecute"], "ConfirmFirst");
    assert_eq!(view["accountBudgets"][0]["sessionEstimatedUsed"], 1000);
    assert_eq!(f.bytes(WORKSPACE_MISSION), before);
    assert_eq!(f.bytes(BINDINGS), bindings_before);

    f.cli(&[
        "--workspace",
        WORKSPACE,
        "plan",
        "--json",
        "Inspect another view.",
    ]);
    let saved = f.mission(WORKSPACE);
    assert_eq!(f.bytes(WORKSPACE_MISSION), before);
    assert_eq!(saved["ThreadId"], legacy["ThreadId"]);
    assert_eq!(saved["LastRun"], legacy["LastRun"]);
    assert_eq!(saved["SessionTokens"], legacy["SessionTokens"]);
    assert_eq!(saved["Fallback"], "Off");
    assert_eq!(saved["WorkspaceKey"], WORKSPACE);
    assert_eq!(saved["AutoExecute"], "ConfirmFirst");
    assert_eq!(saved["Tasks"][0]["State"], "Ready");
}

#[test]
fn cli_errors_keep_mission_intact_and_workspace_lock_is_exclusive() {
    let f = Fixture::new();
    let scoped = &["--workspace", WORKSPACE, "--json"];
    let before_plan = f.run(CLI, &[scoped.as_slice(), &["show"]].concat(), "");
    assert_eq!(before_plan.status.code(), Some(2));
    assert!(before_plan.stdout.is_empty());
    assert!(String::from_utf8_lossy(&before_plan.stderr).contains("No saved mission"));
    f.cli(&[scoped.as_slice(), &["plan", "Inspect the UI."]].concat());
    let before = f.mission(WORKSPACE);
    let invalid = f.run(
        CLI,
        &[scoped.as_slice(), &["override", "99", "--state", "Done"]].concat(),
        "",
    );
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Step"));

    let store = Store::new(f.0.path(), WORKSPACE).unwrap();
    let lock = store.acquire().unwrap();
    let edit = [scoped.as_slice(), &["override", "1", "--state", "Review"]].concat();
    let busy = f.run(CLI, &edit, "");
    assert_eq!(busy.status.code(), Some(2));
    assert!(busy.stdout.is_empty());
    assert_eq!(f.mission(WORKSPACE), before);
    f.cli(&["plan", "Fix a typo in README", "--json"]);
    drop(lock);
    assert_eq!(f.cli(&edit)["tasks"][0]["state"], "Review");
}

#[test]
fn desktop_profiles_round_trip_and_chat_can_only_select() {
    use router::mission_profiles as profiles;
    let f = Fixture::new();
    let db = Store::new(f.0.path(), "").unwrap();
    let original = db.config().unwrap();
    assert_eq!(profiles::Kind::Mission.names(&original.0), ["Default"]);
    assert!(
        profiles::Kind::Mission
            .create(&db, &original, "default")
            .is_err()
    );
    profiles::Kind::Mission
        .create(&db, &original, "Fast")
        .unwrap();
    profiles::Kind::Models
        .create(&db, &db.config().unwrap(), "Fast")
        .unwrap();
    let fast = db.config().unwrap();
    let (mut b, mut r) = fast.clone();
    r["AddInspection"] = json!(false);
    router::engine::set_profile_override(
        &mut b["Accounts"][0],
        "Build",
        Some(("gpt-6-luna", "high")),
    );
    profiles::capture(&mut b, &r);
    db.settings(&fast, &b, &r).unwrap();
    f.tool_error(
        "router_mode",
        json!({"profileOverrides":{"personal":{"Build":null}}}),
        "profileOverrides",
    );
    let panel = |request: Value| f.run(CLI, &["control-panel", "--json"], &request.to_string());
    let first = output_json(panel(json!({"action":"status"})));
    assert_eq!(first["profiles"]["names"], json!(["Default", "Fast"]));
    assert_eq!(first["profiles"]["active"], "Fast");
    assert!(
        !panel(json!({"action":"preset","preset":"Speed"}))
            .status
            .success()
    );
    let select = |name: &str, rev: &Value| {
        panel(json!({"action":"selectProfile","name":name,"profileRevision":rev}))
    };
    let rev = &first["profiles"]["revision"];
    assert!(!select("Unknown", rev).status.success());
    let normal = output_json(select("Default", rev));
    assert_eq!(normal["profiles"]["active"], "Default");
    assert!(!select("Fast", rev).status.success());
    assert_eq!(db.config().unwrap().1, original.1);
    let separate = db.config().unwrap();
    assert_eq!(separate.0["Accounts"], b["Accounts"]);
    assert_eq!(profiles::Kind::Models.active(&separate.0), "Fast");
    assert!(
        profiles::Kind::Mission
            .remove_active(&db, &db.config().unwrap())
            .is_err()
    );
    f.tool("router_mode", json!({"autoRoute":true}));
    f.tool("router_plan", json!({"mission":"Explain routing"}));
    f.tool("router_override", json!({"step":1,"profile":"Build"}));
    let before = f.mission("");
    output_json(select("Fast", &normal["profiles"]["revision"]));
    assert_eq!(before, f.mission(""));
    assert_eq!(db.config().unwrap().1, r);
    assert_eq!(db.config().unwrap().0["AutoRoute"], true);
    let next = f.tool("router_next_dispatch", json!({}));
    assert_eq!(next["delegateTarget"]["model"], "gpt-6-luna");
    assert_eq!(next["delegateTarget"]["options"]["reasoningEffort"], "high");
    profiles::Kind::Mission
        .remove_active(&db, &db.config().unwrap())
        .unwrap();
    let saved = db.config().unwrap();
    assert_eq!(profiles::Kind::Models.names(&saved.0), ["Default", "Fast"]);
    profiles::Kind::Models.remove_active(&db, &saved).unwrap();
    let final_config = db.config().unwrap();
    assert_eq!(final_config.0["Accounts"], original.0["Accounts"]);
    assert_eq!(profiles::Kind::Mission.names(&final_config.0), ["Default"]);
    assert_eq!(final_config.1, original.1);
}

#[test]
fn legacy_profiles_migrate_without_cross_tab_changes() {
    use router::mission_profiles::{
        Kind::{Mission, Models},
        initialize,
    };
    let f = Fixture::new();
    let db = Store::new(f.0.path(), "").unwrap();
    let original = db.config().unwrap();
    let (mut b, r) = original.clone();
    let mut custom = r.clone();
    custom["MaxTasks"] = json!(7);
    custom["Profiles"][0]["Effort"] = json!("high");
    b["MissionProfiles"] =
        json!({"Default":{"routes":r,"overrides":{}},"Alternate":{"routes":custom,"overrides":{}}});
    initialize(&mut b, &r);
    let migrated = b.clone();
    initialize(&mut b, &r);
    assert_eq!(b, migrated);
    db.settings(&original, &b, &r).unwrap();
    Models
        .select(&db, &db.config().unwrap(), "Alternate")
        .unwrap();
    let selected = db.config().unwrap();
    assert_eq!(selected.1["Profiles"], custom["Profiles"]);
    assert_eq!(selected.1["MaxTasks"], r["MaxTasks"]);
    assert_eq!(Mission.active(&selected.0), "Default");
    Mission.select(&db, &selected, "Alternate").unwrap();
    Models
        .select(&db, &db.config().unwrap(), "Default")
        .unwrap();
    let saved = db.config().unwrap();
    assert_eq!(saved.1["MaxTasks"], 7);
    assert_eq!(saved.1["Profiles"], r["Profiles"]);
    assert_eq!(Mission.active(&saved.0), "Alternate");
    assert_eq!(Models.active(&saved.0), "Default");
}

#[test]
fn desktop_workflows_rebuild_only_untouched_tasks() {
    use router::mission_profiles::{Kind::Mission, seed_examples};
    let f = Fixture::new();
    // Seed Default from the shipped rules, independent of the local desktop selection.
    let mut routes = f.json("routes.json");
    routes.as_object_mut().unwrap().remove("WorkflowStyle");
    f.write("routes.json", &routes.to_string());
    let db = Store::new(f.0.path(), "").unwrap();
    let old = db.config().unwrap();
    let mut b = old.0.clone();
    seed_examples(&mut b, &old.1);
    db.settings(&old, &b, &old.1).unwrap();
    db.call(
        "router_plan",
        json!({"mission":"Implement a settings page","notes":"Keep shortcuts"}),
    )
    .unwrap();
    let mut m = db.mission().unwrap();
    m["ThreadId"] = json!("fixture-thread");
    m["LastRun"] = json!("attached-run");
    db.save(&m).unwrap();
    for (name, kinds) in [
        ("Advanced", "Inspect Design Change Verify"),
        ("Debugging", "Diagnose Change Verify"),
        ("Design", "Design Change Verify"),
        ("Fast", "Change Verify"),
        ("Default", "Inspect Change Verify"),
    ] {
        Mission
            .switch_desktop(&db, &db.config().unwrap(), Some(name), &m)
            .unwrap();
        m = db.mission().unwrap();
        assert_eq!(m["MissionProfile"], name);
        assert_eq!(m["LastRun"], "attached-run");
        assert_eq!(m["Notes"], "Keep shortcuts");
        assert_eq!(
            m["Tasks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["Kind"].as_str().unwrap())
                .collect::<Vec<_>>()
                .join(" "),
            kinds
        );
    }
    for key in ["Goal", "State", "Attempted"] {
        let mut edited = m.clone();
        edited["Tasks"][0][key] = match key {
            "Goal" => json!("Custom inspection"),
            "State" => json!("Done"),
            _ => json!(true),
        };
        db.save(&edited).unwrap();
        Mission
            .switch_desktop(&db, &db.config().unwrap(), Some("Advanced"), &edited)
            .unwrap();
        assert_eq!(db.mission().unwrap(), edited);
        Mission
            .switch_desktop(&db, &db.config().unwrap(), Some("Default"), &edited)
            .unwrap();
    }

    db.save(&m).unwrap();
    Mission
        .switch_desktop(&db, &db.config().unwrap(), Some("Design"), &m)
        .unwrap();
    let design = db.mission().unwrap();
    Mission
        .create(&db, &db.config().unwrap(), "My design")
        .unwrap();
    let old = db.config().unwrap();
    assert_eq!(old.1["WorkflowStyle"], "Design");
    let (mut b, mut routes) = old.clone();
    routes["AddVerification"] = json!(false);
    router::mission_profiles::capture(&mut b, &routes);
    db.settings_for_mission(&old, &b, &routes, Some(&design))
        .unwrap();
    let adjusted = db.mission().unwrap();
    assert_eq!(adjusted["Tasks"].as_array().unwrap().len(), 2);
    assert_eq!(adjusted["Tasks"][0]["Kind"], "Design");
    assert!(
        Mission
            .switch_desktop(&db, &db.config().unwrap(), Some("Fast"), &design)
            .is_err()
    );
    assert_eq!(db.mission().unwrap(), adjusted);
}

#[test]
fn three_modes_round_trip_through_mcp_cli_and_desktop_profiles() {
    use router::mission_profiles::{self, Kind};
    let f = Fixture::new();
    let db = Store::new(f.0.path(), "").unwrap();
    let old = db.config().unwrap();
    let mut b = old.0.clone();
    mission_profiles::seed_examples(&mut b, &old.1);
    db.settings(&old, &b, &old.1).unwrap();
    Kind::Mission
        .select(&db, &db.config().unwrap(), "Three steps")
        .unwrap();
    Kind::Mission
        .create(&db, &db.config().unwrap(), "My script")
        .unwrap();
    let text = "Implement a cache and test it";
    f.cli(&["mode", "--routing-mode", "Auto", "--json"]);
    let view = f.tool("router_plan", json!({"mission":text}));
    assert_eq!(view["tasks"].as_array().unwrap().len(), 2);
    let original = f.mission("");
    let preview = output_json(f.run(PREVIEW, &["--routing-mode", "Prompt", "--json", text], ""));
    assert_eq!(preview["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(original, f.mission(""));
    let script = f.tool(
        "router_plan",
        json!({"mission":text,"routingMode":"Mission"}),
    );
    assert_eq!(script["missionProfile"], "My script");
    assert_eq!(script["tasks"].as_array().unwrap().len(), 3);
    let before = f.mission("");
    assert_eq!(
        f.cli(&["dry-run", "--all", "--json"])["steps"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(f.tool("router_mode", json!({}))["routingMode"], "Auto");
    f.tool("router_mode", json!({"routingMode":"Prompt"}));
    assert_eq!(before, f.mission(""));
    f.cli(&["plan", text, "--json"]);
    assert_eq!(f.tool("router_next_dispatch", json!({}))["prompt"], text);
    f.tool_error(
        "router_mode",
        json!({"routingMode":"unknown"}),
        "routingMode",
    );
}

#[test]
fn chat_ai_selection_survives_mcp_restart_and_preview_is_local() {
    let f = Fixture::new();
    let text = "The app has been stuck on the splash screen since yesterday.";
    f.cli(&[
        "mode",
        "--routing-mode",
        "Prompt",
        "--ai-routing",
        "true",
        "--json",
    ]);
    let req = f.tool("router_plan", json!({"mission":text,"workspace":WORKSPACE}));
    assert_eq!(req["action"], "choose_routes");
    assert!(!f.path(WORKSPACE_MISSION).exists());
    let task = json!({"account":"personal","kind":"Diagnose","profile":"Reason","model":"gpt-6.3-astra","effort":"high","reason":"Investigate a startup hang."});
    let args = json!({"mission":text,"workspace":WORKSPACE,"aiDecision":{"revision":req["revision"],"tasks":[task]}});
    let plan = f.tool("router_plan", args.clone());
    assert_eq!(plan["aiRouting"], true);
    let before = f.mission(WORKSPACE);
    f.tool_error("router_plan", args, "changed");
    assert_eq!(before, f.mission(WORKSPACE));
    let dispatch = f.tool("router_next_dispatch", json!({"workspace":WORKSPACE}));
    assert_eq!(dispatch["delegateTarget"]["model"], "gpt-6.3-astra");
    assert_eq!(dispatch["prompt"], text);
    let preview = output_json(f.run(PREVIEW, &[text, "--json"], ""));
    assert_eq!(preview["aiRouting"], false);
    assert_eq!(preview["offline"], true);
}

#[test]
#[cfg(windows)]
fn limits_are_shared_by_instance_and_rechecked_before_dispatch() {
    let f = Fixture::new();
    f.write("quota.cmd","@echo off\r\nif not \"%1 %2\"==\"usage limits\" exit /b 1\r\necho poll>>polls.txt\r\ntype report.json\r\n");
    let mode = f.cli(&[
        "mode",
        "--order",
        "backup_antigravity,backup_codex,personal",
        "--fallback",
        "Automatic",
        "--allow-provider-change",
        "true",
        "--priority",
        "personal=High",
        "--priority",
        "backup_codex=Medium",
        "--priority",
        "backup_antigravity=Low",
        "--json",
    ]);
    assert_eq!(mode["priorities"]["personal"], "High");
    let report = |checked: &str, available: i32| {
        f.write("report.json",&json!({"accounts":[
        {"id":"local:codex","driver":"codex","limits":{"checkedAt":checked,"windows":[{"remainingPercent":available},{"usedPercent":10}]}},
        {"id":"local:antigravity","driver":"antigravity","limits":{"checkedAt":checked,"windows":[{"id":"3p-weekly","remainingPercent":0}]}}
    ]}).to_string())
    };
    let expire_poll = || {
        let mut cache = f.json("availability.local.json");
        cache["last_poll"] = json!(0);
        f.write("availability.local.json", &cache.to_string());
    };
    report("2020-01-01T10:00:00Z", 0);
    let plan = f.tool("router_plan", json!({"mission":"Explain the cache."}));
    assert_eq!(plan["tasks"][0]["primary"]["account"], "backup_codex");
    assert_eq!(
        f.tool("router_next_dispatch", json!({}))["account"],
        "backup_codex"
    );
    assert_eq!(
        String::from_utf8(f.bytes("polls.txt"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let result=f.tool("router_record_result",json!({"step":1,"account":"backup_codex","outcome":"limit","handoff":"usage_limit_reached"}));
    assert_eq!(result["nextAccount"], "backup_antigravity");
    let other = f.tool(
        "router_plan",
        json!({"mission":"Explain a second project.","workspace":WORKSPACE}),
    );
    assert_eq!(
        other["tasks"][0]["primary"]["account"],
        "backup_antigravity"
    );
    report("2020-01-01T11:00:00Z", 90);
    expire_poll();
    assert_eq!(
        f.tool("router_next_dispatch", json!({}))["account"],
        "personal"
    );
    assert_eq!(f.mission("")["Limited"], json!(["backup_codex"]));
    f.tool("router_policy", json!({"clearLimited":true}));
    assert_eq!(
        f.tool("router_next_dispatch", json!({"workspace":WORKSPACE}))["fallbacks"][0]["account"],
        "backup_codex"
    );
}

#[test]
fn saved_claude_accounts_gain_effort_everywhere() {
    let f = Fixture::new();
    let mut b = f.json(BINDINGS);
    let pair = json!({"Model":"claude-sonnet-5-5","Effort":"default"});
    b["Accounts"].as_array_mut().unwrap().extend([
        json!({"Alias":"claude","Instance":"claudeAgent","Driver":"claudeAgent","Label":"Claude",
            "Models":{"claude-sonnet-5-5":["default"]},"ProfileOverrides":{"Build":pair,"Reason":pair}}),
        json!({"Alias":"gateway","Instance":"claudeAgent_openrouter","Driver":"claudeAgent","Label":"Gateway",
            "Models":{"vendor/model":["default"]},"ProfileOverrides":{}}),
    ]);
    b["AccountOrder"] = json!(["claude"]);
    f.write(BINDINGS, &b.to_string());
    let accounts = f.tool("router_accounts", json!({}));
    let of = |alias: &str| {
        accounts["accounts"].as_array().unwrap().iter().find(|a| a["alias"] == alias).unwrap().clone()
    };
    assert_eq!(of("claude")["option"], "effort");
    let levels = &of("claude")["models"]["claude-sonnet-5-5"];
    assert_eq!(*levels, json!(["default", "low", "medium", "high", "xhigh", "max", "ultrathink"]));
    assert_eq!(of("gateway")["models"]["vendor/model"], json!(["default"]));

    f.tool("router_plan", json!({"mission":"Explain the cache.","routingMode":"Prompt"}));
    let d = f.tool("router_next_dispatch", json!({}));
    assert_eq!(d["delegateTarget"]["options"], json!({}));
    f.cli(&["override", "1", "--model", "claude-sonnet-5-5", "--effort", "xhigh", "--json"]);
    let d = f.tool("router_next_dispatch", json!({}));
    assert_eq!(d["delegateTarget"]["options"], json!({"effort":"xhigh"}));
    let dry = f.cli(&["dry-run", "--json"]).to_string();
    assert!(dry.contains("effort=xhigh"), "{dry}");
}

#[test]
fn feature_switches_round_trip_and_old_files_keep_their_behavior() {
    let f = Fixture::new();
    let before = f.bytes(BINDINGS);
    let mode = f.cli(&["mode", "--json"]);
    assert_eq!(mode["modelRouting"], true);
    assert_eq!(mode["quotaRerouting"], false, "no account has a priority yet");
    assert_eq!(f.bytes(BINDINGS), before);
    let tiered = f.cli(&["mode", "--priority", "personal=High", "--json"]);
    assert_eq!(tiered["quotaRerouting"], true);

    let off = f.cli(&["mode", "--model-routing", "false", "--quota-rerouting", "false", "--json"]);
    assert_eq!((&off["modelRouting"], &off["quotaRerouting"]), (&json!(false), &json!(false)));
    let on = f.tool("router_mode", json!({"modelRouting":true,"quotaRerouting":true}));
    assert_eq!((&on["modelRouting"], &on["quotaRerouting"]), (&json!(true), &json!(true)));
    let saved = f.json(BINDINGS);
    assert_eq!((&saved["ModelRouting"], &saved["QuotaRerouting"]), (&json!(true), &json!(true)));
    assert!(f.tool_result("router_mode", json!({"modelRouting":"no"}))["isError"] == true);
    assert!(!f.run(CLI, &["plan", "x", "--model-routing", "false"], "").status.success());
    assert_eq!(f.json(BINDINGS), saved);
}

#[test]
fn quota_rerouting_off_ignores_reports_but_not_limits_that_stopped_a_run() {
    let f = Fixture::new();
    f.write("quota.cmd", "@echo off\r\nif not \"%1 %2\"==\"usage limits\" exit /b 1\r\ntype report.json\r\n");
    f.write("report.json", &json!({"accounts":[{"id":"local:codex","driver":"codex",
        "limits":{"checkedAt":"2020-01-01T10:00:00Z","windows":[{"remainingPercent":0}]}}]}).to_string());
    f.cli(&["mode", "--order", "personal,backup_codex", "--fallback", "Automatic",
        "--priority", "personal=High", "--priority", "backup_codex=Medium", "--json"]);
    let account = |text: &str| {
        f.tool("router_plan", json!({"mission":text}))["tasks"][0]["primary"]["account"].clone()
    };
    assert_eq!(account("Explain the cache."), "backup_codex");
    f.cli(&["mode", "--quota-rerouting", "false", "--json"]);
    assert_eq!(account("Explain the parser."), "personal");
    f.tool("router_next_dispatch", json!({}));
    let result = f.tool("router_record_result",
        json!({"step":1,"account":"personal","outcome":"limit","handoff":"usage_limit_reached"}));
    assert_eq!(result["nextAccount"], "backup_codex");
    assert_eq!(account("Explain the planner."), "backup_codex");
    f.cli(&["mode", "--quota-rerouting", "true", "--json"]);
    assert_eq!(account("Explain the store."), "backup_codex");
}

#[test]
fn replaced_requests_stay_in_history() {
    let f = Fixture::new();
    let st = Store::new(f.0.path(), "").unwrap();
    assert!(st.requests().is_empty());
    f.tool("router_plan", json!({"mission":"Explain the cache."}));
    let shown = f.tool("router_show", json!({}));
    assert!(shown["plannedAt"].is_string());
    let account = shown["tasks"][0]["primary"]["account"].clone();
    f.tool("router_record_result",
        json!({"step":1,"account":account,"outcome":"done","handoff":"It stores quota."}));
    // Both unstarted prompts stay live, apart from the archived result.
    f.tool("router_plan", json!({"mission":"Explain the parser."}));
    f.tool("router_plan", json!({"mission":"Explain the parser."}));
    f.tool("router_plan", json!({"mission":"Explain the other project.","workspace":WORKSPACE}));
    let past = st.requests();
    let objectives: Vec<_> = past.iter().map(|v| v["objective"].as_str().unwrap()).collect();
    assert_eq!(objectives, ["Explain the other project.", "Explain the cache."]);
    assert_eq!(past[0]["workspace"].as_str().unwrap().to_lowercase(), WORKSPACE.to_lowercase());
    assert_eq!(past[1]["status"], "Completed");
    let task = &past[1]["tasks"][0];
    assert_eq!(task["state"], "Done");
    assert_eq!(task["handoff"], "It stores quota.");
    assert_eq!(task["ranOn"]["account"], account);
}

#[test]
fn renaming_a_workflow_keeps_its_rules_and_script() {
    use router::mission_profiles::{self as profiles, Kind};
    let f = Fixture::new();
    let db = Store::new(f.0.path(), "").unwrap();
    let start = db.config().unwrap();
    let (mut b, r) = start.clone();
    profiles::initialize(&mut b, &r);
    profiles::seed_examples(&mut b, &r);
    db.settings(&start, &b, &r).unwrap();
    let config = db.config().unwrap();
    assert!(Kind::Mission.rename(&db, &config, "Main").is_err());

    Kind::Mission.select(&db, &config, "Advanced").unwrap();
    let old = db.config().unwrap();
    for bad in ["", "debugging", "a/b"] {
        assert!(Kind::Mission.rename(&db, &old, bad).is_err(), "{bad}");
    }
    assert_eq!(db.config().unwrap(), old);
    Kind::Mission.rename(&db, &old, "  Deep work ").unwrap();
    let new = db.config().unwrap();
    assert_eq!(Kind::Mission.active(&new.0), "Deep work");
    assert!(!Kind::Mission.names(&new.0).contains(&"Advanced".to_owned()));
    assert_eq!(new.0["MissionProfiles"]["Deep work"], old.0["MissionProfiles"]["Advanced"]);
    assert_eq!(profiles::style(&new.0, &new.1), "Advanced");
    // Changing only the case is a rename too.
    Kind::Mission.rename(&db, &new, "deep work").unwrap();

    Kind::Mission.select(&db, &db.config().unwrap(), "Three steps").unwrap();
    let old = db.config().unwrap();
    Kind::Mission.rename(&db, &old, "Mine").unwrap();
    let new = db.config().unwrap();
    assert_eq!(profiles::steps(&new.0), profiles::steps(&old.0));
}
