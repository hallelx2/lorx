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

/// Compute Engine as far as a pool uses it: machine states, and the starts asked for.
#[derive(Clone, Default)]
struct Cloud {
    status: Arc<Mutex<BTreeMap<String, String>>>,
    starts: Arc<Mutex<Vec<String>>>,
}

impl Cloud {
    async fn serve(machines: &[&str]) -> (Cloud, String) {
        let cloud = Cloud::default();
        for m in machines {
            cloud
                .status
                .lock()
                .unwrap()
                .insert((*m).to_owned(), "TERMINATED".into());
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
                        let s = c
                            .status
                            .lock()
                            .unwrap()
                            .get(&name)
                            .cloned()
                            .unwrap_or_default();
                        Json(json!({ "status": s }))
                    },
                ),
            )
            .route(
                "/compute/projects/p/zones/z/instances/{name}/start",
                post(
                    |State(c): State<Cloud>, Path(name): Path<String>| async move {
                        c.status
                            .lock()
                            .unwrap()
                            .insert(name.clone(), "RUNNING".into());
                        c.starts.lock().unwrap().push(name);
                        Json(json!({ "status": "RUNNING" }))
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
}

fn pool(base: &str, owner: &str, machines: &[&str]) -> RunnerPoolConfig {
    RunnerPoolConfig {
        name: "cloud".into(),
        owner: owner.into(),
        labels: vec!["linux".into(), "x64".into()],
        start_after_secs: 1,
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_job_starts_one_stopped_machine_once() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a", "lorx-runner-b"]).await;
    let server = TestServer::builder()
        .configure({
            let p = pool(&base, "anna", &["lorx-runner-a", "lorx-runner-b"]);
            move |c| c.runner_pools = vec![p]
        })
        .start()
        .await;
    let anna = server.sign_up("anna").await;
    push_workflow(&server, &anna, "anna", "check: echo hi\n").await;
    // Within a couple of checks, one machine is started for the one waiting job...
    for _ in 0..40 {
        if !cloud.starts().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
    // ...and while the job still waits (the machine is booting), nothing more is started.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!(cloud.starts(), ["lorx-runner-a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn jobs_the_pool_cannot_run_or_that_are_not_its_owners_start_nothing() {
    require_git();
    let (cloud, base) = Cloud::serve(&["lorx-runner-a"]).await;
    let server = TestServer::builder()
        .configure({
            let p = pool(&base, "anna", &["lorx-runner-a"]);
            move |c| c.runner_pools = vec![p]
        })
        .start()
        .await;
    // anna's job wants a label the pool's runners don't have.
    let anna = server.sign_up("anna").await;
    push_workflow(
        &server,
        &anna,
        "anna",
        "train:\n  run: echo hi\n  runner: gpu\n",
    )
    .await;
    // bob's job could run there, but the machines are anna's.
    let bob = server.sign_up("bob").await;
    push_workflow(&server, &bob, "bob", "check: echo hi\n").await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(cloud.starts().is_empty(), "started {:?}", cloud.starts());
}
