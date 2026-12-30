//! JSON-RPC and MCP: what is answered here without the editor, and the tools that need it.
use serde_json::{json, Value};

const LONGEST_PATH: usize = 4096;
const LONGEST_NAME: usize = 1024;

/// What a message asks for.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    Reply(String),
    /// A tool of the editor, its arguments checked.
    Tool { id: Value, name: String, arguments: Value },
}

pub fn result(id: &Value, r: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": r}).to_string()
}
pub fn wrong(id: &Value, code: i32, text: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}}).to_string()
}
pub fn notification(method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}
/// The answer of a tool: blocks of text.
pub fn plain(id: &Value, text: &str) -> String {
    result(id, json!({"content": [{"type": "text", "text": text}]}))
}
pub fn structured(id: &Value, v: &Value) -> String {
    plain(id, &v.to_string())
}
/// How a review ended: the text that the file holds now, or a refusal.
pub fn saved(id: &Value, text: Option<&str>, tab: &str) -> String {
    let (what, more) = text.map_or(("DIFF_REJECTED", tab), |t| ("FILE_SAVED", t));
    result(id, json!({"content": [{"type": "text", "text": what}, {"type": "text", "text": more}]}))
}

fn tools() -> Value {
    let tool = |name: &str, about: &str, properties: Value, required: Value| {
        json!({"name": name, "description": about, "inputSchema": {
            "type": "object", "properties": properties, "required": required, "additionalProperties": false,
            "$schema": "http://json-schema.org/draft-07/schema#"}})
    };
    let s = json!({"type": "string"});
    let b = json!({"type": "boolean"});
    json!([
        tool("openFile", "Open a file in the editor and optionally select a range",
            json!({"filePath": s, "preview": b, "startText": s, "endText": s, "selectToEndOfLine": b, "makeFrontmost": b}), json!(["filePath"])),
        tool("openDiff", "Open a diff of a file against the proposed contents and wait for the user to accept or reject it",
            json!({"old_file_path": s, "new_file_path": s, "new_file_contents": s, "tab_name": s}),
            json!(["old_file_path", "new_file_path", "new_file_contents", "tab_name"])),
        tool("getCurrentSelection", "Get the current text selection in the active editor", json!({}), json!([])),
        tool("getLatestSelection", "Get the most recent text selection", json!({}), json!([])),
        tool("getOpenEditors", "Get information about the open editors", json!({}), json!([])),
        tool("getWorkspaceFolders", "Get the workspace folders open in the editor", json!({}), json!([])),
        tool("getDiagnostics", "Get language diagnostics from the editor (none are available)", json!({"uri": s}), json!([])),
        tool("checkDocumentDirty", "Check if a document has unsaved changes", json!({"filePath": s}), json!(["filePath"])),
        tool("saveDocument", "Save a document with unsaved changes", json!({"filePath": s}), json!(["filePath"])),
        tool("close_tab", "Close a diff tab by name", json!({"tab_name": s}), json!(["tab_name"])),
        tool("closeAllDiffTabs", "Close all diff tabs", json!({}), json!([])),
    ])
}

pub fn answer(message: &str) -> Step {
    let Ok(v) = serde_json::from_str::<Value>(message) else { return Step::Reply(wrong(&Value::Null, -32700, "Parse error")) };
    if !v.is_object() {
        return Step::Reply(wrong(&Value::Null, -32600, "Invalid Request"));
    }
    // A notification, or an answer to one of ours.
    let (Some(method), Some(id)) = (v["method"].as_str(), v.get("id")) else { return Step::Nothing };
    if !id.is_number() && !id.is_string() {
        return Step::Reply(wrong(&Value::Null, -32600, "Invalid Request"));
    }
    let p = &v["params"];
    Step::Reply(match method {
        "initialize" => {
            let version = p["protocolVersion"].as_str().filter(|s| !s.is_empty() && s.len() <= 32).unwrap_or("2024-11-05");
            result(id, json!({
                "protocolVersion": version,
                "capabilities": {"logging": {}, "prompts": {"listChanged": true}, "resources": {"subscribe": true, "listChanged": true}, "tools": {"listChanged": true}},
                "serverInfo": {"name": "euklid-editor", "version": "1"}}))
        }
        "tools/list" => result(id, json!({"tools": tools()})),
        "prompts/list" => result(id, json!({"prompts": []})),
        "resources/list" => result(id, json!({"resources": []})),
        "resources/templates/list" => result(id, json!({"resourceTemplates": []})),
        "ping" | "logging/setLevel" => result(id, json!({})),
        "tools/call" => return call(id, p),
        _ => wrong(id, -32601, "Method not found"),
    })
}

fn call(id: &Value, p: &Value) -> Step {
    let arguments = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let Some(name) = p["name"].as_str().filter(|_| arguments.is_object()) else { return Step::Reply(wrong(id, -32602, "Invalid params")) };
    let text = |k: &str, most: usize| arguments[k].as_str().is_some_and(|s| s.chars().count() <= most);
    let refuse = |what: &str| Step::Reply(wrong(id, -32602, what));
    match name {
        // There is no language server, so there is nothing to report.
        "getDiagnostics" => return Step::Reply(plain(id, "[]")),
        "getWorkspaceFolders" | "getOpenEditors" | "getCurrentSelection" | "getLatestSelection" | "closeAllDiffTabs" => {}
        "openFile" | "checkDocumentDirty" | "saveDocument" if !text("filePath", LONGEST_PATH) => return refuse("filePath must be a string"),
        "close_tab" if !text("tab_name", LONGEST_NAME) => return refuse("tab_name must be a string"),
        "openDiff" => {
            if !text("old_file_path", LONGEST_PATH) || !text("new_file_path", LONGEST_PATH) || !text("tab_name", LONGEST_NAME) || !arguments["new_file_contents"].is_string() {
                return refuse("openDiff needs old_file_path, new_file_path, new_file_contents and tab_name as strings");
            }
        }
        "openFile" | "checkDocumentDirty" | "saveDocument" | "close_tab" => {}
        _ => return Step::Reply(wrong(id, -32601, "Unknown tool")),
    }
    Step::Tool { id: id.clone(), name: name.into(), arguments }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(m: Value) -> Value {
        match answer(&m.to_string()) {
            Step::Reply(r) => serde_json::from_str(&r).unwrap(),
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn answers_without_the_editor() {
        let r = reply(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}));
        assert_eq!((r["id"].as_i64(), r["result"]["protocolVersion"].as_str()), (Some(1), Some("2025-03-26")));
        assert_eq!(reply(json!({"id": "a", "method": "tools/list"}))["result"]["tools"].as_array().unwrap().len(), 11);
        assert_eq!(reply(json!({"id": 2, "method": "nope"}))["error"]["code"], -32601);
        assert_eq!(reply(json!({"id": null, "method": "ping"}))["error"]["code"], -32600);
        assert_eq!(answer("{\"method\":\"notifications/initialized\"}"), Step::Nothing);
        assert_eq!(answer("{\"id\":4,\"result\":{}}"), Step::Nothing);
        assert!(matches!(answer("{"), Step::Reply(r) if r.contains("-32700")));
        assert_eq!(reply(json!({"id": 3, "method": "tools/call", "params": {"name": "getDiagnostics"}}))["result"]["content"][0]["text"], "[]");
    }

    #[test]
    fn checks_the_arguments_of_tools() {
        let call = |name: &str, a: Value| answer(&json!({"id": 1, "method": "tools/call", "params": {"name": name, "arguments": a}}).to_string());
        assert!(matches!(call("openFile", json!({"filePath": "/a"})), Step::Tool { .. }));
        assert!(matches!(call("openFile", json!({"filePath": 3})), Step::Reply(_)));
        assert!(matches!(call("openFile", json!([])), Step::Reply(_)));
        assert!(matches!(call("openDiff", json!({"old_file_path": "/a", "new_file_path": "/a", "tab_name": "t"})), Step::Reply(_)));
        assert!(matches!(call("openDiff", json!({"old_file_path": "/a", "new_file_path": "/a", "tab_name": "t", "new_file_contents": ""})), Step::Tool { .. }));
        assert!(matches!(call("format_disk", json!({})), Step::Reply(_)));
    }
}
