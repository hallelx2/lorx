//! Hosted MCP Streamable HTTP endpoint: Bearer auth, JSON-RPC, tools, permission checks
//! and bounded run logs.

use lorx_testkit::{Git, TestServer, require_git};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

const CI: &str = "lint: echo lint\ntest:\n  needs: [lint]\n  run: echo test\n";

struct Fixture {
    server: TestServer,
    anna: lorx_testkit::WebClient,
    write: String,
    read: String,
}

async fn fixture(visibility: &str) -> Fixture {
    require_git();
    let server = TestServer::start().await;
    let anna = server.sign_up("anna").await;
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": visibility }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let write = token(
        &anna,
        json!({ "code": "write", "runs": "write", "change_requests": "write" }),
    )
    .await;
    let read = token(&anna, json!({ "code": "read", "runs": "read" })).await;
    Fixture {
        server,
        anna,
        write,
        read,
    }
}

async fn token(web: &lorx_testkit::WebClient, permissions: Value) -> String {
    let res = web
        .post(
            "/api/v1/user/tokens",
            json!({
                "name": "mcp",
                "expires_in_days": 7,
                "repo_scope": "all_mine",
                "permissions": permissions
            }),
        )
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

impl Fixture {
    fn push_workflow(&self) {
        let work = Git::new(self.server.scratch().join("app"));
        work.run(&["init", "-qb", "main"]);
        let url =
            self.server
                .base_url()
                .replacen("http://", &format!("http://x:{}@", self.write), 1)
                + "/anna/app.git";
        work.run(&["remote", "add", "origin", &url]);
        let dir = work.dir().join(".lorx");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ci.yml"), CI).unwrap();
        work.run(&["add", "-A"]);
        work.run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@lorx.test",
            "commit",
            "-qm",
            "ci",
        ]);
        work.run(&["push", "-q", "origin", "HEAD:main"]);
    }
}

async fn mcp(server: &TestServer, secret: Option<&str>, body: Value) -> reqwest::Response {
    let mut req = reqwest::Client::new()
        .post(server.url("/mcp"))
        .header("content-type", "application/json")
        .json(&body);
    if let Some(s) = secret {
        req = req.bearer_auth(s);
    }
    req.send().await.unwrap()
}

async fn rpc(server: &TestServer, secret: &str, method: &str, params: Value) -> Value {
    let res = mcp(
        server,
        Some(secret),
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
    )
    .await;
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    res.json().await.unwrap()
}

async fn call(server: &TestServer, secret: &str, name: &str, arguments: Value) -> Value {
    rpc(
        server,
        secret,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
    .await
}

fn tool_json(reply: &Value) -> Value {
    reply["result"]["structuredContent"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unauthenticated_mcp_is_401_with_bearer_challenge() {
    let server = TestServer::start().await;
    let res = mcp(
        &server,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let challenge = res
        .headers()
        .get("www-authenticate")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        challenge.to_ascii_lowercase().contains("bearer"),
        "{challenge}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_and_delete_are_method_not_allowed_when_authenticated() {
    let f = fixture("private").await;
    for method in [Method::GET, Method::DELETE] {
        let res = reqwest::Client::new()
            .request(method, f.server.url("/mcp"))
            .bearer_auth(&f.write)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bad_content_type_and_malformed_json() {
    let f = fixture("private").await;
    let res = reqwest::Client::new()
        .post(f.server.url("/mcp"))
        .bearer_auth(&f.write)
        .header("content-type", "text/plain")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let res = reqwest::Client::new()
        .post(f.server.url("/mcp"))
        .bearer_auth(&f.write)
        .header("content-type", "application/json")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32700);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn initialize_and_tools_list() {
    let f = fixture("private").await;
    let init = rpc(
        &f.server,
        &f.write,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    )
    .await;
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let listed = rpc(&f.server, &f.write, "tools/list", json!({})).await;
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for want in [
        "list_repositories",
        "get_repository",
        "list_runs",
        "get_run",
        "get_run_logs",
        "trigger_run",
        "cancel_run",
        "rerun_run",
        "list_runners",
        "create_runner_token",
        "list_pull_requests",
        "get_pull_request",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object");
    }
    let get_run = tools.iter().find(|t| t["name"] == "get_run").unwrap();
    assert!(
        get_run["inputSchema"]["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "run"),
        "{get_run}"
    );
    assert!(get_run["inputSchema"]["anyOf"].is_array(), "{get_run}");
    let mint = tools
        .iter()
        .find(|t| t["name"] == "create_runner_token")
        .unwrap();
    assert!(
        mint["inputSchema"]["properties"]["repository"].is_object(),
        "{mint}"
    );

    let unknown_ver = rpc(
        &f.server,
        &f.write,
        "initialize",
        json!({ "protocolVersion": "1999-01-01", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } }),
    )
    .await;
    assert_eq!(unknown_ver["result"]["protocolVersion"], "2025-03-26");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jsonrpc_errors_for_unknown_method_tool_and_params() {
    let f = fixture("private").await;
    let missing = rpc(&f.server, &f.write, "nope", json!({})).await;
    assert_eq!(missing["error"]["code"], -32601);

    let unknown = call(&f.server, &f.write, "not_a_tool", json!({})).await;
    assert_eq!(unknown["error"]["code"], -32602);

    let bad = rpc(
        &f.server,
        &f.write,
        "tools/call",
        json!({ "arguments": {} }),
    )
    .await;
    assert_eq!(bad["error"]["code"], -32602);

    let invalid = mcp(
        &f.server,
        Some(&f.write),
        json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }),
    )
    .await;
    let body: Value = invalid.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32600);

    let note = mcp(
        &f.server,
        Some(&f.write),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert_eq!(note.status(), StatusCode::ACCEPTED);

    let batch = mcp(
        &f.server,
        Some(&f.write),
        json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "id": 2, "method": "tools/list" }
        ]),
    )
    .await;
    assert_eq!(batch.status(), StatusCode::OK);
    let replies: Value = batch.json().await.unwrap();
    let replies = replies.as_array().unwrap();
    assert_eq!(replies.len(), 2);
    assert!(
        replies
            .iter()
            .any(|r| r["id"] == 1 && r["result"].is_object())
    );
    assert!(
        replies
            .iter()
            .any(|r| r["id"] == 2 && r["result"]["tools"].is_array())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn read_and_write_tools_against_real_server() {
    let f = fixture("private").await;
    f.push_workflow();

    let repos = call(&f.server, &f.write, "list_repositories", json!({})).await;
    assert_eq!(repos["result"]["isError"], false);
    let items = tool_json(&repos)["items"].as_array().unwrap().clone();
    assert!(items.iter().any(|r| r["full_name"] == "anna/app"));

    let got = call(
        &f.server,
        &f.write,
        "get_repository",
        json!({ "repository": "anna/app" }),
    )
    .await;
    assert_eq!(tool_json(&got)["name"], "app");

    let started = call(
        &f.server,
        &f.write,
        "trigger_run",
        json!({ "owner": "anna", "repo": "app", "ref": "main" }),
    )
    .await;
    assert_eq!(started["result"]["isError"], false, "{started}");
    let run = tool_json(&started)["items"][0]["number"].as_i64().unwrap();

    let listed = call(
        &f.server,
        &f.write,
        "list_runs",
        json!({ "repository": "anna/app" }),
    )
    .await;
    assert!(
        tool_json(&listed)["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["number"] == run)
    );

    // The API can tell a run an agent started from one started by hand.
    let shown: Value = reqwest::Client::new()
        .get(format!(
            "{}/api/v1/repos/anna/app/runs/{run}",
            f.server.base_url()
        ))
        .bearer_auth(&f.write)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(shown["trigger"], "manual");
    assert_eq!(shown["source"]["kind"], "mcp", "{shown}");

    let detail = call(
        &f.server,
        &f.write,
        "get_run",
        json!({ "repository": "anna/app", "run": run }),
    )
    .await;
    assert_eq!(tool_json(&detail)["number"], run);
    assert!(!tool_json(&detail)["jobs"].as_array().unwrap().is_empty());

    let cancelled = call(
        &f.server,
        &f.write,
        "cancel_run",
        json!({ "repository": "anna/app", "run": run }),
    )
    .await;
    assert_eq!(cancelled["result"]["isError"], false, "{cancelled}");

    let rerun = call(
        &f.server,
        &f.write,
        "rerun_run",
        json!({ "repository": "anna/app", "run": run }),
    )
    .await;
    assert_eq!(rerun["result"]["isError"], false, "{rerun}");

    let work = Git::new(f.server.scratch().join("app"));
    work.run(&["switch", "-qc", "feature"]);
    std::fs::write(work.dir().join("README.md"), "change\n").unwrap();
    work.run(&["add", "-A"]);
    work.run(&["commit", "-qm", "feature"]);
    work.run(&["push", "-q", "origin", "HEAD:feature"]);
    let opened = f
        .anna
        .post(
            "/api/v1/repos/anna/app/crs",
            json!({ "head": "feature", "title": "A change", "body": "why" }),
        )
        .await;
    assert_eq!(opened.status(), 201, "{}", opened.text().await.unwrap());

    let prs = call(
        &f.server,
        &f.write,
        "list_pull_requests",
        json!({ "repository": "anna/app" }),
    )
    .await;
    assert_eq!(prs["result"]["isError"], false, "{prs}");
    assert!(
        tool_json(&prs)["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["title"] == "A change")
    );
    let one = call(
        &f.server,
        &f.write,
        "get_pull_request",
        json!({ "repository": "anna/app", "number": 1 }),
    )
    .await;
    assert_eq!(tool_json(&one)["title"], "A change");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn private_repo_and_write_tools_are_denied() {
    let f = fixture("private").await;
    f.push_workflow();
    let bob = f.server.sign_up("bob").await;
    let bob_token = token(
        &bob,
        json!({ "code": "write", "runs": "write", "change_requests": "read" }),
    )
    .await;

    let hidden = call(
        &f.server,
        &bob_token,
        "get_repository",
        json!({ "repository": "anna/app" }),
    )
    .await;
    assert_eq!(hidden["result"]["isError"], true);
    let msg = hidden["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        msg.contains("not found")
            || msg.contains("Not found")
            || msg.contains("Repository not found"),
        "{msg}"
    );

    let listed = call(
        &f.server,
        &bob_token,
        "list_repositories",
        json!({ "owner": "anna" }),
    )
    .await;
    assert_eq!(listed["result"]["isError"], false, "{listed}");
    let listed_body = tool_json(&listed);
    let items = listed_body["items"].as_array().unwrap();
    assert!(items.iter().all(|r| r["full_name"] != "anna/app"));

    let denied = call(
        &f.server,
        &f.read,
        "trigger_run",
        json!({ "repository": "anna/app", "ref": "main" }),
    )
    .await;
    assert_eq!(denied["result"]["isError"], true, "{denied}");

    let runners = call(&f.server, &f.write, "list_runners", json!({})).await;
    assert_eq!(runners["result"]["isError"], true, "{runners}");

    let bad_rerun = call(
        &f.server,
        &f.write,
        "rerun_run",
        json!({ "repository": "anna/app", "run": 1, "failed_only": "true" }),
    )
    .await;
    assert_eq!(bad_rerun["error"]["code"], -32602, "{bad_rerun}");
    let msg = bad_rerun["error"]["message"].as_str().unwrap();
    assert!(msg.contains("failed_only"), "{msg}");

    let bad_ref = call(
        &f.server,
        &f.write,
        "trigger_run",
        json!({ "repository": "anna/app", "ref": 1 }),
    )
    .await;
    assert_eq!(bad_ref["error"]["code"], -32602, "{bad_ref}");
    let bad_jobs = call(
        &f.server,
        &f.write,
        "trigger_run",
        json!({ "repository": "anna/app", "jobs": "build" }),
    )
    .await;
    assert_eq!(bad_jobs["error"]["code"], -32602, "{bad_jobs}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn session_can_list_runners_and_mint_token() {
    let f = fixture("private").await;
    let refused = f
        .anna
        .http()
        .post(f.anna.url("/mcp"))
        .header("content-type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_runners", "arguments": {} }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let csrf = f.anna.csrf().await;
    let res = f
        .anna
        .http()
        .post(f.anna.url("/mcp"))
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_runners", "arguments": {} }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200, "{}", res.text().await.unwrap());
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["result"]["isError"], false, "{body}");

    let csrf = f.anna.csrf().await;
    let res = f
        .anna
        .http()
        .post(f.anna.url("/mcp"))
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "create_runner_token", "arguments": { "owner": "anna", "repo": "app" } }
        }))
        .send()
        .await
        .unwrap();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["result"]["isError"], false, "{body}");
    let token = body["result"]["structuredContent"]["token"]
        .as_str()
        .unwrap();
    assert!(token.starts_with("lorx_rr_"), "{token}");

    let csrf = f.anna.csrf().await;
    let res = f
        .anna
        .http()
        .post(f.anna.url("/mcp"))
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "create_runner_token", "arguments": { "repo": "" } }
        }))
        .send()
        .await
        .unwrap();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32602, "{body}");
    assert!(
        body["result"]["structuredContent"]["token"].is_null(),
        "{body}"
    );

    for arguments in [
        json!({ "owner": "anna" }),
        json!({ "repository": "anna" }),
        json!({ "repository": 1 }),
        json!({ "repo": "app" }),
    ] {
        let csrf = f.anna.csrf().await;
        let res = f
            .anna
            .http()
            .post(f.anna.url("/mcp"))
            .header("content-type", "application/json")
            .header("x-csrf-token", csrf)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "create_runner_token", "arguments": arguments }
            }))
            .send()
            .await
            .unwrap();
        let body: Value = res.json().await.unwrap();
        assert_eq!(body["error"]["code"], -32602, "{body}");
        assert!(
            body["result"]["structuredContent"]["token"].is_null(),
            "{body}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_failed_only_and_repo_selector_are_rejected() {
    let f = fixture("private").await;
    f.push_workflow();
    let started = call(
        &f.server,
        &f.write,
        "trigger_run",
        json!({ "repository": "anna/app", "ref": "main" }),
    )
    .await;
    let run = tool_json(&started)["items"][0]["number"].as_i64().unwrap();

    let bad_rerun = call(
        &f.server,
        &f.write,
        "rerun_run",
        json!({ "repository": "anna/app", "run": run, "failed_only": "true" }),
    )
    .await;
    assert_eq!(bad_rerun["error"]["code"], -32602, "{bad_rerun}");
    assert!(
        bad_rerun["error"]["message"]
            .as_str()
            .unwrap()
            .contains("failed_only"),
        "{bad_rerun}"
    );
    let still = call(
        &f.server,
        &f.write,
        "get_run",
        json!({ "repository": "anna/app", "run": run }),
    )
    .await;
    assert_eq!(still["result"]["isError"], false, "{still}");
    assert_eq!(tool_json(&still)["number"], run);

    let csrf = f.anna.csrf().await;
    let res = f
        .anna
        .http()
        .post(f.anna.url("/mcp"))
        .header("content-type", "application/json")
        .header("x-csrf-token", csrf)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "create_runner_token",
                "arguments": { "owner": "anna", "repo": "" }
            }
        }))
        .send()
        .await
        .unwrap();
    let body: Value = res.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32602, "{body}");
    assert!(
        body["result"]["structuredContent"]["token"].is_null(),
        "{body}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn large_logs_are_tailed() {
    let f = fixture("private").await;
    f.push_workflow();
    let started = call(
        &f.server,
        &f.write,
        "trigger_run",
        json!({ "repository": "anna/app", "ref": "main" }),
    )
    .await;
    let detail = tool_json(&started);
    let job = detail["items"][0]["jobs"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let run = detail["items"][0]["number"].as_i64().unwrap();
    let lines: Vec<String> = (0..400)
        .map(|i| format!("log line {i} {}", "x".repeat(40)))
        .collect();
    f.server
        .state
        .store
        .append_runner_log(&job, &lines, 100_000, 16_000_000)
        .await
        .unwrap();

    let logs = call(
        &f.server,
        &f.write,
        "get_run_logs",
        json!({ "repository": "anna/app", "run": run, "job": job, "tail": 50 }),
    )
    .await;
    assert_eq!(logs["result"]["isError"], false, "{logs}");
    let job_log = &tool_json(&logs)["jobs"][0];
    assert_eq!(job_log["truncated"], true);
    assert_eq!(job_log["lines"].as_array().unwrap().len(), 50);
    assert_eq!(job_log["total_lines"], 400);
    let last = job_log["lines"].as_array().unwrap().last().unwrap()["line"]
        .as_str()
        .unwrap();
    assert!(last.contains("log line 399"), "{last}");

    let default_tail = call(
        &f.server,
        &f.write,
        "get_run_logs",
        json!({ "repository": "anna/app", "run": run, "job": job }),
    )
    .await;
    assert_eq!(
        tool_json(&default_tail)["jobs"][0]["lines"]
            .as_array()
            .unwrap()
            .len(),
        200
    );

    let more: Vec<String> = (400..1100)
        .map(|i| format!("log line {i} {}", "x".repeat(40)))
        .collect();
    f.server
        .state
        .store
        .append_runner_log(&job, &more, 100_000, 16_000_000)
        .await
        .unwrap();
    let clamped = call(
        &f.server,
        &f.write,
        "get_run_logs",
        json!({ "repository": "anna/app", "run": run, "job": job, "tail": 5000 }),
    )
    .await;
    assert_eq!(
        tool_json(&clamped)["jobs"][0]["lines"]
            .as_array()
            .unwrap()
            .len(),
        1000
    );

    let fat: Vec<String> = (0..80)
        .map(|i| format!("{i} {}", "y".repeat(2000)))
        .collect();
    f.server
        .state
        .store
        .append_runner_log(&job, &fat, 100_000, 16_000_000)
        .await
        .unwrap();
    let capped = call(
        &f.server,
        &f.write,
        "get_run_logs",
        json!({ "repository": "anna/app", "run": run, "job": job, "tail": 1000 }),
    )
    .await;
    let capped_log = &tool_json(&capped)["jobs"][0];
    assert_eq!(capped_log["truncated"], true);
    let bytes: usize = capped_log["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["line"].as_str().unwrap().len())
        .sum();
    assert!(bytes <= 64 * 1024, "{bytes}");
    assert!(capped_log["lines"].as_array().unwrap().len() < 80);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ping_works() {
    let f = fixture("public").await;
    let pong = rpc(&f.server, &f.write, "ping", json!({})).await;
    assert!(pong["result"].is_object());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn protocol_version_header_and_request_shapes() {
    let f = fixture("private").await;
    let init = mcp(
        &f.server,
        Some(&f.write),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }),
    )
    .await;
    assert_eq!(init.status(), StatusCode::OK);
    assert_eq!(
        init.headers()
            .get("mcp-protocol-version")
            .and_then(|v| v.to_str().ok()),
        Some("2024-11-05")
    );

    let unsupported = reqwest::Client::new()
        .post(f.server.url("/mcp"))
        .bearer_auth(&f.write)
        .header("content-type", "application/json")
        .header("mcp-protocol-version", "1999-01-01")
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unsupported.status(), StatusCode::BAD_REQUEST);

    let null_id = mcp(
        &f.server,
        Some(&f.write),
        json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
    )
    .await;
    assert_eq!(null_id.status(), StatusCode::OK);
    let body: Value = null_id.json().await.unwrap();
    assert!(body["id"].is_null(), "{body}");
    assert!(body["result"].is_object(), "{body}");

    let object_id = mcp(
        &f.server,
        Some(&f.write),
        json!({ "jsonrpc": "2.0", "id": { "n": 1 }, "method": "ping" }),
    )
    .await;
    let body: Value = object_id.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32600, "{body}");

    let scalar_params = mcp(
        &f.server,
        Some(&f.write),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": "nope" }),
    )
    .await;
    let body: Value = scalar_params.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32600, "{body}");
}
