use anyhow::{Context, Result, ensure};
use router::store::{self, Store, rows, s};
use serde_json::{Value as V, json};
use std::io::{self, BufRead, Write};
use std::path::Path;
fn call(root: &Path, tools: &V, p: &V) -> Result<V> {
    let name = s(&p["name"]);
    let schema = &rows(tools)
        .iter()
        .find(|t| t["name"] == name)
        .context("Unknown tool")?["inputSchema"];
    // Some clients send null for a tool without arguments.
    let mut args = p.get("arguments").filter(|v| !v.is_null()).cloned().unwrap_or(json!({}));
    for key in rows(&schema["required"]) {
        ensure!(args.get(s(key)).is_some(), "Missing {key}");
    }
    for (key, value) in args.as_object().context("Expected arguments object")? {
        let prop = &schema["properties"][key];
        ensure!(!prop.is_null(), "Unknown argument {key}");
        ensure!(
            match s(&prop["type"]) {
                "integer" => value.is_i64(),
                "string" => value.is_string(),
                "array" => value.is_array() && rows(value).iter().all(V::is_string),
                "boolean" => value.is_boolean(),
                "object" => value.is_object(),
                _ => true,
            },
            "Invalid {key} type"
        );
        if let Some(list) = prop["enum"].as_array() {
            ensure!(list.contains(value), "Unknown {key}");
        }
    }
    let mut store = Store::new(root, s(&args["workspace"]))?;
    let thread = std::env::var("T3CODE_THREAD_ID").ok()
        .filter(|value| router::activity::valid_external_id(value));
    let environment = std::env::var("T3CODE_ENVIRONMENT_ID").ok();
    let project = std::env::var("T3CODE_PROJECT_ID").ok();
    ensure!(
        name != "router_plan" || !store.desktop_owns_in(s(&args["mission"]), thread.as_deref(), environment.as_deref()),
        "T3 Code already routed this submission. Continue the task directly in this conversation."
    );
    if let Some(thread) = thread {
        store = store.with_t3_scope(environment.as_deref(), project.as_deref(), &thread)?;
    }
    if let Some(request) = args.as_object_mut().and_then(|obj| obj.remove("requestId")) {
        ensure!(name != "router_plan" || args["aiDecision"].is_object(), "A new plan gets a fresh request ID");
        store = store.for_request(s(&request).parse()?);
    }
    store.call(name, args)
}
fn handle(root: &Path, tools: &V, msg: &V) -> Option<V> {
    let id = &msg["id"];
    let method = s(&msg["method"]);
    if msg["jsonrpc"] != "2.0" || method.is_empty() {
        return Some(
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"Invalid request"}}),
        );
    }
    msg.get("id")?;
    let p = &msg["params"];
    let result = match method {
        "initialize" => {
            json!({"protocolVersion":p["protocolVersion"].as_str().unwrap_or("2024-11-05"),"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"t3-model-router","version":env!("CARGO_PKG_VERSION")},"instructions":include_str!("../instructions.txt").trim()})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools}),
        "tools/call" => {
            if s(&p["name"]).is_empty() {
                return Some(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"Missing tool name"}}),
                );
            }
            let (err, body) = match std::panic::catch_unwind(|| call(root, tools, p)) {
                Ok(Ok(v)) => (false, v.to_string()),
                Ok(Err(e)) => (true, format!("Error: {e:#}")),
                Err(_) => (true, "Error: invalid router state".into()),
            };
            json!({"content":[{"type":"text","text":body}],"isError":err})
        }
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            );
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = match args.as_slice() {
        [] => None,
        [flag, value] if flag == "--root" => Some(value.as_str()),
        _ => anyhow::bail!("Usage: RouterMcp [--root DIR]"),
    };
    let root = store::root(path)?;
    let mut tools: V = serde_json::from_str(include_str!("../tools.json"))?;
    for tool in tools.as_array_mut().context("Missing tools")? {
        if tool["name"] == "router_record_result" {
            tool["inputSchema"]["properties"]["taskId"] = json!({
                "type":"string","description":"Optional stable task ID returned by router_next_dispatch."
            });
        }
        match s(&tool["name"]) {
            "router_plan" | "router_show" | "router_next_dispatch" | "router_record_result" |
            "router_override" | "router_task_edit" | "router_policy" => {
                tool["inputSchema"]["properties"]["requestId"] = json!({
                    "type":"string","description":"Optional router request ID from a previous call. Use for follow-up calls when requests overlap."
                });
            }
            _ => {}
        }
    }
    if store::read(&root.join("bindings.local.json"))
        .is_ok_and(|b| b.get("MissionProfiles").is_some())
    {
        for tool in tools.as_array_mut().context("Missing tools")? {
            if tool["name"] == "router_mode" {
                tool["inputSchema"]["properties"]
                    .as_object_mut()
                    .context("Missing properties")?
                    .remove("profileOverrides");
            }
        }
    }
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        // Windows PowerShell 5.1 starts piped text with a byte-order mark.
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str(line) {
            Ok(m) => handle(&root, &tools, &m),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = reply {
            writeln!(out, "{v}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[test]
fn every_mode_setting_is_offered_to_the_chat() {
    let tools: V = serde_json::from_str(include_str!("../tools.json")).unwrap();
    let mode = rows(&tools).iter().find(|t| t["name"] == "router_mode").unwrap();
    let offered = &mode["inputSchema"]["properties"];
    for key in ["autoAcceptEnhanced", "rotationLoop", "rotationCheckSeconds", "excludedAccounts", "fallbackAtOnePercent", "switchAtPercent", "customSwitchLevels", "switchLevels"] {
        assert!(offered[key].is_object(), "{key}");
    }
}

#[test]
fn null_arguments_count_as_none() {
    let tools = json!([{"name":"router_show","inputSchema":{"properties":{},"required":["step"]}}]);
    let missing = call(Path::new("."), &tools, &json!({"name":"router_show","arguments":null})).unwrap_err();
    assert!(missing.to_string().contains("Missing"));
}

#[test]
fn missing_tool_name_is_a_protocol_error() {
    let reply = handle(
        Path::new("."),
        &json!([]),
        &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{}}),
    )
    .unwrap();
    assert_eq!(reply["error"]["code"], -32603);
}
