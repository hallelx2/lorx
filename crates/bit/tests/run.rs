//! HAL-1505: `bit run` and `bit ci check` on real checkouts: the plan's order, the step cache,
//! path filters, failures, timeouts, named jobs, containers, and problems placed on their lines.

#![cfg(unix)]

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

struct Repo {
    dir: tempfile::TempDir,
    cache: tempfile::TempDir,
}

impl Repo {
    fn new(ci: &str) -> Repo {
        let r = Repo {
            dir: tempfile::tempdir().unwrap(),
            cache: tempfile::tempdir().unwrap(),
        };
        r.git(&["init", "-qb", "main"]);
        r.write(".lorx/ci.yml", ci);
        r.write("src/main.rs", "fn main() {}\n");
        r.write("docs/guide.md", "# Guide\n");
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "start"]);
        r
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, file: &str, text: &str) {
        let p = self.path().join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(self.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Runs bit here: (exit code, stdout, stderr).
    fn bit(&self, args: &[&str]) -> (i32, String, String) {
        self.bit_with(args, &[])
    }

    /// Runs bit here with these extra environment variables.
    fn bit_with(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_bit"))
            .args(args)
            .envs(env.iter().copied())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(self.path())
            .env("XDG_CACHE_HOME", self.cache.path())
            .env("HOME", self.cache.path())
            .env("BIT_NO_UPDATE_CHECK", "1")
            .env("NO_COLOR", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn run_json(&self, args: &[&str]) -> (i32, Value) {
        let mut all = vec!["run", "--json"];
        all.extend_from_slice(args);
        let (code, out, err) = self.bit(&all);
        (
            code,
            serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}\n{err}")),
        )
    }
}

/// Each job's outcome in a `--json` report, in order.
fn outcomes(report: &Value) -> Vec<(String, String)> {
    report["report"]["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| {
            (
                j["id"].as_str().unwrap().to_owned(),
                j["outcome"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

const CI: &str = "\
lint: echo linting >> $LOG
test:
  needs: [lint]
  matrix:
    os: [linux, macos]
  run: echo \"test on $MATRIX_OS\" >> $LOG
docs:
  needs: [lint]
  paths: [docs/**]
  run: echo docs >> $LOG
code:
  needs: [lint]
  paths: [src/**]
  run: echo code >> $LOG
nightly:
  on: schedule 0 3 * * *
  run: echo nightly >> $LOG
";

fn ci_with_log(log: &Path) -> String {
    CI.replace("$LOG", &log.display().to_string())
}

fn log_lines(log: &Path) -> Vec<String> {
    let lines: Vec<String> = std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let _ = std::fs::remove_file(log);
    lines
}

#[test]
fn a_run_follows_the_plan_and_a_second_is_served_from_the_cache() {
    let logdir = tempfile::tempdir().unwrap();
    let log = logdir.path().join("log");
    let r = Repo::new(&ci_with_log(&log));

    let (code, report) = r.run_json(&["--all"]);
    assert_eq!(code, 0, "{report}");
    assert_eq!(
        outcomes(&report),
        pairs(&[
            ("lint", "passed"),
            ("test (os=linux)", "passed"),
            ("test (os=macos)", "passed"),
            ("docs", "passed"),
            ("code", "passed"),
        ])
    );
    let lines = log_lines(&log);
    assert_eq!(lines[0], "linting", "lint runs first: {lines:?}");
    assert!(
        lines.contains(&"test on linux".to_owned()) && lines.contains(&"test on macos".to_owned())
    );
    assert!(
        !lines.contains(&"nightly".to_owned()),
        "scheduled jobs do not run on a push"
    );

    // Nothing changed: nothing runs.
    let (code, report) = r.run_json(&["--all"]);
    assert_eq!(code, 0);
    assert!(
        outcomes(&report).iter().all(|(_, o)| o == "cached"),
        "{report}"
    );
    assert!(log_lines(&log).is_empty());

    // Any change is an input to every step (a job's paths say when a push runs it, not what
    // its commands read), so after an edit nothing is a stale cache hit.
    r.write("docs/guide.md", "# Guide, longer\n");
    let (_, report) = r.run_json(&["--all"]);
    assert!(
        outcomes(&report).iter().all(|(_, o)| o == "passed"),
        "{report}"
    );
    let (_, report) = r.run_json(&["--all"]);
    assert!(
        outcomes(&report).iter().all(|(_, o)| o == "cached"),
        "{report}"
    );

    // --no-cache runs everything again.
    let (_, report) = r.run_json(&["--all", "--no-cache"]);
    assert!(
        outcomes(&report).iter().all(|(_, o)| o == "passed"),
        "{report}"
    );
}

#[test]
fn what_a_push_would_run_follows_its_changes() {
    let logdir = tempfile::tempdir().unwrap();
    let log = logdir.path().join("log");
    let r = Repo::new(&ci_with_log(&log));
    // A remote default branch to compare with: this commit.
    r.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    r.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    r.write("src/lib.rs", "pub fn f() {}\n");
    let (code, report) = r.run_json(&[]);
    assert_eq!(code, 0, "{report}");
    let ran: Vec<String> = outcomes(&report).into_iter().map(|(id, _)| id).collect();
    assert!(
        ran.contains(&"code".to_owned()) && !ran.contains(&"docs".to_owned()),
        "{ran:?}"
    );
    let skipped = report["plan"]["skipped"].to_string();
    assert!(
        skipped.contains("docs") && skipped.contains("nothing changed under docs/**"),
        "{skipped}"
    );
}

/// With `fail_fast: false`, a failure stops only what needs it.
#[test]
fn a_kept_going_failure_stops_only_what_needs_it() {
    let r = Repo::new(
        "fail_fast: false\na: exit 3\nb: echo alongside\nc:\n  needs: [a]\n  run: echo never\n",
    );
    let (code, report) = r.run_json(&[]);
    assert_eq!(code, 1);
    assert_eq!(
        outcomes(&report),
        pairs(&[("a", "failed"), ("b", "passed"), ("c", "not_run")])
    );
    let step = &report["report"]["jobs"][0]["steps"][0];
    assert_eq!(
        (step["outcome"].as_str(), step["code"].as_i64()),
        (Some("failed"), Some(3))
    );
    // A failed step is not remembered: it runs again.
    let (_, report) = r.run_json(&[]);
    assert_eq!(outcomes(&report)[0], ("a".into(), "failed".into()));
}

/// By default the first failure ends the run (HAL-2145): a job running alongside is stopped at
/// once, and nothing after it runs. Each says which job's failure stopped it.
#[test]
fn a_failure_stops_the_rest_of_the_run() {
    let r = Repo::new(
        "a: sleep 1; exit 3\nb: sleep 30\nc:\n  needs: [b]\n  run: echo never\nd: echo alone\ne:\n  needs: [d]\n  run: echo never\n",
    );
    let started = std::time::Instant::now();
    let (code, report) = r.run_json(&[]);
    assert_eq!(code, 1);
    assert!(
        started.elapsed().as_secs() < 15,
        "b was stopped, not waited for: {:?}",
        started.elapsed()
    );
    assert_eq!(
        outcomes(&report),
        pairs(&[
            ("a", "failed"),
            ("b", "cancelled"),
            ("d", "passed"),
            ("c", "not_run"),
            ("e", "not_run"),
        ])
    );
    let error = |id: &str| {
        report["report"]["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"] == id)
            .map(|j| j["error"].clone())
            .unwrap()
    };
    assert_eq!(error("b"), "stopped: the run failed: a failed");
    assert_eq!(error("c"), "the run failed: a failed");
    assert_eq!(error("e"), "the run failed: a failed");
}

/// Each workflow is its own run: one failing fast never stops another's jobs, even ones running
/// alongside at the same level (HAL-2145).
#[test]
fn a_failure_never_stops_another_workflow() {
    let r = Repo::new("legacy: echo old\n");
    std::fs::remove_file(r.path().join(".lorx/ci.yml")).unwrap();
    r.write(
        ".lorx/actions/ci.yml",
        "broken: exit 3\nslow: sleep 3\nafter:\n  needs: [slow]\n  run: echo never\n",
    );
    r.write(
        ".lorx/actions/docs.yml",
        "slow: sleep 3\nafter:\n  needs: [slow]\n  run: echo built\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "workflows"]);
    let (code, report) = r.run_json(&["--all", "--no-cache"]);
    assert_eq!(code, 1, "{report}");
    assert_eq!(
        outcomes(&report),
        pairs(&[
            ("ci:broken", "failed"),
            ("ci:slow", "cancelled"),
            ("docs:slow", "passed"),
            ("ci:after", "not_run"),
            ("docs:after", "passed"),
        ])
    );
}

#[test]
fn fail_fast_is_true_or_false() {
    let r = Repo::new("fail_fast: maybe\na: echo\n");
    let (code, out, err) = r.bit(&["ci", "check"]);
    assert_ne!(code, 0);
    assert!(
        format!("{out}{err}").contains("“fail_fast” is a workflow setting"),
        "{out}{err}"
    );
}

#[test]
fn a_job_past_its_timeout_is_stopped() {
    let r = Repo::new("slow:\n  timeout: 1s\n  run: sleep 30\n");
    let started = std::time::Instant::now();
    let (code, report) = r.run_json(&[]);
    assert_eq!(code, 1);
    assert!(started.elapsed().as_secs() < 15, "stopped at its timeout");
    assert_eq!(
        report["report"]["jobs"][0]["steps"][0]["outcome"],
        "timed_out"
    );
}

#[test]
fn a_timeout_stops_what_the_step_started_too() {
    // The shell starts a sleep in the background, which holds the output open: stopping only
    // the shell would leave the run waiting for it.
    let r = Repo::new("slow:\n  timeout: 1s\n  run: sleep 30 & sleep 30; wait\n");
    let started = std::time::Instant::now();
    let (code, report) = r.run_json(&[]);
    assert_eq!(code, 1);
    assert!(
        started.elapsed().as_secs() < 15,
        "took {:?}",
        started.elapsed()
    );
    assert_eq!(
        report["report"]["jobs"][0]["steps"][0]["outcome"],
        "timed_out"
    );
}

#[test]
fn a_path_filtered_job_reruns_when_anything_it_could_read_changes() {
    // paths decide when a job runs, not what it reads: this one reads src/ too.
    let r = Repo::new("docs:\n  paths: [docs/**]\n  run: cat src/main.rs docs/guide.md\n");
    let (_, report) = r.run_json(&["docs"]);
    assert_eq!(outcomes(&report), pairs(&[("docs", "passed")]));
    let (_, report) = r.run_json(&["docs"]);
    assert_eq!(outcomes(&report), pairs(&[("docs", "cached")]));
    r.write("src/main.rs", "fn main() { println!(); }\n");
    let (_, report) = r.run_json(&["docs"]);
    assert_eq!(
        outcomes(&report),
        pairs(&[("docs", "passed")]),
        "not a stale cache hit"
    );
}

#[test]
fn named_jobs_run_with_what_they_need_and_the_list_shows_the_cache() {
    let logdir = tempfile::tempdir().unwrap();
    let log = logdir.path().join("log");
    let r = Repo::new(&ci_with_log(&log));
    let (code, report) = r.run_json(&["docs"]);
    assert_eq!(code, 0);
    assert_eq!(
        outcomes(&report),
        pairs(&[("lint", "passed"), ("docs", "passed")])
    );
    // Scheduled jobs can be run by name.
    let (code, report) = r.run_json(&["nightly"]);
    assert_eq!(
        (code, outcomes(&report)),
        (0, pairs(&[("nightly", "passed")]))
    );

    let (code, out, _) = r.bit(&["run", "--list", "--all"]);
    assert_eq!(code, 0);
    assert!(out.contains("Level 1") && out.contains("Level 2"), "{out}");
    assert!(out.contains("docs (cached: would be skipped)"), "{out}");
    assert!(!out.contains("code (cached"), "code never ran: {out}");
    assert!(out.contains("scheduled nightly (0 3 * * *)"), "{out}");

    let (code, _, err) = r.bit(&["run", "nope"]);
    assert_ne!(code, 0);
    assert!(err.contains("there is no job “nope”"), "{err}");
}

#[test]
fn ci_check_places_problems_on_their_lines() {
    let r = Repo::new(
        "a:\n  needs: [nope]\n  run: echo\n  colour: red\nb:\n  needs: [c]\n  run: echo\nc:\n  needs: [b]\n  run: echo\n",
    );
    let (code, out, err) = r.bit(&["ci", "check"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        err.contains(".lorx/ci.yml:2:11: error: a needs “nope”, which isn't a job in this file."),
        "{err}"
    );
    assert!(
        err.contains(".lorx/ci.yml:4:3: warning: Unknown key “colour” in a. It will be ignored."),
        "{err}"
    );
    assert!(
        err.contains(
            ".lorx/ci.yml:5:1: error: These jobs need each other, so none can start: b, c."
        ),
        "{err}"
    );
    // And bit run refuses to start on it.
    let (code, _, err) = r.bit(&["run"]);
    assert_ne!(code, 0);
    assert!(err.contains("have errors"), "{err}");

    // In its new place, a valid workflow checks clean.
    std::fs::remove_file(r.path().join(".lorx/ci.yml")).unwrap();
    r.write(
        ".lorx/actions/ci.yml",
        "a: echo\nb:\n  needs: [a]\n  run: echo\n",
    );
    let (code, out, _) = r.bit(&["ci", "check"]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("Valid · 1 workflow (ci) · 2 jobs in 2 levels · 2 per push"),
        "{out}"
    );
    let (_, out, _) = r.bit(&["ci", "check", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["valid"], true);
    assert_eq!(v["levels"], serde_json::json!([["a"], ["b"]]));
}

fn container_tool() -> Option<PathBuf> {
    ["docker", "podman"].into_iter().find_map(|t| {
        let ok = Command::new(t)
            .args(["info"])
            .output()
            .is_ok_and(|o| o.status.success());
        ok.then(|| PathBuf::from(t))
    })
}

#[test]
fn a_job_with_an_image_runs_in_a_container() {
    if container_tool().is_none() {
        eprintln!("skipped: neither docker nor podman is available");
        return;
    }
    let r = Repo::new(
        "alpine:\n  image: alpine:3\n  run: cat /etc/alpine-release && test -f src/main.rs && echo in-$MATRIX_X\n  matrix:\n    x: [one]\n",
    );
    let (code, out, err) = r.bit(&["run", "--all"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        err.contains("in-one"),
        "the checkout and the matrix are there: {err}"
    );
}

/// HAL-1621: every .lorx/actions/*.yml is a workflow, all planned together; a step several jobs
/// share runs once (the others wait for it and take its result).
#[test]
fn workflows_in_lorx_actions_run_together_and_share_steps() {
    let logdir = tempfile::tempdir().unwrap();
    let log = logdir.path().join("log");
    let shared = |wf: &str| {
        format!(
            "build:\n  steps:\n    - name: setup\n      run: sleep 1 && echo setup >> {l}\n    - name: deps\n      run: echo deps >> {l}\n    - name: {wf}-only\n      run: echo {wf} >> {l}\n",
            l = log.display()
        )
    };
    let r = Repo::new("legacy: echo old\n");
    std::fs::remove_file(r.path().join(".lorx/ci.yml")).unwrap();
    r.write(".lorx/actions/ci.yml", &shared("ci"));
    r.write(".lorx/actions/release.yml", &shared("release"));
    r.write(".lorx/actions/docs.yml", &shared("docs"));
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "workflows"]);

    let (code, out, _) = r.bit(&["ci", "check"]);
    assert_eq!(code, 0);
    assert!(out.contains("3 workflows (ci, docs, release)"), "{out}");

    let (code, report) = r.run_json(&["--all"]);
    assert_eq!(code, 0, "{report}");
    let ids: Vec<String> = outcomes(&report).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, ["ci:build", "docs:build", "release:build"]);
    let mut lines = log_lines(&log);
    lines.sort();
    // Shared steps once each; each workflow's own step once.
    assert_eq!(
        lines,
        ["ci", "deps", "docs", "release", "setup"],
        "{lines:?}"
    );

    // Names: plain when one workflow has the job, workflow:job always, and --workflow.
    let (_, report) = r.run_json(&["release:build", "--no-cache"]);
    assert_eq!(outcomes(&report), pairs(&[("release:build", "passed")]));
    let (code, _, err) = r.bit(&["run", "build"]);
    assert_ne!(code, 0);
    assert!(err.contains("say which, like ci:build"), "{err}");
    let (_, report) = r.run_json(&["--workflow", "docs", "--all"]);
    assert_eq!(outcomes(&report).len(), 1);

    // The graph.
    let (code, out, _) = r.bit(&["ci", "graph", "--all"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("flowchart LR"), "{out}");
    assert!(
        out.contains("[\"ci:build\"]") && out.contains("class n0 cached"),
        "{out}"
    );
    let (_, out, _) = r.bit(&["ci", "graph", "--all", "--format", "json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["nodes"].as_array().unwrap().len(), 3);
}

#[test]
fn the_old_place_still_runs_with_a_warning() {
    let r = Repo::new("a: echo old place\n");
    let (code, out, err) = r.bit(&["ci", "check"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        err.contains(".lorx/ci.yml:1:1: warning: Workflows live in .lorx/actions/ now"),
        "{err}"
    );
    let (code, report) = r.run_json(&[]);
    assert_eq!((code, outcomes(&report)), (0, pairs(&[("a", "passed")])));
}

/// A failure stops what needs it, not jobs of other workflows (as on the server, where each
/// workflow is its own run).
#[test]
fn a_failure_in_one_workflow_leaves_the_others_alone() {
    let r = Repo::new("x: echo\n");
    std::fs::remove_file(r.path().join(".lorx/ci.yml")).unwrap();
    r.write(
        ".lorx/actions/ci.yml",
        "lint: exit 1\ntest:\n  needs: [lint]\n  run: echo test\n",
    );
    r.write(
        ".lorx/actions/docs.yml",
        "prep: echo prep\nbuild:\n  needs: [prep]\n  run: echo docs\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "two"]);
    let (code, report) = r.run_json(&["--all"]);
    assert_eq!(code, 1);
    let mut o = outcomes(&report);
    o.sort();
    assert_eq!(
        o,
        pairs(&[
            ("ci:lint", "failed"),
            ("ci:test", "not_run"),
            ("docs:build", "passed"),
            ("docs:prep", "passed"),
        ])
    );
}

/// A shared step that fails fails for every job that shares it, with no job left waiting; and a
/// job whose own timeout runs out while it waits stops at its timeout.
#[test]
fn a_shared_step_that_fails_or_outlasts_a_timeout_never_hangs() {
    let r = Repo::new("x: echo\n");
    std::fs::remove_file(r.path().join(".lorx/ci.yml")).unwrap();
    let job = "j:\n  steps:\n    - name: shared\n      run: sleep 1 && exit 7\n";
    r.write(".lorx/actions/a.yml", job);
    r.write(".lorx/actions/b.yml", job);
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "shared failing"]);
    let started = std::time::Instant::now();
    let (code, report) = r.run_json(&["--all"]);
    assert_eq!(code, 1);
    assert!(started.elapsed().as_secs() < 10);
    assert!(
        outcomes(&report).iter().all(|(_, o)| o == "failed"),
        "{report}"
    );

    r.write(
        ".lorx/actions/a.yml",
        "j:\n  steps:\n    - name: shared\n      run: sleep 4\n",
    );
    r.write(
        ".lorx/actions/b.yml",
        "j:\n  timeout: 1s\n  steps:\n    - name: shared\n      run: sleep 4\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "slow shared"]);
    let (_, report) = r.run_json(&["--all"]);
    let jobs = report["report"]["jobs"].as_array().unwrap();
    let b = jobs.iter().find(|j| j["id"] == "b:j").unwrap();
    assert_eq!(b["outcome"], "failed", "{report}");
    assert!(
        b["seconds"].as_f64().unwrap() < 3.0,
        "b stopped at its own timeout: {b}"
    );
    assert_eq!(b["steps"][0]["outcome"], "timed_out");
}

#[test]
fn a_file_given_by_name_keeps_its_name_and_its_place() {
    let r = Repo::new("x: echo\n");
    r.write("ci.local.yml", "a:\n  needs: [nope]\n  run: echo\n");
    let (code, _, err) = r.bit(&["ci", "check", "--file", "ci.local.yml"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("ci.local.yml:2:11: error: a needs “nope”"),
        "{err}"
    );
}

#[test]
fn a_step_knows_its_workflow_even_when_there_is_only_one() {
    // As on a runner: LORX_WORKFLOW is set whether or not the repository has other workflows.
    let r = Repo::new("");
    r.write(
        ".lorx/actions/ci.yml",
        "wf: echo \"wf=$LORX_WORKFLOW job=$LORX_JOB\"\n",
    );
    r.git(&["add", "-A"]);
    r.git(&["commit", "-qm", "one workflow"]);
    let (code, out, err) = r.bit(&["run", "wf", "--no-cache"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(format!("{out}{err}").contains("wf=ci job=wf"), "{out}{err}");
}

/// HAL-2345: `bit run` gives a job the secrets it names from the environment, else from a
/// gitignored `.lorx/secrets.env`. They are masked in its output and never cached; a job that
/// doesn't name one doesn't see it; a tracked, unignored or symlinked file is refused, and a
/// secret found nowhere fails its job, naming it.
#[test]
fn bit_run_takes_secrets_from_the_environment_or_an_ignored_file() {
    let r = Repo::new(concat!(
        "deploy:\n  secrets: [DEPLOY_TOKEN, API_KEY]\n  steps:\n    - name: deploy\n",
        "      run: echo \"token=$DEPLOY_TOKEN key=$API_KEY\"; printf %s \"$DEPLOY_TOKEN$API_KEY\" | wc -c | tr -d ' ' | sed 's/^/length=/'\n",
        "build:\n  steps:\n    - name: build\n      run: echo \"build sees ${DEPLOY_TOKEN:-nothing}\"\n",
    ));
    let token = "tok-9f8e7d6c5b4a";
    let key = "key-from-the-file-31";
    let unset = &[("DEPLOY_TOKEN", token)];
    // The step's output lines, without the job tag bit puts in front.
    let has_line = |err: &str, want: &str| {
        err.lines()
            .any(|l| l.trim_end().ends_with(&format!("│ {want}")))
    };

    // Found nowhere: the job fails, naming what it lacks.
    let (code, _, err) = r.bit_with(&["run", "--all"], unset);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("API_KEY"), "{err}");
    assert!(!err.contains(token), "{err}");

    // In the file, but git doesn't ignore it: refused, and the run never starts.
    r.write(
        ".lorx/secrets.env",
        &format!("# local only\nAPI_KEY=\"{key}\"\n"),
    );
    let (code, _, err) = r.bit_with(&["run", "--all"], unset);
    assert_ne!(code, 0);
    assert!(
        err.contains("not ignored by git") && err.contains(".gitignore"),
        "{err}"
    );
    assert!(!err.contains(key), "{err}");

    // Ignored: the environment's and the file's both reach the step, masked; the job that
    // doesn't name the secret doesn't see it, though it is exported in bit's environment.
    r.write(".gitignore", ".lorx/secrets.env\n");
    r.git(&["add", ".gitignore"]);
    r.git(&["commit", "-qm", "ignore secrets"]);
    let (code, out, err) = r.bit_with(&["run", "--all"], unset);
    assert_eq!(code, 0, "{out}{err}");
    assert!(has_line(&err, "token=*** key=***"), "{err}");
    let both = format!("length={}", token.len() + key.len());
    assert!(has_line(&err, &both), "the step had the real values: {err}");
    assert!(has_line(&err, "build sees nothing"), "{err}");
    assert!(!err.contains(token) && !err.contains(key), "{err}");

    // Never cached: the same run again runs the step again.
    let (code, _, err) = r.bit_with(&["run", "--all"], unset);
    assert_eq!(code, 0, "{err}");
    assert!(has_line(&err, &both), "the step ran again: {err}");

    // The environment wins over the file; an empty variable counts as unset; and bit finds the
    // file from a subdirectory of the checkout.
    let from_env = "key-from-the-environment";
    let (code, _, err) = r.bit_with(
        &["run", "--all"],
        &[("DEPLOY_TOKEN", token), ("API_KEY", from_env)],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        has_line(&err, &format!("length={}", token.len() + from_env.len())),
        "{err}"
    );
    std::fs::create_dir_all(r.path().join("src/deep")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bit"))
        .args(["run", "--all"])
        .current_dir(r.path().join("src/deep"))
        .env("XDG_CACHE_HOME", r.cache.path())
        .env("HOME", r.cache.path())
        .env("BIT_NO_UPDATE_CHECK", "1")
        .env("NO_COLOR", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("DEPLOY_TOKEN", token)
        .env("API_KEY", "")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    assert!(
        has_line(&err, &both),
        "an empty API_KEY fell through to the file: {err}"
    );

    // A symlink, which could point at a tracked file: refused.
    std::fs::rename(r.path().join(".lorx/secrets.env"), r.path().join("dev.env")).unwrap();
    std::os::unix::fs::symlink("../dev.env", r.path().join(".lorx/secrets.env")).unwrap();
    let (code, _, err) = r.bit_with(&["run", "--all"], unset);
    assert_ne!(code, 0);
    assert!(err.contains("symbolic link"), "{err}");
    std::fs::remove_file(r.path().join(".lorx/secrets.env")).unwrap();
    std::fs::rename(r.path().join("dev.env"), r.path().join(".lorx/secrets.env")).unwrap();

    // Tracked: refused with how to fix it, even when the environment has every secret.
    r.git(&["add", "-f", ".lorx/secrets.env"]);
    let (code, _, err) = r.bit_with(
        &["run", "--all"],
        &[("DEPLOY_TOKEN", token), ("API_KEY", from_env)],
    );
    assert_ne!(code, 0);
    assert!(
        err.contains("tracked by git") && err.contains("git rm --cached"),
        "{err}"
    );
    assert!(!err.contains(key), "{err}");
}

#[test]
fn a_line_of_invalid_utf8_does_not_stop_the_rest_of_the_log() {
    let r = Repo::new("j: printf 'before\\n'; printf '\\377\\376\\n'; printf 'after\\n'\n");
    let (code, out, err) = r.bit(&["run", "--all", "--no-cache"]);
    assert_eq!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("before"), "{text}");
    assert!(text.contains("after"), "{text}");
}

#[test]
fn a_matrix_past_the_cap_is_refused_before_anything_runs() {
    let axes: String = (0..17)
        .map(|i| format!("v{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let other: String = (0..16)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let r = Repo::new(&format!(
        "t:\n  matrix:\n    a: [{axes}]\n    b: [{other}]\n  run: echo should-not-run\n"
    ));
    let (code, out, err) = r.bit(&["run", "--all"]);
    assert_ne!(code, 0, "{out}{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("more than the 256 allowed"), "{text}");
    assert!(!text.contains("should-not-run"), "{text}");
}

fn spawn_run(repo: &Repo) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_bit"))
        .args(["run", "--all", "--no-cache"])
        .current_dir(repo.path())
        .env("XDG_CACHE_HOME", repo.cache.path())
        .env("HOME", repo.cache.path())
        .env("BIT_NO_UPDATE_CHECK", "1")
        .env("NO_COLOR", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait_for_pidfile(path: &Path, within: std::time::Duration) -> i32 {
    let start = std::time::Instant::now();
    loop {
        if let Ok(s) = std::fs::read_to_string(path)
            && let Ok(pid) = s.trim().parse::<i32>()
            && pid > 0
        {
            return pid;
        }
        if start.elapsed() > within {
            panic!("{} never appeared", path.display());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn pid_alive(pid: i32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn group_alive(pgid: i32) -> bool {
    // `--` so a negative PGID is not parsed as a kill option (`kill -0 -123` succeeds even
    // when that group is gone on util-linux).
    Command::new("kill")
        .args(["-0", "--", &format!("-{pgid}")])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn stop_and_assert_step_gone(repo: &Repo, signal: &str, times: u32) {
    let mut child = spawn_run(repo);
    let shell = wait_for_pidfile(
        &repo.path().join("step.pid"),
        std::time::Duration::from_secs(10),
    );
    let sleep = wait_for_pidfile(
        &repo.path().join("sleep.pid"),
        std::time::Duration::from_secs(10),
    );
    assert!(pid_alive(shell), "the step shell should be running");
    assert!(pid_alive(sleep), "the step descendant should be running");
    assert!(
        group_alive(shell),
        "the step process group should be running"
    );
    for i in 0..times {
        let sent = Command::new("kill")
            .args([signal, &child.id().to_string()])
            .status()
            .unwrap();
        // The second signal can race with exit after the first; the first must land.
        if i == 0 {
            assert!(sent.success());
        }
    }
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            let _ = child.kill();
            panic!("bit run did not exit after {signal}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(
        !status.success(),
        "a cancelled bit run must not exit 0: {status}"
    );
    // The shell, its descendant, and the whole process group are gone.
    let gone_by = std::time::Instant::now();
    while pid_alive(shell) || pid_alive(sleep) || group_alive(shell) {
        if gone_by.elapsed() > std::time::Duration::from_secs(5) {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{shell}")])
                .status();
            panic!(
                "step processes still alive after {signal}: shell={shell} sleep={sleep} group={}",
                group_alive(shell)
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

const SLOW_WITH_CHILD: &str =
    "slow: \"echo $$ > step.pid; sleep 30 & echo $! > sleep.pid; wait\"\n";

#[test]
fn bit_run_sigint_stops_the_running_step_process_group() {
    let r = Repo::new(SLOW_WITH_CHILD);
    stop_and_assert_step_gone(&r, "-INT", 1);
}

#[test]
fn bit_run_sigterm_stops_the_running_step_process_group() {
    let r = Repo::new(SLOW_WITH_CHILD);
    stop_and_assert_step_gone(&r, "-TERM", 1);
}

#[test]
fn bit_run_second_signal_kills_the_step_process_group() {
    let r = Repo::new(SLOW_WITH_CHILD);
    stop_and_assert_step_gone(&r, "-INT", 2);
}
