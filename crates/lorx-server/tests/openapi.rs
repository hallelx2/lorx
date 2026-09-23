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
