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

    fn run(&self, exe: &str, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(exe)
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
        "{\"jsonrpc\":\"2.0\",\"id\":\"init\",\"method\":\"initialize\",",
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
    let rejected = f.bytes(WORKSPACE_MISSION);
    f.tool_error(
        "router_record_result",
        json!({
            "workspace": WORKSPACE, "step": 1, "outcome": "limit",
            "account": "personal", "handoff": "401 Unauthorized"
        }),
        "confirmed provider usage limit",
    );
    assert_eq!(f.bytes(WORKSPACE_MISSION), rejected);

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

    let stored = f.json(WORKSPACE_MISSION);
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
    assert_eq!(f.json(WORKSPACE_MISSION)["WorkspaceKey"], WORKSPACE);
    assert_eq!(
        f.json("missions/other-workspace-5b54853dffd3.json")["Objective"],
        "Write a summary."
    );
    assert_eq!(f.json(LOCAL_MISSION)["WorkspaceKey"], "");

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
        f.json("missions/other-workspace-5b54853dffd3.json")["Fallback"],
        "Off"
    );
    assert_eq!(f.json(LOCAL_MISSION)["Fallback"], "Off");

    let mission = f.bytes(WORKSPACE_MISSION);
    let bindings = f.bytes(BINDINGS);
    f.tool_error("router_policy", json!({
        "workspace": WORKSPACE, "fallback": "Off", "saveAsDefault": true, "notes": "x".repeat(4001)
    }), "Invalid mission");
    f.tool_error(
        "router_mode",
        json!({"order": ["personal", "personal"]}),
        "Duplicate",
    );
    assert_eq!(f.bytes(WORKSPACE_MISSION), mission);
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

    let mission = f.bytes(LOCAL_MISSION);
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
    assert_eq!(f.bytes(LOCAL_MISSION), mission);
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
    let saved = f.json(WORKSPACE_MISSION);
    assert_eq!(saved["ThreadId"], legacy["ThreadId"]);
    assert_eq!(saved["LastRun"], legacy["LastRun"]);
    assert_eq!(saved["SessionTokens"], legacy["SessionTokens"]);
    assert_eq!(saved["Fallback"], "Ask");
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
    let before = f.bytes(WORKSPACE_MISSION);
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
    assert_eq!(f.bytes(WORKSPACE_MISSION), before);
    f.cli(&["plan", "Fix a typo in README", "--json"]);
    drop(lock);
    assert_eq!(f.cli(&edit)["tasks"][0]["state"], "Review");
}
