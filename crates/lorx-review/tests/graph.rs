//! HAL-2126: the code graph on Lorx itself. Every route in `openapi.json` links to the axum
//! handler that serves it, the graph is deterministic, and one updated file by file equals one
//! rebuilt from scratch.

use std::path::{Path, PathBuf};

use lorx_review::{
    FileFacts,
    graph::{EdgeKind, Graph, Node, NodeKind, Resolution},
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The repository's files the graph reads: Rust under `crates/`, TypeScript and JavaScript
/// under `apps/`, SQL, and the OpenAPI document. Dependencies, build output and worktrees aren't.
fn lorx_files() -> Vec<FileFacts> {
    let root = repo_root();
    let mut out = Vec::new();
    let mut stack = vec![root.join("crates"), root.join("apps")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !matches!(
                    name.as_str(),
                    "node_modules" | "target" | ".next" | "dist" | "fixtures" | "corpus" | "out"
                ) && !name.starts_with('.')
                {
                    stack.push(p);
                }
                continue;
            }
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let wanted = rel.ends_with(".rs")
                || rel.ends_with(".ts")
                || rel.ends_with(".tsx")
                || rel.ends_with(".js")
                || rel.ends_with(".sql")
                || rel == "crates/lorx-server/openapi.json";
            if wanted && !rel.ends_with(".d.ts") {
                let bytes = std::fs::read(&p).unwrap();
                out.push(lorx_review::facts(&rel, &bytes));
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[test]
fn every_route_links_to_its_handler_and_the_web_clients_are_listed() {
    let started = std::time::Instant::now();
    let files = lorx_files();
    let graph = Graph::build(&files);
    let resolved = graph.resolve();
    let elapsed = started.elapsed();
    let routes: Vec<&Node> = resolved.defined(NodeKind::Route).collect();
    assert!(routes.len() > 100, "only {} routes", routes.len());

    let mut unserved = Vec::new();
    let mut unrequested = Vec::new();
    for r in &routes {
        let edges: Vec<_> = resolved.dependents(r).collect();
        let serves: Vec<_> = edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Serves)
            .collect();
        if serves.is_empty() {
            unserved.push(r.key.clone());
        }
        for s in &serves {
            assert!(
                s.from.key.starts_with("lorx_server::"),
                "{} served by {}",
                r.key,
                s.from.key
            );
            assert_eq!(s.how, Resolution::Exact, "{} by {}", r.key, s.from.key);
        }
        if !edges
            .iter()
            .any(|e| e.kind == EdgeKind::Requests && e.path.starts_with("apps/"))
        {
            unrequested.push(r.key.clone());
        }
    }
    assert!(
        unserved.is_empty(),
        "routes without a handler: {unserved:#?}"
    );
    // Not every route has a web client (the runner's and bit's are called from Rust); the list
    // is printed so it can be read, and its size kept honest.
    eprintln!(
        "{} routes, all served; {} without a call from apps/: {unrequested:#?}",
        routes.len(),
        unrequested.len()
    );
    eprintln!(
        "{} files, {} edges, resolved in {elapsed:?}",
        files.len(),
        resolved.edges.len()
    );
    assert!(
        unrequested.len() < routes.len() / 2,
        "most routes should have a web client: {} of {} don't",
        unrequested.len(),
        routes.len()
    );
}

#[test]
fn the_graph_is_deterministic_and_updates_equal_a_rebuild() {
    let files = lorx_files();
    let a = Graph::build(&files).resolve().edges;
    let b = Graph::build(&files).resolve().edges;
    assert_eq!(a, b);

    // A change: one file's new version (a handler renamed away), one file gone, one new.
    let mut graph = Graph::build(&files);
    let secrets = files
        .iter()
        .find(|f| f.path == "crates/lorx-server/src/api/secrets.rs")
        .expect("secrets.rs");
    let source = std::fs::read_to_string(repo_root().join(&secrets.path)).unwrap();
    let changed = lorx_review::facts(
        &secrets.path,
        source
            .replace("pub async fn repo_list(", "pub async fn repo_list_renamed(")
            .as_bytes(),
    );
    let gone = "crates/lorx-server/src/api/runners.rs";
    let new = lorx_review::facts(
        "crates/lorx-server/src/api/extra.rs",
        b"pub fn helper() { crate::api::secrets::repo_list_renamed(); }\n",
    );
    graph
        .update(&[changed.clone(), new.clone()], &[gone])
        .expect("a current graph");

    let mut after: Vec<FileFacts> = files
        .iter()
        .filter(|f| f.path != gone && f.path != secrets.path)
        .cloned()
        .collect();
    after.push(changed);
    after.push(new);
    let rebuilt = Graph::build(&after);
    assert_eq!(graph, rebuilt, "the index");
    assert_eq!(graph.resolve().edges, rebuilt.resolve().edges, "the edges");

    // And the change shows: the new helper calls the renamed handler.
    let renamed = Node::symbol("lorx_server::api::secrets::repo_list_renamed");
    let resolved = graph.resolve();
    assert!(
        resolved
            .dependents(&renamed)
            .any(|e| e.from.key == "lorx_server::api::extra::helper" && e.how == Resolution::Exact),
        "{:?}",
        resolved.dependents(&renamed).collect::<Vec<_>>()
    );
}

#[test]
fn a_graph_kept_from_another_version_is_refused_not_updated() {
    let files = vec![lorx_review::facts(
        "crates/k/src/lib.rs",
        b"pub fn a() {}\n",
    )];
    let mut kept = Graph::build(&files);
    kept.version -= 1;
    assert!(!kept.is_current());
    assert_eq!(
        kept.update(&files, &[]),
        Err(lorx_review::graph::Stale),
        "its unchanged files' indexes are not what indexing makes now"
    );
}
