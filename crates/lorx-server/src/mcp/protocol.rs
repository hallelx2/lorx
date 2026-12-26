//! JSON-RPC 2.0 and MCP method shapes for the Streamable HTTP endpoint.

use serde_json::{Value, json};

/// Protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];
pub const LATEST_PROTOCOL: &str = "2025-03-26";
pub const PROTOCOL_HEADER: &str = "mcp-protocol-version";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, Clone)]
pub struct RpcRequest {
    pub jsonrpc: Option<String>,
    pub id: Option<Value>,
    pub id_present: bool,
    pub method: Option<String>,
    pub params: Option<Value>,
}

impl RpcRequest {
    pub fn is_notification(&self) -> bool {
        !self.id_present
    }
}

/// Parse a JSON-RPC request object. The error id is the request id when it is a legal
/// JSON-RPC id, otherwise `None` so the response uses `null`.
pub fn parse_request(value: &Value) -> Result<RpcRequest, Option<Value>> {
    let Some(obj) = value.as_object() else {
        return Err(None);
    };
    let id_present = obj.contains_key("id");
    let id = match obj.get("id") {
        None => None,
        Some(v) if legal_id(v) => Some(v.clone()),
        Some(_) => return Err(None),
    };
    let params = match obj.get("params") {
        None | Some(Value::Null) => None,
        Some(v) if v.is_object() || v.is_array() => Some(v.clone()),
        Some(_) => return Err(id),
    };
    Ok(RpcRequest {
        jsonrpc: obj
            .get("jsonrpc")
            .and_then(Value::as_str)
            .map(str::to_owned),
        id,
        id_present,
        method: obj.get("method").and_then(Value::as_str).map(str::to_owned),
        params,
    })
}

fn legal_id(value: &Value) -> bool {
    value.is_null() || value.is_string() || value.is_number()
}

pub fn supported_protocol(version: &str) -> Option<&'static str> {
    PROTOCOL_VERSIONS.iter().copied().find(|p| *p == version)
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

    #[test]
    fn parse_keeps_null_id_and_rejects_bad_shapes() {
        let null_id = parse_request(&json!({
            "jsonrpc": "2.0",
            "id": null,
            "method": "ping"
        }))
        .unwrap();
        assert!(null_id.id_present);
        assert_eq!(null_id.id, Some(Value::Null));
        assert!(!null_id.is_notification());

        let note = parse_request(&json!({ "jsonrpc": "2.0", "method": "ping" })).unwrap();
        assert!(note.is_notification());

        assert!(
            parse_request(&json!({
                "jsonrpc": "2.0",
                "id": { "n": 1 },
                "method": "ping"
            }))
            .is_err()
        );
        assert!(
            parse_request(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "ping",
                "params": "nope"
            }))
            .is_err()
        );
    }
}
