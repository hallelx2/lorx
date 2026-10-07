//! Rust: items with their signatures, what is `pub`, imports, calls and complexity per
//! function, and SQL in string literals. Keys are module paths (`lorx_actions::plan::plan`),
//! worked out from the file's place under `src/`.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{
    BodyStats, Extracted, LanguagePack, canonical, fact, field_text, has_placeholder,
    inline_format_names, line, looks_like_sql, parse, query_facts, text,
};
use crate::fact::{Fact, FactKind};

pub struct Rust;

impl LanguagePack for Rust {
    fn name(&self) -> &'static str {
        "rust"
    }

    fn handles(&self, path: &str) -> bool {
        path.ends_with(".rs")
    }

    fn extract(&self, path: &str, source: &str) -> Extracted {
        let Some(tree) = parse(tree_sitter_rust::LANGUAGE.into(), source) else {
            return Extracted {
                facts: Vec::new(),
                partial: true,
            };
        };
        let root = tree.root_node();
        let mut walk = Walk {
            source,
            facts: Vec::new(),
            owners: HashMap::new(),
        };
        walk.items(root, &module_path(path), true);
        walk.queries(root);
        Extracted {
            facts: walk.facts,
            partial: root.has_error(),
        }
    }
}

/// The module a file defines: `crates/lorx-actions/src/plan.rs` is `lorx_actions::plan`,
/// `src/lib.rs` and `src/main.rs` are the crate root, `x/mod.rs` is `x`.
pub fn module_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let (krate, rest) = match path.rfind("/src/") {
        Some(i) => (
            path[..i].rsplit('/').next().unwrap_or("crate"),
            &path[i + 5..],
        ),
        None => match path.strip_prefix("src/") {
            Some(rest) => ("crate", rest),
            None => ("crate", path.as_str()),
        },
    };
    let mut segments = vec![krate.replace('-', "_")];
    let rest = rest.strip_suffix(".rs").unwrap_or(rest);
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if last && (*part == "mod" || (i == 0 && (*part == "lib" || *part == "main"))) {
            continue;
        }
        segments.push(part.replace('-', "_"));
    }
    segments.join("::")
}

/// Kinds that start a new item: body scans stop at them.
const ITEMS: &[&str] = &[
    "function_item",
    "impl_item",
    "trait_item",
    "mod_item",
    "struct_item",
    "enum_item",
    "union_item",
    "macro_definition",
];

struct Walk<'s> {
    source: &'s str,
    facts: Vec<Fact>,
    /// Function, const and static nodes by id, with their keys, so a SQL string can be put
    /// down to the item it is in.
    owners: HashMap<usize, String>,
}

impl Walk<'_> {
    fn items(&mut self, container: Node, prefix: &str, public: bool) {
        let mut cursor = container.walk();
        let children: Vec<Node> = container.named_children(&mut cursor).collect();
        // Types declared here, and whether they are reachable: an inherent `pub fn` on a
        // private type is not public API.
        let types: HashMap<String, bool> = children
            .iter()
            .filter(|i| {
                matches!(
                    i.kind(),
                    "struct_item" | "enum_item" | "union_item" | "type_item" | "trait_item"
                )
            })
            .filter_map(|i| {
                field_text(*i, "name", self.source)
                    .map(|n| (n.to_string(), public && is_pub(*i, self.source)))
            })
            .collect();
        for item in children {
            let name = field_text(item, "name", self.source).map(str::to_string);
            let key = |n: &str| format!("{prefix}::{n}");
            let exported = public && is_pub(item, self.source);
            match item.kind() {
                "function_item" | "function_signature_item" => {
                    if let Some(n) = name {
                        self.function(item, &key(&n), exported);
                    }
                }
                "struct_item" | "union_item" => {
                    let Some(n) = name else { continue };
                    let k = key(&n);
                    let attrs = attributes(item, self.source);
                    let whole = canonical(item, self.source, &|_| false, false);
                    self.symbol(item, &k, format!("{attrs}{whole}"));
                    if exported {
                        let src = self.source;
                        // Callers see the public fields only, and whether there are others:
                        // that decides whether they can build it with a struct literal, so it
                        // is written `..`, as in a pattern.
                        let private = |f: Node| f.kind() == "field_declaration" && !is_pub(f, src);
                        let mut shape = canonical(item, src, &private, false);
                        let mut c = item.walk();
                        let hidden = item
                            .child_by_field_name("body")
                            .is_some_and(|b| b.named_children(&mut c).any(private));
                        if hidden {
                            if let Some(s) = shape.strip_suffix("{}") {
                                shape = format!("{s}{{ .. }}");
                            } else if let Some(s) = shape.strip_suffix(" }") {
                                shape = format!("{s}, .. }}");
                            }
                        }
                        self.public(item, &k, format!("{attrs}{shape}"));
                    }
                }
                "enum_item" | "type_item" | "const_item" | "static_item" | "macro_definition" => {
                    let Some(n) = name else { continue };
                    let k = key(&n);
                    let attrs = if item.kind() == "enum_item" {
                        attributes(item, self.source)
                    } else {
                        String::new()
                    };
                    let value =
                        format!("{attrs}{}", canonical(item, self.source, &|_| false, false));
                    if matches!(item.kind(), "const_item" | "static_item") {
                        self.owners.insert(item.id(), k.clone());
                        // `const API_KEY: &str = "..."` with a real-looking value.
                        use crate::lang::flow::{
                            Sensitivity, looks_like_real_value, secret_kind, sensitivity,
                        };
                        if let Some(v) = item.child_by_field_name("value")
                            && matches!(v.kind(), "string_literal" | "raw_string_literal")
                        {
                            let literal = string_content(text(v, self.source));
                            if secret_kind(literal).is_none()
                                && sensitivity(&n) == Some(Sensitivity::Secret)
                                && looks_like_real_value(literal)
                            {
                                let fp = crate::lang::flow::fingerprint(literal);
                                self.facts.push(fact(
                                    FactKind::Secret,
                                    format!("{k} -> hardcoded {n} {fp}"),
                                    fp,
                                    line(v),
                                ));
                            }
                        }
                    }
                    if exported {
                        self.public(item, &k, value.clone());
                    }
                    self.symbol(item, &k, value);
                }
                "trait_item" => {
                    let Some(n) = name else { continue };
                    let k = key(&n);
                    let body = item.child_by_field_name("body");
                    let header = canonical(item, self.source, &|x| Some(x) == body, false);
                    if exported {
                        self.public(item, &k, header.clone());
                    }
                    self.symbol(item, &k, header);
                    if let Some(body) = body {
                        let mut c = body.walk();
                        let members: Vec<Node> = body.named_children(&mut c).collect();
                        for m in members {
                            if let Some(mn) = field_text(m, "name", self.source)
                                && matches!(m.kind(), "function_item" | "function_signature_item")
                            {
                                self.function(m, &format!("{k}::{mn}"), exported);
                            }
                        }
                    }
                }
                "impl_item" => {
                    // A type declared in this module is as public as it is; one declared
                    // elsewhere cannot be judged from this file, so its methods count.
                    let reachable = item
                        .child_by_field_name("type")
                        .map(|t| base_name(text(t, self.source)))
                        .and_then(|n| types.get(n).copied())
                        .unwrap_or(public);
                    self.implementation(item, prefix, reachable);
                }
                "mod_item" => {
                    let (Some(n), Some(body)) = (name, item.child_by_field_name("body")) else {
                        continue;
                    };
                    self.items(body, &key(&n), exported);
                }
                "use_declaration" => {
                    let Some(arg) = item.child_by_field_name("argument") else {
                        continue;
                    };
                    let path = canonical(arg, self.source, &|_| false, false);
                    if exported {
                        self.public(item, &format!("{prefix}::use {path}"), path.clone());
                    }
                    // The module it is in: a `use` in `mod tests` is that module's alone.
                    self.facts
                        .push(fact(FactKind::Import, path, prefix, line(item)));
                }
                _ => {}
            }
        }
    }

    fn implementation(&mut self, item: Node, prefix: &str, public: bool) {
        let src = self.source;
        let Some(ty) = item.child_by_field_name("type") else {
            return;
        };
        let ty = canonical(ty, src, &|_| false, false);
        let tr = item
            .child_by_field_name("trait")
            .map(|t| canonical(t, src, &|_| false, false));
        let base = match &tr {
            Some(t) => {
                let k = format!("{prefix}::impl {t} for {ty}");
                self.facts.push(fact(FactKind::Symbol, k, "", line(item)));
                format!("{prefix}::<{ty} as {t}>")
            }
            None => format!("{prefix}::{ty}"),
        };
        let Some(body) = item.child_by_field_name("body") else {
            return;
        };
        let mut c = body.walk();
        let members: Vec<Node> = body.named_children(&mut c).collect();
        for m in members {
            let Some(n) = field_text(m, "name", src) else {
                continue;
            };
            let k = format!("{base}::{n}");
            // A trait impl's methods are reached through the trait; an inherent method is
            // public when it says so.
            let exported = public && tr.is_none() && is_pub(m, src);
            match m.kind() {
                "function_item" => self.function(m, &k, exported),
                "const_item" | "type_item" => {
                    let value = canonical(m, src, &|_| false, false);
                    if exported {
                        self.public(m, &k, value.clone());
                    }
                    self.symbol(m, &k, value);
                }
                _ => {}
            }
        }
    }

    fn function(&mut self, item: Node, key: &str, exported: bool) {
        let body = item.child_by_field_name("body");
        let signature = canonical(item, self.source, &|n| Some(n) == body, false);
        if exported {
            self.public(item, key, signature.clone());
        }
        self.symbol(item, key, signature);
        for attr in attribute_texts(item, self.source) {
            let compact: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
            if let Some(op) = utoipa_operation(&compact, key) {
                self.facts.push(fact(
                    FactKind::Handler,
                    format!("{key} -> {}", op.0),
                    op.1,
                    line(item),
                ));
            } else if is_test_attribute(&compact) {
                self.facts.push(fact(FactKind::Test, key, "", line(item)));
            }
        }
        self.owners.insert(item.id(), key.to_string());
        if let Some(body) = body {
            let mut stats = BodyStats::new(key);
            self.scan(body, &mut stats);
            stats.facts(key, line(item), &mut self.facts);
        }
    }

    fn scan(&self, node: Node, stats: &mut BodyStats) {
        match node.kind() {
            "for_expression" => {
                stats.decisions += 1;
                // The iterator is evaluated once; the body once per item.
                let value = node.child_by_field_name("value");
                if let Some(v) = value {
                    self.scan(v, stats);
                }
                let over = value
                    .map(|v| iterated(&canonical(v, self.source, &|_| false, false)))
                    .unwrap_or_default();
                stats.enter_loop(
                    &over,
                    line(node),
                    crate::lang::line_text(self.source, line(node)),
                );
                if let Some(b) = node.child_by_field_name("body") {
                    self.scan(b, stats);
                }
                stats.leave_loop();
                return;
            }
            "while_expression" | "loop_expression" => {
                stats.decisions += 1;
                stats.enter_loop("", line(node), "");
                let mut c = node.walk();
                for child in node.children(&mut c) {
                    self.scan(child, stats);
                }
                stats.leave_loop();
                return;
            }
            "if_expression" => {
                stats.decisions += 1;
            }
            "let_declaration" => self.hardcoded(node, stats),
            "match_expression" => {
                // A match with n arms adds n - 1 paths.
                if let Some(block) = node.child_by_field_name("body") {
                    let mut c = block.walk();
                    let arms = block
                        .named_children(&mut c)
                        .filter(|a| a.kind() == "match_arm")
                        .count();
                    stats.decisions += u32::try_from(arms.saturating_sub(1)).unwrap_or(u32::MAX);
                }
            }
            "binary_expression" => {
                if matches!(field_text(node, "operator", self.source), Some("&&" | "||")) {
                    stats.decisions += 1;
                }
            }
            "call_expression" => {
                let function = node.child_by_field_name("function");
                if let Some(f) = function
                    && let Some(callee) = self.callee(f)
                {
                    let full = canonical(f, self.source, &|_| false, false);
                    stats.loop_call(&callee, &full, line(node));
                    *stats.calls.entry(callee.clone()).or_default() += 1;
                    // `xs.iter().map(|x| ...)`, `.for_each(...)`: the closure runs per item.
                    let leaf = crate::lang::flow::call_leaf(&callee);
                    // `map`/`filter` loop only over an iterator: `maybe_id.map(...)` on an
                    // `Option` or `Result` runs once.
                    let receiver_text = f
                        .child_by_field_name("value")
                        .map(|r| canonical(r, self.source, &|_| false, false))
                        .unwrap_or_default();
                    let iterator = [
                        ".iter()",
                        ".into_iter()",
                        ".iter_mut()",
                        ".chars()",
                        ".lines()",
                        ".keys()",
                        ".values()",
                        ".bytes()",
                        ".drain(",
                        ".windows(",
                        ".chunks(",
                        ".split(",
                        ".enumerate()",
                        ".zip(",
                    ]
                    .iter()
                    .any(|a| receiver_text.contains(a));
                    let per_item = match leaf.as_str() {
                        "for_each" | "try_for_each" => true,
                        "map" | "filter_map" | "flat_map" | "filter" => iterator,
                        _ => false,
                    };
                    if per_item {
                        self.scan(f, stats);
                        let receiver = iterated(&receiver_text);
                        stats.enter_loop(
                            &receiver,
                            line(node),
                            crate::lang::line_text(self.source, line(node)),
                        );
                        if let Some(args) = node.child_by_field_name("arguments") {
                            self.scan(args, stats);
                        }
                        stats.leave_loop();
                        return;
                    }
                }
            }
            "macro_invocation" => {
                if let Some(m) = node.child_by_field_name("macro") {
                    let name = canonical(m, self.source, &|_| false, false);
                    stats.loop_call(&format!("{name}!"), &name, line(node));
                    *stats.calls.entry(format!("{name}!")).or_default() += 1;
                    self.macro_flow(node, &name, stats);
                }
            }
            k if ITEMS.contains(&k) => return,
            _ => {}
        }
        let mut c = node.walk();
        for child in node.children(&mut c) {
            self.scan(child, stats);
        }
    }

    /// What a macro call does with data: logging or erroring with sensitive values, or
    /// formatting values into SQL or a shell command.
    fn macro_flow(&self, node: Node, name: &str, stats: &mut BodyStats) {
        use crate::lang::flow::{call_leaf, sensitivity};
        let leaf = call_leaf(name);
        let sink = match leaf.as_str() {
            "println" | "eprintln" | "print" | "eprint" | "dbg" | "trace" | "debug" | "info"
            | "warn" | "error" | "log" | "event" => Some("log"),
            "panic" | "bail" | "anyhow" | "ensure" | "expect" | "unreachable" | "todo" => {
                Some("error")
            }
            _ => None,
        };
        let Some(args) = node
            .named_children(&mut node.walk())
            .find(|n| n.kind() == "token_tree")
        else {
            return;
        };
        if let Some(sink) = sink {
            let mut seen = std::collections::BTreeSet::new();
            visit_leaves(args, &mut |leaf_node| {
                let names: Vec<(String, u32)> = match leaf_node.kind() {
                    "identifier" | "field_identifier" => {
                        // `token = %x` names a field; the value is what is logged.
                        let next = leaf_node.next_sibling();
                        let next_text = next.map(|n| text(n, self.source));
                        // `x = ...` names a field; `x(...)` (one token tree) calls a function;
                        // a path segment (`AuthError::MissingApiKey`) or a type names a kind
                        // of thing, not a value.
                        let prev_text = leaf_node.prev_sibling().map(|n| text(n, self.source));
                        let name = text(leaf_node, self.source);
                        if next_text == Some("=")
                            || next_text.is_some_and(|t| t.starts_with('(') || t == "::")
                            || prev_text == Some("::")
                            || crate::lang::flow::is_type_name(name)
                        {
                            return;
                        }
                        // `token.id` logs the id: the field is judged on its own. A method
                        // called on it (`token.as_str()`) still logs the token, unless it only
                        // measures it (`token.len()`).
                        if next_text == Some(".") {
                            let member = next.and_then(|n| n.next_sibling());
                            // In a macro the parentheses are one token tree: `()`, `(x)`.
                            let called = member
                                .and_then(|m| m.next_sibling())
                                .is_some_and(|p| text(p, self.source).starts_with('('));
                            let name = member.map(|m| text(m, self.source)).unwrap_or("");
                            if !called || crate::lang::flow::MEASURES.contains(&name) {
                                return;
                            }
                        }
                        vec![(text(leaf_node, self.source).to_string(), line(leaf_node))]
                    }
                    "string_literal" | "raw_string_literal" => {
                        inline_format_names(text(leaf_node, self.source))
                            .into_iter()
                            .map(|n| (n, line(leaf_node)))
                            .collect()
                    }
                    _ => Vec::new(),
                };
                for (n, at) in names {
                    if let Some(s) = sensitivity(&n)
                        && seen.insert(n.clone())
                    {
                        stats.sink(sink, &format!("{name}!"), &n, s, at, self.source);
                    }
                }
            });
            return;
        }
        if leaf == "format" {
            // The format string is the first string literal.
            let mut first = None;
            visit_leaves(args, &mut |n| {
                if first.is_none() && matches!(n.kind(), "string_literal" | "raw_string_literal") {
                    first = Some(n);
                }
            });
            let Some(lit) = first else { return };
            let template = text(lit, self.source);
            if !has_placeholder(template) {
                return;
            }
            if looks_like_sql(string_content(template)) {
                stats.dynamic(FactKind::DynamicSql, template, line(lit));
            } else if self.in_shell_command(node) {
                stats.dynamic(FactKind::DynamicShell, template, line(lit));
            }
        }
    }

    /// Whether a node is an argument of a `Command::new("sh" | "bash" | "cmd")` chain, or
    /// follows a `"-c"` argument: a command line a shell will parse.
    fn in_shell_command(&self, node: Node) -> bool {
        let mut n = node.parent();
        for _ in 0..8 {
            let Some(p) = n else { return false };
            if p.kind() == "call_expression" {
                let t = canonical(p, self.source, &|_| false, false);
                const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "cmd", "powershell", "pwsh"];
                let shell = SHELLS
                    .iter()
                    .any(|s| t.contains(&format!("Command::new(\"{s}\")")));
                // `-c` on a command built elsewhere (`c.arg("-c")`) is a shell's, unless this
                // chain names another program: `git -c key=value` is not a shell, whether the
                // chain starts at `Command::new("git")` or at a helper like `git::command(..)`.
                let root = t.split('(').next().unwrap_or("").to_ascii_lowercase();
                let root_is_call = t.len() > root.len() && !root.contains('.');
                let shell_word = ["sh", "bash", "shell", "cmd", "zsh", "pwsh", "powershell"]
                    .iter()
                    .any(|w| root.rsplit("::").next().unwrap_or("").contains(w));
                let other_program =
                    (t.contains("Command::new(") && !shell) || (root_is_call && !shell_word);
                let dash_c = t.contains(".arg(\"-c\")") || t.contains(".args([\"-c\"");
                if shell || (dash_c && !other_program) {
                    return true;
                }
            }
            if matches!(
                p.kind(),
                "let_declaration" | "expression_statement" | "block"
            ) {
                return false;
            }
            n = p.parent();
        }
        false
    }

    /// `let api_key = "sk-..."`: a real-looking credential assigned in code.
    fn hardcoded(&self, node: Node, stats: &mut BodyStats) {
        use crate::lang::flow::{Sensitivity, looks_like_real_value, secret_kind, sensitivity};
        let (Some(pattern), Some(value)) = (
            node.child_by_field_name("pattern"),
            node.child_by_field_name("value"),
        ) else {
            return;
        };
        if !matches!(value.kind(), "string_literal" | "raw_string_literal") {
            return;
        }
        let name = text(pattern, self.source).trim_start_matches("mut ").trim();
        let literal = string_content(text(value, self.source));
        // Provider formats are found wherever they are (the string pass); here, values that
        // only their name gives away.
        if secret_kind(literal).is_none()
            && sensitivity(name) == Some(Sensitivity::Secret)
            && looks_like_real_value(literal)
        {
            stats.secret(&format!("hardcoded {name}"), literal, line(value));
        }
    }

    fn callee(&self, f: Node) -> Option<String> {
        match f.kind() {
            "identifier" | "scoped_identifier" | "self" | "field_expression" => {
                let full = canonical(f, self.source, &|_| false, false);
                if full.len() <= 48 && !full.contains('(') {
                    Some(full)
                } else {
                    // A method on a long receiver chain: the method is what matters.
                    field_text(f, "field", self.source)
                        .or_else(|| field_text(f, "name", self.source))
                        .map(|m| format!(".{m}"))
                }
            }
            "generic_function" => f
                .child_by_field_name("function")
                .and_then(|g| self.callee(g)),
            _ => None,
        }
    }

    /// SQL in string literals, each put down to the function, const or static it is in.
    fn queries(&mut self, root: Node) {
        let mut found: Vec<(String, String, u32)> = Vec::new();
        let mut secrets: Vec<Fact> = Vec::new();
        collect_strings(root, self.source, &mut |node, content| {
            let owner = || owner_of(node, &self.owners).unwrap_or_else(|| "<file>".into());
            if looks_like_sql(content) {
                found.push((owner(), content.to_string(), line(node)));
            }
            // A provider's key format, wherever it is: never the secret itself in the fact.
            if let Some(kind) = crate::lang::flow::secret_kind(content) {
                let fp = crate::lang::flow::fingerprint(content);
                secrets.push(fact(
                    FactKind::Secret,
                    format!("{} -> {kind} {fp}", owner()),
                    fp,
                    line(node),
                ));
            }
        });
        self.facts.extend(secrets);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (owner, sql, at) in found {
            let n = counts.entry(owner.clone()).or_default();
            *n += 1;
            query_facts(&owner, *n, &sql, at, &mut self.facts);
        }
    }

    fn symbol(&mut self, item: Node, key: &str, value: String) {
        self.facts
            .push(fact(FactKind::Symbol, key, value, line(item)));
    }

    fn public(&mut self, item: Node, key: &str, value: String) {
        self.facts
            .push(fact(FactKind::PublicApi, key, value, line(item)));
    }
}

/// The collection a loop goes over: `&self.jobs`, `jobs.iter()` and `jobs.into_iter()` are all
/// `jobs` (with its receiver).
fn iterated(expr: &str) -> String {
    let mut e = expr
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();
    // A range: `0..ids.len()` goes over `ids`; `1..` or `0..n` counts (pages, retries).
    if e.contains("..") {
        return e
            .split("..")
            .nth(1)
            .and_then(|end| end.trim_start_matches('=').strip_suffix(".len()"))
            .map(|c| c.trim().trim_start_matches("self.").to_string())
            .unwrap_or_default();
    }
    for suffix in [
        ".iter()",
        ".iter_mut()",
        ".into_iter()",
        ".keys()",
        ".values()",
        ".values_mut()",
        ".chars()",
        ".lines()",
    ] {
        if let Some(s) = e.strip_suffix(suffix) {
            e = s;
        }
    }
    e.trim_start_matches("self.").to_string()
}

/// The contents of a string literal: `"x"`, `r#"x"#` give `x`.
fn string_content(t: &str) -> &str {
    let inner = t
        .trim_start_matches('r')
        .trim_start_matches('#')
        .trim_end_matches('#');
    inner
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(inner)
}

/// Every leaf under `node`, string literals counting as one leaf.
fn visit_leaves<'t>(node: Node<'t>, f: &mut dyn FnMut(Node<'t>)) {
    if node.child_count() == 0 || matches!(node.kind(), "string_literal" | "raw_string_literal") {
        f(node);
        return;
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        visit_leaves(child, f);
    }
}

fn owner_of(node: Node, owners: &HashMap<usize, String>) -> Option<String> {
    let mut n = node.parent();
    while let Some(p) = n {
        if let Some(k) = owners.get(&p.id()) {
            return Some(k.clone());
        }
        n = p.parent();
    }
    None
}

fn collect_strings(node: Node, source: &str, f: &mut dyn FnMut(Node, &str)) {
    match node.kind() {
        "string_literal" | "raw_string_literal" => {
            let t = text(node, source);
            if t.starts_with('b') || t.starts_with("br") {
                return;
            }
            let inner = t
                .trim_start_matches('r')
                .trim_start_matches('#')
                .trim_end_matches('#');
            let inner = inner
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(inner);
            f(node, inner);
        }
        _ => {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                collect_strings(child, source, f);
            }
        }
    }
}

/// The attributes on a type that change what other code or the wire sees: derives (Serialize
/// makes it a wire format), `serde`, `non_exhaustive`, `repr` and `cfg`; each followed by a
/// space, so they prefix the type's text.
fn attributes(item: Node, source: &str) -> String {
    let mut found = Vec::new();
    let mut n = item.prev_named_sibling();
    while let Some(a) = n {
        if crate::lang::is_comment(a) {
            n = a.prev_named_sibling();
            continue;
        }
        if a.kind() != "attribute_item" {
            break;
        }
        let text = canonical(a, source, &|_| false, false);
        let name = text
            .trim_start_matches("#[")
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or("");
        if matches!(name, "derive" | "serde" | "non_exhaustive" | "repr" | "cfg") {
            found.push(text);
        }
        n = a.prev_named_sibling();
    }
    found.reverse();
    found.iter().map(|a| format!("{a} ")).collect()
}

/// The text of each attribute on an item, in source order.
fn attribute_texts(item: Node, source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut n = item.prev_named_sibling();
    while let Some(a) = n {
        if crate::lang::is_comment(a) {
            n = a.prev_named_sibling();
            continue;
        }
        if a.kind() != "attribute_item" {
            break;
        }
        found.push(text(a, source).to_string());
        n = a.prev_named_sibling();
    }
    found.reverse();
    found
}

const HTTP_METHODS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];

/// `#[utoipa::path(get, path = "/x", operation_id = "y", ...)]`, whitespace removed: the
/// operation id (utoipa's default is the function's name) and `GET /x`.
fn utoipa_operation(attr: &str, fn_key: &str) -> Option<(String, String)> {
    let inner = attr
        .strip_prefix("#[utoipa::path(")
        .or_else(|| attr.strip_prefix("#[path("))?
        .strip_suffix(")]")?;
    // The top-level arguments, in any order: commas inside parentheses or quotes don't split.
    let mut args = Vec::new();
    let (mut depth, mut quoted, mut start) = (0i32, false, 0);
    for (at, ch) in inner.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                args.push(&inner[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    args.push(&inner[start..]);
    let method = args.iter().copied().find(|a| HTTP_METHODS.contains(a))?;
    let value = |name: &str| {
        args.iter().find_map(|a| {
            a.strip_prefix(name)?
                .strip_prefix("=\"")?
                .strip_suffix('"')
                .map(str::to_string)
        })
    };
    let path = value("path")?;
    let id = value("operation_id")
        .unwrap_or_else(|| fn_key.rsplit("::").next().unwrap_or(fn_key).to_string());
    Some((id, format!("{} {path}", method.to_ascii_uppercase())))
}

/// `#[test]`, `#[tokio::test]`, `#[tokio::test(flavor = ...)]`, `#[rstest]`.
fn is_test_attribute(attr: &str) -> bool {
    let name = attr
        .trim_start_matches("#[")
        .split(['(', ']'])
        .next()
        .unwrap_or("");
    name == "test" || name.ends_with("::test") || name == "rstest"
}

/// `Foo` from `Foo<T>`, `crate::a::Foo` or `&'a Foo`.
fn base_name(ty: &str) -> &str {
    let ty = ty.split('<').next().unwrap_or(ty);
    let ty = ty.rsplit("::").next().unwrap_or(ty);
    ty.trim_start_matches(|c: char| c == '&' || c == '\'' || c.is_whitespace())
        .split_whitespace()
        .last()
        .unwrap_or(ty)
}

/// Exactly `pub`: `pub(crate)` and friends are not part of the public API.
fn is_pub(item: Node, source: &str) -> bool {
    let mut c = item.walk();
    item.children(&mut c)
        .any(|n| n.kind() == "visibility_modifier" && text(n, source) == "pub")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(path: &str, src: &str) -> Vec<Fact> {
        crate::fact::finish(Rust.extract(path, src).facts)
    }

    fn value(facts: &[Fact], kind: FactKind, key: &str) -> Option<String> {
        facts
            .iter()
            .find(|f| f.kind == kind && f.key == key)
            .map(|f| f.value.clone())
    }

    #[test]
    fn module_paths() {
        assert_eq!(
            module_path("crates/lorx-actions/src/plan.rs"),
            "lorx_actions::plan"
        );
        assert_eq!(
            module_path("crates/lorx-actions/src/lib.rs"),
            "lorx_actions"
        );
        assert_eq!(module_path("crates/bit/src/main.rs"), "bit");
        assert_eq!(
            module_path("crates/lorx-server/src/api/mod.rs"),
            "lorx_server::api"
        );
        assert_eq!(
            module_path("crates/lorx-server/src/api/runs.rs"),
            "lorx_server::api::runs"
        );
        assert_eq!(module_path("src/lib.rs"), "crate");
        assert_eq!(module_path("build.rs"), "crate::build");
    }

    #[test]
    fn signatures_ignore_formatting_and_comments() {
        let a = facts(
            "src/a.rs",
            "pub fn plan(w: &Workflow, t: Trigger) -> Plan { todo!() }",
        );
        let b = facts(
            "src/a.rs",
            "/// Plans.\npub fn plan(\n    w: &Workflow, // the workflow\n    t: Trigger,\n) -> Plan {\n    let x = 1;\n    todo!()\n}",
        );
        assert_eq!(
            value(&a, FactKind::PublicApi, "crate::a::plan").unwrap(),
            "pub fn plan(w: &Workflow, t: Trigger) -> Plan"
        );
        assert_eq!(
            value(&a, FactKind::PublicApi, "crate::a::plan"),
            value(&b, FactKind::PublicApi, "crate::a::plan")
        );
    }

    #[test]
    fn public_means_reachable_pub() {
        let f = facts(
            "src/lib.rs",
            "pub mod a { pub fn x() {} pub(crate) fn y() {} }\nmod b { pub fn z() {} }\npub struct S { pub a: u32, b: u32 }\nimpl S { pub fn new() -> S { S { a: 0, b: 0 } } fn hidden(&self) {} }\nimpl Default for S { fn default() -> S { S::new() } }",
        );
        let public: Vec<_> = f
            .iter()
            .filter(|f| f.kind == FactKind::PublicApi)
            .map(|f| (f.key.as_str(), f.value.as_str()))
            .collect();
        assert_eq!(
            public,
            [
                // `..`: it has private fields, so it can't be built outside the crate.
                ("crate::S", "pub struct S { pub a: u32, .. }"),
                ("crate::S::new", "pub fn new() -> S"),
                ("crate::a::x", "pub fn x()"),
            ]
        );
        assert!(value(&f, FactKind::Symbol, "crate::impl Default for S").is_some());
        assert!(value(&f, FactKind::Symbol, "crate::<S as Default>::default").is_some());
        assert!(value(&f, FactKind::Symbol, "crate::b::z").is_some());
    }

    #[test]
    fn pub_methods_of_private_types_are_not_public() {
        let f = facts(
            "src/lib.rs",
            "struct Cache;\nimpl Cache { pub fn get(&self) {} }\npub struct Open;\nimpl<T> Open { pub fn go(&self) {} }\nimpl Elsewhere { pub fn far(&self) {} }",
        );
        let public: Vec<_> = f
            .iter()
            .filter(|f| f.kind == FactKind::PublicApi)
            .map(|f| f.key.as_str())
            .collect();
        // Elsewhere is declared in another file, so this file cannot rule it private.
        assert_eq!(
            public,
            ["crate::Elsewhere::far", "crate::Open", "crate::Open::go"]
        );
        assert!(value(&f, FactKind::Symbol, "crate::Cache::get").is_some());
        assert_eq!(base_name("&'a mut crate::x::Foo<T>"), "Foo");
    }

    #[test]
    fn complexity_and_calls() {
        let f = facts(
            "src/a.rs",
            "fn f(x: u32) -> u32 {\n  if x > 1 && x < 9 { g(x) } else { match x { 0 => 1, _ => self::h(x) } }\n}\nfn g(x: u32) -> u32 { for i in 0..x { println!(\"{i}\"); } x }\nfn h(x: u32) -> u32 { x }",
        );
        // if, &&, and a two-arm match (one more path).
        assert_eq!(value(&f, FactKind::Complexity, "crate::a::f").unwrap(), "4");
        assert_eq!(value(&f, FactKind::Complexity, "crate::a::g").unwrap(), "2");
        assert_eq!(value(&f, FactKind::Call, "crate::a::f -> g").unwrap(), "1");
        assert_eq!(
            value(&f, FactKind::Call, "crate::a::f -> self::h").unwrap(),
            "1"
        );
        assert_eq!(
            value(&f, FactKind::Call, "crate::a::g -> println!").unwrap(),
            "1"
        );
    }

    #[test]
    fn sql_in_strings_is_put_down_to_its_function() {
        let f = facts(
            "crates/lorx-db/src/runs.rs",
            "const ALL: &str = \"SELECT id FROM runs\";\nfn save(db: &Db) { db.execute(r#\"INSERT INTO runs (id, org_id)\n VALUES ($1, $2)\"#); db.execute(\"UPDATE jobs SET x = 1 WHERE id = 2\"); }\nfn msg() -> &'static str { \"Delete this run?\" }",
        );
        assert_eq!(
            value(&f, FactKind::Query, "lorx_db::runs::save#1").unwrap(),
            "INSERT INTO runs (id, org_id) VALUES ($1, $2)"
        );
        assert_eq!(
            value(&f, FactKind::QueryTable, "lorx_db::runs::save -> runs").unwrap(),
            "write"
        );
        assert_eq!(
            value(&f, FactKind::QueryTable, "lorx_db::runs::save -> jobs").unwrap(),
            "write"
        );
        assert_eq!(
            value(&f, FactKind::QueryTable, "lorx_db::runs::ALL -> runs").unwrap(),
            "read"
        );
        assert!(!f.iter().any(|f| f.key.starts_with("lorx_db::runs::msg#")));
    }
}
