//! HAL-1707: cloud runner machines that cost only when used. A job that waits with no runner to
//! take it starts one of its owner's stopped machines, through the Compute Engine API (a local
//! stand-in here, reached by the same code), and nothing else ever does.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, post},
};
use lorx_server::config::{GcePoolConfig, RunnerPoolConfig};
use lorx_testkit::{Git, TestServer, WebClient, require_git};
use serde_json::{Value, json};

/// Compute Engine as far as a pool uses it: machine states and metadata, and the starts asked
/// for. Metadata carries a fingerprint that every write must quote, as the real API's does.
#[derive(Clone, Default)]
struct Cloud {
    status: Arc<Mutex<BTreeMap<String, String>>>,
    starts: Arc<Mutex<Vec<String>>>,
    stops: Arc<Mutex<Vec<String>>>,
    /// Each machine's metadata items and fingerprint (a counter).
    metadata: Arc<Mutex<BTreeMap<String, Metadata>>>,
    /// Machines whose metadata writes are refused, as when the role lacks setMetadata.
    refuse_metadata: Arc<Mutex<Vec<String>>>,
    /// The metadata writes refused, by machine.
    refused: Arc<Mutex<Vec<String>>>,
    /// Machines whose starts are refused (a stock-out, say), and the starts refused.
    refuse_start: Arc<Mutex<Vec<String>>>,
    starts_refused: Arc<Mutex<Vec<String>>>,
}

/// Google's front end refuses a POST that does not state its length, body or not.
fn has_length(headers: &axum::http::HeaderMap) -> bool {
    headers.contains_key(axum::http::header::CONTENT_LENGTH)
        || headers.contains_key(axum::http::header::TRANSFER_ENCODING)
}

/// A machine's metadata: its fingerprint (a counter) and its items.
type Metadata = (u64, BTreeMap<String, String>);

impl Cloud {
    async fn serve(machines: &[&str]) -> (Cloud, String) {
        let cloud = Cloud::default();
        for m in machines {
            cloud
                .status
                .lock()
                .unwrap()
                .insert((*m).to_owned(), "TERMINATED".into());
            // Every machine has its startup script, which a metadata write must keep.
            cloud.metadata.lock().unwrap().insert(
                (*m).to_owned(),
                (
                    1,
                    BTreeMap::from([("startup-script".to_owned(), "#!/bin/bash".to_owned())]),
                ),
            );
        }
        let app = Router::new()
            .route(
                "/meta/instance/service-accounts/default/token",
                get(|| async { Json(json!({ "access_token": "stand-in", "expires_in": 3600 })) }),
            )
            .route(
                "/compute/projects/p/zones/z/instances/{name}",
                get(
                    |State(c): State<Cloud>, Path(name): Path<String>| async move {
                        let s = c.status.lock().unwrap().get(&name).cloned();
                        let meta = c.metadata.lock().unwrap().get(&name).cloned();
                        match (s, meta) {
                            (Some(s), Some((fp, items))) => Ok(Json(json!({
                                "status": s,
                                "metadata": {
                                    "fingerprint": fp.to_string(),
                                    "items": items.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
                                },
                            }))),
                            _ => Err(axum::http::StatusCode::NOT_FOUND),
                        }
                    },
                ),
            )
            .route(
                "/compute/projects/p/zones/z/instances/{name}/setMetadata",
                post(
                    |State(c): State<Cloud>, Path(name): Path<String>, Json(body): Json<Value>| async move {
                        if c.refuse_metadata.lock().unwrap().contains(&name) {
                            c.refused.lock().unwrap().push(name);
                            return Err(axum::http::StatusCode::FORBIDDEN);
                        }
                        let mut all = c.metadata.lock().unwrap();
                        let Some((fp, items)) = all.get_mut(&name) else {
                            return Err(axum::http::StatusCode::NOT_FOUND);
                        };
                        // A write from a stale read is refused, as Compute Engine does.
                        if body["fingerprint"].as_str() != Some(fp.to_string().as_str()) {
                            return Err(axum::http::StatusCode::PRECONDITION_FAILED);
                        }
                        *items = body["items"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|i| (i["key"].as_str().unwrap().to_owned(), i["value"].as_str().unwrap().to_owned()))
                            .collect();
                        *fp += 1;
                        Ok(Json(json!({ "status": "DONE" })))
                    },
                ),
            )
            .route(
                "/compute/projects/p/zones/z/instances/{name}/start",
                post(
                    |State(c): State<Cloud>, Path(name): Path<String>, headers: axum::http::HeaderMap| async move {
                        if !has_length(&headers) {
                            return Err(axum::http::StatusCode::LENGTH_REQUIRED);
                        }
                        if c.refuse_start.lock().unwrap().contains(&name) {
                            c.starts_refused.lock().unwrap().push(name);
                            return Err(axum::http::StatusCode::SERVICE_UNAVAILABLE);
                        }
                        c.status
                            .lock()
                            .unwrap()
                            .insert(name.clone(), "RUNNING".into());
                        c.starts.lock().unwrap().push(name);
                        Ok(Json(json!({ "status": "RUNNING" })))
                    },
                ),
            )
            .route(
                "/compute/projects/p/zones/z/instances/{name}/stop",
                post(
                    |State(c): State<Cloud>, Path(name): Path<String>, headers: axum::http::HeaderMap| async move {
                        if !has_length(&headers) {
                            return Err(axum::http::StatusCode::LENGTH_REQUIRED);
                        }
                        c.status
                            .lock()
                            .unwrap()
                            .insert(name.clone(), "TERMINATED".into());
                        c.stops.lock().unwrap().push(name);
                        Ok(Json(json!({ "status": "TERMINATED" })))
                    },
                ),
            )
            .with_state(cloud.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (cloud, base)
    }

    fn starts(&self) -> Vec<String> {
        self.starts.lock().unwrap().clone()
    }

    fn stops(&self) -> Vec<String> {
        self.stops.lock().unwrap().clone()
    }

    /// A machine's metadata value for `key`.
    fn meta(&self, machine: &str, key: &str) -> Option<String> {
        self.metadata
            .lock()
            .unwrap()
            .get(machine)?
            .1
            .get(key)
            .cloned()
    }

    /// As when the machine powers itself off.
    fn stopped(&self, machine: &str) {
        self.status
            .lock()
            .unwrap()
            .insert(machine.to_owned(), "TERMINATED".into());
    }
}

fn pool(base: &str, owner: &str, machines: &[&str]) -> RunnerPoolConfig {
    RunnerPoolConfig {
        name: "cloud".into(),
        owner: owner.into(),
        labels: vec!["linux".into(), "x64".into()],
        start_after_secs: 1,
        max_wait_secs: 3600,
        boot_secs: 2,
        gce: GcePoolConfig {
            project: "p".into(),
            zone: "z".into(),
            instances: machines.iter().map(|m| (*m).to_owned()).collect(),
            compute_api: format!("{base}/compute"),
            metadata_url: format!("{base}/meta"),
        },
    }
}

async fn push_workflow(server: &TestServer, web: &WebClient, name: &str, ci: &str) {
    let res = web
        .post(
            "/api/v1/repos",
            json!({ "name": "app", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    let res = web
        .post(
            "/api/v1/user/tokens",
            json!({ "name": "git", "expires_in_days": 7, "repo_scope": "all_mine", "permissions": { "code": "write" } }),
        )
        .await;
    let secret = res.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    let work = Git::new(server.scratch().join(format!("{name}-app")));
    work.run(&["init", "-qb", "main"]);
    std::fs::create_dir_all(work.dir().join(".lorx/actions")).unwrap();
    std::fs::write(work.dir().join(".lorx/actions/ci.yml"), ci).unwrap();
    work.run(&["add", "-A"]);
    work.run(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@lorx.test",
        "commit",
        "-qm",
        "c",
    ]);
    let url = server
        .base_url()
        .replacen("http://", &format!("http://x:{secret}@"), 1)
        + &format!("/{name}/app.git");
    work.run(&["push", "-q", &url, "HEAD:main"]);
}

/// Each machine's runner credential, by server and name (the tests run side by side), for the
/// tests that lease as it.
static CREDENTIALS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Leases the next job as the runner named `name` (as its machine would once booted).
async fn lease_as(server: &TestServer, name: &str) -> Value {
    let credential = CREDENTIALS
        .lock()
        .unwrap()
        .get(&format!("{}/{name}", server.base_url()))
        .cloned()
        .unwrap();
    let res = reqwest::Client::new()
        .post(format!("{}/api/v1/runner/lease", server.base_url()))
        .bearer_auth(&credential)
        .json(&json!({ "os": "linux", "arch": "x64", "version": "t", "wait_secs": 5 }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    res.json().await.unwrap()
}

/// Registers a runner named as a pool machine, for the account or one repository, and makes it
/// look as if its machine is off (not seen for five minutes).
async fn machine_runner(
    server: &TestServer,
    web: &WebClient,
    name: &str,
    repo: Option<&str>,
) -> String {
    let path = match repo {
        Some(r) => format!("/api/v1/repos/{r}/runners/registration-token"),
        None => "/api/v1/user/runners/registration-token".to_owned(),
    };
    let token = web
        .post(&path, json!({}))
        .await
        .json::<Value>()
        .await
        .unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let body: Value = reqwest::Client::new()
        .post(format!("{}/api/v1/runner/register", server.base_url()))
        .json(&json!({ "token": token, "name": name, "labels": [], "os": "linux", "arch": "x64", "version": "t" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = body["id"].as_str().unwrap().to_owned();
    let credential = body["credential"].as_str().unwrap().to_owned();
    CREDENTIALS
        .lock()
        .unwrap()
        .insert(format!("{}/{name}", server.base_url()), credential);
    server
        .state
        .store
        .set_runner_last_seen(&id, chrono::Utc::now() - chrono::Duration::minutes(5))
        .await
        .unwrap();
    id
}

async fn wait_for_start(cloud: &Cloud) {
    for _ in 0..40 {
        if !cloud.starts().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn server_with(pool: RunnerPoolConfig) -> TestServer {
    TestServer::builder()
        .configure(move |c| c.runner_pools = vec![pool])
        .start()
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_job_starts_one_machine_not_all() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a", "lorx-runner-b"]).await;
    let mut config = pool(&base, "anna", &["lorx-runner-a", "lorx-runner-b"]);
    // Still booting throughout: this is about one job starting one machine.
    config.boot_secs = 600;
    let server = server_with(config).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    machine_runner(&server, &anna, "lorx-runner-b", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    // One machine for the one waiting job...
    wait_for_start(&cloud).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
    // ...and while it boots the job starts nothing more, not even the other machine.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_starts_for_jobs_no_machine_s_runner_could_take() {
    require_git();
    // (A machine never registered does start: it registers itself. See the HAL-1714 tests.)
    let machines = ["lorx-runner-a", "lorx-runner-b"];
    let (cloud, base) = Cloud::serve(&machines).await;
    let server = server_with(pool(&base, "anna", &machines)).await;
    let anna = server.sign_up("anna").await;
    // a serves another repository only; b is draining.
    let res = anna
        .post(
            "/api/v1/repos",
            json!({ "name": "other", "visibility": "private" }),
        )
        .await;
    assert_eq!(res.status(), 201);
    machine_runner(&server, &anna, "lorx-runner-a", Some("anna/other")).await;
    let b = machine_runner(&server, &anna, "lorx-runner-b", None).await;
    let res = anna
        .post(
            &format!("/api/v1/user/runners/{b}/drain"),
            json!({ "draining": true }),
        )
        .await;
    assert_eq!(res.status(), 200);
    // anna/app's jobs: one any runner could take, one wanting a label none has.
    push_workflow(
        &server,
        &anna,
        "anna",
        "check: echo hi\ntrain:\n  run: echo hi\n  runner: gpu\n",
    )
    .await;
    // bob's job could run there, but the machines are anna's.
    let bob = server.sign_up("bob").await;
    push_workflow(&server, &bob, "bob", "check: echo hi\n").await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(cloud.starts().is_empty(), "started {:?}", cloud.starts());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_broken_machine_does_not_keep_the_others_from_starting() {
    require_git();
    // lorx-runner-gone is in the pool and registered, but no longer exists in the cloud.
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-gone", "lorx-runner-a"])).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-gone", None).await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_runner_that_is_up_takes_the_job_and_nothing_starts() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-a"])).await;
    let anna = server.sign_up("anna").await;
    let id = machine_runner(&server, &anna, "lorx-runner-a", None).await;
    // Seen just now: it is up, and would take the job itself.
    server
        .state
        .store
        .set_runner_last_seen(&id, chrono::Utc::now())
        .await
        .unwrap();
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert!(cloud.starts().is_empty(), "started {:?}", cloud.starts());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_whose_start_led_nowhere_is_left_alone_for_later_jobs() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-a"])).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    push_workflow(&server, &anna, "anna", "one: echo 1\n").await;
    wait_for_start(&cloud).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
    // It powers off without its runner ever checking in (a broken upgrade, say)...
    cloud.stopped("lorx-runner-a");
    // ...and a new job comes. It is another job, but the machine waits out its backoff.
    let res = anna
        .post("/api/v1/repos/anna/app/runs", json!({ "ref": "main" }))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text().await.unwrap());
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarted_server_remembers_what_it_started() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let mut config = pool(&base, "anna", &["lorx-runner-a"]);
    // Long enough that the boot is still being waited for across the restart.
    config.boot_secs = 600;
    let server = server_with(config).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
    let server = server.restart().await;
    cloud.stopped("lorx-runner-a");
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(
        cloud.starts(),
        ["lorx-runner-a"],
        "the restarted server started it again"
    );
    drop(server);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_boot_that_took_no_work_is_stopped_and_its_job_tries_another_machine() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a", "lorx-runner-b"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-a", "lorx-runner-b"])).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    machine_runner(&server, &anna, "lorx-runner-b", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    // a starts, boots (2 s here), and takes nothing: it is stopped, and the job gets b.
    for _ in 0..60 {
        if cloud.starts().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(cloud.starts(), ["lorx-runner-a", "lorx-runner-b"]);
    assert_eq!(cloud.stops()[0], "lorx-runner-a");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rerun_of_a_job_its_machine_took_starts_the_machine_again() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-a"])).await;
    let anna = server.sign_up("anna").await;
    let runner = machine_runner(&server, &anna, "lorx-runner-a", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    // The machine's runner takes the job and it fails; the machine goes off again.
    let job = lease_as(&server, "lorx-runner-a").await;
    let credential = CREDENTIALS
        .lock()
        .unwrap()
        .get(&format!("{}/lorx-runner-a", server.base_url()))
        .cloned()
        .unwrap();
    let id = job["id"].as_str().unwrap();
    let res = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/runner/jobs/{id}/finish",
            server.base_url()
        ))
        .bearer_auth(&credential)
        .json(&json!({ "outcome": "failed", "result": {} }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    // Its boot is judged a success (it took the job), and it powers off: quiet since.
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert!(
        cloud.stops().is_empty(),
        "a machine that took work was stopped"
    );
    cloud.stopped("lorx-runner-a");
    server
        .state
        .store
        .set_runner_last_seen(&runner, chrono::Utc::now() - chrono::Duration::minutes(5))
        .await
        .unwrap();
    // Rerun: the same job, queued afresh, starts the machine again.
    let res = anna
        .post("/api/v1/repos/anna/app/runs/1/rerun", json!({}))
        .await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    for _ in 0..40 {
        if cloud.starts().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(cloud.starts(), ["lorx-runner-a", "lorx-runner-a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_later_boot_is_judged_on_its_own_work_not_an_earlier_one() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-a"])).await;
    let anna = server.sign_up("anna").await;
    let runner = machine_runner(&server, &anna, "lorx-runner-a", None).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    // The first boot takes its job and finishes it: a good boot.
    let job = lease_as(&server, "lorx-runner-a").await;
    let credential = CREDENTIALS
        .lock()
        .unwrap()
        .get(&format!("{}/lorx-runner-a", server.base_url()))
        .cloned()
        .unwrap();
    let res = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/runner/jobs/{}/finish",
            server.base_url(),
            job["id"].as_str().unwrap()
        ))
        .bearer_auth(&credential)
        .json(&json!({ "outcome": "passed", "result": {} }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    tokio::time::sleep(Duration::from_secs(6)).await;
    cloud.stopped("lorx-runner-a");
    server
        .state
        .store
        .set_runner_last_seen(&runner, chrono::Utc::now() - chrono::Duration::minutes(5))
        .await
        .unwrap();
    // A new job starts it again, and this time its runner never takes anything: that boot is
    // stopped, whatever the first one did.
    let res = anna
        .post("/api/v1/repos/anna/app/runs", json!({ "ref": "main" }))
        .await;
    assert_eq!(res.status(), 201);
    for _ in 0..60 {
        if !cloud.stops().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(cloud.starts(), ["lorx-runner-a", "lorx-runner-a"]);
    assert_eq!(cloud.stops(), ["lorx-runner-a"]);
}

// HAL-1714: Lorx's own machines register themselves. A machine with no runner is given a
// one-time registration token in its metadata before it is started; its boot script redeems it;
// once its runner exists the token is taken back out.

/// Registers a runner as a machine's boot script would, with the token from its metadata.
async fn register_from_metadata(server: &TestServer, cloud: &Cloud, machine: &str) -> Value {
    let token = cloud
        .meta(machine, "lorx-registration-token")
        .expect("a registration token in the metadata");
    let labels: Vec<String> = cloud
        .meta(machine, "lorx-runner-labels")
        .unwrap_or_default()
        .split(',')
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    let res = reqwest::Client::new()
        .post(format!("{}/api/v1/runner/register", server.base_url()))
        .json(&json!({ "token": token, "name": machine, "labels": labels, "os": "linux", "arch": "x64", "version": "t" }))
        .send()
        .await
        .unwrap();
    assert!(
        res.status().is_success(),
        "register answered {}",
        res.status()
    );
    let body: Value = res.json().await.unwrap();
    CREDENTIALS.lock().unwrap().insert(
        format!("{}/{machine}", server.base_url()),
        body["credential"].as_str().unwrap().to_owned(),
    );
    body
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_with_no_runner_is_started_with_a_token_to_register_itself() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-new"]).await;
    let mut config = pool(&base, "anna", &["lorx-runner-new"]);
    config.boot_secs = 600;
    let server = server_with(config).await;
    let anna = server.sign_up("anna").await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    assert_eq!(
        cloud.starts(),
        ["lorx-runner-new"],
        "the unregistered machine starts for the waiting job"
    );

    // Before it started, it was given what its boot script needs; its startup script is kept.
    let token = cloud
        .meta("lorx-runner-new", "lorx-registration-token")
        .unwrap();
    assert!(
        token.starts_with("lorx_rr_"),
        "a registration token, not {token:?}"
    );
    assert_eq!(
        cloud.meta("lorx-runner-new", "lorx-host").as_deref(),
        Some(server.base_url().trim_end_matches('/'))
    );
    assert_eq!(
        cloud
            .meta("lorx-runner-new", "lorx-runner-labels")
            .as_deref(),
        Some("linux,x64")
    );
    assert_eq!(
        cloud.meta("lorx-runner-new", "startup-script").as_deref(),
        Some("#!/bin/bash")
    );

    // The token registers a runner for anna's account, named as the machine...
    let runner = register_from_metadata(&server, &cloud, "lorx-runner-new").await;
    assert_eq!(runner["runner"]["name"], "lorx-runner-new");
    // ...which takes anna's waiting job.
    let lease = lease_as(&server, "lorx-runner-new").await;
    assert_eq!(
        (lease["key"].as_str(), lease["run"]["repo"].as_str()),
        (Some("check"), Some("anna/app")),
        "the self-registered runner leases anna's job: {lease}"
    );

    // Spent, the token is taken back out of the metadata (the startup script stays).
    for _ in 0..30 {
        if cloud
            .meta("lorx-runner-new", "lorx-registration-token")
            .is_none()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(
        cloud.meta("lorx-runner-new", "lorx-registration-token"),
        None,
        "the spent token is removed"
    );
    assert_eq!(
        cloud.meta("lorx-runner-new", "startup-script").as_deref(),
        Some("#!/bin/bash")
    );

    // The token was one-time: registering again with it is refused.
    let again = reqwest::Client::new()
        .post(format!("{}/api/v1/runner/register", server.base_url()))
        .json(&json!({ "token": token, "name": "someone-else", "labels": [], "os": "linux", "arch": "x64", "version": "t" }))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 401);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unregistered_machine_starts_only_for_its_owner_s_jobs_its_labels_cover() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-new"]).await;
    let server = server_with(pool(&base, "anna", &["lorx-runner-new"])).await;
    let anna = server.sign_up("anna").await;
    // A job asking for a label the pool does not offer (the pool offers linux and x64).
    push_workflow(
        &server,
        &anna,
        "anna",
        "train:\n  run: echo hi\n  runner: gpu\n",
    )
    .await;
    // bob's job could run anywhere, but the machine is anna's.
    let bob = server.sign_up("bob").await;
    push_workflow(&server, &bob, "bob", "check: echo hi\n").await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(cloud.starts().is_empty(), "started {:?}", cloud.starts());
    assert_eq!(
        cloud.meta("lorx-runner-new", "lorx-registration-token"),
        None,
        "and no token was minted for it"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_that_cannot_be_given_a_token_is_not_started_and_another_is() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a", "lorx-runner-b"]).await;
    cloud
        .refuse_metadata
        .lock()
        .unwrap()
        .push("lorx-runner-a".into());
    let server = server_with(pool(&base, "anna", &["lorx-runner-a", "lorx-runner-b"])).await;
    let anna = server.sign_up("anna").await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    wait_for_start(&cloud).await;
    // lorx-runner-a was tried first, and refused; a machine started without its token would
    // boot, fail to register and bill for nothing, so it was not started.
    assert_eq!(*cloud.refused.lock().unwrap(), ["lorx-runner-a"]);
    assert_eq!(cloud.starts(), ["lorx-runner-b"]);
    assert_eq!(cloud.meta("lorx-runner-a", "lorx-registration-token"), None);
    assert!(
        cloud
            .meta("lorx-runner-b", "lorx-registration-token")
            .is_some_and(|t| t.starts_with("lorx_rr_"))
    );
    // Backed off, the refused machine is not retried on every pass.
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert_eq!(cloud.starts(), ["lorx-runner-b"]);
    assert_eq!(cloud.refused.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_start_compute_engine_refuses_is_backed_off_and_mints_no_more_tokens() {
    require_git();
    // Found live on 2026-10-04: every start failed (411), and each pass, six seconds apart,
    // minted the unregistered machine a new registration token before trying again.
    let (cloud, base) = Cloud::serve(&["lorx-runner-new"]).await;
    cloud
        .refuse_start
        .lock()
        .unwrap()
        .push("lorx-runner-new".into());
    let server = server_with(pool(&base, "anna", &["lorx-runner-new"])).await;
    let anna = server.sign_up("anna").await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    for _ in 0..40 {
        if !cloud.starts_refused.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(*cloud.starts_refused.lock().unwrap(), ["lorx-runner-new"]);
    let token = cloud.meta("lorx-runner-new", "lorx-registration-token");
    assert!(token.as_deref().is_some_and(|t| t.starts_with("lorx_rr_")));
    // Several passes later: not asked again, and still the one token.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(cloud.starts_refused.lock().unwrap().len(), 1);
    assert_eq!(
        cloud.meta("lorx-runner-new", "lorx-registration-token"),
        token
    );
}

/// HAL-2079: a job queued with no runner up starts a machine as soon as it has waited
/// `start_after_secs`, not at the scheduler's next periodic look (every 5 s before, a 30 s
/// backstop now).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_job_starts_a_machine_at_once() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let mut config = pool(&base, "anna", &["lorx-runner-a"]);
    config.start_after_secs = 0;
    config.boot_secs = 600;
    let server = server_with(config).await;
    let anna = server.sign_up("anna").await;
    machine_runner(&server, &anna, "lorx-runner-a", None).await;
    // The scheduler's first look came before anna existed and failed, so it looks again 5 s
    // later. Past that, with nothing waiting, its next look is the 30 s backstop, and only the
    // queued job can explain a start within seconds.
    tokio::time::sleep(Duration::from_secs(6)).await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    let pushed = std::time::Instant::now();
    while cloud.starts().is_empty() {
        assert!(
            pushed.elapsed() < Duration::from_secs(10),
            "no machine started"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let took = pushed.elapsed();
    eprintln!("pushed to machine started: {took:?}");
    // Under 1 s measured; 2.5 s leaves room on a loaded machine and still rules out any
    // periodic look.
    assert!(took < Duration::from_millis(2500), "took {took:?}");
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
}
