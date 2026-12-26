//! Engine and executor: DAG order, skipped dependents, matrix runs, timeouts, cancellation,
//! fail-fast vs keep_going, secret masking, step failure, non-UTF-8 logs, and local vs runner
//! (`run` vs `run_spec`) parity.

#![cfg(unix)]

use std::{
    collections::BTreeMap,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use lorx_actions::{
    Trigger,
    local::{Event, JobOutcome, LocalRunner, StepOutcome},
    parse, plan,
    spec::JobSpec,
};
use zeroize::Zeroizing;

fn runner(root: &Path) -> LocalRunner {
    LocalRunner {
        root: root.to_path_buf(),
        cache: None,
        reuse: true,
        container: None,
        cancel: None,
        workflow: None,
        cache_scope: None,
        secrets: BTreeMap::new(),
    }
}

fn push() -> Trigger {
    Trigger::Push {
        branch: "main".into(),
        changed: None,
    }
}

fn run_yaml(root: &Path, yaml: &str) -> (lorx_actions::local::Report, Vec<Event>) {
    let parsed = parse(yaml);
    assert!(parsed.is_valid(), "workflow errors: {:?}", parsed.problems);
    let p = plan(&parsed.workflow, &push());
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    let runner = runner(root);
    let (tx, rx) = mpsc::channel();
    let report = runner.run(&parsed.workflow, &p, &tx);
    drop(tx);
    (report, rx.into_iter().collect())
}

fn outcomes(report: &lorx_actions::local::Report) -> Vec<(String, JobOutcome)> {
    report
        .jobs
        .iter()
        .map(|j| (j.id.clone(), j.outcome))
        .collect()
}

fn lines_of(events: &[Event], id: &str) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Line { id: i, line } if i == id => Some(line.clone()),
            _ => None,
        })
        .collect()
}

fn job<'a>(
    report: &'a lorx_actions::local::Report,
    id: &str,
) -> &'a lorx_actions::local::JobResult {
    report
        .jobs
        .iter()
        .find(|j| j.id == id)
        .unwrap_or_else(|| panic!("no job {id} in {:?}", outcomes(report)))
}

#[test]
fn jobs_run_in_dag_order() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("order.log");
    let yaml = format!(
        "a: echo a >> {log}\n\
         b:\n  needs: [a]\n  run: echo b >> {log}\n\
         c:\n  needs: [b]\n  run: echo c >> {log}\n",
        log = log.display()
    );
    let (report, _) = run_yaml(dir.path(), &yaml);
    assert!(report.passed, "{:?}", outcomes(&report));
    assert_eq!(
        outcomes(&report),
        [
            ("a".into(), JobOutcome::Passed),
            ("b".into(), JobOutcome::Passed),
            ("c".into(), JobOutcome::Passed),
        ]
    );
    let text = std::fs::read_to_string(&log).unwrap();
    assert_eq!(text, "a\nb\nc\n");
}

#[test]
fn a_failed_dependency_is_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
fail_fast: false
a: exit 4
b:
  needs: [a]
  run: echo never
c: echo alongside
";
    let (report, _) = run_yaml(dir.path(), yaml);
    assert!(!report.passed);
    assert_eq!(job(&report, "a").outcome, JobOutcome::Failed);
    assert_eq!(job(&report, "b").outcome, JobOutcome::NotRun);
    assert_eq!(
        job(&report, "b").error.as_deref(),
        Some("a job it needs did not pass")
    );
    assert_eq!(job(&report, "c").outcome, JobOutcome::Passed);
    match &job(&report, "a").steps[0].outcome {
        StepOutcome::Failed { code: Some(4), .. } => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_matrix_expands_and_each_instance_sees_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
t:
  matrix:
    os: [linux, macos]
    rust: [stable, nightly]
  run: echo \"$MATRIX_OS $MATRIX_RUST\"
";
    let (report, events) = run_yaml(dir.path(), yaml);
    assert!(report.passed, "{:?}", outcomes(&report));
    let ids: Vec<_> = report.jobs.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "t (os=linux, rust=stable)",
            "t (os=linux, rust=nightly)",
            "t (os=macos, rust=stable)",
            "t (os=macos, rust=nightly)",
        ]
    );
    for (id, want) in [
        ("t (os=linux, rust=stable)", "linux stable"),
        ("t (os=linux, rust=nightly)", "linux nightly"),
        ("t (os=macos, rust=stable)", "macos stable"),
        ("t (os=macos, rust=nightly)", "macos nightly"),
    ] {
        assert_eq!(job(&report, id).outcome, JobOutcome::Passed);
        assert!(
            lines_of(&events, id).iter().any(|l| l == want),
            "{id}: {:?}",
            lines_of(&events, id)
        );
    }
}

#[test]
fn a_job_past_its_timeout_is_stopped_and_later_steps_are_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
slow:
  timeout: 1s
  steps:
    - sleep 20
    - echo never
";
    let started = Instant::now();
    let (report, _) = run_yaml(dir.path(), yaml);
    assert!(started.elapsed() < Duration::from_secs(15), "timeout hung");
    assert!(!report.passed);
    let slow = job(&report, "slow");
    assert_eq!(slow.outcome, JobOutcome::Failed);
    assert!(matches!(
        slow.steps[0].outcome,
        StepOutcome::TimedOut { .. }
    ));
    assert_eq!(slow.steps[1].outcome, StepOutcome::NotRun);
}

#[test]
fn cancellation_stops_a_running_step_and_later_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
slow: sleep 20
after:
  needs: [slow]
  run: echo never
";
    let parsed = parse(yaml);
    let p = plan(&parsed.workflow, &push());
    let cancel = Arc::new(AtomicBool::new(false));
    let mut r = runner(dir.path());
    r.cancel = Some(cancel.clone());
    let (tx, rx) = mpsc::channel();
    let flag = cancel.clone();
    std::thread::spawn(move || {
        // Wait until the long step has started, then cancel.
        for ev in rx {
            if matches!(ev, Event::StepStarted { .. }) {
                std::thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::Relaxed);
                break;
            }
        }
    });
    let started = Instant::now();
    let report = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "cancel hung: {:?}",
        started.elapsed()
    );
    assert!(!report.passed);
    assert_eq!(job(&report, "slow").outcome, JobOutcome::Cancelled);
    assert!(matches!(
        job(&report, "slow").steps[0].outcome,
        StepOutcome::Cancelled { .. }
    ));
    assert_eq!(job(&report, "after").outcome, JobOutcome::Cancelled);
}

#[test]
fn cancellation_of_the_last_level_does_not_report_success() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "slow: sleep 20\n";
    let parsed = parse(yaml);
    let p = plan(&parsed.workflow, &push());
    let cancel = Arc::new(AtomicBool::new(false));
    let mut r = runner(dir.path());
    r.cancel = Some(cancel.clone());
    let (tx, rx) = mpsc::channel();
    let flag = cancel.clone();
    std::thread::spawn(move || {
        for ev in rx {
            if matches!(ev, Event::StepStarted { .. }) {
                std::thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::Relaxed);
                break;
            }
        }
    });
    let started = Instant::now();
    let report = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "cancel hung: {:?}",
        started.elapsed()
    );
    assert_eq!(job(&report, "slow").outcome, JobOutcome::Cancelled);
    assert!(
        !report.passed,
        "a cancelled last-level job must not pass: {:?}",
        outcomes(&report)
    );
}

#[test]
fn cancellation_kills_a_background_descendant_holding_the_log_pipe() {
    let dir = tempfile::tempdir().unwrap();
    // The shell exits immediately; `sleep` keeps stdout open.
    let yaml = "slow: \"sleep 30 & echo started\"\n";
    let parsed = parse(yaml);
    let p = plan(&parsed.workflow, &push());
    let cancel = Arc::new(AtomicBool::new(false));
    let mut r = runner(dir.path());
    r.cancel = Some(cancel.clone());
    let (tx, rx) = mpsc::channel();
    let flag = cancel.clone();
    std::thread::spawn(move || {
        for ev in rx {
            if matches!(&ev, Event::Line { line, .. } if line == "started") {
                std::thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::Relaxed);
                break;
            }
        }
    });
    let started = Instant::now();
    let report = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "cancel hung on a background descendant: {:?}",
        started.elapsed()
    );
    assert!(!report.passed);
    assert_eq!(job(&report, "slow").outcome, JobOutcome::Cancelled);
    assert!(matches!(
        job(&report, "slow").steps[0].outcome,
        StepOutcome::Cancelled { .. }
    ));
}

#[test]
fn a_cancelled_waiter_does_not_start_the_shared_step() {
    let dir = tempfile::tempdir().unwrap();
    git_init(dir.path());
    let cache = tempfile::tempdir().unwrap();
    let marker = dir.path().join("started.out");
    let yaml = format!(
        "fail_fast: false\n\
         a: echo started >> {marker}; sleep 20\n\
         b: echo started >> {marker}; sleep 20\n",
        marker = marker.display()
    );
    let parsed = parse(&yaml);
    assert!(parsed.is_valid(), "{:?}", parsed.problems);
    let p = plan(&parsed.workflow, &push());
    let cancel = Arc::new(AtomicBool::new(false));
    let mut r = runner(dir.path());
    r.cache = Some(lorx_actions::cache::Store::new(cache.path()));
    r.reuse = true;
    r.cancel = Some(cancel.clone());
    let (tx, _rx) = mpsc::channel();
    let flag = cancel.clone();
    let marker_wait = marker.clone();
    std::thread::spawn(move || {
        // Cancel once the shared step has started and the other job has had time to wait.
        let began = Instant::now();
        while !marker_wait.exists() {
            if began.elapsed() > Duration::from_secs(10) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(200));
        flag.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let report = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "cancel hung: {:?}",
        started.elapsed()
    );
    assert!(!report.passed, "{:?}", outcomes(&report));
    let text = std::fs::read_to_string(&marker).unwrap_or_default();
    assert_eq!(
        text.lines().count(),
        1,
        "the waiting job started the shared step after cancel: {text:?} {:?}",
        outcomes(&report)
    );
}

fn git_init(root: &Path) {
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn fail_fast_stops_jobs_running_alongside_keep_going_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let fail_fast = "\
a: sleep 0.2; exit 3
b: sleep 20
c:
  needs: [b]
  run: echo never
";
    let started = Instant::now();
    let (report, _) = run_yaml(dir.path(), fail_fast);
    assert!(started.elapsed() < Duration::from_secs(15));
    assert_eq!(job(&report, "a").outcome, JobOutcome::Failed);
    assert_eq!(job(&report, "b").outcome, JobOutcome::Cancelled);
    assert_eq!(job(&report, "c").outcome, JobOutcome::NotRun);

    let keep = "\
fail_fast: false
a: exit 3
b: echo alongside
c:
  needs: [a]
  run: echo never
";
    let (report, _) = run_yaml(dir.path(), keep);
    assert_eq!(job(&report, "a").outcome, JobOutcome::Failed);
    assert_eq!(job(&report, "b").outcome, JobOutcome::Passed);
    assert_eq!(job(&report, "c").outcome, JobOutcome::NotRun);
}

#[test]
fn secrets_reach_the_step_masked_and_job_env_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
deploy:
  secrets: [DEPLOY_TOKEN]
  env:
    MODE: prod
  run: echo \"mode=$MODE token=$DEPLOY_TOKEN\"
build:
  run: echo \"build sees ${DEPLOY_TOKEN:-unset}\"
";
    let parsed = parse(yaml);
    let p = plan(&parsed.workflow, &push());
    let mut r = runner(dir.path());
    r.secrets.insert(
        "DEPLOY_TOKEN".into(),
        Zeroizing::new("tok-9f8e7d6c5b4a".into()),
    );
    let (tx, rx) = mpsc::channel();
    let report = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    let events: Vec<_> = rx.into_iter().collect();
    assert!(report.passed, "{:?}", outcomes(&report));
    let deploy = lines_of(&events, "deploy");
    assert!(
        deploy.iter().any(|l| l == "mode=prod token=***"),
        "{deploy:?}"
    );
    assert!(
        !deploy.iter().any(|l| l.contains("tok-9f8e7d6c5b4a")),
        "{deploy:?}"
    );
    let build = lines_of(&events, "build");
    assert!(build.iter().any(|l| l == "build sees unset"), "{build:?}");
}

#[test]
fn a_failed_step_skips_the_rest_of_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
j:
  steps:
    - name: boom
      run: exit 9
    - name: later
      run: echo never
";
    let (report, events) = run_yaml(dir.path(), yaml);
    let j = job(&report, "j");
    assert_eq!(j.outcome, JobOutcome::Failed);
    match &j.steps[0].outcome {
        StepOutcome::Failed { code: Some(9), .. } => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(j.steps[1].outcome, StepOutcome::NotRun);
    assert!(
        !lines_of(&events, "j").iter().any(|l| l == "never"),
        "{:?}",
        lines_of(&events, "j")
    );
}

#[test]
fn non_utf8_output_does_not_stop_log_capture() {
    let dir = tempfile::tempdir().unwrap();
    // A line of invalid UTF-8 between two valid ones: capture must keep going.
    let yaml = "j: printf 'before\\n'; printf '\\377\\376\\n'; printf 'after\\n'\n";
    let (report, events) = run_yaml(dir.path(), yaml);
    assert!(report.passed, "{:?}", outcomes(&report));
    let lines = lines_of(&events, "j");
    assert!(lines.iter().any(|l| l == "before"), "{lines:?}");
    assert!(lines.iter().any(|l| l == "after"), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains('\u{FFFD}')),
        "lossy replacement: {lines:?}"
    );
}

#[test]
fn local_run_and_runner_run_spec_agree_on_the_same_job() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "\
fail_fast: false
ok:
  env:
    GREETING: hello
  steps:
    - echo \"$GREETING from $LORX_JOB\"
    - echo done
bad:
  steps:
    - echo starting
    - exit 5
    - echo never
";
    let parsed = parse(yaml);
    let p = plan(&parsed.workflow, &push());
    let r = runner(dir.path());

    let (tx, rx) = mpsc::channel();
    let local = r.run(&parsed.workflow, &p, &tx);
    drop(tx);
    let local_events: Vec<_> = rx.into_iter().collect();

    for inst in p.instances() {
        let spec = JobSpec::new(&parsed.workflow.jobs[&inst.job], inst);
        let (tx, rx) = mpsc::channel();
        let remote = r.run_spec(&spec, None, &tx);
        drop(tx);
        let remote_events: Vec<_> = rx.into_iter().collect();
        let local_job = job(&local, &inst.id);
        assert_eq!(
            remote.outcome, local_job.outcome,
            "{}: local {:?} runner {:?}",
            inst.id, local_job.outcome, remote.outcome
        );
        assert_eq!(remote.steps.len(), local_job.steps.len());
        for (a, b) in remote.steps.iter().zip(&local_job.steps) {
            assert_eq!(a.name, b.name);
            assert_eq!(
                std::mem::discriminant(&a.outcome),
                std::mem::discriminant(&b.outcome),
                "{} / {}: {:?} vs {:?}",
                inst.id,
                a.name,
                a.outcome,
                b.outcome
            );
        }
        let local_lines = lines_of(&local_events, &inst.id);
        let remote_lines = lines_of(&remote_events, &inst.id);
        assert_eq!(local_lines, remote_lines, "{}", inst.id);
    }
}

#[test]
fn a_missing_secret_fails_the_job_before_any_step() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "deploy:\n  secrets: [MISSING]\n  run: echo never\n";
    let (report, events) = run_yaml(dir.path(), yaml);
    let d = job(&report, "deploy");
    assert_eq!(d.outcome, JobOutcome::Failed);
    assert!(d.steps.is_empty());
    assert!(
        d.error.as_deref().unwrap_or("").contains("MISSING"),
        "{:?}",
        d.error
    );
    assert!(lines_of(&events, "deploy").is_empty());
}

#[test]
fn ci_markers_are_in_the_step_environment() {
    let dir = tempfile::tempdir().unwrap();
    let yaml = "j: echo \"CI=$CI LORX=$LORX JOB=$LORX_JOB\"\n";
    let (report, events) = run_yaml(dir.path(), yaml);
    assert!(report.passed);
    assert!(
        lines_of(&events, "j")
            .iter()
            .any(|l| l == "CI=true LORX=true JOB=j"),
        "{:?}",
        lines_of(&events, "j")
    );
}
