//! `lexiploy mcp`: a Model Context Protocol server over stdio, so AI agents can run the CLI commands
//! as tools. Messages are newline-delimited JSON-RPC 2.0. The tools work in the directory the server
//! was started in and use LEXIPLOY_TOKEN from its environment, like the CLI.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::VERSION;
use crate::commands::{Io, run_with};

const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Lexiploy stores UI strings, versions translations and serves i18next JSON. \
These tools run the Lexiploy CLI in the project directory the server was started in (it holds lexiploy.yml). \
Typical flow: lexiploy_push after changing source strings, translate the files yourself or with lexiploy_translate, \
push them with with_translations, lexiploy_validate, lexiploy_publish, then lexiploy_pull. \
Guide: https://lexiploy.com/integrate.md";

struct Tool {
    name: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    read_only: bool,
    destructive: bool,
    argv: fn(&Value) -> Result<Vec<String>, String>,
}

fn string(args: &Value, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Array(items)) => {
            let parts: Vec<String> = items
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .collect();
            (!parts.is_empty()).then(|| parts.join(","))
        }
        _ => None,
    }
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn push_value(argv: &mut Vec<String>, args: &Value, key: &str, option: &str) {
    if let Some(value) = string(args, key) {
        argv.push(option.into());
        argv.push(value);
    }
}

fn push_flag(argv: &mut Vec<String>, args: &Value, key: &str, option: &str) {
    if flag(args, key) {
        argv.push(option.into());
    }
}

fn required(args: &Value, key: &str) -> Result<String, String> {
    string(args, key).ok_or_else(|| format!("{key} is required"))
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "lexiploy_init",
            description: "Create lexiploy.yml in the project directory for an existing Lexiploy project.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Project slug in Lexiploy, for example shop" },
                        "source": { "type": "string", "description": "Source locale, default en" },
                        "locales": { "type": "array", "items": { "type": "string" }, "description": "Locales to pull, for example [\"en\", \"de\"]" },
                        "files": { "type": "string", "description": "File pattern, default locales/{locale}/{namespace}.json. The extension sets the format: .json (i18next), .yml/.yaml or .xlf/.xliff" }
                    },
                    "required": ["project"]
                })
            },
            read_only: false,
            destructive: false,
            argv: |a| {
                let mut argv = vec!["init".to_string(), "--project".into(), required(a, "project")?];
                push_value(&mut argv, a, "source", "--source");
                push_value(&mut argv, a, "locales", "--locales");
                push_value(&mut argv, a, "files", "--files");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_push",
            description: "Upload the source language files to Lexiploy; with with_translations also the other locales. Strings edited in the Lexiploy editor are not overwritten.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "with_translations": { "type": "boolean", "description": "Also upload translations from the other locale folders" },
                        "prune": { "type": "boolean", "description": "Archive keys that are no longer in the files" }
                    }
                })
            },
            read_only: false,
            destructive: false,
            argv: |a| {
                let mut argv = vec!["push".to_string()];
                push_flag(&mut argv, a, "with_translations", "--with-translations");
                push_flag(&mut argv, a, "prune", "--prune");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_pull",
            description: "Write the translation files of an environment to disk, keeping key order. Without force it refuses to drop local keys the environment does not have. With to and out it exports native files instead (android, ios, arb, po).",
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "env": { "type": "string", "description": "Environment, default from lexiploy.yml (production)" },
                        "force": { "type": "boolean", "description": "Overwrite even when local keys would be lost" },
                        "to": { "type": "string", "enum": ["android", "ios", "arb", "po"], "description": "Native format to export" },
                        "out": { "type": "string", "description": "Output folder for the native format, relative to the project folder" }
                    }
                })
            },
            read_only: false,
            destructive: true,
            argv: |a| {
                let mut argv = vec!["pull".to_string()];
                push_value(&mut argv, a, "env", "--env");
                push_flag(&mut argv, a, "force", "--force");
                push_value(&mut argv, a, "to", "--to");
                push_value(&mut argv, a, "out", "--out");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_validate",
            description: "Check variables ({{name}}) in all translations. Reports errors and warnings.",
            schema: || json!({ "type": "object", "properties": {} }),
            read_only: true,
            destructive: false,
            argv: |_| Ok(vec!["validate".to_string()]),
        },
        Tool {
            name: "lexiploy_publish",
            description: "Create a new version from the current strings and deploy it to the project's default environment.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "note": { "type": "string", "description": "Release note for the version" } }
                })
            },
            read_only: false,
            destructive: true,
            argv: |a| {
                let mut argv = vec!["publish".to_string()];
                push_value(&mut argv, a, "note", "--note");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_promote",
            description: "Move a version to another environment, by number or by taking whatever another environment serves (from).",
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "to": { "type": "string", "description": "Target environment, for example production" },
                        "version": { "type": "integer", "description": "Version number" },
                        "from": { "type": "string", "description": "Take the version this environment serves, for example staging" }
                    },
                    "required": ["to"]
                })
            },
            read_only: false,
            destructive: true,
            argv: |a| {
                let mut argv = vec!["promote".to_string(), "--to".into(), required(a, "to")?];
                push_value(&mut argv, a, "version", "--version");
                push_value(&mut argv, a, "from", "--from");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_rollback",
            description: "Return an environment to its previous version.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "env": { "type": "string", "description": "Environment to roll back" } },
                    "required": ["env"]
                })
            },
            read_only: false,
            destructive: true,
            argv: |a| Ok(vec!["rollback".to_string(), "--env".into(), required(a, "env")?]),
        },
        Tool {
            name: "lexiploy_types",
            description: "Write a TypeScript union type of all translation keys to a file.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "out": { "type": "string", "description": "Output .ts file inside the project folder, default src/i18n.d.ts. An existing file is overwritten" } }
                })
            },
            read_only: false,
            destructive: true,
            argv: |a| {
                let mut argv = vec!["types".to_string()];
                push_value(&mut argv, a, "out", "--out");
                Ok(argv)
            },
        },
        Tool {
            name: "lexiploy_translate",
            description: "AI translation in Lexiploy. Without yes it only estimates the credits; with yes it spends them and writes drafts.",
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "locales": { "type": "array", "items": { "type": "string" }, "description": "Target locales, for example [\"de\", \"uk\"]" },
                        "missing": { "type": "boolean", "description": "Only missing strings (default: missing and outdated)" },
                        "yes": { "type": "boolean", "description": "Spend the credits and run the translation" }
                    },
                    "required": ["locales"]
                })
            },
            read_only: false,
            destructive: false,
            argv: |a| {
                let mut argv = vec!["translate".to_string(), "--locales".into(), required(a, "locales")?];
                push_flag(&mut argv, a, "missing", "--missing");
                push_flag(&mut argv, a, "yes", "--yes");
                Ok(argv)
            },
        },
    ]
}

fn tool_list() -> Value {
    let list: Vec<Value> = tools()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "annotations": {
                    "readOnlyHint": t.read_only,
                    "destructiveHint": t.destructive,
                    "openWorldHint": true
                }
            })
        })
        .collect();
    json!({ "tools": list })
}

/// Runs one tool and returns the MCP tool result.
pub fn call_tool(name: &str, args: &Value) -> Result<Value, String> {
    let tools = tools();
    let tool = tools
        .iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("Unknown tool: {name}"))?;
    let empty = json!({});
    let args = if args.is_object() { args } else { &empty };
    let (text, failed) = match (tool.argv)(args) {
        Err(message) => (message, true),
        Ok(argv) => {
            let mut out: Vec<u8> = Vec::new();
            let mut err: Vec<u8> = Vec::new();
            let result = run_with(
                &argv,
                &mut Io {
                    out: &mut out,
                    err: &mut err,
                },
            );
            let mut text = String::from_utf8_lossy(&out).into_owned();
            text.push_str(&String::from_utf8_lossy(&err));
            if let Err(message) = &result {
                text.push_str(message);
            }
            let text = text.trim().to_string();
            (if text.is_empty() { "Done".into() } else { text }, result.is_err())
        }
    };
    Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
}

fn response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Handles one JSON-RPC message; notifications get no reply.
pub fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = id?;
    Some(match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            response(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "lexiploy", "title": "Lexiploy", "version": VERSION },
                    "instructions": INSTRUCTIONS
                }),
            )
        }
        "ping" => response(&id, json!({})),
        "tools/list" => response(&id, tool_list()),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(name, &args) {
                Ok(result) => response(&id, result),
                Err(message) => error(&id, -32602, &message),
            }
        }
        _ => error(&id, -32601, &format!("Method not found: {method}")),
    })
}

/// Serves MCP on stdin/stdout until stdin closes.
pub fn serve() -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(handle).collect();
                (!replies.is_empty()).then(|| Value::Array(replies))
            }
            Ok(message) => handle(&message),
            Err(e) => Some(error(&Value::Null, -32700, &format!("Parse error: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_negotiates_the_protocol_version() {
        let reply = handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        let reply = handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } })).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn lists_tools_and_maps_arguments() {
        let list = handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 9);
        for tool in list["result"]["tools"].as_array().unwrap() {
            let writes_over = ["pull", "publish", "promote", "rollback", "types"]
                .iter()
                .any(|name| tool["name"] == format!("lexiploy_{name}"));
            assert_eq!(tool["annotations"]["destructiveHint"], writes_over, "{}", tool["name"]);
        }
        let promote = tools().into_iter().find(|t| t.name == "lexiploy_promote").unwrap();
        assert_eq!(
            (promote.argv)(&json!({ "to": "production", "from": "staging" })).unwrap(),
            ["promote", "--to", "production", "--from", "staging"]
        );
        assert!((promote.argv)(&json!({})).is_err());
        let translate = tools().into_iter().find(|t| t.name == "lexiploy_translate").unwrap();
        assert_eq!(
            (translate.argv)(&json!({ "locales": ["de", "uk"], "yes": true })).unwrap(),
            ["translate", "--locales", "de,uk", "--yes"]
        );
    }

    #[test]
    fn tool_errors_are_results_and_unknown_methods_are_errors() {
        let reply = handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "lexiploy_rollback", "arguments": {} } })).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let reply = handle(&json!({ "jsonrpc": "2.0", "id": 4, "method": "nope" })).unwrap();
        assert_eq!(reply["error"]["code"], -32601);
    }
}
