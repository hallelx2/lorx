//! The committed `openapi.json` must match what the handlers generate, because the TypeScript
//! client for web and mobile is built from the committed file (HAL-1476).
//! Regenerate with: UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi

#[test]
fn committed_openapi_matches_the_handlers() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    let generated = lorx_server::openapi::document_json();
    if std::env::var_os("UPDATE_OPENAPI").is_some() {
        std::fs::write(&path, &generated).expect("write openapi.json");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "crates/lorx-server/openapi.json is out of date with the handlers.\nRegenerate: UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi"
    );
}

/// Every operation has its own operationId: the TypeScript client keys its types by it, so two
/// operations sharing one would type one of them with the other's request and answer (HAL-1591).
#[test]
fn every_operation_id_is_unique_and_the_document_is_lorxs() {
    let doc: serde_json::Value =
        serde_json::from_str(&lorx_server::openapi::document_json()).unwrap();
    let mut seen = std::collections::BTreeMap::<String, String>::new();
    for (path, ops) in doc["paths"].as_object().unwrap() {
        for (method, op) in ops.as_object().unwrap() {
            let id = op["operationId"]
                .as_str()
                .unwrap_or_else(|| panic!("{method} {path} has no operationId"));
            if let Some(other) = seen.insert(id.to_owned(), format!("{method} {path}")) {
                panic!("operationId {id} is used by both {other} and {method} {path}");
            }
        }
    }
    assert_eq!(doc["info"]["title"], "Lorx API");
    assert_eq!(doc["info"]["contact"]["email"], "hello@lorx.space");
    assert!(
        doc["info"].get("license").is_none(),
        "Lorx isn't released under a licence"
    );
}
