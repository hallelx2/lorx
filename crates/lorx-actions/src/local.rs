//! Running a plan on this machine (HAL-1505): what `bit run` does, and what the runners will do
//! remotely with the same plan. Each level's jobs run together; a job's steps run in order, each
//! skipped when its cache key has passed before; a job with an `image` runs in a container
//! (docker or podman) with the checkout mounted, any other in the host's shell. The first
//! failure lets its level finish and stops the levels after it.

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use serde::Serialize;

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
/// [`cache::files_digest`]).
pub fn step_keys(job: &Job, inst: &Instance, digest: &str) -> Vec<String> {
    let env = job_env(job, inst);
    job.steps
        .iter()
        .enumerate()
        .map(|(n, step)| {
            cache::step_key(&cache::StepInputs {
                job: &job.name,
                step: n,
                command: &step.run,
                env: &env,
                image: job.image.as_deref(),
                matrix: &inst.matrix,
                files: digest,
            })
        })
        .collect()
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
    /// An earlier step of the job failed.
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
    },
    /// One line a step printed (stdout and stderr both).
    Line {
        id: String,
        line: String,
    },
    JobFinished {
        result: JobResult,
    },
    /// A level failed: the ones after it will not run.
    Stopping {
        failed: Vec<String>,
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

pub struct LocalRunner {
    /// The checkout.
    pub root: PathBuf,
    /// Where passing steps are remembered; `None` remembers nothing.
    pub cache: Option<Store>,
    /// Skip steps the cache says passed (`bit run --no-cache` runs them all, and still
    /// remembers them).
    pub reuse: bool,
    pub container: Option<String>,
}

impl LocalRunner {
    /// Runs `plan` (made from `workflow`), telling `events` as it goes.
    pub fn run(&self, workflow: &Workflow, plan: &Plan, events: &mpsc::Sender<Event>) -> Report {
        let started = Instant::now();
        let mut results: Vec<JobResult> = Vec::new();
        let mut failed = false;
        // What every step reads, for its cache key: the whole checkout (a job's `paths` say when
        // it runs, not what its commands read: `cargo test -p x` reads x's dependencies too).
        // Worked out once, and only when there is a cache to use.
        let digest: Option<Result<String, String>> = self
            .cache
            .as_ref()
            .map(|_| cache::files_digest(&self.root, None).map_err(|e| e.to_string()));
        for level in &plan.levels {
            if failed {
                for inst in level {
                    let r = JobResult {
                        id: inst.id.clone(),
                        outcome: JobOutcome::NotRun,
                        steps: Vec::new(),
                        seconds: 0.0,
                        error: None,
                    };
                    let _ = events.send(Event::JobFinished { result: r.clone() });
                    results.push(r);
                }
                continue;
            }
            let level_results: Vec<JobResult> = std::thread::scope(|s| {
                let handles: Vec<_> = level
                    .iter()
                    .map(|inst| {
                        let job = &workflow.jobs[&inst.job];
                        let digest = digest.clone();
                        let tx = events.clone();
                        s.spawn(move || self.run_job(job, inst, digest, &tx))
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("a job thread never panics"))
                    .collect()
            });
            let failures: Vec<String> = level_results
                .iter()
                .filter(|r| r.outcome == JobOutcome::Failed)
                .map(|r| r.id.clone())
                .collect();
            results.extend(level_results);
            if !failures.is_empty() {
                failed = true;
                let _ = events.send(Event::Stopping { failed: failures });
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
    ) -> JobResult {
        let started = Instant::now();
        let _ = events.send(Event::JobStarted {
            id: inst.id.clone(),
        });
        let finish = |outcome: JobOutcome, steps: Vec<StepResult>, error: Option<String>| {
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
        let env = job_env(job, inst);
        let deadline = job.timeout_secs.map(|s| started + Duration::from_secs(s));
        let mut steps = Vec::new();
        let mut broken = false;
        let mut all_cached = true;
        for (n, step) in job.steps.iter().enumerate() {
            // No key without a cache: nothing is looked up or remembered.
            let key = digest
                .as_deref()
                .map(|files| {
                    cache::step_key(&cache::StepInputs {
                        job: &job.name,
                        step: n,
                        command: &step.run,
                        env: &env,
                        image: job.image.as_deref(),
                        matrix: &inst.matrix,
                        files,
                    })
                })
                .unwrap_or_default();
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
                });
                steps.push(StepResult {
                    name: step.name.clone(),
                    key,
                    outcome: StepOutcome::Cached,
                });
                continue;
            }
            all_cached = false;
            let _ = events.send(Event::StepStarted {
                id: inst.id.clone(),
                step: step.name.clone(),
            });
            let outcome = self.run_step(job, inst, &step.run, &env, deadline, events);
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
            if !matches!(outcome, StepOutcome::Passed { .. }) {
                broken = true;
            }
            steps.push(StepResult {
                name: step.name.clone(),
                key,
                outcome,
            });
        }
        let outcome = if broken {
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
        deadline: Option<Instant>,
        events: &mpsc::Sender<Event>,
    ) -> StepOutcome {
        let started = Instant::now();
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
                for dir in &job.cache {
                    c.arg("--volume").arg(format!(
                        "{}:/work/{}",
                        volume_name(&self.root, dir),
                        dir.trim_start_matches("./")
                    ));
                }
                for (k, v) in env {
                    c.arg("--env").arg(format!("{k}={v}"));
                }
                c.args([image.as_str(), "sh", "-ec", script]);
                c
            }
            _ => {
                let mut c = shell(script);
                c.current_dir(&self.root).envs(env);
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
        let pipes: Vec<Box<dyn std::io::Read + Send>> = vec![
            Box::new(child.stdout.take().expect("piped")),
            Box::new(child.stderr.take().expect("piped")),
        ];
        let readers: Vec<_> = pipes
            .into_iter()
            .map(|p| {
                let tx = events.clone();
                let id = inst.id.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(p).lines().map_while(Result::ok) {
                        let _ = tx.send(Event::Line {
                            id: id.clone(),
                            line,
                        });
                    }
                })
            })
            .collect();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) => {}
                Err(_) => break None,
            }
            if deadline.is_some_and(|d| Instant::now() >= d) {
                if let (Some(_), Some(tool)) = (&job.image, &self.container) {
                    let _ = Command::new(tool)
                        .args(["kill", &container_name])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                kill_tree(&mut child);
                let _ = child.wait();
                for r in readers {
                    let _ = r.join();
                }
                return StepOutcome::TimedOut {
                    seconds: started.elapsed().as_secs_f64(),
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        };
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
}

/// Stops a step and everything it started: its whole process group on Unix.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
    let _ = child.kill();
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
fn job_env(job: &Job, inst: &Instance) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("CI".to_owned(), "true".to_owned());
    env.insert("LORX".to_owned(), "true".to_owned());
    env.insert("LORX_JOB".to_owned(), inst.id.clone());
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
fn volume_name(root: &Path, dir: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = hex::encode(Sha256::digest(
        format!("{}\0{dir}", root.display()).as_bytes(),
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
