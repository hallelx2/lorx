//! The code graph (HAL-2126): what depends on what across the whole repository, and across
//! languages, resolved from facts.
//!
//! - **Nodes** are what code can depend on: symbols (Rust items, TypeScript functions, classes
//!   and methods), HTTP routes from the OpenAPI document, and SQL tables.
//! - **Edges** point from the dependent to what it depends on: a function calls another
//!   (`Calls`), or a test calls it (`Tests`); a handler serves a route (`Serves`); client code
//!   requests a route (`Requests`); code queries a table (`Queries`).
//! - **Each edge says how sure it is** ([`Resolution`]): an exact path, a path resolved through the
//!   file's imports, or a name that is unique in the repository. Detectors can then tell exact
//!   edges from guesses.
//!
//! The graph is a pure function of the repository's facts, which are cached by blob id. Each
//! file contributes an index of what it defines and what it refers to ([`FileIndex`]), and
//! [`Graph::update`] re-indexes only the files a change touched. Edges are resolved against the
//! whole index in one pass ([`Graph::resolve`]), so a graph updated file by file equals one
//! rebuilt from scratch, by construction.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{FactKind, FileFacts};

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// A Rust item (`lorx_server::api::secrets::list`) or a TypeScript one
    /// (`apps/site/src/lib/api.ts#createLorxClient`).
    Symbol,
    /// `GET /api/v1/repos/{}/{}`: an operation in the OpenAPI document, its parameters
    /// written `{}`.
    Route,
    /// A SQL table, by name.
    Table,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Node {
    pub kind: NodeKind,
    pub key: String,
}

impl Node {
    pub fn symbol(key: impl Into<String>) -> Node {
        Node {
            kind: NodeKind::Symbol,
            key: key.into(),
        }
    }

    pub fn route(method: &str, path: &str) -> Node {
        Node {
            kind: NodeKind::Route,
            key: format!("{} {}", method.to_ascii_uppercase(), normalize_path(path)),
        }
    }

    pub fn table(name: &str) -> Node {
        Node {
            kind: NodeKind::Table,
            key: name.to_ascii_lowercase(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Calls,
    /// A call from a test.
    Tests,
    Serves,
    Requests,
    Queries,
}

/// How an edge was resolved, most certain first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// The reference names its target by a path that exists as written (or by an operation id).
    Exact,
    /// Through the file's imports.
    Imported,
    /// Only by a name that one definition in the repository has.
    Named,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Edge {
    /// The dependent.
    pub from: Node,
    /// What it depends on.
    pub to: Node,
    pub kind: EdgeKind,
    pub how: Resolution,
    /// Where the reference is.
    pub path: String,
    pub line: u32,
}

/// The language a file's facts came from, as the graph treats it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Rust,
    TypeScript,
    Sql,
    OpenApi,
    Other,
}

/// What one file contributes: its definitions and its references, before resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileIndex {
    pub path: String,
    pub blob: String,
    pub lang: Lang,
    /// Rust: the module the file is (`lorx_server::api::secrets`).
    pub module: String,
    /// Nodes defined here, with their lines.
    pub defines: Vec<(Node, u32)>,
    /// Operation id to route, from an OpenAPI document.
    pub operations: Vec<(String, Node)>,
    /// Rust: local name to full path, from `use`. TypeScript: local name to
    /// (module specifier, name exported there; `*` for a namespace).
    pub imports: BTreeMap<String, (String, String)>,
    /// Rust: `use a::b::*` prefixes.
    pub globs: Vec<String>,
    pub tests: BTreeSet<String>,
    pub refs: Vec<Ref>,
}

/// A reference waiting to be resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ref {
    /// The symbol that makes it.
    pub from: String,
    pub target: Target,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// A call as written (`step_up::require`, `self.helper`, `x`).
    Call(String),
    /// A handler: the operation id it serves, and `METHOD /path` as its attribute writes it.
    Serves {
        operation: String,
        route: String,
    },
    /// `METHOD /path` requested.
    Requests(String),
    Queries(String),
}

/// Every file's index. Serializable, so it can be kept anywhere (a file for `bit review`, a
/// Durable Object's SQLite on Cloudflare).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graph {
    pub files: BTreeMap<String, FileIndex>,
}

impl Graph {
    pub fn build(files: &[FileFacts]) -> Graph {
        let mut g = Graph::default();
        g.update(files, &[]);
        g
    }

    /// Re-indexes the files a change touched: `changed` holds their new facts, `removed` the
    /// paths that are gone. A file whose blob is unchanged is not re-indexed.
    pub fn update(&mut self, changed: &[FileFacts], removed: &[&str]) {
        for path in removed {
            self.files.remove(*path);
        }
        for f in changed {
            if self.files.get(&f.path).is_some_and(|i| i.blob == f.blob) {
                continue;
            }
            self.files.insert(f.path.clone(), index(f));
        }
    }

    /// Every edge, resolved against the whole index.
    pub fn resolve(&self) -> Resolved {
        let ix = GlobalIndex::new(self);
        let mut edges: Vec<Edge> = Vec::new();
        for file in self.files.values() {
            for r in &file.refs {
                if let Some(e) = ix.resolve(file, r) {
                    edges.push(e);
                }
            }
        }
        edges.sort();
        edges.dedup();
        let mut into: BTreeMap<Node, Vec<usize>> = BTreeMap::new();
        let mut out_of: BTreeMap<Node, Vec<usize>> = BTreeMap::new();
        for (i, e) in edges.iter().enumerate() {
            into.entry(e.to.clone()).or_default().push(i);
            out_of.entry(e.from.clone()).or_default().push(i);
        }
        let mut defined: BTreeMap<Node, (String, u32)> = BTreeMap::new();
        for file in self.files.values() {
            for (n, line) in &file.defines {
                defined
                    .entry(n.clone())
                    .or_insert((file.path.clone(), *line));
            }
        }
        Resolved {
            edges,
            into,
            out_of,
            defined,
        }
    }
}

/// A graph's edges, indexed both ways.
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub edges: Vec<Edge>,
    into: BTreeMap<Node, Vec<usize>>,
    out_of: BTreeMap<Node, Vec<usize>>,
    defined: BTreeMap<Node, (String, u32)>,
}

impl Resolved {
    /// What depends on `node`.
    pub fn dependents(&self, node: &Node) -> impl Iterator<Item = &Edge> {
        self.into
            .get(node)
            .into_iter()
            .flatten()
            .map(|i| &self.edges[*i])
    }

    /// What `node` depends on.
    pub fn dependencies(&self, node: &Node) -> impl Iterator<Item = &Edge> {
        self.out_of
            .get(node)
            .into_iter()
            .flatten()
            .map(|i| &self.edges[*i])
    }

    /// Where a node is defined, if the repository defines it.
    pub fn definition(&self, node: &Node) -> Option<(&str, u32)> {
        self.defined.get(node).map(|(p, l)| (p.as_str(), *l))
    }

    /// Every node some file defines, of one kind.
    pub fn defined(&self, kind: NodeKind) -> impl Iterator<Item = &Node> {
        self.defined.keys().filter(move |n| n.kind == kind)
    }
}

// ---- indexing one file -----------------------------------------------------------------------

fn lang_of(f: &FileFacts) -> Lang {
    match f.language.as_deref() {
        Some("rust") => Lang::Rust,
        Some("typescript") => Lang::TypeScript,
        Some("sql") => Lang::Sql,
        Some("openapi") => Lang::OpenApi,
        _ => Lang::Other,
    }
}

/// A TypeScript node key: the file and the name in it.
fn ts_key(path: &str, name: &str) -> String {
    format!("{path}#{name}")
}

fn is_ts_test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    [".test.", ".spec."].iter().any(|m| name.contains(m))
        || path
            .split('/')
            .any(|seg| seg == "__tests__" || seg == "e2e")
}

pub fn index(f: &FileFacts) -> FileIndex {
    let lang = lang_of(f);
    let module = match lang {
        Lang::Rust => crate::lang::rust::module_path(&f.path),
        _ => String::new(),
    };
    let mut out = FileIndex {
        path: f.path.clone(),
        blob: f.blob.clone(),
        lang,
        module,
        defines: Vec::new(),
        operations: Vec::new(),
        imports: BTreeMap::new(),
        globs: Vec::new(),
        tests: BTreeSet::new(),
        refs: Vec::new(),
    };
    // The symbol a fact's owner names, as a node key.
    let owner_key = |owner: &str| match lang {
        Lang::TypeScript => ts_key(&f.path, owner),
        _ => owner.to_string(),
    };
    let ts_test = lang == Lang::TypeScript && is_ts_test_file(&f.path);
    for fact in &f.facts {
        let key = strip_ordinal(&fact.key);
        match fact.kind {
            FactKind::Symbol => {
                let k = owner_key(key);
                if ts_test {
                    out.tests.insert(k.clone());
                }
                out.defines.push((Node::symbol(k), fact.line));
            }
            FactKind::Test => {
                out.tests.insert(key.to_string());
            }
            FactKind::Route => {
                if let Some((method, path)) = key.split_once(' ') {
                    let node = Node::route(method, path);
                    if let Some(id) = operation_id(&fact.value) {
                        out.operations.push((id, node.clone()));
                    }
                    out.defines.push((node, fact.line));
                }
            }
            FactKind::Table => out.defines.push((Node::table(key), fact.line)),
            FactKind::Import => match lang {
                Lang::Rust => {
                    let mut pairs = Vec::new();
                    // ` as ` survives the whitespace going as `@as@`.
                    let tree = compact(&key.replace(" as ", "@as@"));
                    rust_use_tree("", &tree, &mut pairs, &mut out.globs);
                    for (alias, full) in pairs {
                        let full = absolute(&full, &out.module);
                        out.imports.insert(alias, (full, String::new()));
                    }
                    out.globs = out.globs.iter().map(|g| absolute(g, &out.module)).collect();
                }
                Lang::TypeScript => {
                    for (local, exported) in ts_import_names(&fact.value) {
                        out.imports.insert(local, (key.to_string(), exported));
                    }
                }
                _ => {}
            },
            FactKind::Call => {
                if let Some((owner, callee)) = key.split_once(" -> ") {
                    out.refs.push(Ref {
                        from: owner_key(owner),
                        target: Target::Call(callee.to_string()),
                        line: fact.line,
                    });
                }
            }
            FactKind::Handler => {
                if let Some((owner, op)) = key.split_once(" -> ") {
                    out.refs.push(Ref {
                        from: owner_key(owner),
                        target: Target::Serves {
                            operation: op.to_string(),
                            route: fact.value.clone(),
                        },
                        line: fact.line,
                    });
                }
            }
            FactKind::ApiCall => {
                if let Some((owner, call)) = key.split_once(" -> ") {
                    out.refs.push(Ref {
                        from: owner_key(owner),
                        target: Target::Requests(call.to_string()),
                        line: fact.line,
                    });
                }
            }
            FactKind::QueryTable => {
                if let Some((owner, table)) = key.split_once(" -> ") {
                    out.refs.push(Ref {
                        from: owner_key(owner),
                        target: Target::Queries(table.to_string()),
                        line: fact.line,
                    });
                }
            }
            _ => {}
        }
    }
    out.defines.sort();
    out.defines.dedup();
    out.operations.sort();
    out.globs.sort();
    out.globs.dedup();
    out
}

fn strip_ordinal(key: &str) -> &str {
    match key.rsplit_once('#') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => key,
    }
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn operation_id(op_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(op_json).ok()?;
    v["operationId"].as_str().map(str::to_string)
}

/// A URL path with every parameter written `{}`: `/repos/{owner}/{repo}` and
/// `/repos/{}/{}` are the same route.
pub fn normalize_path(path: &str) -> String {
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
    out
}

/// Expands a Rust use tree (whitespace removed) into (local name, path) pairs and glob
/// prefixes: `a::{b,c::{d as e,self},*}` gives `b -> a::b`, `e -> a::c::d`, `c -> a::c` and the
/// glob `a`.
fn rust_use_tree(
    prefix: &str,
    tree: &str,
    out: &mut Vec<(String, String)>,
    globs: &mut Vec<String>,
) {
    let join = |a: &str, b: &str| {
        if a.is_empty() {
            b.to_string()
        } else {
            format!("{a}::{b}")
        }
    };
    let tree = tree.trim_start_matches("::");
    if let Some(inner) = tree.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
        for part in split_top(inner) {
            if !part.is_empty() {
                rust_use_tree(prefix, part, out, globs);
            }
        }
        return;
    }
    // The first `::{` at the top level starts a group.
    if let Some(at) = tree.find("::{") {
        let head = &tree[..at];
        rust_use_tree(&join(prefix, head), &tree[at + 2..], out, globs);
        return;
    }
    if tree == "*" {
        globs.push(prefix.to_string());
        return;
    }
    if let Some(head) = tree.strip_suffix("::*") {
        globs.push(join(prefix, head));
        return;
    }
    let (path, alias) = match tree.split_once("@as@") {
        Some((p, a)) => (p, Some(a)),
        None => (tree, None),
    };
    if path == "self" {
        let name = prefix.rsplit("::").next().unwrap_or(prefix).to_string();
        out.push((
            alias.map(str::to_string).unwrap_or(name),
            prefix.to_string(),
        ));
        return;
    }
    let full = join(prefix, path);
    let name = alias
        .map(str::to_string)
        .unwrap_or_else(|| path.rsplit("::").next().unwrap_or(path).to_string());
    if name != "_" {
        out.push((name, full));
    }
}

/// Splits on commas at the top level of a `{...}` group.
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            '{' | '(' | '<' => depth += 1,
            '}' | ')' | '>' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// A use path made absolute: `crate::x` in its crate, `self::` and `super::` from the module.
fn absolute(path: &str, module: &str) -> String {
    let krate = module.split("::").next().unwrap_or(module);
    let mut segs: Vec<&str> = path.split("::").collect();
    let mut base: Vec<&str> = match segs.first().copied() {
        Some("crate") => {
            segs.remove(0);
            vec![krate]
        }
        Some("self") => {
            segs.remove(0);
            module.split("::").collect()
        }
        Some("super") => {
            let mut m: Vec<&str> = module.split("::").collect();
            while segs.first() == Some(&"super") {
                segs.remove(0);
                m.pop();
            }
            m
        }
        _ => Vec::new(),
    };
    base.extend(segs);
    base.join("::")
}

/// The names a TypeScript import brings in: `{ a, b as c }`, `X`, `* as ns`, `X, { a }`, with
/// `type` markers ignored. (local name, exported name), `default` for a default import, `*`
/// for a namespace.
fn ts_import_names(what: &str) -> Vec<(String, String)> {
    let what = what.trim().trim_start_matches("type ").trim();
    let mut out = Vec::new();
    let (head, group) = match what.find('{') {
        Some(at) => (&what[..at], Some(&what[at..])),
        None => (what, None),
    };
    for part in head.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(ns) = part.strip_prefix("* as ") {
            out.push((ns.trim().to_string(), "*".to_string()));
        } else {
            out.push((part.to_string(), "default".to_string()));
        }
    }
    if let Some(g) = group {
        let g = g.trim_start_matches('{');
        let g = g.split('}').next().unwrap_or("");
        for part in g.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let part = part.trim_start_matches("type ").trim();
            match part.split_once(" as ") {
                Some((exported, local)) => {
                    out.push((local.trim().to_string(), exported.trim().to_string()))
                }
                None => out.push((part.to_string(), part.to_string())),
            }
        }
    }
    out
}

// ---- resolving --------------------------------------------------------------------------------

/// Every file's definitions together, for resolving references.
struct GlobalIndex<'g> {
    graph: &'g Graph,
    rust: BTreeSet<&'g str>,
    /// Rust symbols by their last segment.
    rust_by_name: BTreeMap<&'g str, Vec<&'g str>>,
    ts: BTreeSet<&'g str>,
    routes: BTreeSet<&'g Node>,
    operations: BTreeMap<&'g str, &'g Node>,
    tests: BTreeSet<&'g str>,
}

impl<'g> GlobalIndex<'g> {
    fn new(graph: &'g Graph) -> Self {
        let mut ix = GlobalIndex {
            graph,
            rust: BTreeSet::new(),
            rust_by_name: BTreeMap::new(),
            ts: BTreeSet::new(),
            routes: BTreeSet::new(),
            operations: BTreeMap::new(),
            tests: BTreeSet::new(),
        };
        for f in graph.files.values() {
            for (n, _) in &f.defines {
                match (n.kind, f.lang) {
                    (NodeKind::Symbol, Lang::Rust) => {
                        ix.rust.insert(&n.key);
                        let last = n.key.rsplit("::").next().unwrap_or(&n.key);
                        ix.rust_by_name.entry(last).or_default().push(&n.key);
                    }
                    (NodeKind::Symbol, Lang::TypeScript) => {
                        ix.ts.insert(&n.key);
                    }
                    (NodeKind::Route, _) => {
                        ix.routes.insert(n);
                    }
                    _ => {}
                }
            }
            for (id, n) in &f.operations {
                ix.operations.insert(id, n);
            }
            for t in &f.tests {
                ix.tests.insert(t);
            }
        }
        ix
    }

    fn resolve(&self, file: &FileIndex, r: &Ref) -> Option<Edge> {
        let from = Node::symbol(r.from.clone());
        let edge = |to: Node, kind: EdgeKind, how: Resolution| Edge {
            from: from.clone(),
            to,
            kind,
            how,
            path: file.path.clone(),
            line: r.line,
        };
        match &r.target {
            Target::Call(callee) => {
                let (to, how) = match file.lang {
                    Lang::Rust => self.rust_call(file, &r.from, callee)?,
                    Lang::TypeScript => self.ts_call(file, callee)?,
                    _ => return None,
                };
                if to.key == r.from {
                    return None;
                }
                let kind = if self.tests.contains(r.from.as_str()) {
                    EdgeKind::Tests
                } else {
                    EdgeKind::Calls
                };
                Some(edge(to, kind, how))
            }
            Target::Serves { operation, route } => {
                if let Some(n) = self.operations.get(operation.as_str()) {
                    return Some(edge((*n).clone(), EdgeKind::Serves, Resolution::Exact));
                }
                // No operation of that id: a route whose path ends with the handler's (the
                // router nests it under a prefix).
                let (method, path) = route.split_once(' ')?;
                let want = Node::route(method, path);
                let found: Vec<&&Node> = self
                    .routes
                    .iter()
                    .filter(|n| {
                        n.key.starts_with(method) && n.key.ends_with(&want.key[method.len()..])
                    })
                    .collect();
                (found.len() == 1)
                    .then(|| edge((*found[0]).clone(), EdgeKind::Serves, Resolution::Named))
            }
            Target::Requests(call) => {
                let (method, path) = call.split_once(' ')?;
                let want = Node::route(method, path);
                if self.routes.contains(&want) {
                    return Some(edge(want, EdgeKind::Requests, Resolution::Exact));
                }
                // A client that adds the prefix itself: `/repos/...` against `/api/v1/repos/...`.
                let found: Vec<&&Node> = self
                    .routes
                    .iter()
                    .filter(|n| {
                        n.key.starts_with(method) && n.key.ends_with(&want.key[method.len()..])
                    })
                    .collect();
                (found.len() == 1)
                    .then(|| edge((*found[0]).clone(), EdgeKind::Requests, Resolution::Named))
            }
            Target::Queries(table) => Some(edge(
                Node::table(table),
                EdgeKind::Queries,
                Resolution::Exact,
            )),
        }
    }

    /// A Rust call as written, from `caller`, resolved to a symbol.
    fn rust_call(
        &self,
        file: &FileIndex,
        caller: &str,
        callee: &str,
    ) -> Option<(Node, Resolution)> {
        let callee = strip_turbofish(callee.trim_start_matches('&'));
        let callee = callee.as_str();
        if callee.ends_with('!') || callee.is_empty() {
            return None;
        }
        let found = |key: &str| self.rust.contains(key).then(|| Node::symbol(key));
        // A method on a value: only a method name one item in the repository has.
        if let Some(method) = callee.rsplit_once('.').map(|(_, m)| m) {
            return self
                .unique_method(method)
                .map(|k| (Node::symbol(k), Resolution::Named));
        }
        let segs: Vec<&str> = callee.split("::").collect();
        // `Self::x`: the caller's own type.
        if segs[0] == "Self" {
            let ty = caller.rsplit_once("::").map(|(t, _)| t)?;
            let key = format!("{ty}::{}", segs[1..].join("::"));
            return found(&key).map(|n| (n, Resolution::Exact));
        }
        if matches!(segs[0], "crate" | "self" | "super") {
            let module = caller_module(caller, &file.module);
            let key = absolute(callee, &module);
            return found(&key).map(|n| (n, Resolution::Exact));
        }
        // Through an import: `x` or `x::rest` where `x` is a name `use` brought in.
        if let Some((full, _)) = file.imports.get(segs[0]) {
            let key = if segs.len() == 1 {
                full.clone()
            } else {
                format!("{full}::{}", segs[1..].join("::"))
            };
            if let Some(n) = found(&key) {
                return Some((n, Resolution::Imported));
            }
            // An imported type's associated function: `Store::new` with `use lorx_db::Store`.
            return None;
        }
        // In scope lexically: the caller's module, then its parents (`mod tests` with
        // `use super::*`).
        let module = caller_module(caller, &file.module);
        let mut scope: Vec<&str> = module.split("::").collect();
        let mut first = true;
        while !scope.is_empty() {
            let key = format!("{}::{callee}", scope.join("::"));
            if let Some(n) = found(&key) {
                return Some((
                    n,
                    if first {
                        Resolution::Exact
                    } else {
                        Resolution::Named
                    },
                ));
            }
            first = false;
            scope.pop();
        }
        // An absolute path (`lorx_db::Store::new`), or a glob import.
        if let Some(n) = found(callee) {
            return Some((n, Resolution::Exact));
        }
        for g in &file.globs {
            if let Some(n) = found(&format!("{g}::{callee}")) {
                return Some((n, Resolution::Imported));
            }
        }
        None
    }

    fn unique_method(&self, name: &str) -> Option<&'g str> {
        let c = self.rust_by_name.get(name)?;
        // A method is an item under a type (a capitalised segment before it).
        let methods: Vec<&&str> = c
            .iter()
            .filter(|k| {
                k.rsplit("::")
                    .nth(1)
                    .is_some_and(|t| t.starts_with(|ch: char| ch.is_ascii_uppercase()))
            })
            .collect();
        (methods.len() == 1).then(|| *methods[0])
    }

    /// A TypeScript call as written, resolved to a symbol in this file or one it imports.
    fn ts_call(&self, file: &FileIndex, callee: &str) -> Option<(Node, Resolution)> {
        let (head, rest) = match callee.split_once('.') {
            Some((h, r)) => (h, Some(r)),
            None => (callee, None),
        };
        if rest.is_none() {
            let here = ts_key(&file.path, head);
            if self.ts.contains(here.as_str()) {
                return Some((Node::symbol(here), Resolution::Exact));
            }
        }
        let (spec, exported) = file.imports.get(head)?;
        let target = self.ts_module(&file.path, spec)?;
        let name = match (exported.as_str(), rest) {
            ("*", Some(r)) => r.split('.').next().unwrap_or(r).to_string(),
            ("*", None) => return None,
            (e, None) => e.to_string(),
            // `X.method` on an imported class: `X.method` is its key.
            (e, Some(r)) => format!("{e}.{}", r.split('.').next().unwrap_or(r)),
        };
        let key = ts_key(target, &name);
        self.ts
            .contains(key.as_str())
            .then(|| (Node::symbol(key), Resolution::Imported))
    }

    /// The file an import specifier names, if it is in the repository: relative (`./x`) or the
    /// `@/` alias for the package's `src`.
    fn ts_module(&self, from: &str, spec: &str) -> Option<&'g str> {
        let base = if let Some(rest) = spec.strip_prefix("@/") {
            let root = from.find("/src/").map(|i| &from[..i + 5])?;
            format!("{root}{rest}")
        } else if spec.starts_with('.') {
            let dir = from.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            join_relative(dir, spec)
        } else {
            return None;
        };
        let candidates = [
            format!("{base}.ts"),
            format!("{base}.tsx"),
            format!("{base}/index.ts"),
            format!("{base}/index.tsx"),
            base.clone(),
        ];
        candidates
            .iter()
            .find_map(|c| self.graph.files.get_key_value(c).map(|(k, _)| k.as_str()))
    }
}

fn join_relative(dir: &str, spec: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in spec.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// The module a caller's code is in: its key without the item name (and without the type, for
/// a method). Falls back to the file's module.
fn caller_module(caller: &str, file_module: &str) -> String {
    let mut segs: Vec<&str> = caller.split("::").collect();
    segs.pop();
    if segs
        .last()
        .is_some_and(|t| t.starts_with(|c: char| c.is_ascii_uppercase() || c == '<'))
    {
        segs.pop();
    }
    if segs.is_empty() {
        file_module.to_string()
    } else {
        segs.join("::")
    }
}

/// `collect::<Vec<_>>` → `collect`, `Vec::<u8>::new` → `Vec::new`: generic arguments
/// dropped.
fn strip_turbofish(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    let out = out.replace("::::", "::");
    out.trim_end_matches("::").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(tree: &str) -> (Vec<(String, String)>, Vec<String>) {
        let (mut out, mut globs) = (Vec::new(), Vec::new());
        rust_use_tree(
            "",
            &compact(&tree.replace(" as ", "@as@")),
            &mut out,
            &mut globs,
        );
        out.sort();
        (out, globs)
    }

    #[test]
    fn rust_use_trees_expand() {
        let (p, g) = pairs(
            "crate:: { audit, auth:: { context::RequestContext, step_up as su }, x::{ self }, y::* }",
        );
        assert_eq!(
            p,
            [
                (
                    "RequestContext".to_string(),
                    "crate::auth::context::RequestContext".to_string()
                ),
                ("audit".into(), "crate::audit".into()),
                ("su".into(), "crate::auth::step_up".into()),
                ("x".into(), "crate::x".into()),
            ]
        );
        assert_eq!(g, ["crate::y"]);
        assert_eq!(pairs("super::*").1, ["super"]);
        assert_eq!(
            absolute("super::super::a::b", "k::m::n"),
            "k::a::b",
            "super climbs per segment"
        );
        assert_eq!(absolute("crate::a", "lorx_db::runs"), "lorx_db::a");
        assert_eq!(absolute("self::a", "lorx_db::runs"), "lorx_db::runs::a");
    }

    #[test]
    fn ts_imports() {
        let mut got = ts_import_names("Def, { a, b as c, type T }");
        got.sort();
        assert_eq!(
            got,
            [
                ("Def".to_string(), "default".to_string()),
                ("T".into(), "T".into()),
                ("a".into(), "a".into()),
                ("c".into(), "b".into()),
            ]
        );
        assert_eq!(
            ts_import_names("* as api"),
            [("api".to_string(), "*".to_string())]
        );
    }

    #[test]
    fn turbofish_and_paths() {
        assert_eq!(strip_turbofish("collect::<Vec<_>>"), "collect");
        assert_eq!(strip_turbofish("Vec::<u8>::new"), "Vec::new");
        assert_eq!(normalize_path("/repos/{owner}/{repo}"), "/repos/{}/{}");
        assert_eq!(
            join_relative("apps/site/src/a", "../lib/api"),
            "apps/site/src/lib/api"
        );
    }

    fn rust(path: &str, src: &str) -> FileFacts {
        crate::facts(path, src.as_bytes())
    }

    #[test]
    fn rust_calls_resolve_exactly_through_imports_and_by_name() {
        let a = rust(
            "crates/k/src/a.rs",
            "use crate::b::helper as h;\nuse crate::c::*;\npub fn caller() { h(); local(); globbed(); Store::open(); self::local(); x.only_method(); }\nfn local() {}\n#[test]\nfn t() { local(); }\n",
        );
        let b = rust("crates/k/src/b.rs", "pub fn helper() {}\n");
        let c = rust(
            "crates/k/src/c.rs",
            "pub fn globbed() {}\npub struct Store;\nimpl Store { pub fn open() {} pub fn only_method(&self) {} }\n",
        );
        let g = Graph::build(&[a, b, c]).resolve();
        let to = |from: &str| -> Vec<(String, EdgeKind, Resolution)> {
            g.dependencies(&Node::symbol(from))
                .map(|e| (e.to.key.clone(), e.kind, e.how))
                .collect()
        };
        let caller = to("k::a::caller");
        assert!(
            caller.contains(&("k::b::helper".into(), EdgeKind::Calls, Resolution::Imported)),
            "{caller:?}"
        );
        assert!(
            caller.contains(&("k::a::local".into(), EdgeKind::Calls, Resolution::Exact)),
            "{caller:?}"
        );
        assert!(
            caller.contains(&(
                "k::c::globbed".into(),
                EdgeKind::Calls,
                Resolution::Imported
            )),
            "{caller:?}"
        );
        assert!(
            caller.contains(&(
                "k::c::Store::only_method".into(),
                EdgeKind::Calls,
                Resolution::Named
            )),
            "{caller:?}"
        );
        let t = to("k::a::t");
        assert_eq!(
            t,
            [(
                "k::a::local".to_string(),
                EdgeKind::Tests,
                Resolution::Exact
            )]
        );
    }

    #[test]
    fn handlers_serve_routes_and_clients_request_them_across_languages() {
        let api = rust(
            "crates/s/src/api.rs",
            "#[utoipa::path(operation_id = \"things_get\", get, path = \"/things/{id}\")]\npub async fn get_thing() {}\n",
        );
        let doc = crate::facts(
            "crates/s/openapi.json",
            br#"{"openapi":"3.1.0","info":{"title":"t","version":"1"},"paths":{"/api/v1/things/{id}":{"get":{"operationId":"things_get","responses":{}}}}}"#,
        );
        let web = crate::facts(
            "apps/w/src/thing.ts",
            b"export async function load(id: string) { return api.GET(\"/api/v1/things/{id}\", { params: { path: { id } } }); }\nexport function link(id: string) { return `/api/v1/things/${id}`; }\n",
        );
        let sql = crate::facts(
            "crates/s/src/db.rs",
            b"pub fn read() { let q = \"SELECT id FROM things WHERE id = $1\"; }\n",
        );
        let g = Graph::build(&[api, doc, web, sql]).resolve();
        let route = Node::route("GET", "/api/v1/things/{id}");
        let mut deps: Vec<(String, EdgeKind)> = g
            .dependents(&route)
            .map(|e| (e.from.key.clone(), e.kind))
            .collect();
        deps.sort();
        assert_eq!(
            deps,
            [
                ("apps/w/src/thing.ts#link".to_string(), EdgeKind::Requests),
                ("apps/w/src/thing.ts#load".into(), EdgeKind::Requests),
                ("s::api::get_thing".into(), EdgeKind::Serves),
            ]
        );
        let q: Vec<_> = g
            .dependents(&Node::table("things"))
            .map(|e| e.from.key.clone())
            .collect();
        assert_eq!(q, ["s::db::read"]);
    }

    #[test]
    fn ts_calls_resolve_through_relative_and_alias_imports() {
        let lib = crate::facts(
            "apps/w/src/lib/api.ts",
            b"export function client() {}\nexport class Box { open() {} }\n",
        );
        let page = crate::facts(
            "apps/w/src/app/page.ts",
            b"import { client } from \"@/lib/api\";\nimport * as api from \"../lib/api\";\nexport function page() { client(); api.client(); here(); }\nfunction here() {}\n",
        );
        let g = Graph::build(&[lib, page]).resolve();
        let mut to: Vec<(String, Resolution)> = g
            .dependencies(&Node::symbol("apps/w/src/app/page.ts#page"))
            .map(|e| (e.to.key.clone(), e.how))
            .collect();
        to.sort();
        to.dedup();
        assert_eq!(
            to,
            [
                ("apps/w/src/app/page.ts#here".to_string(), Resolution::Exact),
                ("apps/w/src/lib/api.ts#client".into(), Resolution::Imported),
            ]
        );
    }
}
