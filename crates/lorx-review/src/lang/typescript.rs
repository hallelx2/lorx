//! TypeScript and JavaScript (TSX for `.tsx`/`.jsx`): declarations with their signatures,
//! exports, imports, calls and complexity per function, file directives such as `"use client"`,
//! and SQL in strings. Keys are names within the file (`Class.method` for members).

use std::collections::{BTreeMap, HashMap};

use tree_sitter::{Language, Node};

use super::{
    BodyStats, Extracted, LanguagePack, canonical, collapse, fact, field_text, line,
    looks_like_sql, parse, query_facts, text,
};
use crate::fact::{Fact, FactKind};
use crate::lang::flow::is_type_name;

pub struct TypeScript;

const EXTENSIONS: &[&str] = &[".ts", ".mts", ".cts", ".js", ".mjs", ".cjs", ".tsx", ".jsx"];

impl LanguagePack for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn handles(&self, path: &str) -> bool {
        !path.ends_with(".d.ts") && EXTENSIONS.iter().any(|e| path.ends_with(e))
    }

    fn extract(&self, path: &str, source: &str) -> Extracted {
        let language: Language = if path.ends_with(".tsx") || path.ends_with(".jsx") {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        let Some(tree) = parse(language, source) else {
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
            exported: export_list(root, source),
        };
        walk.directives(root);
        walk.program(root);
        walk.queries(root);
        Extracted {
            facts: walk.facts,
            partial: root.has_error(),
        }
    }
}

struct Walk<'s> {
    source: &'s str,
    facts: Vec<Fact>,
    owners: HashMap<usize, String>,
    /// Local names exported by `export { a, b as c }`, with the names they are exported as.
    exported: BTreeMap<String, Vec<String>>,
}

/// Names exported by export clauses without a declaration.
fn export_list(root: Node, source: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut c = root.walk();
    for stmt in root.named_children(&mut c) {
        if stmt.kind() != "export_statement" || stmt.child_by_field_name("source").is_some() {
            continue;
        }
        let mut c2 = stmt.walk();
        for clause in stmt
            .named_children(&mut c2)
            .filter(|n| n.kind() == "export_clause")
        {
            let mut c3 = clause.walk();
            for spec in clause.named_children(&mut c3) {
                let Some(name) = field_text(spec, "name", source) else {
                    continue;
                };
                let alias = field_text(spec, "alias", source).unwrap_or(name);
                out.entry(name.to_string())
                    .or_default()
                    .push(alias.to_string());
            }
        }
    }
    out
}

const FUNCTIONS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "arrow_function",
    "method_definition",
    "generator_function",
];

impl Walk<'_> {
    fn directives(&mut self, root: Node) {
        let mut c = root.walk();
        for stmt in root.named_children(&mut c) {
            if crate::lang::is_comment(stmt) {
                continue;
            }
            let directive = (stmt.kind() == "expression_statement")
                .then(|| stmt.named_child(0))
                .flatten()
                .filter(|s| s.kind() == "string");
            match directive {
                Some(s) => {
                    let t = text(s, self.source);
                    let inner = t.trim_matches(|c| c == '"' || c == '\'');
                    self.facts
                        .push(fact(FactKind::Directive, inner, "", line(stmt)));
                }
                None => break,
            }
        }
    }

    fn program(&mut self, root: Node) {
        let mut c = root.walk();
        let stmts: Vec<Node> = root.named_children(&mut c).collect();
        for stmt in stmts {
            match stmt.kind() {
                "export_statement" => self.export(stmt),
                "import_statement" => {
                    let Some(from) = stmt.child_by_field_name("source") else {
                        continue;
                    };
                    let from = text(from, self.source).trim_matches(|c| c == '"' || c == '\'');
                    let mut c2 = stmt.walk();
                    let what = stmt
                        .named_children(&mut c2)
                        .find(|n| n.kind() == "import_clause")
                        .map(|n| canonical(n, self.source, &|_| false, false))
                        .unwrap_or_default();
                    self.facts
                        .push(fact(FactKind::Import, from, what, line(stmt)));
                }
                _ => self.declaration(stmt, None),
            }
        }
    }

    fn export(&mut self, stmt: Node) {
        let src = self.source;
        if let Some(from) = stmt.child_by_field_name("source") {
            // A re-export is part of this module's API.
            let value = canonical(stmt, src, &|_| false, false);
            let from = text(from, src).trim_matches(|c| c == '"' || c == '\'');
            self.facts.push(fact(
                FactKind::PublicApi,
                format!("export from {from}"),
                value,
                line(stmt),
            ));
            return;
        }
        let is_default = {
            let mut c = stmt.walk();
            stmt.children(&mut c).any(|n| n.kind() == "default")
        };
        if let Some(decl) = stmt.child_by_field_name("declaration") {
            let alias = is_default.then(|| "default".to_string());
            self.declaration(decl, Some(alias));
        } else if let Some(value) = stmt.child_by_field_name("value") {
            let shown = match value.kind() {
                "identifier" => text(value, src).to_string(),
                k if FUNCTIONS.contains(&k) => {
                    self.function(value, "default", true, None);
                    return;
                }
                k => format!("<{k}>"),
            };
            self.facts
                .push(fact(FactKind::PublicApi, "default", shown, line(stmt)));
        }
    }

    /// `exported` is `Some(alias)` inside an export statement (`Some(Some("default"))` for a
    /// default export), `None` for a plain declaration, which may still be exported by name.
    fn declaration(&mut self, decl: Node, exported: Option<Option<String>>) {
        let src = self.source;
        let name = field_text(decl, "name", src).map(str::to_string);
        let public_as = |this: &Self, name: &str| this.public_as(&exported, name);
        match decl.kind() {
            "function_declaration" | "generator_function_declaration" => {
                let Some(n) = name else { return };
                let names = public_as(self, &n);
                self.function(decl, &n, false, Some(&names));
            }
            "class_declaration" | "abstract_class_declaration" => {
                let Some(n) = name else { return };
                let names = public_as(self, &n);
                self.class(decl, &n, &names);
            }
            "interface_declaration" | "type_alias_declaration" | "enum_declaration" => {
                let Some(n) = name else { return };
                let value = canonical(decl, src, &|_| false, false);
                for p in public_as(self, &n) {
                    self.facts
                        .push(fact(FactKind::PublicApi, p, value.clone(), line(decl)));
                }
                self.facts
                    .push(fact(FactKind::Symbol, n, value, line(decl)));
            }
            "lexical_declaration" | "variable_declaration" => {
                let mut c = decl.walk();
                let declarators: Vec<Node> = decl
                    .named_children(&mut c)
                    .filter(|d| d.kind() == "variable_declarator")
                    .collect();
                for d in declarators {
                    let Some(n) = field_text(d, "name", src).map(str::to_string) else {
                        continue;
                    };
                    let names = public_as(self, &n);
                    match d.child_by_field_name("value") {
                        Some(v) if FUNCTIONS.contains(&v.kind()) => {
                            self.function_value(d, v, &n, &names);
                        }
                        value => {
                            let shown = match (d.child_by_field_name("type"), value) {
                                (Some(t), _) => {
                                    format!("{n}{}", canonical(t, src, &|_| false, false))
                                }
                                (None, Some(v)) => format!("{n} = <{}>", v.kind()),
                                (None, None) => n.clone(),
                            };
                            for p in &names {
                                self.facts.push(fact(
                                    FactKind::PublicApi,
                                    p.clone(),
                                    shown.clone(),
                                    line(d),
                                ));
                            }
                            self.facts
                                .push(fact(FactKind::Symbol, n.clone(), shown, line(d)));
                            self.owners.insert(d.id(), n);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The names a declaration is exported under: its own (and `default`) inside an export
    /// statement, plus any `export { name as alias }` elsewhere in the file.
    fn public_as(&self, exported: &Option<Option<String>>, name: &str) -> Vec<String> {
        let mut names = match exported {
            Some(Some(alias)) => vec![name.to_string(), alias.clone()],
            Some(None) => vec![name.to_string()],
            None => Vec::new(),
        };
        if let Some(more) = self.exported.get(name) {
            names.extend(more.iter().cloned());
        }
        names.sort();
        names.dedup();
        names
    }

    /// `const f = (a: A): R => ...`: a function under the variable's name.
    fn function_value(&mut self, declarator: Node, value: Node, name: &str, public: &[String]) {
        let src = self.source;
        let body = value.child_by_field_name("body");
        let ty = declarator
            .child_by_field_name("type")
            .map(|t| canonical(t, src, &|_| false, false))
            .unwrap_or_default();
        let signature = format!(
            "const {name}{ty} = {}",
            canonical(value, src, &|n| Some(n) == body, false)
        );
        self.record_function(declarator, value, name, signature, public);
    }

    fn function(
        &mut self,
        node: Node,
        name: &str,
        public_default: bool,
        public: Option<&[String]>,
    ) {
        let body = node.child_by_field_name("body");
        let signature = canonical(node, self.source, &|n| Some(n) == body, false);
        let names: Vec<String> = match public {
            Some(p) => p.to_vec(),
            None if public_default => vec![name.to_string()],
            None => Vec::new(),
        };
        self.record_function(node, node, name, signature, &names);
    }

    fn record_function(
        &mut self,
        at: Node,
        func: Node,
        key: &str,
        signature: String,
        public: &[String],
    ) {
        for p in public {
            self.facts.push(fact(
                FactKind::PublicApi,
                p.clone(),
                signature.clone(),
                line(at),
            ));
        }
        self.facts
            .push(fact(FactKind::Symbol, key, signature, line(at)));
        self.owners.insert(func.id(), key.to_string());
        if let Some(body) = func.child_by_field_name("body") {
            let mut stats = BodyStats::new(key);
            self.scan(body, &mut stats);
            stats.facts(key, line(at), &mut self.facts);
        }
    }

    fn class(&mut self, decl: Node, name: &str, public: &[String]) {
        let src = self.source;
        let body = decl.child_by_field_name("body");
        let header = canonical(decl, src, &|n| Some(n) == body, false);
        for p in public {
            self.facts.push(fact(
                FactKind::PublicApi,
                p.clone(),
                header.clone(),
                line(decl),
            ));
        }
        self.facts
            .push(fact(FactKind::Symbol, name, header, line(decl)));
        let Some(body) = body else { return };
        let mut c = body.walk();
        let members: Vec<Node> = body.named_children(&mut c).collect();
        for m in members {
            let Some(mn) = field_text(m, "name", src) else {
                continue;
            };
            let key = format!("{name}.{mn}");
            let hidden = mn.starts_with('#') || {
                let mut c2 = m.walk();
                m.children(&mut c2).any(|x| {
                    x.kind() == "accessibility_modifier"
                        && matches!(text(x, src), "private" | "protected")
                })
            };
            let member_public: Vec<String> = if public.is_empty() || hidden {
                Vec::new()
            } else {
                vec![key.clone()]
            };
            match m.kind() {
                "method_definition" | "method_signature" | "abstract_method_signature" => {
                    self.function(m, &key, false, Some(&member_public));
                }
                "public_field_definition" | "property_signature" => {
                    let value = m.child_by_field_name("value");
                    let shown = canonical(m, src, &|n| Some(n) == value, false);
                    for p in &member_public {
                        self.facts.push(fact(
                            FactKind::PublicApi,
                            p.clone(),
                            shown.clone(),
                            line(m),
                        ));
                    }
                    self.facts.push(fact(FactKind::Symbol, key, shown, line(m)));
                }
                _ => {}
            }
        }
    }

    fn scan(&self, node: Node, stats: &mut BodyStats) {
        match node.kind() {
            "for_in_statement" => {
                // `for (const x of xs)`: `xs` once, the body per item.
                stats.decisions += 1;
                let right = node.child_by_field_name("right");
                if let Some(r) = right {
                    self.scan(r, stats);
                }
                let over = right
                    .map(|r| canonical(r, self.source, &|_| false, false))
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
            "for_statement" | "while_statement" | "do_statement" => {
                stats.decisions += 1;
                // `for (let i = 0; i < ids.length; i++)` goes over `ids`; `while` pages; and
                // `for (; j < lines.length; j++)`, with no start of its own, continues a cursor
                // shared with an outer loop (a scan, not a loop over the items again).
                let fresh = node
                    .child_by_field_name("initializer")
                    .is_some_and(|i| !matches!(text(i, self.source).trim(), "" | ";"));
                let over = (node.kind() == "for_statement" && fresh)
                    .then(|| node.child_by_field_name("condition"))
                    .flatten()
                    .and_then(|c| {
                        let t = text(c, self.source);
                        let before = t
                            .split(".length")
                            .next()
                            .filter(|_| t.contains(".length"))?;
                        Some(before.rsplit(['<', ' ', '=']).next()?.trim().to_string())
                    })
                    .unwrap_or_default();
                stats.enter_loop(
                    &over,
                    line(node),
                    crate::lang::line_text(self.source, line(node)),
                );
                let mut c = node.walk();
                for child in node.children(&mut c) {
                    self.scan(child, stats);
                }
                stats.leave_loop();
                return;
            }
            "if_statement" | "switch_case" | "catch_clause" | "ternary_expression" => {
                stats.decisions += 1;
            }
            "binary_expression" => {
                if matches!(
                    field_text(node, "operator", self.source),
                    Some("&&" | "||" | "??")
                ) {
                    stats.decisions += 1;
                }
                // `"SELECT ... " + id`: SQL built by concatenation.
                if field_text(node, "operator", self.source) == Some("+")
                    && node.parent().map(|p| p.kind()) != Some("binary_expression")
                {
                    let t = text(node, self.source);
                    let has_sql_literal = {
                        let mut found = false;
                        visit(node, &mut |n| {
                            if n.kind() == "string"
                                && looks_like_sql(
                                    text(n, self.source).trim_matches(|c| c == '"' || c == '\''),
                                )
                            {
                                found = true;
                            }
                        });
                        found
                    };
                    let has_value = {
                        let mut found = false;
                        visit(node, &mut |n| {
                            if matches!(
                                n.kind(),
                                "identifier" | "member_expression" | "call_expression"
                            ) {
                                found = true;
                            }
                        });
                        found
                    };
                    if has_sql_literal && has_value {
                        stats.dynamic(FactKind::DynamicSql, t, line(node));
                    }
                }
            }
            "template_string" => self.template_flow(node, stats),
            "variable_declarator" => self.hardcoded(node, stats),
            "throw_statement" => {
                // `throw new Error(`... ${token}`)`: the message reaches whoever catches it,
                // often a log or a response.
                self.sensitive_args(node, "error", "throw", stats);
            }
            "call_expression" => {
                if let Some(f) = node.child_by_field_name("function")
                    && let Some(callee) = self.callee(f)
                {
                    let full = canonical(f, self.source, &|_| false, false);
                    stats.loop_call(&callee, &full, line(node));
                    *stats.calls.entry(callee.clone()).or_default() += 1;
                    if let Some(call) = self.api_call(&full, node) {
                        let owner = stats.owner.clone();
                        stats.flow.push(fact(
                            FactKind::ApiCall,
                            format!("{owner} -> {call}"),
                            "",
                            line(node),
                        ));
                    }
                    if let Some(sink) = sink_of(&full)
                        && let Some(args) = node.child_by_field_name("arguments")
                    {
                        self.sensitive_args(args, sink, &full, stats);
                    }
                    let args_text = node
                        .child_by_field_name("arguments")
                        .map(|a| text(a, self.source))
                        .unwrap_or("");
                    if is_shell_call(&full, args_text)
                        && let Some(args) = node.child_by_field_name("arguments")
                        && let Some(first) = args.named_child(0)
                        && (first.kind() == "binary_expression"
                            || (first.kind() == "template_string" && has_substitution(first)))
                    {
                        stats.dynamic(
                            FactKind::DynamicShell,
                            text(first, self.source),
                            line(first),
                        );
                    }
                    // `xs.forEach(x => ...)`, `xs.map(async x => ...)`: the callback runs per item.
                    let leaf = crate::lang::flow::call_leaf(&callee);
                    if matches!(
                        leaf.as_str(),
                        "foreach" | "map" | "flatmap" | "filter" | "reduce"
                    ) {
                        self.scan(f, stats);
                        let receiver = f
                            .child_by_field_name("object")
                            .map(|o| canonical(o, self.source, &|_| false, false))
                            .unwrap_or_default();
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
            "class_declaration" | "function_declaration" => return,
            "arrow_function" | "function_expression" | "function" => {
                // A function defined inside a loop runs later (a click handler, a callback
                // passed on): it starts outside every loop, unless it is the loop's own
                // callback (`xs.forEach(x => ...)`).
                let loop_callback = node
                    .parent()
                    .filter(|p| p.kind() == "arguments")
                    .and_then(|a| a.parent())
                    .filter(|c| c.kind() == "call_expression")
                    .and_then(|c| c.child_by_field_name("function"))
                    .and_then(|f| self.callee(f))
                    .is_some_and(|callee| {
                        let leaf = crate::lang::flow::call_leaf(&callee);
                        matches!(
                            leaf.as_str(),
                            "foreach" | "map" | "flatmap" | "filter" | "reduce"
                        )
                    });
                if !loop_callback && !stats.loops.is_empty() {
                    let outer = std::mem::take(&mut stats.loops);
                    let mut c = node.walk();
                    for child in node.children(&mut c) {
                        self.scan(child, stats);
                    }
                    stats.loops = outer;
                    return;
                }
            }
            _ => {}
        }
        let mut c = node.walk();
        for child in node.children(&mut c) {
            self.scan(child, stats);
        }
    }

    /// Sensitive names among a call's arguments or a statement's expressions: identifiers,
    /// member properties (`user.password`), object keys (`{ token }`, `{ token: t }`), and
    /// template substitutions.
    fn sensitive_args(&self, node: Node, sink: &str, via: &str, stats: &mut BodyStats) {
        use crate::lang::flow::sensitivity;
        let mut seen = std::collections::BTreeSet::new();
        let mut found: Vec<(String, u32)> = Vec::new();
        visit(node, &mut |n| {
            let name = match n.kind() {
                "shorthand_property_identifier" => Some(text(n, self.source)),
                "property_identifier" => {
                    let parent = n.parent();
                    // `{ password: "Use at least 8 characters" }`: a key whose value is a
                    // literal sends the literal, not the secret.
                    let literal_value = parent.filter(|p| p.kind() == "pair").is_some_and(|p| {
                        p.child_by_field_name("value").is_some_and(|v| {
                            matches!(v.kind(), "string" | "number" | "true" | "false" | "null")
                                || (v.kind() == "template_string" && !has_substitution(v))
                        })
                    });
                    (!literal_value).then(|| text(n, self.source))
                }
                "identifier" => {
                    let parent = n.parent();
                    let kind = parent.map(|p| p.kind());
                    // Not a parameter of a callback.
                    let parameter = matches!(
                        kind,
                        Some("required_parameter" | "optional_parameter" | "arrow_function")
                    );
                    // `token.id` sends the id, judged on its own; `token.trim()` sends the
                    // token, unless the method only measures it (`token.length`).
                    let object_of_member = parent.is_some_and(|p| {
                        p.kind() == "member_expression"
                            && p.child_by_field_name("object") == Some(n)
                            && {
                                let prop = p
                                    .child_by_field_name("property")
                                    .map(|x| text(x, self.source))
                                    .unwrap_or("");
                                let called = p.parent().is_some_and(|c| {
                                    c.kind() == "call_expression"
                                        && c.child_by_field_name("function") == Some(p)
                                });
                                !called || crate::lang::flow::MEASURES.contains(&prop)
                            }
                    });
                    // A class or type (`new InvalidTokenError(...)`, `PasswordPolicy`) names a
                    // kind of thing, not a value.
                    let constructor = parent.is_some_and(|p| {
                        p.kind() == "new_expression"
                            && p.child_by_field_name("constructor") == Some(n)
                    });
                    let type_name = is_type_name(text(n, self.source));
                    (!parameter && !object_of_member && !constructor && !type_name)
                        .then(|| text(n, self.source))
                }
                _ => None,
            };
            if let Some(name) = name {
                found.push((name.to_string(), line(n)));
            }
        });
        for (name, at) in found {
            if let Some(s) = sensitivity(&name)
                && seen.insert(name.clone())
            {
                stats.sink(sink, via, &name, s, at, self.source);
            }
        }
    }

    /// A template literal that builds SQL from values, unless a tag (`sql\`...\``) turns the
    /// values into bound parameters.
    fn template_flow(&self, node: Node, stats: &mut BodyStats) {
        if !has_substitution(node) {
            return;
        }
        let tagged = node.parent().is_some_and(|p| {
            p.kind() == "call_expression" && p.child_by_field_name("arguments") == Some(node)
        });
        if tagged {
            return;
        }
        let t = text(node, self.source);
        if looks_like_sql(t.trim_matches('`')) {
            stats.dynamic(FactKind::DynamicSql, t, line(node));
        }
    }

    /// `const apiKey = "..."`: a real-looking credential assigned in code.
    fn hardcoded(&self, node: Node, stats: &mut BodyStats) {
        use crate::lang::flow::{Sensitivity, looks_like_real_value, secret_kind, sensitivity};
        let (Some(name), Some(value)) = (
            node.child_by_field_name("name"),
            node.child_by_field_name("value"),
        ) else {
            return;
        };
        if value.kind() != "string" {
            return;
        }
        let name = text(name, self.source);
        let literal = text(value, self.source).trim_matches(|c| c == '"' || c == '\'');
        if secret_kind(literal).is_none()
            && sensitivity(name) == Some(Sensitivity::Secret)
            && looks_like_real_value(literal)
        {
            stats.secret(&format!("hardcoded {name}"), literal, line(value));
        }
    }

    /// `api.GET("/api/v1/repos/{owner}/{repo}", ...)` (openapi-fetch) or
    /// `fetch(`${origin}/api/v1/auth/csrf`, { method: "POST" })`: `METHOD /path`, with every
    /// parameter written `{}`.
    fn api_call(&self, callee: &str, call: Node) -> Option<String> {
        let args = call.child_by_field_name("arguments")?;
        let first = args.named_child(0)?;
        let method = callee.rsplit('.').next().unwrap_or(callee);
        if matches!(
            method,
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
        ) && callee.contains('.')
        {
            let path = api_path(first, self.source)?;
            return path.starts_with('/').then(|| format!("{method} {path}"));
        }
        if callee == "fetch" || callee.ends_with(".fetch") {
            let path = api_path(first, self.source)?;
            let at = path.find("/api/")?;
            // The method from the options object; GET when there are none. Options it can't
            // read (a variable, a computed method) leave the call out rather than guessing.
            let method = match args.named_child(1) {
                None => "GET".to_string(),
                Some(o) => fetch_method(o, self.source)?,
            };
            return Some(format!("{method} {}", &path[at..]));
        }
        None
    }

    fn callee(&self, f: Node) -> Option<String> {
        match f.kind() {
            "identifier" | "member_expression" | "super" | "import" => {
                let full = canonical(f, self.source, &|_| false, false);
                if full.len() <= 48 && !full.contains('(') {
                    Some(full)
                } else {
                    field_text(f, "property", self.source).map(|p| format!(".{p}"))
                }
            }
            _ => None,
        }
    }

    fn queries(&mut self, root: Node) {
        let mut found: Vec<(String, String, u32)> = Vec::new();
        let mut secrets: Vec<Fact> = Vec::new();
        let mut urls: Vec<Fact> = Vec::new();
        collect_strings(root, self.source, &mut |node, content| {
            let owner = || owner_of(node, &self.owners).unwrap_or_else(|| "<file>".into());
            if looks_like_sql(content) {
                found.push((owner(), content.to_string(), line(node)));
            }
            // An API URL built for an `EventSource`, a link or an image: a GET of that route.
            // (One passed to `api.METHOD` or `fetch` is that call's, with its method.)
            if content.contains("/api/")
                && !is_request_argument(node, self.source)
                && let Some(path) = api_path(node, self.source)
                && path.starts_with("/api/")
            {
                urls.push(fact(
                    FactKind::ApiCall,
                    format!("{} -> ANY {path}", owner()),
                    "",
                    line(node),
                ));
            }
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
        self.facts.extend(urls);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (owner, sql, at) in found {
            let n = counts.entry(owner.clone()).or_default();
            *n += 1;
            query_facts(&owner, *n, &sql, at, &mut self.facts);
        }
    }
}

/// The `method` of a `fetch` options object, upper-cased: `GET` when the object has none,
/// `None` when it isn't an object literal or its method isn't a string.
fn fetch_method(options: Node, source: &str) -> Option<String> {
    if options.kind() != "object" {
        return None;
    }
    let mut c = options.walk();
    for pair in options.named_children(&mut c) {
        match pair.kind() {
            "pair" => {}
            // `{ ...opts }` could carry any method, and `{ method }` names it elsewhere.
            "spread_element" => return None,
            "shorthand_property_identifier" if text(pair, source) == "method" => return None,
            _ => continue,
        }
        let key = pair
            .child_by_field_name("key")
            .map(|k| text(k, source).trim_matches(|c| c == '"' || c == '\''))
            .unwrap_or("");
        if key != "method" {
            continue;
        }
        let v = pair.child_by_field_name("value")?;
        if v.kind() != "string" {
            return None;
        }
        let t = text(v, source);
        return Some(t.get(1..t.len().saturating_sub(1))?.to_ascii_uppercase());
    }
    Some("GET".to_string())
}

/// Whether a literal is the URL argument of a request call `api_call` already reads.
fn is_request_argument(node: Node, source: &str) -> bool {
    let Some(call) = node
        .parent()
        .filter(|p| p.kind() == "arguments")
        .and_then(|a| a.parent())
        .filter(|c| c.kind() == "call_expression")
    else {
        return false;
    };
    let f = call
        .child_by_field_name("function")
        .map(|f| text(f, source))
        .unwrap_or("");
    let method = f.rsplit('.').next().unwrap_or(f);
    f == "fetch"
        || f.ends_with(".fetch")
        || (f.contains('.')
            && matches!(
                method,
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ))
}

/// A string or template literal as a URL path: `${...}` and `{name}` both become `{}`, and any
/// query string is dropped.
fn api_path(node: Node, source: &str) -> Option<String> {
    let raw = match node.kind() {
        "string" => {
            let t = text(node, source);
            t.get(1..t.len().saturating_sub(1))?.to_string()
        }
        "template_string" => {
            let mut out = String::new();
            let mut c = node.walk();
            for part in node.children(&mut c) {
                match part.kind() {
                    "template_substitution" => out.push_str("{}"),
                    "`" => {}
                    _ => out.push_str(text(part, source)),
                }
            }
            out
        }
        _ => return None,
    };
    let path = raw.split(['?', '#']).next().unwrap_or("");
    let mut out = String::with_capacity(path.len());
    let mut in_param = false;
    for ch in path.chars() {
        match ch {
            '{' => {
                in_param = true;
                out.push_str("{}");
            }
            '}' => in_param = false,
            _ if in_param => {}
            _ => out.push(ch),
        }
    }
    // An origin in front (`${origin}/api/...`) is not part of the path.
    Some(match out.find("/api/") {
        Some(at) if at > 0 && out[..at].chars().all(|c| c == '{' || c == '}') => {
            out[at..].to_string()
        }
        _ => out,
    })
}

/// Where a call sends its arguments: `log` (console, a logger), or `response` (an HTTP
/// response body).
fn sink_of(callee: &str) -> Option<&'static str> {
    let (receiver, method) = callee.rsplit_once('.').unwrap_or(("", callee));
    let receiver = receiver
        .rsplit('.')
        .next()
        .unwrap_or(receiver)
        .to_ascii_lowercase();
    let method = method.to_ascii_lowercase();
    let logs = ["log", "info", "warn", "error", "debug", "trace", "fatal"];
    if (receiver == "console"
        || receiver.contains("logger")
        || receiver == "log"
        || receiver == "pino"
        || receiver == "winston")
        && logs.contains(&method.as_str())
    {
        return Some("log");
    }
    let responses = ["json", "send", "end", "write"];
    if responses.contains(&method.as_str())
        && (matches!(
            receiver.as_str(),
            "res" | "response" | "reply" | "c" | "ctx" | "nextresponse"
        ) || callee.starts_with("NextResponse.")
            || callee.starts_with("Response."))
    {
        return Some("response");
    }
    None
}

/// Calls that hand a string to a shell.
/// Calls that hand a string to a shell. `exec` is a shell only from `child_process` (or
/// imported bare): `db.exec(...)` (D1, SQLite) runs SQL. `spawn` uses a shell only with
/// `shell: true`.
fn is_shell_call(callee: &str, args: &str) -> bool {
    let (receiver, leaf) = callee.rsplit_once('.').unwrap_or(("", callee));
    let from_child_process = receiver.is_empty()
        || matches!(
            receiver.rsplit('.').next().unwrap_or(receiver),
            "child_process" | "cp" | "childProcess" | "proc"
        );
    match leaf {
        "exec" | "execSync" => from_child_process,
        "execaCommand" | "execaCommandSync" => true,
        "spawn" | "spawnSync" | "execa" => {
            from_child_process && args.replace(' ', "").contains("shell:true")
        }
        _ => false,
    }
}

fn has_substitution(template: Node) -> bool {
    let mut c = template.walk();
    template
        .children(&mut c)
        .any(|n| n.kind() == "template_substitution")
}

fn visit<'t>(node: Node<'t>, f: &mut dyn FnMut(Node<'t>)) {
    f(node);
    let mut c = node.walk();
    for child in node.children(&mut c) {
        visit(child, f);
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

/// String and template literal contents; `${...}` in a template becomes `?`.
fn collect_strings(node: Node, source: &str, f: &mut dyn FnMut(Node, &str)) {
    match node.kind() {
        "string" => {
            let t = text(node, source);
            f(node, t.get(1..t.len().saturating_sub(1)).unwrap_or(""));
        }
        "template_string" => {
            let mut s = String::new();
            let mut c = node.walk();
            for part in node.children(&mut c) {
                match part.kind() {
                    "`" => {}
                    "template_substitution" => s.push('?'),
                    _ => s.push_str(text(part, source)),
                }
            }
            f(node, &collapse(&s));
        }
        _ => {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                collect_strings(child, source, f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(path: &str, src: &str) -> Vec<Fact> {
        crate::fact::finish(TypeScript.extract(path, src).facts)
    }

    fn value(facts: &[Fact], kind: FactKind, key: &str) -> Option<String> {
        facts
            .iter()
            .find(|f| f.kind == kind && f.key == key)
            .map(|f| f.value.clone())
    }

    fn keys(facts: &[Fact], kind: FactKind) -> Vec<String> {
        facts
            .iter()
            .filter(|f| f.kind == kind)
            .map(|f| f.key.clone())
            .collect()
    }

    #[test]
    fn exports_and_signatures() {
        let f = facts(
            "src/a.ts",
            "import { x } from \"./x\";\nexport function plan(w: Workflow,\n  t?: Trigger,\n): Plan { return x(w); }\nfunction hidden() {}\nconst helper = (a: number): number => a + 1;\nexport { helper as plus };\nexport interface Run { id: string; state: State }\nexport default class Store { constructor(private db: Db) {} async save(r: Run): Promise<void> { await this.db.query(`INSERT INTO runs (id) VALUES (${r.id})`); } private secret() {} }",
        );
        assert_eq!(
            value(&f, FactKind::PublicApi, "plan").unwrap(),
            "function plan(w: Workflow, t?: Trigger): Plan"
        );
        assert_eq!(
            keys(&f, FactKind::PublicApi),
            [
                "Run",
                "Store",
                "Store.constructor",
                "Store.save",
                "default",
                "plan",
                "plus"
            ]
        );
        assert_eq!(value(&f, FactKind::Import, "./x").unwrap(), "{ x }");
        assert!(value(&f, FactKind::Symbol, "hidden").is_some());
        assert_eq!(value(&f, FactKind::Call, "plan -> x").unwrap(), "1");
        assert_eq!(
            value(&f, FactKind::Call, "Store.save -> this.db.query").unwrap(),
            "1"
        );
        assert_eq!(
            value(&f, FactKind::Query, "Store.save#1").unwrap(),
            "INSERT INTO runs (id) VALUES (?)"
        );
        assert_eq!(
            value(&f, FactKind::QueryTable, "Store.save -> runs").unwrap(),
            "write"
        );
    }

    #[test]
    fn directives_and_tsx() {
        let f = facts(
            "src/app/page.tsx",
            "'use client';\n// a page\nexport default function Page({ id }: { id: string }) {\n  return id ? <View id={id} /> : null;\n}",
        );
        assert_eq!(keys(&f, FactKind::Directive), ["use client"]);
        assert_eq!(keys(&f, FactKind::PublicApi), ["Page", "default"]);
        assert_eq!(value(&f, FactKind::Complexity, "Page").unwrap(), "2");
    }

    #[test]
    fn formatting_does_not_change_facts() {
        let a = facts(
            "a.ts",
            "export const f = (a: number, b: string): void => { g(a); };",
        );
        let b = facts(
            "a.ts",
            "export const f = (\n  a: number,\n  b: string, // why\n): void => {\n  g(a)\n}",
        );
        let strip = |f: &[Fact]| {
            f.iter()
                .map(|f| (f.kind, f.key.clone(), f.value.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&a), strip(&b));
    }
}
