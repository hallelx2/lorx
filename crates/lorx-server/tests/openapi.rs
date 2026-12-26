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
    assert_eq!(doc["info"]["license"]["name"], "AGPL-3.0-only");
    assert_eq!(
        doc["info"]["license"]["url"],
        "https://www.gnu.org/licenses/agpl-3.0.html"
    );
}

/// No two API types share a schema name. utoipa names a schema after its Rust type, and two types
/// of the same name in different modules quietly become one schema, typing one with the other's
/// fields (the review engine caught a stream's `LogLines` replacing the runner's, HAL-2182). Read
/// from the sources, since the document only ever shows the one that won.
#[test]
fn every_api_type_has_its_own_schema_name() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut seen = std::collections::BTreeMap::<String, String>::new();
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !(line.contains("#[derive(") && line.contains("ToSchema")) {
                    continue;
                }
                // The type it derives for: the next `struct` or `enum` line, unless renamed with
                // #[schema(as = ...)].
                let mut renamed = None;
                let Some(name) = lines[i + 1..].iter().find_map(|l| {
                    let l = l.trim();
                    if let Some(rest) = l.strip_prefix("#[schema(as = ") {
                        renamed = rest.split([')', ',']).next().map(|s| s.trim().to_owned());
                    }
                    let rest = l
                        .strip_prefix("pub struct ")
                        .or_else(|| l.strip_prefix("pub enum "))
                        .or_else(|| l.strip_prefix("struct "))
                        .or_else(|| l.strip_prefix("enum "))?;
                    Some(
                        rest.split(|c: char| !c.is_alphanumeric() && c != '_')
                            .next()?
                            .to_owned(),
                    )
                }) else {
                    continue;
                };
                let name = renamed.unwrap_or(name);
                let at = format!("{}:{}", path.display(), i + 1);
                if let Some(other) = seen.insert(name.clone(), at.clone()) {
                    panic!("two API types are both named {name}: {other} and {at}; rename one");
                }
            }
        }
    }
    assert!(seen.len() > 50, "found only {} API types", seen.len());
}
