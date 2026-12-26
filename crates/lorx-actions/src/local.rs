//! Running a plan on this machine (HAL-1505): what `bit run` does, and what the runners will do
//! remotely with the same plan. Each level's jobs run together; a job's steps run in order, each
//! skipped when its cache key has passed before; a job with an `image` runs in a container
//! (docker or podman) with the checkout mounted, any other in the host's shell. The first
//! failure lets its level finish and stops the levels after it.

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use zeroize::Zeroizing;

use crate::{
    cache::{self, Passed, Store},
    plan::{Instance, Plan},
    workflow::{Job, Workflow},
};

/// Whether a step's key has passed before (what `bit run --list` shows).
pub fn is_cached(store: &Store, key: &str) -> bool {
    store.passed(key).is_some()
}

/// The keys of a job instance's steps, as a run would compute them (`digest`: the job's
/// [`cache::files_digest`]), for the checkout at `root` with `container` (`docker`/`podman`).
/// `workflow` names the workflow when the plan is of one (its jobs are then not `workflow:job`).
/// An image not pulled yet is keyed by its tag here: nothing can have passed in it anyway.
pub fn step_keys(
    job: &Job,
    inst: &Instance,
    digest: &str,
    workflow: Option<&str>,
    root: &std::path::Path,
    container: Option<&str>,
) -> Vec<String> {
    let env = job_env(job, inst, workflow);
    let inputs = KeyInputs::new(job, root, container, &env, false);
    let mut previous = String::new();
    job.steps
        .iter()
        .map(|step| {
            let measured = inputs.measure(&step.run, job);
            previous = cache::step_key(&cache::StepInputs {
                previous: &previous,
                command: &step.run,
                env: &env,
                image: inputs.image.as_deref(),
                files: digest,
                tools: &measured.text,
            });
            previous.clone()
        })
        .collect()
}

/// What a job's step keys need beyond its commands and files (HAL-2272): a container job's
/// image by digest, or, for a job in this machine's shell, the tools its steps call.
/// A workflow's stop (HAL-2145): raised by the first of its jobs to fail when it fails fast, and
/// read by its other jobs, which stop and say which job's failure stopped them.
#[derive(Default)]
struct Stop {
    raised: AtomicBool,
    by: std::sync::Mutex<Option<String>>,
}

impl Stop {
    /// Stops the workflow because `job` failed; a later failure leaves the first as the cause.
    fn raise(&self, job: &str) {
        self.by
            .lock()
            .expect("never poisoned")
            .get_or_insert_with(|| job.to_owned());
        self.raised.store(true, Ordering::Relaxed);
    }

    /// The job whose failure stopped the workflow, once one has.
    fn by(&self) -> Option<String> {
        self.by.lock().expect("never poisoned").clone()
    }
}

/// When a running step must end early: its job's timeout passes, or (`stop`) the job is cancelled
/// or its workflow fails fast.
#[derive(Clone, Copy)]
struct Halt<'a> {
    deadline: Option<Instant>,
    stop: &'a AtomicBool,
}

struct KeyInputs<'a> {
    image: Option<String>,
    toolbox: Option<crate::tools::Toolbox<'a>>,
}

impl<'a> KeyInputs<'a> {
    /// `pull`: fetch an image that isn't here yet to learn its digest (a run is about to pull
    /// it anyway); otherwise its tag stands in.
    fn new(
        job: &Job,
        root: &'a std::path::Path,
        container: Option<&str>,
        env: &'a BTreeMap<String, String>,
        pull: bool,
    ) -> KeyInputs<'a> {
        match (&job.image, container) {
            (Some(image), Some(tool)) => KeyInputs {
                image: Some(image_digest(tool, image, pull).unwrap_or_else(|| image.clone())),
                toolbox: None,
            },
            // No container tool: the job can't run, and fails before any key matters.
            (Some(image), None) => KeyInputs {
                image: Some(image.clone()),
                toolbox: None,
            },
            (None, _) => KeyInputs {
                image: None,
                toolbox: Some(crate::tools::Toolbox::new(root, env)),
            },
        }
    }

    fn measure(&self, script: &str, job: &Job) -> crate::tools::Measured {
        self.toolbox
            .as_ref()
            .map(|t| t.measure(script, &job.cache_inputs))
            .unwrap_or_default()
    }
}

/// `image`'s id as `tool` has it (`sha256:…`), pulling it first when `pull` and it isn't here.
/// `None` when it can't be had: the tag stands in.
fn image_digest(tool: &str, image: &str, pull: bool) -> Option<String> {
    let inspect = || {
        Command::new(tool)
            .args(["image", "inspect", "--format", "{{.Id}}", image])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|id| !id.is_empty())
    };
    inspect().or_else(|| {
        if !pull {
            return None;
        }
        let pulled = Command::new(tool)
            .args(["pull", "-q", image])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if pulled { inspect() } else { None }
    })
}

/// Steps running now, by key: a job reaching a step another job is already running waits for
/// it and takes its result, instead of doing the same work twice at once.
#[derive(Default)]
struct Flights {
    running: std::sync::Mutex<BTreeMap<String, std::sync::Arc<Flight>>>,
}

#[derive(Default)]
struct Flight {
    done: std::sync::Mutex<bool>,
    wake: std::sync::Condvar,
}

/// Lands a flight when dropped.
struct Landing<'a> {
    flights: &'a Flights,
    key: Option<String>,
}

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        if let Some(k) = &self.key {
            self.flights.land(k);
        }
    }
}

enum Turn {
    /// Nobody else is running it: run it, then call [`Flights::land`].
    Mine,
    /// Another job ran it while this one waited.
    Waited,
    /// The job's own deadline came while it waited.
    OutOfTime,
}

impl Flights {
    /// Claims `key`, or waits (until `deadline`, if any) for the job running it.
    fn take_off(&self, key: &str, deadline: Option<Instant>) -> Turn {
        let flight = {
            let mut running = self.running.lock().expect("never poisoned");
            match running.get(key) {
                Some(f) => f.clone(),
                None => {
                    running.insert(key.to_owned(), std::sync::Arc::new(Flight::default()));
                    return Turn::Mine;
                }
            }
        };
        let mut done = flight.done.lock().expect("never poisoned");
        while !*done {
            match deadline {
                Some(d) => {
                    let left = d.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Turn::OutOfTime;
                    }
                    done = flight
                        .wake
                        .wait_timeout(done, left)
                        .expect("never poisoned")
                        .0;
                }
                None => done = flight.wake.wait(done).expect("never poisoned"),
            }
        }
        Turn::Waited
    }

    fn land(&self, key: &str) {
        if let Some(f) = self.running.lock().expect("never poisoned").remove(key) {
            *f.done.lock().expect("never poisoned") = true;
            f.wake.notify_all();
        }
    }
}

/// How a step went.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum StepOutcome {
    Passed {
        seconds: f64,
    },
    /// Its key passed before; not run.
    Cached,
    Failed {
        seconds: f64,
        code: Option<i32>,
    },
    TimedOut {
        seconds: f64,
    },
    /// Stopped because the job was cancelled while it ran.
    Cancelled {
        seconds: f64,
    },
    /// An earlier step of the job failed, or the job was cancelled before it.
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepResult {
    pub name: String,
    pub key: String,
    #[serde(flatten)]
    pub outcome: StepOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobOutcome {
    Passed,
    /// Every step was cached.
    Cached,
    Failed,
    /// A level before it failed.
    NotRun,
    /// Cancelled while it ran (or before it started).
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobResult {
    pub id: String,
    pub outcome: JobOutcome,
    pub steps: Vec<StepResult>,
    pub seconds: f64,
    /// Why it could not start, when it could not.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub jobs: Vec<JobResult>,
    pub passed: bool,
    pub seconds: f64,
}

/// What the run tells whoever watches it, as it happens.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    JobStarted {
        id: String,
    },
    StepStarted {
        id: String,
        step: String,
    },
    StepCached {
        id: String,
        step: String,
        /// The tool versions it matched on (`rustc 1.98.1`), when it called any (HAL-2272).
        inputs: Vec<String>,
    },
    /// One line a step printed (stdout and stderr both).
    Line {
        id: String,
        line: String,
    },
    JobFinished {
        result: JobResult,
    },
    /// Jobs failed. `fail_fast`: their workflows stop, running jobs included; otherwise only the
    /// jobs that need them will not run.
    Stopping {
        failed: Vec<String>,
        fail_fast: bool,
    },
}

/// The container tool to use: `LORX_CONTAINER` (docker or podman), else the first on PATH.
pub fn container_tool() -> Option<String> {
    if let Ok(t) = std::env::var("LORX_CONTAINER")
        && !t.is_empty()
    {
        return Some(t);
    }
    ["docker", "podman"]
        .into_iter()
        .find(|t| {
            Command::new(t)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
        .map(str::to_owned)
}

/// The workflow a job of a plan belongs to: the part before `workflow:job`, or "" when the plan
/// is of one workflow and its jobs are not qualified.
fn workflow_of(job: &str) -> &str {
    job.split_once(crate::workflows::SEP).map_or("", |(w, _)| w)
}

pub struct LocalRunner {
    /// The checkout.
    pub root: PathBuf,
    /// Where passing steps are remembered; `None` remembers nothing.
    pub cache: Option<Store>,
    /// Skip steps the cache says passed (`bit run --no-cache` runs them all, and still
    /// remembers them).
    pub reuse: bool,
    pub container: Option<String>,
    /// Set to stop: the running step's processes are stopped and later steps don't run (a
    /// runner sets it when its job is cancelled). `None` for runs nobody cancels.
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The workflow every job belongs to, when the plan is of one: its jobs are not written
    /// `workflow:job` then, and steps still get `LORX_WORKFLOW` as on a runner.
    pub workflow: Option<String>,
    /// What a container job's `cache:` volumes are named after, with the directory and the
    /// image: on a runner, the repository, so every job of it shares them (its checkout is new
    /// for each job, HAL-1739); `None` names them after the checkout, as `bit run` wants.
    pub cache_scope: Option<String>,
    /// Secret values by name (HAL-1622): a runner's from its lease, `bit run`'s from the
    /// environment or `.lorx/secrets.env`. A job gets only the ones its `secrets:` names, in its
    /// steps' environment and nowhere else; every value is masked in what the job prints.
    /// Values are wiped when the runner is dropped.
    pub secrets: BTreeMap<String, Zeroizing<String>>,
}

impl LocalRunner {
    /// What every line a job prints is masked with: all the secrets this runner holds.
    fn masker(&self) -> crate::secrets::Masker {
        crate::secrets::Masker::new(self.secrets.values().map(|v| v.as_str()))
    }

    /// See [`LocalRunner::cache_scope`].
    fn scope(&self) -> String {
        self.cache_scope
            .clone()
            .unwrap_or_else(|| self.root.display().to_string())
    }

    /// Whether to stop: the runner cancelled the job, or (`stop`) another job of its workflow
    /// failed and the workflow fails fast.
    fn cancelled(&self, stop: &AtomicBool) -> bool {
        stop.load(Ordering::Relaxed)
            || self
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::Relaxed))
    }

    /// Runs one job as the server planned it (what a runner leases), telling `events` as it
    /// goes: the same engine, step by step, as [`LocalRunner::run`] uses for a whole plan.
    /// `workflow` is the workflow it belongs to (for `LORX_WORKFLOW`).
    pub fn run_spec(
        &self,
        spec: &crate::spec::JobSpec,
        workflow: Option<&str>,
        events: &mpsc::Sender<Event>,
    ) -> JobResult {
        let job = spec.to_job();
        let inst = Instance {
            id: spec.id.clone(),
            job: match workflow {
                Some(w) => format!("{w}{}{}", crate::workflows::SEP, spec.job),
                None => spec.job.clone(),
            },
            matrix: spec.matrix.clone(),
            needs: Vec::new(),
        };
        let digest = self
            .cache
            .as_ref()
            .map(|_| cache::files_digest(&self.root, None).map_err(|e| e.to_string()));
        self.run_job(
            &job,
            &inst,
            digest,
            events,
            &Flights::default(),
            // On a runner, the server stops the job: it cancels it at a heartbeat.
            &Stop::default(),
        )
    }

    /// Runs `plan` (made from `workflow`), telling `events` as it goes.
    pub fn run(&self, workflow: &Workflow, plan: &Plan, events: &mpsc::Sender<Event>) -> Report {
        let started = Instant::now();
        let flights = &Flights::default();
        let mut results: Vec<JobResult> = Vec::new();
        let mut failed = false;
        // What every step reads, for its cache key: the whole checkout (a job's `paths` say when
        // it runs, not what its commands read: `cargo test -p x` reads x's dependencies too).
        // Worked out once, and only when there is a cache to use.
        let digest: Option<Result<String, String>> = self
            .cache
            .as_ref()
            .map(|_| cache::files_digest(&self.root, None).map_err(|e| e.to_string()));
        // Jobs that did not pass: what needs them does not run. Each workflow is its own run, as on
        // the server: a failure never stops another workflow's jobs. Within a workflow that fails
        // fast (the default, HAL-2145) the first failure stops the rest of it, running jobs
        // included; with `fail_fast: false`, only what needs the failed job.
        let mut not_passed: std::collections::BTreeSet<String> = Default::default();
        // Each workflow's stop.
        let stops: BTreeMap<&str, Stop> = workflow
            .jobs
            .keys()
            .map(|j| (workflow_of(j), Stop::default()))
            .collect();
        let stopped_by = |inst: &Instance| stops[workflow_of(&inst.job)].by();
        let cancelled = || {
            self.cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::Relaxed))
        };
        for level in &plan.levels {
            // Ctrl-C / a runner cancel: jobs not yet started do not start.
            if cancelled() {
                for inst in level {
                    let r = JobResult {
                        id: inst.id.clone(),
                        outcome: JobOutcome::Cancelled,
                        steps: Vec::new(),
                        seconds: 0.0,
                        error: Some("cancelled".to_owned()),
                    };
                    let _ = events.send(Event::JobFinished { result: r.clone() });
                    results.push(r);
                }
                failed = true;
                continue;
            }
            let (blocked, ready): (Vec<&Instance>, Vec<&Instance>) =
                level.iter().partition(|inst| {
                    inst.needs.iter().any(|n| not_passed.contains(n)) || stopped_by(inst).is_some()
                });
            for inst in blocked {
                let error = match stopped_by(inst) {
                    Some(failed) => format!("the run failed: {failed} failed"),
                    None => "a job it needs did not pass".to_owned(),
                };
                let r = JobResult {
                    id: inst.id.clone(),
                    outcome: JobOutcome::NotRun,
                    steps: Vec::new(),
                    seconds: 0.0,
                    error: Some(error),
                };
                not_passed.insert(inst.id.clone());
                let _ = events.send(Event::JobFinished { result: r.clone() });
                results.push(r);
            }
            let level_results: Vec<JobResult> = std::thread::scope(|s| {
                let handles: Vec<_> = ready
                    .iter()
                    .map(|inst| {
                        let job = &workflow.jobs[&inst.job];
                        let digest = digest.clone();
                        let tx = events.clone();
                        let stop = &stops[workflow_of(&inst.job)];
                        s.spawn(move || {
                            let r = self.run_job(job, inst, digest, &tx, flights, stop);
                            // Fails fast: stop the workflow's other jobs now, not at the level's end.
                            if r.outcome == JobOutcome::Failed && !job.keep_going {
                                stop.raise(&inst.id);
                            }
                            r
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("a job thread never panics"))
                    .collect()
            });
            // Said once for the failures that stop their whole workflow, once for those that stop
            // only what needs them.
            let (mut stops_all, mut stops_after) = (Vec::new(), Vec::new());
            for r in level_results
                .iter()
                .filter(|r| r.outcome == JobOutcome::Failed)
            {
                let keep_going = ready
                    .iter()
                    .find(|i| i.id == r.id)
                    .is_some_and(|i| workflow.jobs[&i.job].keep_going);
                if keep_going {
                    &mut stops_after
                } else {
                    &mut stops_all
                }
                .push(r.id.clone());
            }
            results.extend(level_results);
            // A cancelled job in the last level never hits the next-level cancel check, so
            // `passed` has to treat Cancelled as a failure here.
            if results.iter().any(|r| r.outcome == JobOutcome::Cancelled) {
                failed = true;
            }
            for (failures, fail_fast) in [(stops_all, true), (stops_after, false)] {
                if !failures.is_empty() {
                    failed = true;
                    not_passed.extend(failures.iter().cloned());
                    let _ = events.send(Event::Stopping {
                        failed: failures,
                        fail_fast,
                    });
                }
            }
        }
        Report {
            passed: !failed,
            jobs: results,
            seconds: started.elapsed().as_secs_f64(),
        }
    }

    fn run_job(
        &self,
        job: &Job,
        inst: &Instance,
        digest: Option<Result<String, String>>,
        events: &mpsc::Sender<Event>,
        flights: &Flights,
        stop: &Stop,
    ) -> JobResult {
        let started = Instant::now();
        let _ = events.send(Event::JobStarted {
            id: inst.id.clone(),
        });
        let finish = |outcome: JobOutcome, steps: Vec<StepResult>, error: Option<String>| {
            // Stopped because another job of its workflow failed: it says which, in the result
            // and in the event that reports it.
            let error = error.or_else(|| {
                (outcome == JobOutcome::Cancelled)
                    .then(|| stop.by())
                    .flatten()
                    .filter(|failed| *failed != inst.id)
                    .map(|failed| format!("stopped: the run failed: {failed} failed"))
            });
            let r = JobResult {
                id: inst.id.clone(),
                outcome,
                steps,
                seconds: started.elapsed().as_secs_f64(),
                error,
            };
            let _ = events.send(Event::JobFinished { result: r.clone() });
            r
        };
        let digest = match digest {
            Some(Ok(d)) => Some(d),
            None => None,
            Some(Err(e)) => {
                return finish(
                    JobOutcome::Failed,
                    Vec::new(),
                    Some(format!("reading the checkout for the step cache: {e}")),
                );
            }
        };
        if job.image.is_some() && self.container.is_none() {
            return finish(
                JobOutcome::Failed,
                Vec::new(),
                Some(format!(
                    "{} runs in the image {}, and neither docker nor podman is installed (or set LORX_CONTAINER)",
                    job.name,
                    job.image.as_deref().unwrap_or_default()
                )),
            );
        }
        let env = job_env(job, inst, self.workflow.as_deref());
        // Secrets it names that this runner does not have: it does not start without them.
        let missing: Vec<&String> = job
            .secrets
            .iter()
            .filter(|n| !self.secrets.contains_key(*n))
            .collect();
        if !missing.is_empty() {
            return finish(
                JobOutcome::Failed,
                Vec::new(),
                Some(format!(
                    "{} needs secrets that are not here: {}",
                    job.name,
                    missing
                        .iter()
                        .map(|n| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            );
        }
        // A job with secrets is never cached (HAL-1622): its steps get no key, so nothing is
        // looked up, remembered or shared with another job's run of the same step. Such steps
        // deploy or publish, and a key made from a secret would be a fingerprint of it.
        let digest = if job.secrets.is_empty() { digest } else { None };
        // Nor does it mount the repository's cache volumes: any branch's job can write to them,
        // so they could hand it something planted, or keep what it wrote with a secret in hand.
        if !job.secrets.is_empty() && job.image.is_some() && !job.cache.is_empty() {
            let _ = events.send(Event::Line {
                id: inst.id.clone(),
                line: "(cache: not mounted, since a job with secrets shares no cache)".into(),
            });
        }
        // Only with a cache: no key, nothing to measure.
        let inputs = digest
            .is_some()
            .then(|| KeyInputs::new(job, &self.root, self.container.as_deref(), &env, true));
        let deadline = job.timeout_secs.map(|s| started + Duration::from_secs(s));
        let mut steps = Vec::new();
        let mut broken = false;
        let mut all_cached = true;
        let mut cancelled = false;
        let mut previous = String::new();
        for step in &job.steps {
            // No key without a cache: nothing is looked up or remembered.
            let measured = inputs
                .as_ref()
                .map(|i| i.measure(&step.run, job))
                .unwrap_or_default();
            let key = digest
                .as_deref()
                .map(|files| {
                    cache::step_key(&cache::StepInputs {
                        previous: &previous,
                        command: &step.run,
                        env: &env,
                        image: inputs.as_ref().and_then(|i| i.image.as_deref()),
                        files,
                        tools: &measured.text,
                    })
                })
                .unwrap_or_default();
            previous = key.clone();
            if !broken && self.cancelled(&stop.raised) {
                broken = true;
                cancelled = true;
            }
            if broken {
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::NotRun,
                });
                continue;
            }
            // The same step running in another job right now: wait for it, and take its result
            // if it passed; if it did not, claim it and run it here. Only the job that claimed a
            // step lands it.
            let shareable = !key.is_empty() && self.reuse && self.cache.is_some();
            let mut claimed = false;
            let mut out_of_time = false;
            if shareable {
                loop {
                    match flights.take_off(&key, deadline) {
                        Turn::Mine => {
                            claimed = true;
                            break;
                        }
                        Turn::OutOfTime => {
                            out_of_time = true;
                            break;
                        }
                        Turn::Waited => {
                            let _ = events.send(Event::Line {
                                id: inst.id.clone(),
                                line: format!(
                                    "(waited for the same step running in another job: {})",
                                    step.name
                                ),
                            });
                            if self
                                .cache
                                .as_ref()
                                .is_some_and(|c| c.passed(&key).is_some())
                            {
                                break;
                            }
                        }
                    }
                }
            }
            // Lands when this step is done with, waking any job waiting on it.
            let _landing = Landing {
                flights,
                key: claimed.then(|| key.clone()),
            };
            if out_of_time {
                all_cached = false;
                broken = true;
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::TimedOut {
                        seconds: started.elapsed().as_secs_f64(),
                    },
                });
                continue;
            }
            // A waiter can wake after cancel: do not claim-and-run, and do not start a step
            // that was claimed just as the stop arrived.
            if !broken && self.cancelled(&stop.raised) {
                broken = true;
                cancelled = true;
            }
            if broken {
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::NotRun,
                });
                continue;
            }
            if self.reuse
                && !key.is_empty()
                && let Some(store) = &self.cache
                && store.passed(&key).is_some()
            {
                let _ = events.send(Event::StepCached {
                    id: inst.id.clone(),
                    step: step.name.clone(),
                    inputs: measured.summary.clone(),
                });
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::Cached,
                });
                continue;
            }
            if self.cancelled(&stop.raised) {
                cancelled = true;
                broken = true;
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::NotRun,
                });
                continue;
            }
            all_cached = false;
            let _ = events.send(Event::StepStarted {
                id: inst.id.clone(),
                step: step.name.clone(),
            });
            let outcome = self.run_step(
                job,
                inst,
                &step.run,
                &env,
                events,
                Halt {
                    deadline,
                    stop: &stop.raised,
                },
            );
            if let StepOutcome::Passed { seconds } = outcome
                && !key.is_empty()
                && let Some(store) = &self.cache
                && let Err(e) = store.record(
                    &key,
                    &Passed {
                        job: inst.id.clone(),
                        step: step.name.clone(),
                        seconds,
                        at: now(),
                    },
                )
            {
                let _ = events.send(Event::Line {
                    id: inst.id.clone(),
                    line: format!("(could not remember that this step passed: {e})"),
                });
            }
            if matches!(outcome, StepOutcome::Cancelled { .. }) {
                cancelled = true;
            }
            if !matches!(outcome, StepOutcome::Passed { .. }) {
                broken = true;
            }
            steps.push(StepResult {
                name: step.name.clone(),
                key,
                outcome,
            });
        }
        let outcome = if cancelled {
            JobOutcome::Cancelled
        } else if broken {
            JobOutcome::Failed
        } else if all_cached {
            JobOutcome::Cached
        } else {
            JobOutcome::Passed
        };
        finish(outcome, steps, None)
    }

    fn run_step(
        &self,
        job: &Job,
        inst: &Instance,
        script: &str,
        env: &BTreeMap<String, String>,
        events: &mpsc::Sender<Event>,
        halt: Halt<'_>,
    ) -> StepOutcome {
        let started = Instant::now();
        // Its secrets, beside the environment its cache key was made from, never in it; and on
        // the step's own process environment, never on a command line, which any local user
        // can read.
        let secrets: Vec<(&String, &Zeroizing<String>)> = job
            .secrets
            .iter()
            .filter_map(|n| Some((n, self.secrets.get(n)?)))
            .collect();
        let masker = self.masker();
        // A container gets a name, so a timeout can stop the container itself (killing the
        // docker client leaves it running), and an init, so signals reach its processes.
        let container_name = format!("lorx-step-{}-{}", std::process::id(), unique());
        let mut cmd = match (&job.image, &self.container) {
            (Some(image), Some(tool)) => {
                let mut c = Command::new(tool);
                c.args([
                    "run",
                    "--rm",
                    "-i",
                    "--init",
                    "--workdir",
                    "/work",
                    "--name",
                ]);
                c.arg(&container_name);
                c.arg("--volume")
                    .arg(format!("{}:/work", self.root.display()));
                // A job with secrets mounts none: see run_job.
                for dir in job.cache.iter().filter(|_| job.secrets.is_empty()) {
                    c.arg("--volume").arg(format!(
                        "{}:/work/{}",
                        volume_name(&self.scope(), dir, image),
                        dir.trim_start_matches("./")
                    ));
                }
                for (k, v) in env {
                    if !secrets.iter().any(|(n, _)| *n == k) {
                        c.arg("--env").arg(format!("{k}={v}"));
                    }
                }
                // By name only: docker and podman take the value from their own environment.
                for (k, v) in &secrets {
                    c.arg("--env").arg(k.as_str()).env(k, v.as_str());
                }
                c.args([image.as_str(), "sh", "-ec", script]);
                c
            }
            _ => {
                let mut c = shell(script);
                // A host step inherits this process's environment: the secrets its job doesn't
                // name are taken out of it (with `bit run` they may be exported in the shell),
                // before its own `env:`, which may set the same name to something else.
                for k in self.secrets.keys().filter(|k| !job.secrets.contains(k)) {
                    c.env_remove(k);
                }
                c.current_dir(&self.root).envs(env);
                for (k, v) in &secrets {
                    c.env(k, v.as_str());
                }
                c
            }
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group: a timeout stops everything the step started, not just the
        // shell (a forked `bun` or `cargo` would otherwise hold the output open and run on).
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = events.send(Event::Line {
                    id: inst.id.clone(),
                    line: format!("could not start: {e}"),
                });
                return StepOutcome::Failed {
                    seconds: started.elapsed().as_secs_f64(),
                    code: None,
                };
            }
        };
        let _tracked = track_step(child.id());
        let pipes: Vec<Box<dyn std::io::Read + Send>> = vec![
            Box::new(child.stdout.take().expect("piped")),
            Box::new(child.stderr.take().expect("piped")),
        ];
        let readers: Vec<_> = pipes
            .into_iter()
            .map(|p| {
                let tx = events.clone();
                let id = inst.id.clone();
                let masker = masker.clone();
                std::thread::spawn(move || {
                    emit_lines(p, &tx, &id, &masker);
                })
            })
            .collect();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) => {}
                Err(_) => break None,
            }
            let cancelled = self.cancelled(halt.stop);
            if cancelled || halt.deadline.is_some_and(|d| Instant::now() >= d) {
                self.stop_step(job, &mut child, &container_name, readers);
                let seconds = started.elapsed().as_secs_f64();
                return if cancelled {
                    StepOutcome::Cancelled { seconds }
                } else {
                    StepOutcome::TimedOut { seconds }
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // The shell can exit while a background descendant still holds the pipes. Keep
        // watching cancel and the deadline until the readers finish, then kill the group.
        loop {
            if readers.iter().all(|r| r.is_finished()) {
                break;
            }
            let cancelled = self.cancelled(halt.stop);
            if cancelled || halt.deadline.is_some_and(|d| Instant::now() >= d) {
                self.stop_step(job, &mut child, &container_name, readers);
                let seconds = started.elapsed().as_secs_f64();
                return if cancelled {
                    StepOutcome::Cancelled { seconds }
                } else {
                    StepOutcome::TimedOut { seconds }
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for r in readers {
            let _ = r.join();
        }
        let seconds = started.elapsed().as_secs_f64();
        match status {
            Some(s) if s.success() => StepOutcome::Passed { seconds },
            Some(s) => StepOutcome::Failed {
                seconds,
                code: s.code(),
            },
            None => StepOutcome::Failed {
                seconds,
                code: None,
            },
        }
    }

    fn stop_step(
        &self,
        job: &Job,
        child: &mut std::process::Child,
        container_name: &str,
        readers: Vec<std::thread::JoinHandle<()>>,
    ) {
        if let (Some(_), Some(tool)) = (&job.image, &self.container) {
            kill_container(tool, container_name);
        }
        kill_tree(child);
        let _ = child.wait();
        for r in readers {
            let _ = r.join();
        }
    }
}

/// Forwards every line a step prints. Invalid UTF-8 is decoded lossily so one bad byte does
/// not stop capture of the rest of the log (`BufRead::lines` would).
fn emit_lines(
    pipe: impl std::io::Read,
    events: &mpsc::Sender<Event>,
    id: &str,
    masker: &crate::secrets::Masker,
) {
    let mut reader = BufReader::new(pipe);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                }
                if buf.last() == Some(&b'\r') {
                    buf.pop();
                }
                let line = String::from_utf8_lossy(&buf);
                let _ = events.send(Event::Line {
                    id: id.to_owned(),
                    line: masker.mask(&line),
                });
            }
            Err(_) => break,
        }
    }
}

/// How long a container `kill` may take before cancellation gives up on the runtime.
const CONTAINER_KILL_WAIT: Duration = Duration::from_secs(2);

/// PIDs of steps this process is running, so a second stop signal can kill their groups
/// before `bit run` exits.
static STEP_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

struct TrackedStep(u32);

impl Drop for TrackedStep {
    fn drop(&mut self) {
        STEP_PIDS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|p| *p != self.0);
    }
}

fn track_step(pid: u32) -> TrackedStep {
    STEP_PIDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(pid);
    TrackedStep(pid)
}

/// Kills every step this process is still running. Used when a second stop signal arrives
/// before the engine has finished cancelling.
pub fn kill_running_steps() {
    let pids = STEP_PIDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for pid in pids {
        kill_pid_tree(pid);
    }
}

/// Asks the container runtime to stop `name`, and does not wait forever if it hangs.
fn kill_container(tool: &str, name: &str) {
    let mut cmd = Command::new(tool);
    cmd.args(["kill", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut killer) = cmd.spawn() else {
        return;
    };
    let until = Instant::now() + CONTAINER_KILL_WAIT;
    loop {
        match killer.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) if Instant::now() >= until => {
                let _ = killer.kill();
                let _ = killer.wait();
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Stops a step and everything it started: its whole process group on Unix, the process
/// tree on Windows.
fn kill_tree(child: &mut std::process::Child) {
    kill_pid_tree(child.id());
    let _ = child.kill();
}

fn kill_pid_tree(pid: u32) {
    #[cfg(unix)]
    {
        if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

/// A number no other step of this process has had.
fn unique() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A script in the host's shell: `sh -ec` (stop at the first failing command), or `cmd /C`.
fn shell(script: &str) -> Command {
    if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", script]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-ec", script]);
        c
    }
}

/// The job's environment: what it sets, the matrix as MATRIX_<AXIS>, and the CI markers.
fn job_env(job: &Job, inst: &Instance, workflow: Option<&str>) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("CI".to_owned(), "true".to_owned());
    env.insert("LORX".to_owned(), "true".to_owned());
    env.insert("LORX_JOB".to_owned(), inst.id.clone());
    // In a plan of several workflows a job is `workflow:job`; in one of a single workflow, the
    // runner is told which.
    if let Some(w) = inst
        .job
        .split_once(crate::workflows::SEP)
        .map(|(w, _)| w)
        .or(workflow)
    {
        env.insert("LORX_WORKFLOW".to_owned(), w.to_owned());
    }
    for (axis, value) in &inst.matrix {
        let name: String = axis
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        env.insert(format!("MATRIX_{name}"), value.clone());
    }
    env.extend(job.env.clone());
    env
}

/// The named volume a job's cache directory lives in, per checkout and directory.
/// The volume a container job's `cache:` directory `dir` lives in, for `scope` (the repository
/// on a runner, the checkout locally) and `image`: the same for every job of that repository
/// and image, so the cache is found again. The image is in it because a cache built in one
/// toolchain's image is no use, or harm, in another's.
pub fn volume_name(scope: &str, dir: &str, image: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = hex::encode(Sha256::digest(
        format!(
            "{scope}\0{}\0{image}",
            dir.trim_start_matches("./").trim_end_matches('/')
        )
        .as_bytes(),
    ));
    format!("lorx-cache-{}", &h[..16])
}

fn now() -> String {
    // Seconds since the epoch are enough for a record nobody parses.
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HAL-1739: on a runner every job has a checkout of its own; its cache volume must still
    /// be the same one, found again, and a different image must not share it.
    #[test]
    fn a_cache_volume_is_named_after_the_repository_not_the_checkout() {
        let a = volume_name("anna/app", "target", "rust:1");
        assert_eq!(a, volume_name("anna/app", "./target/", "rust:1"));
        assert_ne!(a, volume_name("anna/app", "target", "rust:2"));
        assert_ne!(a, volume_name("anna/web", "target", "rust:1"));
        assert_ne!(a, volume_name("anna/app", "node_modules", "rust:1"));
        assert!(a.starts_with("lorx-cache-") && a.len() == "lorx-cache-".len() + 16);

        // The runner names it from the repository whatever the work directory is.
        let runner = |root: &str| LocalRunner {
            root: PathBuf::from(root),
            cache: None,
            reuse: true,
            container: None,
            cancel: None,
            workflow: None,
            cache_scope: Some("anna/app".into()),
            secrets: Default::default(),
        };
        assert_eq!(runner("/w/job-1").scope(), runner("/w/job-2").scope());
        let local = LocalRunner {
            cache_scope: None,
            secrets: Default::default(),
            ..runner("/home/anna/app")
        };
        assert_eq!(local.scope(), "/home/anna/app");
    }

    /// A checkout with one committed file, fake `cargo`/`rustc` reporting the version in
    /// `bin/version`, and a step cache: for the HAL-2272 tests.
    struct Bench {
        dir: PathBuf,
        bin: PathBuf,
        runner: LocalRunner,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let dir = std::env::temp_dir().join(format!("lorx-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let repo = dir.join("repo");
            let bin = dir.join("bin");
            std::fs::create_dir_all(&repo).unwrap();
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(repo.join("main.rs"), "fn main() {}\n").unwrap();
            for args in [
                &["init", "-q"][..],
                &["add", "-A"],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@lorx.test",
                    "commit",
                    "-qm",
                    "c",
                ],
            ] {
                assert!(
                    Command::new("git")
                        .args(args)
                        .current_dir(&repo)
                        .status()
                        .unwrap()
                        .success()
                );
            }
            for tool in ["cargo", "rustc"] {
                let p = bin.join(tool);
                std::fs::write(
                    &p,
                    format!(
                        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo \"{tool} $(cat {})\"; else echo built; fi\n",
                        bin.join("version").display()
                    ),
                )
                .unwrap();
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            std::fs::write(bin.join("version"), "1.98.0\n").unwrap();
            let runner = LocalRunner {
                root: repo,
                cache: Some(Store::new(dir.join("cache"))),
                reuse: true,
                container: None,
                cancel: None,
                workflow: None,
                cache_scope: None,
                secrets: Default::default(),
            };
            Bench { dir, bin, runner }
        }

        /// Runs a one-step job; the step's outcome and any skip note.
        fn run(&self, command: &str, cache_inputs: &[&str]) -> (StepOutcome, Vec<String>) {
            let mut env = BTreeMap::new();
            env.insert(
                "PATH".to_owned(),
                format!(
                    "{}:{}",
                    self.bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            );
            let spec = crate::spec::JobSpec {
                id: "build".into(),
                job: "build".into(),
                matrix: BTreeMap::new(),
                steps: vec![crate::spec::SpecStep {
                    name: "build".into(),
                    run: command.into(),
                }],
                env,
                image: None,
                timeout_secs: None,
                cache: Vec::new(),
                cache_inputs: cache_inputs.iter().map(|s| (*s).to_owned()).collect(),
                artifacts: Vec::new(),
                secrets: Vec::new(),
                runner: None,
            };
            let (tx, rx) = mpsc::channel();
            let r = self.runner.run_spec(&spec, None, &tx);
            drop(tx);
            let note = rx
                .iter()
                .find_map(|e| match e {
                    Event::StepCached { inputs, .. } => Some(inputs),
                    _ => None,
                })
                .unwrap_or_default();
            (r.steps[0].outcome.clone(), note)
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// HAL-2272, done when: a new compiler on the machine, with no change to the repository,
    /// runs the step again instead of reusing the old compiler's pass.
    #[test]
    fn a_new_compiler_on_the_machine_runs_the_step_again() {
        let b = Bench::new("toolchain");
        assert!(matches!(
            b.run("cargo build", &[]).0,
            StepOutcome::Passed { .. }
        ));
        let (again, note) = b.run("cargo build", &[]);
        assert_eq!(again, StepOutcome::Cached);
        assert_eq!(note, ["cargo 1.98.0", "rustc 1.98.0"]);

        std::fs::write(b.bin.join("version"), "1.99.0\n").unwrap();
        assert!(
            matches!(b.run("cargo build", &[]).0, StepOutcome::Passed { .. }),
            "the upgraded compiler's build must run"
        );
        assert_eq!(b.run("cargo build", &[]).0, StepOutcome::Cached);
    }

    /// `cache_inputs:` puts what the files don't pin into the key.
    #[test]
    fn a_jobs_cache_inputs_are_part_of_its_steps_keys() {
        let b = Bench::new("inputs");
        let stamp = b.dir.join("stamp");
        std::fs::write(&stamp, "a\n").unwrap();
        let input = format!("cat {}", stamp.display());
        assert!(matches!(
            b.run("echo hi", &[&input]).0,
            StepOutcome::Passed { .. }
        ));
        assert_eq!(b.run("echo hi", &[&input]).0, StepOutcome::Cached);
        std::fs::write(&stamp, "b\n").unwrap();
        assert!(matches!(
            b.run("echo hi", &[&input]).0,
            StepOutcome::Passed { .. }
        ));
    }

    /// HAL-2344: a job's secret reaches its step's environment, is masked in everything the job
    /// prints, and keeps the step out of the cache; a secret the runner does not have fails the
    /// job before anything runs.
    #[test]
    fn a_job_s_secrets_reach_its_steps_masked_and_never_cached() {
        let mut b = Bench::new("secrets");
        b.runner.secrets.insert(
            "DEPLOY_TOKEN".into(),
            Zeroizing::new("tok-9f8e7d6c5b4a".into()),
        );
        b.runner
            .secrets
            .insert("UNNAMED".into(), Zeroizing::new("not-for-this-job".into()));
        let spec = |secrets: &[&str], run: &str| crate::spec::JobSpec {
            id: "deploy".into(),
            job: "deploy".into(),
            matrix: BTreeMap::new(),
            steps: vec![crate::spec::SpecStep {
                name: "deploy".into(),
                run: run.into(),
            }],
            env: BTreeMap::new(),
            image: None,
            timeout_secs: None,
            cache: Vec::new(),
            cache_inputs: Vec::new(),
            artifacts: Vec::new(),
            secrets: secrets.iter().map(|s| (*s).to_owned()).collect(),
            runner: None,
        };
        let run = |spec: &crate::spec::JobSpec| {
            let (tx, rx) = mpsc::channel();
            let r = b.runner.run_spec(spec, None, &tx);
            drop(tx);
            let lines: Vec<String> = rx
                .iter()
                .filter_map(|e| match e {
                    Event::Line { line, .. } => Some(line),
                    _ => None,
                })
                .collect();
            (r, lines)
        };
        let script = "echo \"token=$DEPLOY_TOKEN\"; echo \"other=${UNNAMED:-unset}\"; printf %s \"$DEPLOY_TOKEN\" | sha256sum | cut -c1-64";
        let job = spec(&["DEPLOY_TOKEN"], script);
        let (r, lines) = run(&job);
        assert_eq!(r.outcome, JobOutcome::Passed, "{lines:?}");
        assert_eq!(lines[0], "token=***");
        // A secret the job does not name is not in its environment.
        assert_eq!(lines[1], "other=unset");
        // The step had the real value: its hash is the value's.
        use sha2::Digest;
        assert_eq!(
            lines[2],
            hex::encode(sha2::Sha256::digest(b"tok-9f8e7d6c5b4a"))
        );
        // Again, with a cache: it runs again, never taken from or written to the cache.
        let (r, _) = run(&job);
        assert!(
            matches!(r.steps[0].outcome, StepOutcome::Passed { .. }),
            "{:?}",
            r.steps[0].outcome
        );
        assert!(
            r.steps[0].key.is_empty(),
            "a step with secrets has no cache key"
        );
        // A secret the runner does not have: the job fails before it starts, naming it.
        let (r, lines) = run(&spec(&["DEPLOY_TOKEN", "NOT_HERE"], "echo never"));
        assert_eq!(r.outcome, JobOutcome::Failed);
        assert!(r.steps.is_empty() && lines.is_empty(), "{lines:?}");
        assert!(
            r.error.as_deref().unwrap_or_default().contains("NOT_HERE"),
            "{:?}",
            r.error
        );
    }

    /// HAL-2344, in a container: a secret goes to docker by name, its value only in docker's own
    /// environment (a command line is readable by every local user), and the repository's
    /// cache volumes are not mounted for a job that has secrets.
    #[cfg(unix)]
    #[test]
    fn a_container_step_gets_its_secrets_by_name_and_no_cache_volume() {
        use std::os::unix::fs::PermissionsExt;
        let mut b = Bench::new("secrets-container");
        let args = b.dir.join("docker-args");
        let docker = b.dir.join("docker");
        std::fs::write(
            &docker,
            format!(
                "#!/bin/sh\n{{ echo ---; printf '%s\\n' \"$@\"; }} >> '{}'\nprintf %s \"$DEPLOY_TOKEN\" | sha256sum | cut -c1-64\n",
                args.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
        b.runner.container = Some(docker.display().to_string());
        b.runner.secrets.insert(
            "DEPLOY_TOKEN".into(),
            Zeroizing::new("tok-9f8e7d6c5b4a".into()),
        );
        let spec = |secrets: &[&str]| crate::spec::JobSpec {
            id: "deploy".into(),
            job: "deploy".into(),
            matrix: BTreeMap::new(),
            steps: vec![crate::spec::SpecStep {
                name: "deploy".into(),
                run: "make deploy".into(),
            }],
            env: BTreeMap::from([("MODE".to_owned(), "prod".to_owned())]),
            image: Some("alpine:3".into()),
            timeout_secs: None,
            cache: vec!["node_modules".into()],
            cache_inputs: Vec::new(),
            artifacts: Vec::new(),
            secrets: secrets.iter().map(|s| (*s).to_owned()).collect(),
            runner: None,
        };
        let run = |spec: &crate::spec::JobSpec| {
            let (tx, rx) = mpsc::channel();
            let r = b.runner.run_spec(spec, None, &tx);
            drop(tx);
            let lines: Vec<String> = rx
                .iter()
                .filter_map(|e| match e {
                    Event::Line { line, .. } => Some(line),
                    _ => None,
                })
                .collect();
            // The last `docker run`: the cache key may have asked docker other things first.
            let all = std::fs::read_to_string(&args).unwrap();
            let argv: Vec<String> = all
                .split("---\n")
                .filter(|call| call.starts_with("run\n"))
                .last()
                .expect("docker run was called")
                .lines()
                .map(str::to_owned)
                .collect();
            (r, lines, argv)
        };
        let (r, lines, argv) = run(&spec(&["DEPLOY_TOKEN"]));
        assert_eq!(r.outcome, JobOutcome::Passed, "{lines:?}");
        assert!(
            !argv.iter().any(|a| a.contains("tok-9f8e7d6c5b4a")),
            "a secret value on docker's command line: {argv:?}"
        );
        assert!(
            argv.windows(2)
                .any(|w| w[0] == "--env" && w[1] == "DEPLOY_TOKEN"),
            "{argv:?}"
        );
        assert!(
            argv.windows(2)
                .any(|w| w[0] == "--env" && w[1] == "MODE=prod"),
            "{argv:?}"
        );
        // Docker had the value: its hash is the value's.
        use sha2::Digest;
        let hash = hex::encode(sha2::Sha256::digest(b"tok-9f8e7d6c5b4a"));
        assert!(lines.contains(&hash), "{lines:?}");
        assert!(
            !argv.iter().any(|a| a.contains("node_modules")),
            "a job with secrets mounted a cache volume: {argv:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("cache: not mounted")),
            "{lines:?}"
        );
        // The same job without secrets mounts its cache, as before.
        let (r, _, argv) = run(&spec(&[]));
        assert_eq!(r.outcome, JobOutcome::Passed);
        assert!(
            argv.windows(2)
                .any(|w| w[0] == "--volume" && w[1].ends_with(":/work/node_modules")),
            "{argv:?}"
        );
    }

    /// A container runtime that never returns from `kill` must not pin cancellation.
    #[cfg(unix)]
    #[test]
    fn a_hanging_container_kill_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("hang-kill");
        std::fs::write(&tool, "#!/bin/sh\nsleep 30\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let started = Instant::now();
        kill_container(tool.to_str().unwrap(), "lorx-step");
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "container kill hung: {:?}",
            started.elapsed()
        );
    }
}
