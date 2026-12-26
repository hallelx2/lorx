//! JSON-RPC 2.0 and MCP method shapes for the Streamable HTTP endpoint.

use serde::Deserialize;
use serde_json::{Value, json};

/// Protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];
pub const LATEST_PROTOCOL: &str = "2025-03-26";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, Clone, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: Option<String>,
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Option<Value>,
}

impl RpcRequest {
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}

pub fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: Option<Value>, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": { "code": code, "message": message.into() }
    })
}

/// Pick a protocol version the client asked for, or the latest we speak.
pub fn negotiate(requested: Option<&str>) -> &'static str {
    match requested {
        Some(v) if PROTOCOL_VERSIONS.contains(&v) => PROTOCOL_VERSIONS
            .iter()
            .copied()
            .find(|p| *p == v)
            .unwrap_or(LATEST_PROTOCOL),
        _ => LATEST_PROTOCOL,
    }
}

pub fn initialize_result(protocol: &str) -> Value {
    json!({
        "protocolVersion": protocol,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "lorx",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Lorx MCP: inspect and act on repositories, change requests, CI runs and runners. Authenticate with Authorization: Bearer <token>."
    })
}

pub fn tool_text(value: &Value, is_error: bool) -> Value {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": value,
        "isError": is_error
    })
}

pub fn tool_error(code: &str, message: impl Into<String>) -> Value {
    tool_text(
        &json!({ "error": { "code": code, "message": message.into() } }),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiate_keeps_known_versions_and_falls_back() {
        assert_eq!(negotiate(Some("2024-11-05")), "2024-11-05");
        assert_eq!(negotiate(Some("2025-03-26")), "2025-03-26");
        assert_eq!(negotiate(Some("1999-01-01")), LATEST_PROTOCOL);
        assert_eq!(negotiate(None), LATEST_PROTOCOL);
    }

    #[test]
    fn jsonrpc_error_uses_null_id_when_missing() {
        let v = error(None, PARSE_ERROR, "Parse error");
        assert_eq!(v["id"], Value::Null);
        assert_eq!(v["error"]["code"], PARSE_ERROR);
    }
}
