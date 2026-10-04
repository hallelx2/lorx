//! OpenAPI documents (JSON): every operation, every schema, and every schema property with
//! whether it is required. Prose (descriptions, summaries, examples) is left out, so rewording
//! documentation is never an API change.

use serde_json::Value;

use super::{Extracted, LanguagePack, fact};
use crate::fact::{Fact, FactKind};

pub struct OpenApi;

const METHODS: &[&str] = &[
    "get", "put", "post", "delete", "patch", "head", "options", "trace",
];
/// Keys that only document.
const PROSE: &[&str] = &[
    "description",
    "summary",
    "example",
    "examples",
    "externalDocs",
];

impl LanguagePack for OpenApi {
    fn name(&self) -> &'static str {
        "openapi"
    }

    fn handles(&self, path: &str) -> bool {
        let file = path.rsplit('/').next().unwrap_or(path);
        matches!(file, "openapi.json" | "swagger.json") || file.ends_with(".openapi.json")
    }

    fn extract(&self, _path: &str, source: &str) -> Extracted {
        let Ok(doc) = serde_json::from_str::<Value>(source) else {
            return Extracted {
                facts: Vec::new(),
                partial: true,
            };
        };
        let mut facts = Vec::new();
        let lines = Lines::new(source);
        if let Some(paths) = doc.get("paths").and_then(Value::as_object) {
            for (path, item) in paths {
                let at = lines.of(&format!("\"{path}\""), 0);
                // Parameters on the path item apply to every operation under it.
                let shared = item.get("parameters").cloned();
                for method in METHODS {
                    let Some(op) = item.get(*method) else {
                        continue;
                    };
                    let mut op = op.clone();
                    if let (Some(shared), Some(obj)) = (&shared, op.as_object_mut()) {
                        obj.entry("pathParameters").or_insert(shared.clone());
                    }
                    facts.push(fact(
                        FactKind::Route,
                        format!("{} {path}", method.to_ascii_uppercase()),
                        canonical_json(&op),
                        at,
                    ));
                }
            }
        }
        let schemas = doc
            .get("components")
            .and_then(|c| c.get("schemas"))
            .and_then(Value::as_object);
        if let Some(schemas) = schemas {
            let from = source.find("\"schemas\"").unwrap_or(0);
            for (name, schema) in schemas {
                let at = lines.of(&format!("\"{name}\""), from);
                facts.push(fact(FactKind::ApiSchema, name, canonical_json(schema), at));
                fields(name, schema, at, &mut facts);
            }
        }
        Extracted {
            facts,
            partial: false,
        }
    }
}

fn fields(name: &str, schema: &Value, at: u32, out: &mut Vec<Fact>) {
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    for (prop, def) in props {
        let value = format!(
            "{} {}",
            if required.contains(&prop.as_str()) {
                "required"
            } else {
                "optional"
            },
            canonical_json(def)
        );
        out.push(fact(
            FactKind::ApiField,
            format!("{name}.{prop}"),
            value,
            at,
        ));
    }
}

/// JSON with keys sorted and prose removed, whatever order the document was written in.
pub(crate) fn canonical_json(v: &Value) -> String {
    let mut out = String::new();
    write(v, false, &mut out);
    out
}

/// `names` is set for maps whose keys are names (a schema's `properties`), where `description`
/// is a property like any other, not prose.
fn write(v: &Value, names: bool, out: &mut String) {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map
                .keys()
                .filter(|k| names || (!PROSE.contains(&k.as_str()) && !k.starts_with("x-")))
                .collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push(':');
                let child_names =
                    !names && matches!(k.as_str(), "properties" | "patternProperties");
                write(&map[k.as_str()], child_names, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, false, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Line numbers for byte offsets.
struct Lines<'s> {
    source: &'s str,
}

impl<'s> Lines<'s> {
    fn new(source: &'s str) -> Self {
        Lines { source }
    }

    /// The line where `needle` first appears at or after byte `from`.
    fn of(&self, needle: &str, from: usize) -> u32 {
        let at = self
            .source
            .get(from..)
            .and_then(|s| s.find(needle))
            .map_or(0, |i| i + from);
        let n = self.source[..at].bytes().filter(|b| *b == b'\n').count() + 1;
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r##"{
  "openapi": "3.1.0",
  "paths": {
    "/api/v1/runs/{id}": {
      "parameters": [{"name": "id", "in": "path", "required": true}],
      "get": {
        "summary": "One run.",
        "responses": {"200": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Run"}}}}}
      }
    }
  },
  "components": {
    "schemas": {
      "Run": {
        "type": "object",
        "required": ["id"],
        "description": "A run.",
        "properties": {"id": {"type": "string"}, "note": {"type": "string", "description": "Free text."}, "description": {"type": "string"}}
      }
    }
  }
}"##;

    fn facts(src: &str) -> Vec<Fact> {
        crate::fact::finish(OpenApi.extract("openapi.json", src).facts)
    }

    #[test]
    fn routes_schemas_and_fields() {
        let f = facts(DOC);
        let route = f.iter().find(|f| f.kind == FactKind::Route).unwrap();
        assert_eq!(route.key, "GET /api/v1/runs/{id}");
        assert_eq!(route.line, 4);
        assert!(route.value.contains("\"pathParameters\""));
        assert!(!route.value.contains("One run."));
        let field = |k: &str| {
            f.iter()
                .find(|f| f.kind == FactKind::ApiField && f.key == k)
                .unwrap()
                .value
                .clone()
        };
        assert_eq!(field("Run.id"), "required {\"type\":\"string\"}");
        assert_eq!(field("Run.note"), "optional {\"type\":\"string\"}");
        // A property called `description` is a field, not prose.
        assert_eq!(field("Run.description"), "optional {\"type\":\"string\"}");
        let schema = f.iter().find(|f| f.kind == FactKind::ApiSchema).unwrap();
        assert!(
            schema
                .value
                .contains("\"description\":{\"type\":\"string\"}")
        );
        assert!(!schema.value.contains("A run."));
    }

    #[test]
    fn prose_and_key_order_are_not_changes() {
        let reworded = DOC.replace("One run.", "Fetch a run by id.").replace(
            "\"type\": \"object\",\n        \"required\": [\"id\"],",
            "\"required\": [\"id\"],\n        \"type\": \"object\",",
        );
        let strip = |f: Vec<Fact>| {
            f.into_iter()
                .map(|f| (f.kind, f.key, f.value))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(facts(DOC)), strip(facts(&reworded)));
    }
}
