//! Breaking changes (HAL-2093): what a change does to things other code depends on. Public API
//! (Rust `pub`, TypeScript exports), HTTP routes and API fields in OpenAPI documents, and schema
//! changes in SQL migrations. Each finding carries the before and after as evidence, and says
//! who breaks and how.

use crate::review::RuleInfo;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::top_level_list;
use crate::{
    Category, Context, Detector, Evidence, Fact, FactKind, FileDiff, Finding, Location, Severity,
    diff::Changed,
};

fn change_evidence(c: &Changed) -> Evidence {
    Evidence::FactChange {
        kind: c.kind,
        key: c.key.clone(),
        before: Some(c.before.clone()),
        after: Some(c.after.clone()),
    }
}

fn removal_evidence(f: &Fact) -> Evidence {
    Evidence::FactChange {
        kind: f.kind,
        key: f.key.clone(),
        before: Some(f.value.clone()),
        after: None,
    }
}

fn addition_evidence(f: &Fact) -> Evidence {
    Evidence::FactChange {
        kind: f.kind,
        key: f.key.clone(),
        before: None,
        after: Some(f.value.clone()),
    }
}

fn is_rust(file: &FileDiff) -> bool {
    file.path.ends_with(".rs")
}

/// The last path segment of a key: `plan` from `lorx_actions::plan::plan`, `save` from
/// `Store.save`.
fn leaf(key: &str) -> &str {
    key.rsplit([':', '.']).next().unwrap_or(key)
}

// ---------------------------------------------------------------------------------------------
// Public API

pub struct PublicApi;

impl Detector for PublicApi {
    fn id(&self) -> &'static str {
        "builtin:breaking/public-api"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[RuleInfo {
            id: "builtin:breaking/public-api",
            category: Category::Breaking,
            severity: Severity::High,
            summary: "A public function, type, field or export other code can use was removed, renamed or changed incompatibly.",
        }]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        // Public items added anywhere in the change, by name and shape: a removal with a match
        // here is a move.
        let mut added: BTreeMap<(&str, &str), (&str, &str)> = BTreeMap::new();
        for file in &cx.diff.files {
            for f in file.added.iter().filter(|f| f.kind == FactKind::PublicApi) {
                added.insert((leaf(&f.key), shape(&f.value)), (&f.key, &file.path));
            }
        }
        let mut out = Vec::new();
        for file in &cx.diff.files {
            let rust = is_rust(file);
            for f in file
                .removed
                .iter()
                .filter(|f| f.kind == FactKind::PublicApi)
            {
                let at = Location::new(&file.path, f.line);
                let finding = match added.get(&(leaf(&f.key), shape(&f.value))) {
                    Some((to, path)) => Finding::new(
                        self.id(),
                        Category::Breaking,
                        Severity::Medium,
                        at,
                        &f.key,
                        format!(
                            "`{}` moved to `{to}` ({path}): code that names the old path breaks unless it is re-exported there",
                            f.key
                        ),
                        removal_evidence(f),
                    ),
                    None => Finding::new(
                        self.id(),
                        Category::Breaking,
                        Severity::High,
                        at,
                        &f.key,
                        if rust {
                            format!(
                                "`{}` was removed from the public API: code outside this crate that uses it no longer compiles",
                                f.key
                            )
                        } else {
                            format!(
                                "`{}` is no longer exported: modules that import it break",
                                f.key
                            )
                        },
                        removal_evidence(f),
                    ),
                };
                out.push(finding);
            }
            for f in file
                .possibly_removed
                .iter()
                .filter(|f| f.kind == FactKind::PublicApi)
            {
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    Severity::Low,
                    Location::new(&file.path, f.line),
                    &f.key,
                    format!(
                        "`{}` may have been removed: the new version has syntax errors, so this is not certain",
                        f.key
                    ),
                    removal_evidence(f),
                ));
            }
            for c in file
                .changed
                .iter()
                .filter(|c| c.kind == FactKind::PublicApi)
            {
                let verdict = if rust {
                    rust_change(&c.before, &c.after)
                } else {
                    ts_change(&c.before, &c.after)
                };
                let Some((severity, why)) = verdict else {
                    continue;
                };
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    severity,
                    Location::new(&file.path, c.line_after),
                    &c.key,
                    format!("`{}` {why}", c.key),
                    change_evidence(c),
                ));
            }
        }
        // In a package nothing outside the repository can use, the compiler or type checker
        // already finds every caller this change breaks: worth knowing, not worth blocking on.
        for f in &mut out {
            if let Some(p) = cx.package_of(&f.at.path).filter(|p| p.internal) {
                f.severity = Severity::Info;
                f.message.push_str(&format!(
                    " ({} is internal to this repository, so its callers here are checked when it builds.)",
                    p.name
                ));
            }
        }
        out
    }
}

/// A public item's text without its `pub`/`export` and attributes: what has to match for a
/// removal and an addition to be the same item moved.
fn shape(value: &str) -> &str {
    let mut v = value;
    while let Some(rest) = v.strip_prefix("#[") {
        match rest.find("] ") {
            Some(i) => v = &rest[i + 2..],
            None => break,
        }
    }
    v.strip_prefix("pub ").unwrap_or(v)
}

fn has_attr(value: &str, needle: &str) -> bool {
    let mut v = value;
    while let Some(rest) = v.strip_prefix("#[") {
        let Some(i) = rest.find("] ") else { break };
        if rest[..i].contains(needle) {
            return true;
        }
        v = &rest[i + 2..];
    }
    false
}

/// A Rust public item's change: how severe, and why, or `None` when nothing outside breaks.
fn rust_change(before: &str, after: &str) -> Option<(Severity, String)> {
    let wire = has_attr(before, "Serialize") || has_attr(before, "Deserialize");
    let wire_note = if wire {
        " It is serialized, so stored data and other services reading it may break too."
    } else {
        ""
    };
    let (b, a) = (shape(before), shape(after));
    if b.contains("fn ") && a.contains("fn ") && !b.contains("struct ") && !b.contains("enum ") {
        return rust_fn_change(b, a);
    }
    for kind in ["struct ", "enum ", "union "] {
        if b.starts_with(kind) && a.starts_with(kind) {
            let (Some(old), Some(new)) = (members(b), members(a)) else {
                break;
            };
            let removed: Vec<&String> = old.iter().filter(|m| !new.contains(*m)).collect();
            let gained: Vec<&String> = new.iter().filter(|m| !old.contains(*m)).collect();
            let what = if kind == "enum " {
                "variant"
            } else {
                "public field"
            };
            if !removed.is_empty() {
                let changed = !gained.is_empty();
                return Some((
                    Severity::High,
                    format!(
                        "{} {what}{} {}{}: code that uses {} no longer compiles.{wire_note}",
                        if changed {
                            "changed or removed"
                        } else {
                            "lost"
                        },
                        if removed.len() == 1 { "" } else { "s" },
                        quote_list(&removed),
                        if changed {
                            format!(" (now {})", quote_list(&gained))
                        } else {
                            String::new()
                        },
                        if removed.len() == 1 { "it" } else { "them" },
                    ),
                ));
            }
            // `..` in the shape: the struct has private fields (see the Rust pack).
            let private = |s: &str| s.contains(", .. }") || s.contains("{ .. }");
            if kind != "enum " && !private(b) && private(a) && !has_attr(before, "non_exhaustive") {
                return Some((
                    Severity::Medium,
                    format!(
                        "gained a private field: code outside this crate can no longer build it with a struct literal or match it exhaustively. Give it a constructor, or mark it #[non_exhaustive].{wire_note}"
                    ),
                ));
            }
            if !gained.is_empty() {
                if has_attr(before, "non_exhaustive") {
                    return wire.then(|| {
                        (
                            Severity::Low,
                            format!(
                                "gained {what}{} {}; it is #[non_exhaustive], so code outside the crate is unaffected.{wire_note}",
                                if gained.len() == 1 { "" } else { "s" },
                                quote_list(&gained)
                            ),
                        )
                    });
                }
                let breaks = if kind == "enum " {
                    "every exhaustive `match` on it outside this crate stops compiling"
                } else {
                    "struct literals and exhaustive patterns outside this crate stop compiling"
                };
                return Some((
                    Severity::Medium,
                    format!(
                        "gained {what}{} {}: {breaks}. Mark it #[non_exhaustive] if it will keep growing.{wire_note}",
                        if gained.len() == 1 { "" } else { "s" },
                        quote_list(&gained)
                    ),
                ));
            }
            // Same members. If the attributes are also the same, the generics or bounds changed.
            if attrs_of(before) == attrs_of(after) {
                if private(b) != private(a) {
                    // Lost its private fields: it can now be built anywhere, which breaks nothing.
                    return None;
                }
                let head = |s: &str| s[..s.find('{').unwrap_or(s.len())].trim().to_string();
                return Some((
                    Severity::Medium,
                    format!(
                        "changed its generics or bounds from `{}` to `{}`: code naming the type with its parameters may break",
                        head(b),
                        head(a)
                    ),
                ));
            }
            return Some((
                if wire {
                    Severity::Medium
                } else {
                    Severity::Low
                },
                format!(
                    "changed attributes: `{}` became `{}`.{}",
                    attrs_of(before),
                    attrs_of(after),
                    if wire {
                        " Serde attributes decide the wire format, so readers of stored or sent data may break."
                    } else {
                        ""
                    }
                ),
            ));
        }
    }
    Some((
        Severity::Medium,
        format!("changed from `{b}` to `{a}`: check what depends on it.{wire_note}"),
    ))
}

/// A Rust function's change. Callers pass arguments by position, so a renamed parameter breaks
/// nothing; a retyped, added or removed one, a new return type, or becoming `async` or `unsafe`
/// does. Becoming `const` breaks nothing; stopping being `const` breaks const callers.
fn rust_fn_change(b: &str, a: &str) -> Option<(Severity, String)> {
    let (Some((old, old_end)), Some((new, new_end))) = (params_of(b), params_of(a)) else {
        return Some((Severity::High, describe_fn(b, a, false)));
    };
    let types = |ps: &[String]| ps.iter().map(|p| Param::parse(p).ty).collect::<Vec<_>>();
    let ret = |s: &str, end: usize| s[end + 1..].trim().to_string();
    if types(&old) != types(&new) || ret(b, old_end) != ret(a, new_end) {
        return Some((Severity::High, describe_fn(b, a, false)));
    }
    // Same parameter types and return: what is left is names, qualifiers and generics.
    let head = |s: &str| s[..s.find('(').unwrap_or(s.len())].trim().to_string();
    let (hb, ha) = (head(b), head(a));
    if hb == ha {
        return None;
    }
    let words = |s: &str| -> BTreeSet<String> {
        s.split(|c: char| !c.is_alphanumeric() && c != '_')
            .map(str::to_string)
            .collect()
    };
    let (wb, wa) = (words(&hb), words(&ha));
    let gained: BTreeSet<&String> = wa.difference(&wb).collect();
    let lost: BTreeSet<&String> = wb.difference(&wa).collect();
    let has = |set: &BTreeSet<&String>, w: &str| set.iter().any(|x| x.as_str() == w);
    if has(&gained, "async") {
        return Some((
            Severity::High,
            "is now `async`: every caller must await it".to_string(),
        ));
    }
    if has(&gained, "unsafe") {
        return Some((
            Severity::High,
            "is now `unsafe`: every caller needs an unsafe block".to_string(),
        ));
    }
    if has(&lost, "const") {
        return Some((
            Severity::Medium,
            "is no longer `const`: callers in const contexts break".to_string(),
        ));
    }
    let qualifiers = ["const", "async", "unsafe", "extern"];
    if gained
        .iter()
        .chain(&lost)
        .all(|w| qualifiers.contains(&w.as_str()) || w.is_empty())
    {
        // `const` added, or `async`/`unsafe` removed: no caller breaks.
        return None;
    }
    if hb.contains('<') || ha.contains('<') {
        return Some((
            Severity::Medium,
            format!(
                "changed its generic parameters from `{hb}` to `{ha}`: callers naming them explicitly may break"
            ),
        ));
    }
    // Only parameter names changed (they are not in the head, so this is the name itself).
    Some((
        Severity::Medium,
        format!("changed from `{hb}` to `{ha}`: check what depends on it"),
    ))
}

fn attrs_of(value: &str) -> String {
    let body = shape(value);
    value[..value.len() - body.len()]
        .trim_end()
        .trim_end_matches("pub")
        .trim()
        .to_string()
}

/// A TypeScript export's change, or `None` when every existing caller still works.
fn ts_change(before: &str, after: &str) -> Option<(Severity, String)> {
    let is_fn = |s: &str| {
        s.starts_with("function")
            || s.starts_with("async function")
            || s.starts_with("const ") && s.contains("=>")
    };
    if is_fn(before) && is_fn(after) {
        let (Some((old, old_end)), Some((new, new_end))) = (params_of(before), params_of(after))
        else {
            return Some((
                Severity::Medium,
                format!("changed from `{before}` to `{after}`"),
            ));
        };
        // What callers pass is positional: names can change. Each old parameter must keep its
        // type and stay at least as optional; any new one must be optional.
        let (old_p, new_p): (Vec<Param>, Vec<Param>) = (
            old.iter().map(|p| Param::parse(p)).collect(),
            new.iter().map(|p| Param::parse(p)).collect(),
        );
        let compatible_params = new_p.len() >= old_p.len()
            && old_p
                .iter()
                .zip(&new_p)
                .all(|(o, n)| o.ty == n.ty && (n.optional || !o.optional))
            && new_p[old_p.len()..].iter().all(|p| p.optional);
        let ret_old = before[old_end + 1..].trim();
        let ret_new = after[new_end + 1..].trim();
        if compatible_params && ret_old == ret_new {
            return None;
        }
        if compatible_params {
            return Some((
                Severity::Medium,
                format!(
                    "now returns `{}` instead of `{}`: callers relying on the old type need checking",
                    ret_new.trim_start_matches(':').trim(),
                    ret_old.trim_start_matches(':').trim()
                ),
            ));
        }
        return Some((Severity::High, describe_fn(before, after, true)));
    }
    let is_shape =
        |s: &str| s.starts_with("interface ") || s.starts_with("type ") || s.starts_with("enum ");
    if is_shape(before)
        && is_shape(after)
        && let (Some(old), Some(new)) = (members(before), members(after))
    {
        let removed: Vec<&String> = old.iter().filter(|m| !new.contains(*m)).collect();
        let gained: Vec<&String> = new.iter().filter(|m| !old.contains(*m)).collect();
        if removed.is_empty() && gained.iter().all(|m| optional_member(m)) {
            return None;
        }
        if !removed.is_empty() {
            return Some((
                Severity::High,
                format!(
                    "lost or changed {} {}: code reading {} breaks",
                    if removed.len() == 1 {
                        "member"
                    } else {
                        "members"
                    },
                    quote_list(&removed),
                    if removed.len() == 1 { "it" } else { "them" }
                ),
            ));
        }
        let required: Vec<&String> = gained.into_iter().filter(|m| !optional_member(m)).collect();
        return Some((
            Severity::Medium,
            format!(
                "gained required {} {}: code building this type must now provide {}",
                if required.len() == 1 {
                    "member"
                } else {
                    "members"
                },
                quote_list(&required),
                if required.len() == 1 { "it" } else { "them" }
            ),
        ));
    }
    Some((
        Severity::Medium,
        format!("changed from `{before}` to `{after}`: check what depends on it"),
    ))
}

/// One parameter: its name, its type, and whether a caller may leave it out (TypeScript `a?`,
/// a default value, a rest parameter).
#[derive(Debug, PartialEq)]
struct Param {
    name: String,
    ty: String,
    optional: bool,
}

impl Param {
    fn parse(p: &str) -> Param {
        let p = p.trim();
        // The name ends at the first `:` that is not part of `::`, outside any brackets.
        let colon = top_level_index(p, |b, i| {
            b[i] == b':' && b.get(i + 1) != Some(&b':') && (i == 0 || b[i - 1] != b':')
        });
        // A default is a top-level `=` that is not part of `=>`, `==`, `<=`, `>=` or `!=`.
        let default = top_level_index(p, |b, i| {
            b[i] == b'='
                && !matches!(b.get(i + 1), Some(b'>' | b'='))
                && (i == 0 || !matches!(b[i - 1], b'=' | b'<' | b'>' | b'!'))
        });
        let name_end = colon.or(default).unwrap_or(p.len());
        let raw_name = p[..name_end].trim();
        let ty = match colon {
            Some(c) => p[c + 1..default.filter(|d| *d > c).unwrap_or(p.len())]
                .trim()
                .to_string(),
            // `&self`, `self`, or a TypeScript parameter with no annotation.
            None => p[..default.unwrap_or(p.len())].trim().to_string(),
        };
        Param {
            name: raw_name
                .trim_end_matches('?')
                .trim_start_matches("...")
                .trim()
                .to_string(),
            optional: raw_name.ends_with('?') || default.is_some() || raw_name.starts_with("..."),
            ty,
        }
    }
}

/// The first index where `at` holds outside any brackets or quotes.
fn top_level_index(s: &str, at: impl Fn(&[u8], usize) -> bool) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    for i in 0..b.len() {
        if let Some(q) = quote {
            if b[i] == q {
                quote = None;
            }
            continue;
        }
        match b[i] {
            b'"' | b'\'' | b'`' => quote = Some(b[i]),
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'>' if i > 0 && !matches!(b[i - 1], b'-' | b'=') => depth -= 1,
            _ if depth == 0 && at(b, i) => return Some(i),
            _ => {}
        }
    }
    None
}

fn optional_member(m: &str) -> bool {
    m.split(':')
        .next()
        .is_some_and(|n| n.trim_end().ends_with('?'))
}

/// A function's parameter list and the index of its closing parenthesis.
fn params_of(sig: &str) -> Option<(Vec<String>, usize)> {
    // The parameter list is the first `(` after the name (generics may come first).
    let mut depth = 0;
    for (i, c) in sig.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            '(' if depth == 0 => return top_level_list(sig, i),
            _ => {}
        }
    }
    None
}

/// A function's change, said plainly: parameters gained, lost or retyped, and the return type.
fn describe_fn(before: &str, after: &str, ts: bool) -> String {
    let callers = if ts {
        "every call site must change"
    } else {
        "every caller outside this crate must change"
    };
    let (Some((old, old_end)), Some((new, new_end))) = (params_of(before), params_of(after)) else {
        return format!("changed from `{before}` to `{after}`: {callers}");
    };
    let mut parts = Vec::new();
    let gained: Vec<&String> = new.iter().filter(|p| !old.contains(p)).collect();
    let lost: Vec<&String> = old.iter().filter(|p| !new.contains(p)).collect();
    if !gained.is_empty() {
        parts.push(format!("takes {}", quote_list(&gained)));
    }
    if !lost.is_empty() {
        parts.push(format!("no longer takes {}", quote_list(&lost)));
    }
    if gained.is_empty() && lost.is_empty() && old != new {
        parts.push("takes its parameters in a new order".to_string());
    }
    let ret = |s: &str, end: usize| {
        s[end + 1..]
            .trim()
            .trim_start_matches(':')
            .trim_start_matches("->")
            .trim()
            .to_string()
    };
    let (rb, ra) = (ret(before, old_end), ret(after, new_end));
    if rb != ra {
        parts.push(format!(
            "returns `{}` instead of `{}`",
            if ra.is_empty() { "()" } else { &ra },
            if rb.is_empty() { "()" } else { &rb }
        ));
    }
    let head = |s: &str| s[..s.find('(').unwrap_or(0)].to_string();
    if parts.is_empty() && head(before) != head(after) {
        parts.push(format!(
            "is now `{}` (was `{}`)",
            head(after).trim(),
            head(before).trim()
        ));
    }
    if parts.is_empty() {
        return format!("changed from `{before}` to `{after}`: {callers}");
    }
    format!("now {}: {callers}", parts.join(", and "))
}

/// The members of a `{ ... }` body (fields, variants, properties), or of an enum's body.
fn members(s: &str) -> Option<BTreeSet<String>> {
    let open = s.find('{')?;
    let (items, _) = top_level_list(s, open)?;
    Some(
        items
            .iter()
            .flat_map(|i| i.split("; "))
            .map(|m| m.trim().trim_end_matches(';').trim().to_string())
            .filter(|m| !m.is_empty() && m != "..")
            .collect(),
    )
}

fn quote_list<S: AsRef<str>>(items: &[S]) -> String {
    items
        .iter()
        .map(|s| format!("`{}`", s.as_ref()))
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------------------------
// HTTP routes, API schemas and fields (OpenAPI)

pub struct Routes;

impl Detector for Routes {
    fn id(&self) -> &'static str {
        "builtin:breaking/route"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[RuleInfo {
            id: "builtin:breaking/route",
            category: Category::Breaking,
            severity: Severity::High,
            summary: "An HTTP route in an OpenAPI document was removed, or its method, path or parameters changed in a way clients notice.",
        }]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        for file in &cx.diff.files {
            for f in file.removed.iter().filter(|f| f.kind == FactKind::Route) {
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    Severity::High,
                    Location::new(&file.path, f.line),
                    &f.key,
                    format!(
                        "`{}` was removed: clients calling it now get an error",
                        f.key
                    ),
                    removal_evidence(f),
                ));
            }
            for c in file.changed.iter().filter(|c| c.kind == FactKind::Route) {
                let (Ok(old), Ok(new)) = (
                    serde_json::from_str::<Value>(&c.before),
                    serde_json::from_str::<Value>(&c.after),
                ) else {
                    continue;
                };
                for (severity, why) in route_changes(&old, &new) {
                    out.push(Finding::new(
                        self.id(),
                        Category::Breaking,
                        severity,
                        Location::new(&file.path, c.line_after),
                        &format!("{} {why}", c.key),
                        format!("`{}` {why}", c.key),
                        change_evidence(c),
                    ));
                }
            }
        }
        out
    }
}

/// Parameters by (location, name), with whether each is required.
fn params(op: &Value) -> BTreeMap<(String, String), bool> {
    let mut out = BTreeMap::new();
    for list in [op.get("pathParameters"), op.get("parameters")]
        .into_iter()
        .flatten()
    {
        for p in list.as_array().into_iter().flatten() {
            let (Some(name), Some(at)) = (
                p.get("name").and_then(Value::as_str),
                p.get("in").and_then(Value::as_str),
            ) else {
                continue;
            };
            let required = p
                .get("required")
                .and_then(Value::as_bool)
                .unwrap_or(at == "path");
            out.insert((at.to_string(), name.to_string()), required);
        }
    }
    out
}

/// The schema a response or body declares, as text: a `$ref`'s name, or the JSON.
fn schema_of(content: Option<&Value>) -> Option<String> {
    let schema = content?
        .get("content")?
        .as_object()?
        .values()
        .next()?
        .get("schema")?;
    Some(match schema.get("$ref").and_then(Value::as_str) {
        Some(r) => r.rsplit('/').next().unwrap_or(r).to_string(),
        None => crate::lang::openapi::canonical_json(schema),
    })
}

fn route_changes(old: &Value, new: &Value) -> Vec<(Severity, String)> {
    let mut out = Vec::new();
    let (p_old, p_new) = (params(old), params(new));
    for ((at, name), required) in &p_new {
        let was = p_old.get(&(at.clone(), name.clone()));
        if *required && was != Some(&true) {
            out.push((
                Severity::High,
                format!("now requires {at} parameter `{name}`: clients that don't send it get 400"),
            ));
        }
    }
    for (at, name) in p_old.keys() {
        if !p_new.contains_key(&(at.clone(), name.clone())) {
            out.push((
                Severity::Medium,
                format!("no longer reads {at} parameter `{name}`: clients sending it are silently ignored"),
            ));
        }
    }
    let body_required = |v: &Value| {
        v.get("requestBody")
            .and_then(|b| b.get("required"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    if body_required(new) && !body_required(old) {
        out.push((
            Severity::High,
            "now requires a request body: clients that send none get 400".to_string(),
        ));
    }
    let (b_old, b_new) = (
        schema_of(old.get("requestBody")),
        schema_of(new.get("requestBody")),
    );
    if b_old.is_some() && b_new.is_some() && b_old != b_new {
        out.push((
            Severity::Medium,
            format!(
                "takes `{}` as its body instead of `{}`",
                b_new.unwrap_or_default(),
                b_old.unwrap_or_default()
            ),
        ));
    }
    let responses = |v: &Value| -> BTreeMap<String, Option<String>> {
        v.get("responses")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(code, r)| (code.clone(), schema_of(Some(r))))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (r_old, r_new) = (responses(old), responses(new));
    for (code, schema) in &r_old {
        let ok = code.starts_with('2');
        match r_new.get(code) {
            None if ok => out.push((
                Severity::High,
                format!("no longer answers {code}: clients expecting it break"),
            )),
            Some(s) if ok && s != schema => out.push((
                Severity::High,
                format!(
                    "answers {code} with `{}` instead of `{}`: clients parsing the old shape break",
                    s.clone().unwrap_or_else(|| "nothing".into()),
                    schema.clone().unwrap_or_else(|| "nothing".into())
                ),
            )),
            _ => {}
        }
    }
    if old.get("security") != new.get("security") {
        out.push((
            Severity::Medium,
            "changed who may call it (security): clients without the new credentials get 401/403"
                .to_string(),
        ));
    }
    out
}

pub struct ApiFields;

/// Which way a schema travels: in request bodies, in responses, or both. Unknown (no head
/// version of the document to read) counts as both, the cautious case.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Direction {
    sent: bool,
    received: bool,
}

const BOTH: Direction = Direction {
    sent: true,
    received: true,
};

/// Every `$ref` name inside a JSON value.
fn refs(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("$ref").and_then(Value::as_str) {
                out.insert(r.rsplit('/').next().unwrap_or(r).to_string());
            }
            for x in m.values() {
                refs(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
        _ => {}
    }
}

/// For each schema in a document's new version, which way it travels: the schemas request
/// bodies and responses name, and everything those refer to in turn.
fn directions(head: &crate::FileFacts) -> BTreeMap<String, Direction> {
    let mut sent = BTreeSet::new();
    let mut received = BTreeSet::new();
    let mut schema_refs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in &head.facts {
        let Ok(v) = serde_json::from_str::<Value>(&f.value) else {
            continue;
        };
        match f.kind {
            FactKind::Route => {
                if let Some(b) = v.get("requestBody") {
                    refs(b, &mut sent);
                }
                if let Some(r) = v.get("responses") {
                    refs(r, &mut received);
                }
            }
            FactKind::ApiSchema => {
                let mut r = BTreeSet::new();
                refs(&v, &mut r);
                schema_refs.insert(f.key.clone(), r);
            }
            _ => {}
        }
    }
    let close = |mut set: BTreeSet<String>| {
        let mut todo: Vec<String> = set.iter().cloned().collect();
        while let Some(s) = todo.pop() {
            for r in schema_refs.get(&s).into_iter().flatten() {
                if set.insert(r.clone()) {
                    todo.push(r.clone());
                }
            }
        }
        set
    };
    let (sent, received) = (close(sent), close(received));
    let mut out = BTreeMap::new();
    for name in sent.iter().chain(&received) {
        out.insert(
            name.clone(),
            Direction {
                sent: sent.contains(name),
                received: received.contains(name),
            },
        );
    }
    out
}

/// The schema an `ApiField` key belongs to: `Run` from `Run.note`, `v1.Run` from `v1.Run.note`
/// (property names have no dots; schema names may).
fn field_schema(key: &str) -> &str {
    key.rsplit_once('.').map_or(key, |(schema, _)| schema)
}

/// A field type that only gained `null` (`"string"` became `["string","null"]`).
fn only_became_nullable(old: &str, new: &str) -> bool {
    let types = |s: &str| -> Option<BTreeSet<String>> {
        let v: Value = serde_json::from_str(s).ok()?;
        Some(match v.get("type")? {
            Value::String(t) => [t.clone()].into(),
            Value::Array(a) => a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => return None,
        })
    };
    let rest = |s: &str| -> Option<Value> {
        let mut v: Value = serde_json::from_str(s).ok()?;
        v.as_object_mut()?.remove("type");
        Some(v)
    };
    let (Some(o), Some(n)) = (types(old), types(new)) else {
        return false;
    };
    !o.contains("null")
        && n.contains("null")
        && n.len() == o.len() + 1
        && o.is_subset(&n)
        && rest(old) == rest(new)
}

impl Detector for ApiFields {
    fn id(&self) -> &'static str {
        "builtin:breaking/api-field"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[RuleInfo {
            id: "builtin:breaking/api-field",
            category: Category::Breaking,
            severity: Severity::High,
            summary: "A field in an API request or response changed in the direction clients depend on: removed or retyped in a response, newly required in a request.",
        }]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        for file in &cx.diff.files {
            let dirs = cx.head(&file.path).map(directions);
            let dir = |key: &str| -> Direction {
                // A schema no route here reaches (one named through components/responses, or
                // used from another file) is unknown, and unknown is the cautious case: both.
                match &dirs {
                    Some(d) => d.get(key).copied().unwrap_or(BOTH),
                    None => BOTH,
                }
            };
            let mut push = |line: u32, key: &str, severity, why: String, ev| {
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    severity,
                    Location::new(&file.path, line),
                    key,
                    why,
                    ev,
                ));
            };
            for f in &file.removed {
                match f.kind {
                    FactKind::ApiField => {
                        let d = dir(field_schema(&f.key));
                        if d.received {
                            push(
                                f.line,
                                &f.key,
                                Severity::High,
                                format!(
                                    "API field `{}` was removed from a response: clients reading it get nothing",
                                    f.key
                                ),
                                removal_evidence(f),
                            );
                        } else if d.sent {
                            push(
                                f.line,
                                &f.key,
                                Severity::Low,
                                format!(
                                    "API field `{}` was removed from a request: clients still sending it are ignored, so check nothing relied on it",
                                    f.key
                                ),
                                removal_evidence(f),
                            );
                        }
                    }
                    FactKind::ApiSchema => push(
                        f.line,
                        &f.key,
                        Severity::High,
                        format!("API schema `{}` was removed", f.key),
                        removal_evidence(f),
                    ),
                    _ => {}
                }
            }
            for f in file.added.iter().filter(|f| f.kind == FactKind::ApiField) {
                let new_schema = file.added.iter().any(|s| {
                    s.kind == FactKind::ApiSchema && f.key.starts_with(&format!("{}.", s.key))
                });
                if f.value.starts_with("required") && !new_schema && dir(field_schema(&f.key)).sent
                {
                    push(
                        f.line,
                        &f.key,
                        Severity::High,
                        format!(
                            "API field `{}` is new and required in a request: clients that don't send it get 400",
                            f.key
                        ),
                        addition_evidence(f),
                    );
                }
            }
            for c in &file.changed {
                match c.kind {
                    FactKind::ApiField => {
                        let d = dir(field_schema(&c.key));
                        let split = |v: &str| {
                            v.split_once(' ')
                                .map(|(r, s)| (r == "required", s.to_string()))
                                .unwrap_or((false, v.to_string()))
                        };
                        let ((req_old, ty_old), (req_new, ty_new)) =
                            (split(&c.before), split(&c.after));
                        if ty_old != ty_new {
                            if only_became_nullable(&ty_old, &ty_new) {
                                // Sending null is newly allowed, which breaks nobody; reading
                                // it does.
                                if d.received {
                                    push(
                                        c.line_after,
                                        &c.key,
                                        Severity::High,
                                        format!(
                                            "API field `{}` can now be null in responses: clients that assume a value break",
                                            c.key
                                        ),
                                        change_evidence(c),
                                    );
                                }
                            } else if d.sent || d.received {
                                let who = match (d.sent, d.received) {
                                    (true, true) => "sending or reading",
                                    (true, false) => "sending",
                                    _ => "reading",
                                };
                                push(
                                    c.line_after,
                                    &c.key,
                                    Severity::High,
                                    format!(
                                        "API field `{}` changed type from `{ty_old}` to `{ty_new}`: clients {who} it break",
                                        c.key
                                    ),
                                    change_evidence(c),
                                );
                            }
                        } else if req_old && !req_new && d.received {
                            push(
                                c.line_after,
                                &c.key,
                                Severity::Medium,
                                format!(
                                    "API field `{}` is no longer always in responses: clients that assume it is break when it isn't",
                                    c.key
                                ),
                                change_evidence(c),
                            );
                        } else if !req_old && req_new && d.sent {
                            push(
                                c.line_after,
                                &c.key,
                                Severity::High,
                                format!(
                                    "API field `{}` is now required in requests: clients that don't send it get 400",
                                    c.key
                                ),
                                change_evidence(c),
                            );
                        }
                    }
                    FactKind::ApiSchema => {
                        let d = dir(&c.key);
                        // `None`: no `enum`, so any value of the type.
                        let enum_values = |v: &str| -> Option<BTreeSet<String>> {
                            let j: Value = serde_json::from_str(v).ok()?;
                            Some(
                                j.get("enum")?
                                    .as_array()?
                                    .iter()
                                    .map(|e| e.to_string())
                                    .collect(),
                            )
                        };
                        let list = |v: Vec<&String>| {
                            v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                        };
                        let (old, new) = match (enum_values(&c.before), enum_values(&c.after)) {
                            (Some(o), Some(n)) => (o, n),
                            (Some(o), None) => {
                                // Any value is accepted now: wider, never narrower.
                                if d.received {
                                    push(
                                        c.line_after,
                                        &format!("{} unrestricted", c.key),
                                        Severity::Low,
                                        format!(
                                            "API enum `{}` is no longer limited to {} in responses: clients that match every value need a default case",
                                            c.key,
                                            list(o.iter().collect())
                                        ),
                                        change_evidence(c),
                                    );
                                }
                                continue;
                            }
                            _ => continue,
                        };
                        let lost: Vec<&String> = old.difference(&new).collect();
                        if !lost.is_empty() && d.sent {
                            push(
                                c.line_after,
                                &c.key,
                                Severity::High,
                                format!(
                                    "API enum `{}` no longer accepts {}: clients sending them get 400",
                                    c.key,
                                    list(lost)
                                ),
                                change_evidence(c),
                            );
                        } else if !lost.is_empty() && d.received {
                            push(
                                c.line_after,
                                &c.key,
                                Severity::Low,
                                format!(
                                    "API enum `{}` no longer returns {}: code matching on them keeps a dead case",
                                    c.key,
                                    list(lost)
                                ),
                                change_evidence(c),
                            );
                        }
                        let gained: Vec<&String> = new.difference(&old).collect();
                        if !gained.is_empty() && d.received {
                            push(
                                c.line_after,
                                &format!("{} gained", c.key),
                                Severity::Low,
                                format!(
                                    "API enum `{}` gained {} in responses: clients that match every value need a new case",
                                    c.key,
                                    list(gained)
                                ),
                                change_evidence(c),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// SQL schema changes

pub struct Migrations;

impl Detector for Migrations {
    fn id(&self) -> &'static str {
        "builtin:breaking/migration"
    }

    fn rules(&self) -> &'static [RuleInfo] {
        &[RuleInfo {
            id: "builtin:breaking/migration",
            category: Category::Breaking,
            severity: Severity::High,
            summary: "A SQL migration drops or rewrites something running code still reads, or changes a column in a way existing rows or queries break on.",
        }]
    }

    fn detect(&self, cx: &Context) -> Vec<Finding> {
        let mut out = Vec::new();
        // Tables and columns defined somewhere in the new version: one that leaves a file but
        // is defined in another (a migration renamed or squashed) did not go anywhere.
        let defined: BTreeSet<(FactKind, &str)> = cx
            .diff
            .files
            .iter()
            .flat_map(|f| f.added.iter())
            .filter(|f| matches!(f.kind, FactKind::Table | FactKind::Column))
            .map(|f| (f.kind, f.key.as_str()))
            .collect();
        for file in &cx.diff.files {
            for f in file.added.iter().filter(|f| f.kind == FactKind::Migration) {
                let (op, target) = f.key.split_once(' ').unwrap_or((&f.key, ""));
                let target = target.split('#').next().unwrap_or(target);
                // Whole tokens, so a column called `is_default` is not a DEFAULT clause.
                let words: Vec<String> = f
                    .value
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .filter(|w| !w.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect();
                let not_null = words.windows(2).any(|w| w[0] == "not" && w[1] == "null");
                let has_default = words.iter().any(|w| w == "default");
                let verdict = match op {
                    "drop_table" => Some((
                        Severity::High,
                        format!(
                            "drops table `{target}`: its data is gone, and code querying it breaks"
                        ),
                    )),
                    "drop_column" => Some((
                        Severity::High,
                        format!(
                            "drops column `{target}`: its data is gone, and queries naming it break"
                        ),
                    )),
                    "rename_column" | "rename_object" => Some((
                        Severity::High,
                        format!(
                            "renames `{target}`: code using the old name breaks, including any instance still running the previous release"
                        ),
                    )),
                    "add_column" if not_null && !has_default => Some((
                        Severity::High,
                        format!(
                            "adds `{target}` as NOT NULL with no DEFAULT: fails on a table that has rows, and older code inserting rows without it breaks"
                        ),
                    )),
                    "alter_column" => Some((
                        Severity::Medium,
                        format!(
                            "alters column `{target}`: check the new type or nullability against existing rows and the code writing them"
                        ),
                    )),
                    "drop_index" => Some((
                        Severity::Low,
                        format!("drops index `{target}`: queries that relied on it may slow down"),
                    )),
                    _ => None,
                };
                if let Some((severity, why)) = verdict {
                    out.push(Finding::new(
                        self.id(),
                        Category::Breaking,
                        severity,
                        Location::new(&file.path, f.line),
                        &f.key,
                        format!("This migration {why}"),
                        addition_evidence(f),
                    ));
                }
            }
            for f in &file.removed {
                if !matches!(f.kind, FactKind::Table | FactKind::Column)
                    || defined.contains(&(f.kind, f.key.as_str()))
                {
                    continue;
                }
                let what = if f.kind == FactKind::Table {
                    "Table"
                } else {
                    "Column"
                };
                // A deleted file only stops declaring the table; dropping it takes a migration.
                let (severity, why) = if file.status == crate::FileStatus::Deleted {
                    (
                        Severity::Low,
                        format!(
                            "{what} `{}` is no longer declared anywhere in this change ({} was deleted): check whether it should still exist",
                            f.key, file.path
                        ),
                    )
                } else {
                    (
                        Severity::High,
                        format!(
                            "{what} `{}` was removed from the schema: code using it breaks",
                            f.key
                        ),
                    )
                };
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    severity,
                    Location::new(&file.path, f.line),
                    &f.key,
                    why,
                    removal_evidence(f),
                ));
            }
            for c in file.changed.iter().filter(|c| c.kind == FactKind::Column) {
                out.push(Finding::new(
                    self.id(),
                    Category::Breaking,
                    Severity::Medium,
                    Location::new(&file.path, c.line_after),
                    &c.key,
                    format!(
                        "Column `{}` changed from `{}` to `{}`: check existing rows and the code writing them",
                        c.key, c.before, c.after
                    ),
                    change_evidence(c),
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FactDiff, Package, Repo, facts, review_in, review_with};

    /// Reviews one file's change, with its new version available as the head.
    fn run(path: &str, before: &str, after: &str, d: &dyn Detector) -> Vec<Finding> {
        let a = facts(path, before.as_bytes());
        let b = facts(path, after.as_bytes());
        let heads = [b.clone()];
        let repo = Repo {
            heads: &heads,
            packages: &[],
        };
        review_in(FactDiff::new([(Some(&a), Some(&b))]), repo, &[d]).findings
    }

    fn summary(f: &[Finding]) -> Vec<(Severity, String)> {
        f.iter().map(|f| (f.severity, f.message.clone())).collect()
    }

    // ---- Rust

    #[test]
    fn a_new_parameter_breaks_every_caller() {
        let f = run(
            "src/lib.rs",
            "pub fn plan(w: u32) -> u32 { w }",
            "pub fn plan(w: u32, strict: bool) -> u32 { w }",
            &PublicApi,
        );
        assert_eq!(
            summary(&f),
            [(
                Severity::High,
                "`crate::plan` now takes `strict: bool`: every caller outside this crate must change".into()
            )]
        );
        assert!(matches!(f[0].evidence[0], Evidence::FactChange { .. }));
    }

    #[test]
    fn return_types_and_removals() {
        let f = run(
            "src/lib.rs",
            "pub fn a() -> u32 { 1 }\npub fn gone() {}",
            "pub fn a() -> u64 { 1 }",
            &PublicApi,
        );
        let s = summary(&f);
        assert_eq!(s.len(), 2);
        assert!(
            s.iter()
                .any(|(sev, m)| *sev == Severity::High
                    && m.contains("returns `u64` instead of `u32`"))
        );
        assert!(
            s.iter()
                .any(|(sev, m)| *sev == Severity::High && m.contains("`crate::gone` was removed"))
        );
    }

    #[test]
    fn struct_fields_and_non_exhaustive() {
        let gained = run(
            "src/lib.rs",
            "pub struct S { pub a: u32 }",
            "pub struct S { pub a: u32, pub b: u8 }",
            &PublicApi,
        );
        assert_eq!(gained[0].severity, Severity::Medium);
        assert!(
            gained[0]
                .message
                .contains("gained public field `pub b: u8`"),
            "{}",
            gained[0].message
        );

        let fine = run(
            "src/lib.rs",
            "#[non_exhaustive]\npub struct S { pub a: u32 }",
            "#[non_exhaustive]\npub struct S { pub a: u32, pub b: u8 }",
            &PublicApi,
        );
        assert!(fine.is_empty(), "{:?}", summary(&fine));

        let lost = run(
            "src/lib.rs",
            "pub struct S { pub a: u32, pub b: u8 }",
            "pub struct S { pub a: u32 }",
            &PublicApi,
        );
        assert_eq!(lost[0].severity, Severity::High);

        // The first private field stops code outside building it with a literal.
        let first_private = run(
            "src/lib.rs",
            "pub struct S { pub a: u32 }",
            "pub struct S { pub a: u32, b: u8 }",
            &PublicApi,
        );
        assert_eq!(first_private[0].severity, Severity::Medium);
        assert!(first_private[0].message.contains("gained a private field"));
        // Once there is one, more private fields change nothing callers see.
        let another = run(
            "src/lib.rs",
            "pub struct S { pub a: u32, b: u8 }",
            "pub struct S { pub a: u32, b: u8, c: u8 }",
            &PublicApi,
        );
        assert!(another.is_empty(), "{:?}", summary(&another));
        // Generics changing are named as that, not as attributes.
        let generic = run(
            "src/lib.rs",
            "pub struct S<T> { pub a: T }",
            "pub struct S<T, U> { pub a: T }",
            &PublicApi,
        );
        assert!(
            generic[0].message.contains("changed its generics"),
            "{}",
            generic[0].message
        );
    }

    #[test]
    fn renames_and_qualifiers_break_no_caller() {
        let renamed = run(
            "src/lib.rs",
            "pub fn f(w: u32) {}",
            "pub fn f(width: u32) {}",
            &PublicApi,
        );
        assert!(renamed.is_empty(), "{:?}", summary(&renamed));
        let made_const = run(
            "src/lib.rs",
            "pub fn f(w: u32) {}",
            "pub const fn f(w: u32) {}",
            &PublicApi,
        );
        assert!(made_const.is_empty(), "{:?}", summary(&made_const));
        let made_async = run(
            "src/lib.rs",
            "pub fn f(w: u32) {}",
            "pub async fn f(w: u32) {}",
            &PublicApi,
        );
        assert!(
            made_async[0].message.contains("now `async`"),
            "{:?}",
            summary(&made_async)
        );
        let ts_renamed = run(
            "web/a.ts",
            "export function f(a: string): void {}",
            "export function f(name?: string): void {}",
            &PublicApi,
        );
        assert!(ts_renamed.is_empty(), "{:?}", summary(&ts_renamed));
        // A required callback is required, whatever its `=>` looks like.
        let callback = run(
            "web/a.ts",
            "export function f(a: string): void {}",
            "export function f(a: string, cb: () => void): void {}",
            &PublicApi,
        );
        assert_eq!(
            callback[0].severity,
            Severity::High,
            "{:?}",
            summary(&callback)
        );
        // A default value really is optional.
        let defaulted = run(
            "web/a.ts",
            "export function f(a: string): void {}",
            "export function f(a: string, n: number = 1): void {}",
            &PublicApi,
        );
        assert!(defaulted.is_empty(), "{:?}", summary(&defaulted));
    }

    #[test]
    fn params_parse() {
        let p = Param::parse("cb: (x: number) => void");
        assert_eq!(
            (p.name.as_str(), p.ty.as_str(), p.optional),
            ("cb", "(x: number) => void", false)
        );
        let p = Param::parse("n: number = 1");
        assert_eq!(
            (p.name.as_str(), p.ty.as_str(), p.optional),
            ("n", "number", true)
        );
        let p = Param::parse("...rest: string[]");
        assert!(p.optional && p.name == "rest");
        let p = Param::parse("path: std::path::PathBuf");
        assert_eq!(p.ty, "std::path::PathBuf");
        let p = Param::parse("&mut self");
        assert_eq!(p.ty, "&mut self");
    }

    #[test]
    fn enums_and_the_wire() {
        let f = run(
            "src/lib.rs",
            "#[derive(Serialize, Deserialize)]\npub enum Event { Push, Merge }",
            "#[derive(Serialize, Deserialize)]\npub enum Event { Push, Merge, Revert }",
            &PublicApi,
        );
        assert_eq!(f[0].severity, Severity::Medium);
        assert!(f[0].message.contains("exhaustive `match`"));
        assert!(f[0].message.contains("serialized"), "{}", f[0].message);

        let renamed = run(
            "src/lib.rs",
            "#[derive(Serialize)]\npub struct E { pub id: u32 }",
            "#[derive(Serialize)]\n#[serde(rename_all = \"camelCase\")]\npub struct E { pub id: u32 }",
            &PublicApi,
        );
        assert_eq!(renamed[0].severity, Severity::Medium);
        assert!(
            renamed[0].message.contains("wire format"),
            "{}",
            renamed[0].message
        );
    }

    #[test]
    fn a_move_is_named_as_one() {
        let a1 = facts("src/a.rs", b"pub fn helper(x: u8) {}");
        let a2 = facts("src/a.rs", b"");
        let b2 = facts("src/b.rs", b"pub fn helper(x: u8) {}");
        let f = review_with(
            FactDiff::new([(Some(&a1), Some(&a2)), (None, Some(&b2))]),
            &[&PublicApi],
        )
        .findings;
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].severity, Severity::Medium);
        assert!(
            f[0].message.contains("moved to `crate::b::helper`"),
            "{}",
            f[0].message
        );
    }

    // ---- TypeScript

    #[test]
    fn optional_parameters_break_nothing() {
        let f = run(
            "web/api.ts",
            "export function get(id: string): Promise<Run> { return x; }",
            "export function get(id: string, full?: boolean): Promise<Run> { return x; }",
            &PublicApi,
        );
        assert!(f.is_empty(), "{:?}", summary(&f));
        let required = run(
            "web/api.ts",
            "export function get(id: string): Promise<Run> { return x; }",
            "export function get(id: string, full: boolean): Promise<Run> { return x; }",
            &PublicApi,
        );
        assert_eq!(required[0].severity, Severity::High);
        assert!(required[0].message.contains("every call site must change"));
    }

    #[test]
    fn interfaces_gain_optional_members_safely() {
        let ok = run(
            "web/t.ts",
            "export interface Run { id: string; state: string }",
            "export interface Run { id: string; state: string; note?: string }",
            &PublicApi,
        );
        assert!(ok.is_empty(), "{:?}", summary(&ok));
        let lost = run(
            "web/t.ts",
            "export interface Run { id: string; state: string }",
            "export interface Run { id: string }",
            &PublicApi,
        );
        assert_eq!(lost[0].severity, Severity::High);
        assert!(
            lost[0].message.contains("`state: string`"),
            "{}",
            lost[0].message
        );
    }

    // ---- OpenAPI

    const DOC: &str = r##"{"openapi":"3.1.0","paths":{"/runs/{id}":{"get":{"parameters":[{"name":"id","in":"path","required":true}],"responses":{"200":{"content":{"application/json":{"schema":{"$ref":"#/components/schemas/Run"}}}}}}},"/runs":{"post":{"responses":{"201":{}}}}},"components":{"schemas":{"State":{"type":"string","enum":["queued","running","done"]},"Run":{"type":"object","required":["id"],"properties":{"id":{"type":"string"},"note":{"type":"string"},"state":{"$ref":"#/components/schemas/State"}}}}}}"##;

    #[test]
    fn routes() {
        let removed = DOC.replace(r#","/runs":{"post":{"responses":{"201":{}}}}"#, "");
        assert_ne!(removed, DOC);
        let f = run("openapi.json", DOC, &removed, &Routes);
        assert_eq!(
            summary(&f),
            [(
                Severity::High,
                "`POST /runs` was removed: clients calling it now get an error".into()
            )]
        );

        let stricter = DOC.replace(
            r#"[{"name":"id","in":"path","required":true}]"#,
            r#"[{"name":"id","in":"path","required":true},{"name":"org","in":"query","required":true}]"#,
        );
        let f = run("openapi.json", DOC, &stricter, &Routes);
        assert_eq!(f[0].severity, Severity::High);
        assert!(f[0].message.contains("now requires query parameter `org`"));

        let retyped = DOC.replace(
            r##""$ref":"#/components/schemas/Run""##,
            r##""$ref":"#/components/schemas/State""##,
        );
        let f = run("openapi.json", DOC, &retyped, &Routes);
        assert!(
            f[0].message
                .contains("answers 200 with `State` instead of `Run`"),
            "{}",
            f[0].message
        );
    }

    #[test]
    fn fields_and_enums() {
        let f = run(
            "openapi.json",
            DOC,
            &DOC.replace(r#","note":{"type":"string"}"#, ""),
            &ApiFields,
        );
        assert_eq!(f[0].severity, Severity::High);
        assert!(f[0].message.contains("`Run.note` was removed"));

        let retyped = DOC.replace(r#""id":{"type":"string"}"#, r#""id":{"type":"integer"}"#);
        let f = run("openapi.json", DOC, &retyped, &ApiFields);
        assert!(f[0].message.contains("changed type"), "{}", f[0].message);

        let optional = DOC.replace(r#""required":["id"]"#, r#""required":[]"#);
        let f = run("openapi.json", DOC, &optional, &ApiFields);
        assert_eq!(f[0].severity, Severity::Medium);
        assert!(f[0].message.contains("no longer always in responses"));

        let nullable = DOC.replace(
            r#""id":{"type":"string"}"#,
            r#""id":{"type":["string","null"]}"#,
        );
        let f = run("openapi.json", DOC, &nullable, &ApiFields);
        assert!(
            f[0].message.contains("can now be null in responses"),
            "{}",
            f[0].message
        );

        // State only travels in responses (through Run): losing a value there breaks nobody.
        let lost = DOC.replace(r#""queued","running","done""#, r#""queued","done""#);
        let f = run("openapi.json", DOC, &lost, &ApiFields);
        assert_eq!(f[0].severity, Severity::Low);
        assert!(
            f[0].message.contains("no longer returns \"running\""),
            "{}",
            f[0].message
        );

        // Dropping the enum widens it: never High.
        let open = DOC.replace(r#","enum":["queued","running","done"]"#, "");
        let f = run("openapi.json", DOC, &open, &ApiFields);
        assert_eq!(f[0].severity, Severity::Low, "{:?}", summary(&f));
        assert!(
            f[0].message.contains("no longer limited"),
            "{}",
            f[0].message
        );

        // Prose changes nothing.
        let reworded = DOC.replace(
            r#""type":"object","#,
            r#""type":"object","description":"A run.","#,
        );
        assert!(run("openapi.json", DOC, &reworded, &ApiFields).is_empty());
    }

    /// A schema clients send: what breaks is the other way round from a response.
    const REQ: &str = r##"{"openapi":"3.1.0","paths":{"/runs":{"post":{"requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/NewRun"}}}},"responses":{"201":{}}}}},"components":{"schemas":{"NewRun":{"type":"object","required":["name"],"properties":{"name":{"type":"string"},"note":{"type":"string"}}}}}}"##;

    #[test]
    fn request_schemas() {
        // Removing a field clients send breaks nothing much.
        let f = run(
            "openapi.json",
            REQ,
            &REQ.replace(r#","note":{"type":"string"}"#, ""),
            &ApiFields,
        );
        assert_eq!(summary(&f)[0].0, Severity::Low);
        // Making one required breaks clients that don't send it.
        let f = run(
            "openapi.json",
            REQ,
            &REQ.replace(r#""required":["name"]"#, r#""required":["name","note"]"#),
            &ApiFields,
        );
        assert_eq!(f[0].severity, Severity::High);
        assert!(
            f[0].message.contains("now required in requests"),
            "{}",
            f[0].message
        );
        // A new required field too; a new optional one is fine.
        let added = REQ.replace(
            r#""note":{"type":"string"}"#,
            r#""note":{"type":"string"},"org":{"type":"string"}"#,
        );
        assert!(run("openapi.json", REQ, &added, &ApiFields).is_empty());
        let added_required =
            added.replace(r#""required":["name"]"#, r#""required":["name","org"]"#);
        let f = run("openapi.json", REQ, &added_required, &ApiFields);
        assert!(
            f[0].message.contains("new and required in a request"),
            "{}",
            f[0].message
        );
        // Accepting null in a request breaks nobody.
        let nullable = REQ.replace(
            r#""note":{"type":"string"}"#,
            r#""note":{"type":["string","null"]}"#,
        );
        assert!(run("openapi.json", REQ, &nullable, &ApiFields).is_empty());
    }

    #[test]
    fn a_schema_no_route_reaches_directly_is_still_checked() {
        // The route names a shared response, not the schema: its direction is unknown, and
        // unknown is treated as both.
        let doc = r##"{"openapi":"3.1.0","paths":{"/x":{"get":{"responses":{"200":{"$ref":"#/components/responses/Shared"}}}}},"components":{"schemas":{"Item":{"type":"object","properties":{"id":{"type":"string"},"note":{"type":"string"}}}}}}"##;
        let f = run(
            "openapi.json",
            doc,
            &doc.replace(r#","note":{"type":"string"}"#, ""),
            &ApiFields,
        );
        assert_eq!(f.len(), 1, "{:?}", summary(&f));
        assert_eq!(f[0].severity, Severity::High);
        assert_eq!(field_schema("v1.Item.note"), "v1.Item");
    }

    #[test]
    fn internal_packages_are_info() {
        let a = facts("crates/core/src/lib.rs", b"pub fn plan(w: u32) {}");
        let b = facts("crates/core/src/lib.rs", b"pub fn plan(w: u64) {}");
        let packages = [Package {
            root: "crates/core".into(),
            name: "core".into(),
            internal: true,
        }];
        let repo = Repo {
            heads: &[],
            packages: &packages,
        };
        let f = review_in(FactDiff::new([(Some(&a), Some(&b))]), repo, &[&PublicApi]).findings;
        assert_eq!(f[0].severity, Severity::Info);
        assert!(
            f[0].message.contains("core is internal"),
            "{}",
            f[0].message
        );
        // Published (or unknown): as it was.
        let f = review_with(FactDiff::new([(Some(&a), Some(&b))]), &[&PublicApi]).findings;
        assert_eq!(f[0].severity, Severity::High);
    }

    // ---- SQL

    #[test]
    fn each_alter_operation_is_judged_alone() {
        let f = run(
            "migrations/0003.sql",
            "",
            "ALTER TABLE t ADD COLUMN a INT NOT NULL DEFAULT 0, ADD COLUMN b INT NOT NULL;\nALTER TABLE t ADD COLUMN is_default BOOLEAN NOT NULL;\nALTER TABLE u ADD COLUMN x TEXT;",
            &Migrations,
        );
        let s = summary(&f);
        let flagged = |col: &str| {
            s.iter()
                .any(|(_, m)| m.contains(&format!("`{col}` as NOT NULL")))
        };
        assert!(!flagged("t.a"), "a has a DEFAULT: {s:?}");
        assert!(flagged("t.b"), "{s:?}");
        assert!(
            flagged("t.is_default"),
            "a column named is_default is not a DEFAULT: {s:?}"
        );
        assert!(!flagged("u.x"), "{s:?}");
    }

    #[test]
    fn a_renamed_migration_file_drops_nothing() {
        let create = "CREATE TABLE runs (id TEXT, note TEXT);";
        let old = facts("migrations/0005_runs.sql", create.as_bytes());
        let new = facts("migrations/0002_runs.sql", create.as_bytes());
        let f = review_with(
            FactDiff::new([(Some(&old), None), (None, Some(&new))]),
            &[&Migrations],
        )
        .findings;
        assert!(f.is_empty(), "{:?}", summary(&f));
        // Deleted with nothing re-declaring it: worth a look, not an alarm.
        let f = review_with(FactDiff::new([(Some(&old), None)]), &[&Migrations]).findings;
        assert!(
            f.iter().all(|x| x.severity == Severity::Low),
            "{:?}",
            summary(&f)
        );
    }

    #[test]
    fn migrations() {
        let f = run(
            "migrations/0002.sql",
            "",
            "ALTER TABLE runs DROP COLUMN note;\nALTER TABLE runs ADD COLUMN org TEXT NOT NULL;\nALTER TABLE runs ADD COLUMN tag TEXT NOT NULL DEFAULT 'x';\nALTER TABLE runs RENAME COLUMN a TO b;\nDROP TABLE old;",
            &Migrations,
        );
        let s = summary(&f);
        let has = |needle: &str| {
            s.iter()
                .any(|(sev, m)| *sev == Severity::High && m.contains(needle))
        };
        assert!(has("drops column `runs.note`"), "{s:?}");
        assert!(has("adds `runs.org` as NOT NULL with no DEFAULT"), "{s:?}");
        assert!(has("renames `runs.a`"), "{s:?}");
        assert!(has("drops table `old`"), "{s:?}");
        assert!(
            !s.iter().any(|(_, m)| m.contains("runs.tag")),
            "a DEFAULT makes it safe: {s:?}"
        );

        let f = run(
            "schema.sql",
            "CREATE TABLE runs (id TEXT, note TEXT);",
            "CREATE TABLE runs (id INTEGER);",
            &Migrations,
        );
        let s = summary(&f);
        assert!(
            s.iter()
                .any(|(sev, m)| *sev == Severity::High
                    && m.contains("Column `runs.note` was removed")),
            "{s:?}"
        );
        assert!(
            s.iter()
                .any(|(sev, m)| *sev == Severity::Medium && m.contains("Column `runs.id` changed")),
            "{s:?}"
        );
    }
}
