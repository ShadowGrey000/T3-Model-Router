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
    let args = p.get("arguments").cloned().unwrap_or(json!({}));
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
    Store::new(root, s(&args["workspace"]))?.call(name, args)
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
fn missing_tool_name_is_a_protocol_error() {
    let reply = handle(
        Path::new("."),
        &json!([]),
        &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{}}),
    )
    .unwrap();
    assert_eq!(reply["error"]["code"], -32603);
}
