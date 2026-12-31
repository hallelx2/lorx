//! HAL-1492: reading code over the API, checked against the git CLI on the same repository.
//! A fixture repository (directories, a rename, a binary file, a merge, a tag) is pushed to a
//! real server, and every answer is compared with what `git` itself says.

use std::collections::HashMap;

use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

struct Fixture {
    server: TestServer,
    anna: WebClient,
    work: Git,
}

fn commit(work: &Git, files: &[(&str, &str)], message: &str) -> String {
    for (path, text) in files {
        let p = work.dir().join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", message]);
    work.run(&["rev-parse", "HEAD"])
}

async fn fixture(visibility: &str) -> Fixture {
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": visibility }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = anna
        .post("/api/v1/user/tokens", json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }))
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join("app"));
    work.run(&["init", "-qb", "main"]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + "/anna/app.git";
    work.run(&["remote", "add", "origin", &url]);

    // Several commits that touch different paths, a rename, a binary file, a merge and a tag.
    let lines: String = (1..=40).map(|i| format!("line {i}\n")).collect();
    commit(
        &work,
        &[
            ("README.md", "# App\n\nHello.\n"),
            ("src/main.rs", "fn main() {}\n"),
            ("src/lib.rs", &lines),
        ],
        "start",
    );
    commit(
        &work,
        &[(
            "src/lib.rs",
            &lines
                .replace("line 5\n", "line five\n")
                .replace("line 30\n", "line thirty\n"),
        )],
        "edit lib",
    );
    std::fs::write(work.dir().join("logo.bin"), [0u8, 159, 146, 150, 0, 1, 2]).unwrap();
    commit(
        &work,
        &[("docs/guide.md", "Guide\n")],
        "add docs and a binary",
    );
    work.run(&["mv", "src/main.rs", "src/app.rs"]);
    commit(&work, &[], "rename main");
    work.run(&["switch", "-qc", "feature"]);
    commit(
        &work,
        &[("src/feature.rs", "pub fn f() {}\n")],
        "feature work",
    );
    work.run(&["switch", "-q", "main"]);
    commit(&work, &[("docs/guide.md", "Guide\n\nMore.\n")], "more docs");
    work.run(&["merge", "-q", "--no-ff", "-m", "merge feature", "feature"]);
    work.run(&["tag", "v1.0"]);
    work.run(&["push", "-q", "origin", "main", "feature", "v1.0"]);
    Fixture { server, anna, work }
}

async fn get(web: &WebClient, path: &str) -> Value {
    let res = web.get(path).await;
    let status = res.status();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    assert_eq!(status, 200, "GET {path}: {body}");
    body
}

async fn status(web: &WebClient, path: &str) -> (u16, String) {
    let res = web.get(path).await;
    let s = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    (s, body["error"]["code"].as_str().unwrap_or("").to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_matches_git_log() {
    require_git();
    let f = fixture("private").await;
    let all: Vec<String> = f
        .work
        .run(&["log", "--format=%H", "main"])
        .lines()
        .map(str::to_owned)
        .collect();
    // Paged, 3 at a time, until the end.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let q = cursor
            .as_ref()
            .map(|c| format!("&cursor={c}"))
            .unwrap_or_default();
        let page = get(
            &f.anna,
            &format!("/api/v1/repos/anna/app/commits?limit=3{q}"),
        )
        .await;
        seen.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["sha"].as_str().unwrap().to_owned()),
        );
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, all);
    // A path's history.
    for path in ["src/lib.rs", "docs/guide.md", "src"] {
        let want: Vec<String> = f
            .work
            .run(&["log", "--format=%H", "main", "--", path])
            .lines()
            .map(str::to_owned)
            .collect();
        let page = get(
            &f.anna,
            &format!("/api/v1/repos/anna/app/commits?path={path}&limit=100"),
        )
        .await;
        let got: Vec<String> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["sha"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(got, want, "log -- {path}");
    }
    // Author, message and parents come through.
    let first = &get(&f.anna, "/api/v1/repos/anna/app/commits?limit=1").await["items"][0];
    assert_eq!(first["summary"], "merge feature");
    assert_eq!(first["parents"].as_array().unwrap().len(), 2);
    assert_eq!(first["author"]["name"], "Lorx Test");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commit_diffs_match_git_show() {
    require_git();
    let f = fixture("private").await;
    // main^2 is the feature commit; main~1 more docs, ~2 the rename, ~3 docs and binary,
    // ~4 the lib edit, ~5 the first commit. (A merge shows no numstat by default.)
    for rev in ["main^2", "main~1", "main~2", "main~3", "main~4", "main~5"] {
        let sha = f.work.run(&["rev-parse", rev]);
        let detail = get(&f.anna, &format!("/api/v1/repos/anna/app/commits/{sha}")).await;
        // numstat: path -> (additions, deletions); renames as their new path.
        let mut want: HashMap<String, (String, String)> = HashMap::new();
        for line in f
            .work
            .run(&["show", "-M", "--numstat", "--format=", &sha])
            .lines()
        {
            let mut parts = line.splitn(3, '\t');
            let (a, d, p) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            // A rename prints as `old => new`, or `dir/{old => new}/rest` when they share parts.
            let p = match (p.find('{'), p.find('}')) {
                (Some(open), Some(close)) if p[open..close].contains(" => ") => {
                    let (_, to) = p[open + 1..close].split_once(" => ").unwrap();
                    format!("{}{}{}", &p[..open], to, &p[close + 1..]).replace("//", "/")
                }
                _ => match p.split_once(" => ") {
                    Some((_, to)) => to.to_owned(),
                    None => p.to_owned(),
                },
            };
            want.insert(p, (a.to_owned(), d.to_owned()));
        }
        let mut got: HashMap<String, (String, String)> = HashMap::new();
        for file in detail["files"].as_array().unwrap() {
            let (a, d) = if file["binary"] == true {
                ("-".to_owned(), "-".to_owned())
            } else {
                (file["additions"].to_string(), file["deletions"].to_string())
            };
            got.insert(file["path"].as_str().unwrap().to_owned(), (a, d));
        }
        assert_eq!(got, want, "numstat of {rev}");
    }
    // Hunks: the edit to src/lib.rs, line for line as `git show` prints it.
    let sha = f.work.run(&["rev-parse", "main~4"]);
    let patch = f
        .work
        .run(&["show", "--format=", "-U3", &sha, "--", "src/lib.rs"]);
    // Split on \n only: `lines()` would also drop the \r this case is about.
    let want: Vec<String> = patch
        .split('\n')
        .skip_while(|l| !l.starts_with("@@"))
        .map(|l| {
            if l.starts_with("@@") {
                l.split(" @@").next().unwrap().to_owned() + " @@"
            } else {
                l.to_owned()
            }
        })
        .collect();
    let detail = get(
        &f.anna,
        &format!("/api/v1/repos/anna/app/commits/{sha}?file=src/lib.rs"),
    )
    .await;
    let mut got = Vec::new();
    for hunk in detail["files"][0]["hunks"].as_array().unwrap() {
        got.push(hunk["header"].as_str().unwrap().to_owned());
        for l in hunk["lines"].as_array().unwrap() {
            let sign = match l["kind"].as_str().unwrap() {
                "add" => "+",
                "del" => "-",
                _ => " ",
            };
            got.push(format!("{sign}{}", l["text"].as_str().unwrap()));
        }
    }
    assert_eq!(got, want);
    // The rename is a rename.
    let renamed = get(
        &f.anna,
        &format!(
            "/api/v1/repos/anna/app/commits/{}",
            f.work.run(&["rev-parse", "main~2"])
        ),
    )
    .await;
    let file = &renamed["files"][0];
    assert_eq!(
        (
            file["status"].as_str(),
            file["old_path"].as_str(),
            file["path"].as_str()
        ),
        (Some("renamed"), Some("src/main.rs"), Some("src/app.rs"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn blame_matches_git_blame() {
    require_git();
    let f = fixture("private").await;
    let porcelain = f
        .work
        .run(&["blame", "--line-porcelain", "main", "--", "src/lib.rs"]);
    let want: Vec<String> = porcelain
        .lines()
        .filter(|l| l.len() > 40 && l.as_bytes()[..40].iter().all(u8::is_ascii_hexdigit))
        .map(|l| l[..40].to_owned())
        .collect();
    let blame = get(&f.anna, "/api/v1/repos/anna/app/blame?path=src/lib.rs").await;
    let mut got = Vec::new();
    for r in blame["ranges"].as_array().unwrap() {
        for _ in r["start"].as_u64().unwrap()..=r["end"].as_u64().unwrap() {
            got.push(r["commit"].as_str().unwrap().to_owned());
        }
    }
    assert_eq!(got, want);
    assert!(blame["commits"].as_array().unwrap().len() >= 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trees_files_refs_and_compare() {
    require_git();
    let f = fixture("private").await;
    let tree = get(&f.anna, "/api/v1/repos/anna/app/tree").await;
    let names: Vec<&str> = tree["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["docs", "src", "README.md", "logo.bin"],
        "directories first, then by name"
    );
    assert_eq!(tree["readme"]["path"], "README.md");
    assert_eq!(tree["commit"]["sha"], f.work.run(&["rev-parse", "main"]));
    // Last commit per entry, as `git log --first-parent -1 -- path`.
    for e in tree["entries"].as_array().unwrap() {
        let want = f.work.run(&[
            "log",
            "--first-parent",
            "-1",
            "--format=%H",
            "main",
            "--",
            e["path"].as_str().unwrap(),
        ]);
        assert_eq!(
            e["last_commit"]["sha"].as_str().unwrap(),
            want,
            "{}",
            e["path"]
        );
    }
    // A subdirectory, at a tag and at a sha.
    let src = get(&f.anna, "/api/v1/repos/anna/app/tree?ref=v1.0&path=src").await;
    assert_eq!(src["entries"].as_array().unwrap().len(), 3);
    let old = f.work.run(&["rev-parse", "main~5"]);
    let src_then = get(
        &f.anna,
        &format!("/api/v1/repos/anna/app/tree?ref={}&path=src", &old[..10]),
    )
    .await;
    assert_eq!(src_then["commit"]["sha"], old);

    // Files.
    let blob = get(&f.anna, "/api/v1/repos/anna/app/blob?path=src/lib.rs").await;
    assert_eq!(
        (
            blob["lines"].as_u64(),
            blob["language"].as_str(),
            blob["binary"].as_bool()
        ),
        (Some(40), Some("Rust"), Some(false))
    );
    let bin = get(&f.anna, "/api/v1/repos/anna/app/blob?path=logo.bin").await;
    assert_eq!(
        (bin["binary"].as_bool(), bin["text"].is_null()),
        (Some(true), true)
    );
    let raw = f
        .anna
        .get("/api/v1/repos/anna/app/raw?path=README.md")
        .await;
    assert_eq!(raw.headers()["content-type"], "text/plain; charset=utf-8");
    assert_eq!(raw.headers()["x-content-type-options"], "nosniff");
    assert!(
        raw.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(raw.text().await.unwrap(), "# App\n\nHello.\n");

    // Refs.
    let branches = get(&f.anna, "/api/v1/repos/anna/app/refs").await;
    let names: Vec<&str> = branches["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names[0], "main");
    assert!(names.contains(&"feature"));
    assert_eq!(branches["items"][0]["default"], true);
    assert!(
        branches["items"][0].get("ahead").is_none(),
        "divergence is counted only when it is asked for"
    );

    // How far each branch is from the default one, as `git rev-list --left-right --count` says.
    let counted = get(&f.anna, "/api/v1/repos/anna/app/refs?divergence=true").await;
    for r in counted["items"].as_array().unwrap() {
        let name = r["name"].as_str().unwrap();
        let git = f.work.run(&[
            "rev-list",
            "--left-right",
            "--count",
            &format!("main...{name}"),
        ]);
        let git: Vec<u64> = git.split_whitespace().map(|n| n.parse().unwrap()).collect();
        assert_eq!(
            (r["behind"].as_u64(), r["ahead"].as_u64()),
            (Some(git[0]), Some(git[1])),
            "{name}"
        );
        let author = f.work.run(&["log", "-1", "--format=%an", name]);
        assert_eq!(r["author"].as_str(), Some(author.trim()), "{name}");
    }
    let tags = get(&f.anna, "/api/v1/repos/anna/app/refs?kind=tag").await;
    assert_eq!(tags["items"][0]["name"], "v1.0");

    // Compare, as `git rev-list --left-right --count base...head`.
    let base = f.work.run(&["rev-parse", "main~2"]);
    let cmp = get(
        &f.anna,
        &format!("/api/v1/repos/anna/app/compare?base={base}&head=feature"),
    )
    .await;
    let counts = f.work.run(&[
        "rev-list",
        "--left-right",
        "--count",
        &format!("{base}...feature"),
    ]);
    let (behind, ahead) = counts.split_once('\t').unwrap();
    assert_eq!(cmp["ahead"].to_string(), ahead);
    assert_eq!(cmp["behind"].to_string(), behind);
    assert_eq!(cmp["commits"][0]["summary"], "feature work");
    assert_eq!(cmp["files"][0]["path"], "src/feature.rs");

    // Stats.
    let stats = get(&f.anna, "/api/v1/repos/anna/app/stats").await;
    assert_eq!(
        stats["commits"].to_string(),
        f.work.run(&["rev-list", "--count", "main"])
    );
    assert_eq!(
        (stats["branches"].as_u64(), stats["tags"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(stats["languages"][0]["name"], "Rust");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_cannot_be_read() {
    require_git();
    let f = fixture("private").await;
    // Someone else cannot see a private repository, through any of it.
    let bob = f.server.sign_up("bob").await;
    let main = f.work.run(&["rev-parse", "main"]);
    let sha_path = format!("commits/{main}");
    let compare_path = format!("compare?base={main}&head=feature");
    for path in [
        "tree",
        "blob?path=README.md",
        "raw?path=README.md",
        "commits",
        "refs",
        "blame?path=README.md",
        "stats",
        sha_path.as_str(),
        compare_path.as_str(),
    ] {
        assert_eq!(
            status(&bob, &format!("/api/v1/repos/anna/app/{path}"))
                .await
                .0,
            404,
            "{path}"
        );
        assert_eq!(
            status(&f.server.web(), &format!("/api/v1/repos/anna/app/{path}"))
                .await
                .0,
            404,
            "anonymous {path}"
        );
    }
    // Revision syntax, hidden refs, escaping paths, unknown things.
    for (path, code) in [
        ("tree?ref=main~1", "ref_not_found"),
        ("tree?ref=main..feature", "ref_not_found"),
        ("tree?ref=refs/lorx/history/x", "ref_not_found"),
        ("tree?ref=nope", "ref_not_found"),
        ("tree?path=../etc", "path_not_found"),
        ("tree?path=nope", "path_not_found"),
        ("blob?path=src", "path_not_found"),
        ("commits/zzzz", "ref_not_found"),
    ] {
        assert_eq!(
            status(&f.anna, &format!("/api/v1/repos/anna/app/{path}")).await,
            (404, code.into()),
            "{path}"
        );
    }
    // An empty repository says so.
    let res = f
        .anna
        .post(
            "/api/v1/repos",
            json!({ "name": "empty", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(
        status(&f.anna, "/api/v1/repos/anna/empty/tree").await,
        (409, "empty_repository".into())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ten_thousand_file_tree_lists_quickly() {
    require_git();
    let f = fixture("private").await;
    let dir = f.work.dir().join("big");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..10_000 {
        std::fs::write(dir.join(format!("f{i:05}.txt")), format!("{i}\n")).unwrap();
    }
    commit(&f.work, &[], "ten thousand files");
    f.work.run(&["push", "-q", "origin", "main"]);
    let path = "/api/v1/repos/anna/app/tree?path=big";
    let started = std::time::Instant::now();
    let first = get(&f.anna, path).await;
    let cold = started.elapsed();
    assert_eq!(first["entries"].as_array().unwrap().len(), 10_000);
    // Warm: the listing is cached. The fastest of five, since a loaded CI machine slows most
    // tries (HAL-2373); and under half the cold listing, so it is the cache that made it fast
    // (measured 2026-10-07: 254 ms cold, 71 ms warm).
    let mut times = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        get(&f.anna, path).await;
        times.push(started.elapsed());
    }
    times.sort();
    let took = times[0];
    assert!(
        took < std::time::Duration::from_millis(200),
        "warm 10k-file tree took {took:?} (fastest of {times:?})"
    );
    assert!(
        took * 2 < cold,
        "warm {took:?} is not well under cold {cold:?}: is the listing cached?"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn blame_follows_renames_like_git() {
    require_git();
    let f = fixture("private").await;
    // src/app.rs was src/main.rs: its line comes from "start", not "rename main".
    let want = f
        .work
        .run(&["blame", "--porcelain", "main", "--", "src/app.rs"]);
    let want = &want[..40];
    let blame = get(&f.anna, "/api/v1/repos/anna/app/blame?path=src/app.rs").await;
    assert_eq!(blame["ranges"][0]["commit"], want);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edge_case_diffs_match_git() {
    require_git();
    let f = fixture("private").await;
    // One-line sides, a missing final newline, and a CRLF line.
    std::fs::write(f.work.dir().join("one.txt"), "old\n").unwrap();
    std::fs::write(f.work.dir().join("crlf.txt"), "a\r\nb\r\n").unwrap();
    commit(&f.work, &[], "edge files");
    std::fs::write(f.work.dir().join("one.txt"), "new").unwrap();
    std::fs::write(f.work.dir().join("crlf.txt"), "a\r\nB\r\n").unwrap();
    let sha = commit(&f.work, &[], "edge edits");
    f.work.run(&["push", "-q", "origin", "main"]);
    for file in ["one.txt", "crlf.txt"] {
        // Raw output: `run` trims, which would take the last line's \r with it.
        let out = f
            .work
            .output(&["show", "--format=", "-U3", &sha, "--", file]);
        let patch = String::from_utf8_lossy(&out.stdout).into_owned();
        let want: Vec<String> = patch
            .trim_end_matches('\n')
            .split('\n')
            .skip_while(|l| !l.starts_with("@@"))
            .map(|l| {
                if l.starts_with("@@") {
                    l.split(" @@").next().unwrap().to_owned() + " @@"
                } else {
                    l.to_owned()
                }
            })
            .collect();
        let detail = get(
            &f.anna,
            &format!("/api/v1/repos/anna/app/commits/{sha}?file={file}"),
        )
        .await;
        let mut got = Vec::new();
        for hunk in detail["files"][0]["hunks"].as_array().unwrap() {
            got.push(hunk["header"].as_str().unwrap().to_owned());
            for l in hunk["lines"].as_array().unwrap() {
                let sign = match l["kind"].as_str().unwrap() {
                    "add" => "+",
                    "del" => "-",
                    _ => " ",
                };
                got.push(format!("{sign}{}", l["text"].as_str().unwrap()));
                if l["no_newline"] == true {
                    got.push("\\ No newline at end of file".into());
                }
            }
        }
        assert_eq!(got, want, "{file}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chmod_is_a_change_and_a_sha_named_branch_cannot_pose_as_a_commit() {
    require_git();
    let f = fixture("private").await;
    f.work.run(&["update-index", "--chmod=+x", "src/lib.rs"]);
    f.work.run(&["commit", "-qm", "make lib executable"]);
    let chmod = f.work.run(&["rev-parse", "HEAD"]);
    // A branch named after an older commit's full sha, pointing somewhere else.
    let first = f.work.run(&["rev-parse", "main~6"]);
    f.work.run(&["branch", &first, "main"]);
    f.work.run(&["push", "-q", "origin", "main", &first]);
    let src = get(&f.anna, "/api/v1/repos/anna/app/tree?path=src").await;
    let lib = src["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "lib.rs")
        .unwrap();
    assert_eq!(lib["last_commit"]["sha"], chmod);
    assert_eq!(lib["executable"], true);
    let shown = get(&f.anna, &format!("/api/v1/repos/anna/app/commits/{first}")).await;
    assert_eq!(
        shown["commit"]["sha"], first,
        "the commit, not the branch that shares its name"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn blame_refuses_a_huge_file() {
    require_git();
    let f = fixture("private").await;
    let big = "x\n".repeat(700_000);
    commit(&f.work, &[("big.txt", &big)], "big file");
    f.work.run(&["push", "-q", "origin", "main"]);
    assert_eq!(
        status(&f.anna, "/api/v1/repos/anna/app/blame?path=big.txt").await,
        (413, "file_too_large".into())
    );
    let blob = get(&f.anna, "/api/v1/repos/anna/app/blob?path=big.txt").await;
    assert_eq!(blob["truncated"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn raw_images_are_images_by_their_bytes_and_nothing_else_renders() {
    let f = fixture("public").await;
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01";
    let jpeg: &[u8] = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00";
    let dir = f.work.dir();
    std::fs::write(dir.join("pic.png"), png).unwrap();
    std::fs::write(dir.join("photo.jpg"), jpeg).unwrap();
    // A page named like a picture, and a picture that can run script.
    std::fs::write(
        dir.join("fake.png"),
        "<html><script>alert(1)</script></html>\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("logo.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>\n",
    )
    .unwrap();
    commit(&f.work, &[], "pictures");
    f.work.run(&["push", "-q", "origin", "main"]);
    let raw = |path: &'static str| {
        let web = f.anna.clone();
        async move {
            let r = web
                .get(&format!("/api/v1/repos/anna/app/raw?path={path}"))
                .await;
            let h = |k: &str| r.headers()[k].to_str().unwrap().to_owned();
            (
                h("content-type"),
                h("content-disposition"),
                h("content-security-policy"),
                h("x-content-type-options"),
            )
        }
    };
    let (ty, disp, csp, nosniff) = raw("pic.png").await;
    assert_eq!(ty, "image/png");
    assert!(disp.starts_with("inline"), "{disp}");
    assert!(csp.contains("sandbox"), "{csp}");
    assert_eq!(nosniff, "nosniff");
    assert_eq!(raw("photo.jpg").await.0, "image/jpeg");
    // Its name says png; its bytes say text: text it is.
    assert_eq!(raw("fake.png").await.0, "text/plain; charset=utf-8");
    // SVG is never served as an image.
    assert_eq!(raw("logo.svg").await.0, "text/plain; charset=utf-8");
    // Other binaries stay attachments.
    let (ty, disp, ..) = raw("logo.bin").await;
    assert_eq!(ty, "application/octet-stream");
    assert!(disp.starts_with("attachment"), "{disp}");
}
