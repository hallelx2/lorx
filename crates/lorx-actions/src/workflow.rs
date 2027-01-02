//! `.lorx/ci.yml`: one file whose top-level keys are jobs, a bare string being a `run`
//! (HAL-1505). Parsing never stops at the first mistake: every problem is reported with its line
//! and column, in the words the workflows editor uses, and whatever is well-formed is kept, so
//! the plan can still be drawn.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::Serialize;

use crate::yaml::{self, Key, Node, Pos};

/// Top-level keys that are workflow settings, not jobs.
pub const FAIL_FAST: &str = "fail_fast";
/// When false, a newer commit on the same branch or pull request leaves this workflow's
/// older runs alone. The default is to cancel them.
pub const CANCEL_IN_PROGRESS: &str = "cancel_in_progress";

/// The keys a job may have.
pub const JOB_KEYS: &[&str] = &[
    "run",
    "steps",
    "needs",
    "matrix",
    "paths",
    "branches",
    "on",
    "env",
    "image",
    "runner",
    "timeout",
    "secrets",
    "artifacts",
    "cache",
    "if",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// One command, with where it was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    /// `run`, or the name given in `steps`.
    pub name: String,
    pub run: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Job {
    pub name: String,
    pub line: usize,
    pub steps: Vec<Step>,
    /// Jobs that must pass first, each with where it is named.
    pub needs: Vec<(String, Pos)>,
    /// Each axis and its values, in the order written.
    pub matrix: IndexMap<String, Vec<String>>,
    /// Only when a change touches one of these (globs, relative to the repository root).
    pub paths: Option<Vec<String>>,
    /// Only on these branches (globs).
    pub branches: Option<Vec<String>>,
    /// A cron schedule (five fields): a scheduled job does not run on pushes.
    pub schedule: Option<String>,
    pub env: BTreeMap<String, String>,
    /// A container image to run in; the host otherwise.
    pub image: Option<String>,
    pub runner: Option<String>,
    /// Seconds a job may take before it is stopped.
    pub timeout_secs: Option<u64>,
    pub secrets: Vec<String>,
    pub artifacts: Vec<String>,
    /// Directories kept between runs.
    pub cache: Vec<String>,
    /// Commands whose output is part of each step's cache key (HAL-2272): what the files don't
    /// pin, such as `clang --version`. Well-known tools a step calls are measured anyway.
    pub cache_inputs: Vec<String>,
    /// A condition the job runs under (kept as written; evaluated by the planner).
    pub condition: Option<String>,
    /// Its workflow's `fail_fast: false`: a failure here stops only what needs this job, not
    /// the rest of the run. Carried by each job so it survives [`crate::workflows::Set::combined`].
    pub keep_going: bool,
}

impl Job {
    pub fn new(name: String, line: usize) -> Job {
        Job {
            name,
            line,
            steps: Vec::new(),
            needs: Vec::new(),
            matrix: IndexMap::new(),
            paths: None,
            branches: None,
            schedule: None,
            env: BTreeMap::new(),
            image: None,
            runner: None,
            timeout_secs: None,
            secrets: Vec::new(),
            artifacts: Vec::new(),
            cache: Vec::new(),
            cache_inputs: Vec::new(),
            condition: None,
            keep_going: false,
        }
    }

    /// How many runs the matrix makes (1 without one). Saturates at `usize::MAX` rather than
    /// wrapping, so a huge matrix cannot look small; [`crate::plan::matrix_len`] is the check
    /// that refuses one past the planner's cap.
    pub fn matrix_size(&self) -> usize {
        self.matrix
            .values()
            .map(|v| v.len().max(1))
            .fold(1usize, |n, k| n.saturating_mul(k))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Workflow {
    pub jobs: IndexMap<String, Job>,
    /// `fail_fast: false`. By default (fail fast) the first job to fail ends its run: jobs not
    /// started don't run and running ones are stopped. Kept going, a failure stops only the jobs
    /// that need it.
    pub keep_going: bool,
    /// `cancel_in_progress: false` keeps older runs of this workflow when a newer commit
    /// arrives. By default those runs are cancelled.
    pub cancel_in_progress: bool,
}

impl Default for Workflow {
    fn default() -> Self {
        Self {
            jobs: IndexMap::new(),
            keep_going: false,
            cancel_in_progress: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Parsed {
    pub workflow: Workflow,
    /// Sorted by line, then column.
    pub problems: Vec<Problem>,
}

impl Parsed {
    pub fn errors(&self) -> impl Iterator<Item = &Problem> {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
    }

    pub fn is_valid(&self) -> bool {
        self.errors().next().is_none()
    }
}

struct Ctx {
    problems: Vec<Problem>,
}

impl Ctx {
    fn err(&mut self, pos: Pos, message: impl Into<String>) {
        self.push(Severity::Error, pos, message);
    }
    fn warn(&mut self, pos: Pos, message: impl Into<String>) {
        self.push(Severity::Warning, pos, message);
    }
    fn push(&mut self, severity: Severity, pos: Pos, message: impl Into<String>) {
        self.problems.push(Problem {
            severity,
            line: pos.line,
            column: pos.column,
            message: message.into(),
        });
    }
}

/// Reads a workflow, and everything wrong with it.
pub fn parse(text: &str) -> Parsed {
    let mut cx = Ctx {
        problems: Vec::new(),
    };
    let mut workflow = Workflow::default();
    let root = match yaml::parse(text) {
        Ok(Some(root)) => root,
        Ok(None) => return finish(workflow, cx),
        Err(e) => {
            // YAML's own verdict decides (a tab inside a block of text is fine); when it is a
            // tab in the indentation it trips on, the editor's plain words say so.
            match tab_indented(text, e.pos.line) {
                Some(pos) => cx.err(pos, "Tabs are not allowed. Indent with two spaces."),
                None => cx.err(e.pos, e.message),
            }
            return finish(workflow, cx);
        }
    };
    let Node::Map { entries, .. } = root else {
        cx.err(
            root.pos(),
            "Expected “job: command” or “job:” followed by indented keys.",
        );
        return finish(workflow, cx);
    };
    // HAL-1740: a GitHub Actions file would otherwise read as jobs named `name`, `on` and
    // `jobs`, each wrong in its own confusing way. Say what it is, once.
    if let Some(pos) = github_format(&entries) {
        cx.err(
            pos,
            "This looks like a GitHub Actions workflow (top-level “on:” and “jobs:”). \
             In Lorx every top-level key is a job, such as “build: cargo build”, or “build:” \
             with indented “run:”, “needs:” and “image:”. GitHub workflows can't be run or \
             converted yet.",
        );
        return finish(workflow, cx);
    }
    for (key, value) in entries {
        if key.name == FAIL_FAST {
            match &value {
                Node::Scalar { value: v, quoted: false, .. } if v == "true" || v == "false" => {
                    workflow.keep_going = v == "false";
                }
                other => cx.err(
                    other.pos(),
                    "“fail_fast” is a workflow setting, not a job: write “fail_fast: true” (the default: the first failure stops the run) or “fail_fast: false” (a failure stops only what needs it).",
                ),
            }
            continue;
        }
        if key.name == CANCEL_IN_PROGRESS {
            match &value {
                Node::Scalar { value: v, quoted: false, .. } if v == "true" || v == "false" => {
                    workflow.cancel_in_progress = v == "true";
                }
                other => cx.err(
                    other.pos(),
                    "“cancel_in_progress” is a workflow setting, not a job: write “cancel_in_progress: true” (the default: a newer commit cancels this workflow's older runs) or “cancel_in_progress: false” (older runs keep going).",
                ),
            }
            continue;
        }
        if !valid_job_name(&key.name) {
            cx.err(
                key.pos,
                format!(
                    "“{}” can't name a job: use letters, digits, “-” and “_”.",
                    key.name
                ),
            );
            continue;
        }
        if workflow.jobs.contains_key(&key.name) {
            cx.err(key.pos, format!("The job “{}” is defined twice.", key.name));
            continue;
        }
        let job = job(&mut cx, &key, value);
        workflow.jobs.insert(key.name.clone(), job);
    }
    for j in workflow.jobs.values_mut() {
        j.keep_going = workflow.keep_going;
    }
    for j in workflow.jobs.values() {
        for step in &j.steps {
            check_github_expr(&mut cx, &step.run, step.line, &j.name);
        }
        for (axis, values) in &j.matrix {
            for value in values {
                check_github_expr(&mut cx, value, j.line, &format!("{}.matrix.{axis}", j.name));
            }
        }
        for input in &j.cache_inputs {
            check_github_expr(&mut cx, input, j.line, &format!("{}.cache_inputs", j.name));
        }
    }
    // Across jobs: what each needs must exist.
    let names: Vec<String> = workflow.jobs.keys().cloned().collect();
    for j in workflow.jobs.values() {
        for (n, pos) in &j.needs {
            if !names.contains(n) {
                cx.err(
                    *pos,
                    format!("{} needs “{n}”, which isn't a job in this file.", j.name),
                );
            } else if n == &j.name {
                cx.err(*pos, format!("{} can't need itself.", j.name));
            }
        }
    }
    finish(workflow, cx)
}

/// Where a file shows itself to be GitHub Actions' format: a top-level `jobs:` holding jobs
/// with `runs-on:` or `steps:`, or `jobs:` beside `on:`. A Lorx workflow could name a job `on`
/// or `jobs`, but not with GitHub's shape under it.
fn github_format(entries: &[(Key, Node)]) -> Option<Pos> {
    let get = |name: &str| entries.iter().find(|(k, _)| k.name == name);
    let jobs = get("jobs")?;
    let github_jobs = match &jobs.1 {
        Node::Map { entries, .. } => entries.iter().any(|(_, v)| match v {
            Node::Map { entries, .. } => entries
                .iter()
                .any(|(k, _)| matches!(k.name.as_str(), "runs-on" | "steps" | "uses")),
            _ => false,
        }),
        _ => false,
    };
    (github_jobs || get("on").is_some())
        .then(|| get("on").map(|(k, _)| k.pos).unwrap_or(jobs.0.pos))
}

/// A tab in the indentation of `line` (or the line before, where the scanner may stop).
fn tab_indented(text: &str, line: usize) -> Option<Pos> {
    let lines: Vec<&str> = text.lines().collect();
    [line, line.saturating_sub(1)]
        .into_iter()
        .filter(|l| *l >= 1)
        .find_map(|l| {
            let s = lines.get(l - 1)?;
            let indent = &s[..s.len() - s.trim_start().len()];
            indent.find('\t').map(|c| Pos {
                line: l,
                column: c + 1,
            })
        })
}

/// GitHub Actions writes `${{ matrix.os }}`. Lorx passes that text to the shell, which treats
/// `${{` as a command substitution. Report it, unless it sits in single quotes as a literal.
fn check_github_expr(cx: &mut Ctx, text: &str, line: usize, job: &str) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut single = false;
    let mut double = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && !single {
            i += 2;
            continue;
        }
        if c == '\'' && !double {
            single = !single;
            i += 1;
            continue;
        }
        if c == '"' && !single {
            double = !double;
            i += 1;
            continue;
        }
        if !single && chars[i..].starts_with(&['$', '{', '{']) {
            let rest = &chars[i + 3..];
            let end = rest
                .windows(2)
                .position(|w| w == ['}', '}'])
                .unwrap_or(rest.len());
            let expr: String = rest[..end].iter().collect::<String>().trim().to_owned();
            let shown: String = expr.chars().filter(|c| !c.is_control()).collect();
            let hint = lorx_form(&shown);
            cx.err(
                Pos { line, column: 1 },
                format!(
                    "{job} uses the GitHub expression “${{{{ {shown} }}}}”. Lorx does not expand those: {hint} See /docs/ci/workflows."
                ),
            );
            i += 3 + end + usize::from(end < rest.len()) * 2;
            continue;
        }
        i += 1;
    }
}

fn lorx_form(expr: &str) -> String {
    if let Some(axis) = expr.strip_prefix("matrix.") {
        let axis = axis.trim();
        if !axis.is_empty()
            && axis
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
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
            return format!("use $MATRIX_{name} instead.");
        }
    }
    "use Lorx environment variables instead, such as $MATRIX_OS for a matrix axis.".into()
}

fn finish(workflow: Workflow, mut cx: Ctx) -> Parsed {
    cx.problems.sort_by_key(|p| (p.line, p.column, p.severity));
    cx.problems.dedup();
    Parsed {
        workflow,
        problems: cx.problems,
    }
}

fn valid_job_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 100
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A list of names: `[a, b]`, a block list, or one name on its own.
fn names(cx: &mut Ctx, node: &Node, what: &str) -> Vec<(String, Pos)> {
    match node {
        Node::Scalar { value, pos, .. } if !value.is_empty() => vec![(value.clone(), *pos)],
        Node::Seq { items, .. } => items
            .iter()
            .filter_map(|i| match i {
                Node::Scalar { value, pos, .. } if !value.is_empty() => Some((value.clone(), *pos)),
                other => {
                    cx.err(
                        other.pos(),
                        format!("Each of {what} should be text, not {}.", other.kind()),
                    );
                    None
                }
            })
            .collect(),
        n if n.is_null() => Vec::new(),
        other => {
            cx.err(
                other.pos(),
                format!(
                    "{what} should be a list, like [a, b], not {}.",
                    other.kind()
                ),
            );
            Vec::new()
        }
    }
}

fn text(cx: &mut Ctx, node: &Node, what: &str) -> Option<String> {
    match node {
        Node::Scalar { value, .. } if !value.trim().is_empty() => Some(value.clone()),
        n if n.is_null() => None,
        other => {
            cx.err(
                other.pos(),
                format!("{what} should be text, not {}.", other.kind()),
            );
            None
        }
    }
}

fn job(cx: &mut Ctx, key: &Key, value: Node) -> Job {
    let mut j = Job::new(key.name.clone(), key.pos.line);
    match value {
        // `fmt: cargo fmt --check`
        Node::Scalar { value, pos, .. } if !value.trim().is_empty() => {
            j.steps.push(Step {
                name: "run".into(),
                run: value,
                line: pos.line,
            });
        }
        Node::Map { entries, .. } => {
            for (k, v) in entries {
                job_key(cx, &mut j, &k, v);
            }
        }
        n if n.is_null() => {}
        other => cx.err(
            other.pos(),
            format!(
                "Expected “{0}: command” or “{0}:” followed by indented keys, not {1}.",
                key.name,
                other.kind()
            ),
        ),
    }
    if j.steps.is_empty() {
        cx.err(
            key.pos,
            format!(
                "{0} has nothing to run. Add “run:” or write “{0}: <command>”.",
                j.name
            ),
        );
    }
    j
}

fn job_key(cx: &mut Ctx, j: &mut Job, k: &Key, v: Node) {
    match k.name.as_str() {
        "run" => {
            if let Some(run) = text(cx, &v, "run") {
                if !j.steps.is_empty() {
                    cx.err(k.pos, format!("{} has both “run” and “steps”: use one.", j.name));
                }
                j.steps.push(Step {
                    name: "run".into(),
                    run,
                    line: v.pos().line,
                });
            }
        }
        "steps" => match &v {
            Node::Seq { items, .. } => {
                if !j.steps.is_empty() {
                    cx.err(k.pos, format!("{} has both “run” and “steps”: use one.", j.name));
                }
                for (i, item) in items.iter().enumerate() {
                    match item {
                        Node::Scalar { value, pos, .. } if !value.trim().is_empty() => {
                            j.steps.push(Step {
                                name: format!("step {}", i + 1),
                                run: value.clone(),
                                line: pos.line,
                            });
                        }
                        Node::Map { entries, pos } => {
                            let mut name = format!("step {}", i + 1);
                            let mut run = None;
                            for (sk, sv) in entries {
                                match sk.name.as_str() {
                                    "name" => {
                                        if let Some(n) = text(cx, sv, "A step's name") {
                                            name = n;
                                        }
                                    }
                                    "run" => run = text(cx, sv, "A step's run"),
                                    other => cx.warn(
                                        sk.pos,
                                        format!("Unknown key “{other}” in a step of {}. It will be ignored.", j.name),
                                    ),
                                }
                            }
                            match run {
                                Some(run) => j.steps.push(Step {
                                    name,
                                    run,
                                    line: pos.line,
                                }),
                                None => cx.err(*pos, format!("A step of {} has nothing to run.", j.name)),
                            }
                        }
                        other => cx.err(
                            other.pos(),
                            "Each step should be a command, or “name:” and “run:”.",
                        ),
                    }
                }
            }
            other => cx.err(
                other.pos(),
                format!("steps should be a list of commands, not {}.", other.kind()),
            ),
        },
        "needs" => {
            j.needs = names(cx, &v, "needs");
        }
        "matrix" => match &v {
            Node::Map { entries, .. } => {
                for (axis, values) in entries {
                    let vals: Vec<String> = names(cx, values, &format!("matrix.{}", axis.name))
                        .into_iter()
                        .map(|(n, _)| n)
                        .collect();
                    if vals.is_empty() {
                        cx.err(axis.pos, format!("matrix.{} has no values.", axis.name));
                    }
                    if j.matrix.insert(axis.name.clone(), vals).is_some() {
                        cx.err(axis.pos, format!("matrix.{} is defined twice.", axis.name));
                    }
                }
            }
            other => cx.err(
                other.pos(),
                format!(
                    "matrix should list each axis and its values, like “os: [linux, macos]”, not {}.",
                    other.kind()
                ),
            ),
        },
        "paths" | "branches" => {
            let globs: Vec<String> = names(cx, &v, &k.name)
                .into_iter()
                .filter_map(|(g, p)| match globset::Glob::new(&g) {
                    Ok(_) => Some(g),
                    Err(e) => {
                        cx.err(p, format!("“{g}” is not a pattern: {}.", e.kind()));
                        None
                    }
                })
                .collect();
            if k.name == "paths" {
                j.paths = Some(globs);
            } else {
                j.branches = Some(globs);
            }
        }
        "on" => {
            if let Some(on) = text(cx, &v, "on") {
                let cron = on.strip_prefix("schedule").map(str::trim);
                match cron {
                    Some(c) if c.parse::<croner::Cron>().is_ok() && c.split_whitespace().count() == 5 => {
                        j.schedule = Some(c.to_owned());
                    }
                    Some(c) => cx.err(
                        v.pos(),
                        format!("“{c}” is not a schedule: use five cron fields, like “schedule 0 3 * * *”."),
                    ),
                    None => cx.err(
                        v.pos(),
                        "on takes a schedule, like “schedule 0 3 * * *” (jobs run on pushes without it).",
                    ),
                }
            }
        }
        "env" => match &v {
            Node::Map { entries, .. } => {
                for (name, value) in entries {
                    if !name
                        .name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        || name.name.is_empty()
                    {
                        cx.err(name.pos, format!("“{}” can't name an environment variable.", name.name));
                        continue;
                    }
                    match value {
                        Node::Scalar { value, pos, .. } => {
                            check_github_expr(
                                cx,
                                value,
                                pos.line,
                                &format!("{}.{}", j.name, name.name),
                            );
                            j.env.insert(name.name.clone(), value.clone());
                        }
                        other => cx.err(
                            other.pos(),
                            format!("env.{} should be text, not {}.", name.name, other.kind()),
                        ),
                    }
                }
            }
            other => cx.err(
                other.pos(),
                format!("env should be names and values, like “RUST_LOG: debug”, not {}.", other.kind()),
            ),
        },
        "image" => j.image = text(cx, &v, "image"),
        "runner" => j.runner = text(cx, &v, "runner"),
        "timeout" => {
            if let Some(t) = text(cx, &v, "timeout") {
                match parse_seconds(&t) {
                    Some(s) if s > 0 && s <= 24 * 60 * 60 => j.timeout_secs = Some(s),
                    _ => cx.err(
                        v.pos(),
                        format!("“{t}” is not a timeout: give minutes (“30” or “30m”), hours (“2h”) or seconds (“90s”), up to a day."),
                    ),
                }
            }
        }
        // HAL-1622: the secrets the job is given, by name, from its repository's or account's
        // (on a runner) or the environment and `.lorx/secrets.env` (`bit run`).
        "secrets" => {
            j.secrets = names(cx, &v, "secrets").into_iter().map(|(n, _)| n).collect();
        }
        "artifacts" => {
            j.artifacts = names(cx, &v, "artifacts").into_iter().map(|(n, _)| n).collect();
            if !j.artifacts.is_empty() {
                cx.warn(
                    k.pos,
                    format!(
                        "Artifacts aren't supported yet: {} is not kept after {} finishes.",
                        j.artifacts.join(", "),
                        j.name
                    ),
                );
            }
        }
        "cache" => j.cache = names(cx, &v, "cache").into_iter().map(|(n, _)| n).collect(),
        "cache_inputs" => {
            j.cache_inputs = names(cx, &v, "cache_inputs")
                .into_iter()
                .map(|(n, _)| n)
                .collect()
        }
        "if" => {
            if let Some(c) = text(cx, &v, "if") {
                // Its syntax is checked now, whatever the trigger: a scheduled job's condition,
                // or one on a branch not checked out here, must not wait to be found wrong.
                if let Err(e) = crate::condition::eval(&c, "push", Some("")) {
                    cx.err(v.pos(), format!("{}'s condition “{c}”: {e}", j.name));
                }
                check_github_expr(cx, &c, v.pos().line, &j.name);
                j.condition = Some(c);
            }
        }
        other => cx.warn(
            k.pos,
            format!("Unknown key “{other}” in {}. It will be ignored.", j.name),
        ),
    }
}

/// `30` and `30m` are minutes, `2h` hours, `90s` seconds: in seconds.
fn parse_seconds(t: &str) -> Option<u64> {
    let t = t.trim();
    let (n, unit) = if let Some(n) = t.strip_suffix('h') {
        (n, 3600)
    } else if let Some(n) = t.strip_suffix('s') {
        (n, 1)
    } else {
        (t.strip_suffix('m').unwrap_or(t), 60)
    };
    n.trim().parse::<u64>().ok()?.checked_mul(unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The workflows editor's sample.
    pub const SAMPLE: &str = "# One file. Top-level keys are jobs; a bare string is a run.
fmt: cargo fmt --all --check
clippy: cargo clippy --workspace -- -D warnings

test:
  needs: [fmt]
  matrix:
    os: [linux, macos]
  run: cargo test --workspace

build-bit:
  needs: [clippy, test]
  paths: [crates/bit/**, crates/lorx-core/**]
  run: cargo build -p bit --release
  artifacts: [target/release/bit]

nightly:
  on: schedule 0 3 * * *
  run: cargo test --workspace --all-features && cargo audit";

    #[test]
    fn the_sample_reads_as_the_editor_reads_it() {
        let p = parse(SAMPLE);
        // The design's sample keeps `artifacts:`, which nothing implements yet: the one
        // problem is the warning that says so (HAL-1740).
        let found: Vec<(Severity, usize, &str)> = p
            .problems
            .iter()
            .map(|p| (p.severity, p.line, p.message.as_str()))
            .collect();
        assert_eq!(
            found,
            [(
                Severity::Warning,
                15,
                "Artifacts aren't supported yet: target/release/bit is not kept after build-bit finishes."
            )]
        );
        let w = &p.workflow;
        assert_eq!(
            w.jobs.keys().collect::<Vec<_>>(),
            ["fmt", "clippy", "test", "build-bit", "nightly"]
        );
        assert_eq!(w.jobs["fmt"].steps[0].run, "cargo fmt --all --check");
        assert_eq!(w.jobs["fmt"].line, 2);
        assert_eq!(w.jobs["test"].matrix_size(), 2);
        assert_eq!(
            w.jobs["test"].needs,
            vec![(
                "fmt".to_owned(),
                Pos {
                    line: 6,
                    column: 11
                }
            )]
        );
        assert_eq!(
            w.jobs["build-bit"].paths.as_deref(),
            Some(&["crates/bit/**".to_owned(), "crates/lorx-core/**".to_owned()][..])
        );
        assert_eq!(w.jobs["nightly"].schedule.as_deref(), Some("0 3 * * *"));
    }

    fn problems(text: &str) -> Vec<(Severity, usize, String)> {
        parse(text)
            .problems
            .into_iter()
            .map(|p| (p.severity, p.line, p.message))
            .collect()
    }

    /// HAL-1740: what isn't implemented says so instead of being taken in silence. Secrets are
    /// given now (HAL-1622), so they no longer warn.
    #[test]
    fn a_github_workflow_is_named_as_one_and_secrets_no_longer_warn() {
        use Severity::*;
        let gh = "name: CI\non: [push]\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - run: make\n";
        let p = problems(gh);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!((p[0].0, p[0].1), (Error, 2));
        assert!(
            p[0].2
                .starts_with("This looks like a GitHub Actions workflow"),
            "{}",
            p[0].2
        );
        // `jobs:` with GitHub's shape alone is enough; a Lorx job named `jobs` is not.
        assert!(
            problems("jobs:\n  build:\n    runs-on: ubuntu-latest\n")[0]
                .2
                .starts_with("This looks like")
        );
        assert!(problems("jobs: make all\n").is_empty());

        assert!(problems("deploy:\n  run: make deploy\n  secrets: [TOKEN, KEY]\n").is_empty());
    }

    #[test]
    fn mistakes_are_reported_on_their_lines() {
        use Severity::*;
        // The unknown name itself, to the column.
        let p = parse("a: echo\nb:\n  needs: [a, c]\n  run: echo\n").problems;
        assert_eq!((p[0].line, p[0].column), (3, 14));
        assert_eq!(
            problems("a: echo\nb:\n  needs: [a, c]\n  run: echo\n"),
            [(
                Error,
                3,
                "b needs “c”, which isn't a job in this file.".to_owned()
            )]
        );
        assert_eq!(
            problems("a: echo\na: echo again\n"),
            [(Error, 2, "The job “a” is defined twice.".to_owned())]
        );
        assert_eq!(
            problems("a:\n  needs: [b]\nb: echo\n"),
            [(
                Error,
                1,
                "a has nothing to run. Add “run:” or write “a: <command>”.".to_owned()
            )]
        );
        assert_eq!(
            problems("a:\n  run: echo\n  flavour: vanilla\n"),
            [(
                Warning,
                3,
                "Unknown key “flavour” in a. It will be ignored.".to_owned()
            )]
        );
        assert_eq!(
            problems("a:\n\trun: echo\n"),
            [(
                Error,
                2,
                "Tabs are not allowed. Indent with two spaces.".to_owned()
            )]
        );
        let p = problems("a:\n  run: echo\n  on: schedule every day\n");
        assert_eq!(p[0].1, 3, "{p:?}");
        assert!(p[0].2.contains("is not a schedule"), "{p:?}");
        let p = problems("a:\n  run: echo\n  timeout: forever\n");
        assert_eq!(
            (p[0].1, p[0].2.contains("not a timeout")),
            (3, true),
            "{p:?}"
        );
        let p = problems("a:\n  run: echo\n  matrix:\n    os: []\n");
        assert_eq!(
            (p[0].1, p[0].2.as_str()),
            (4, "matrix.os has no values."),
            "{p:?}"
        );
    }

    #[test]
    fn steps_timeouts_and_env_are_read() {
        let p = parse(
            "a:\n  steps:\n    - cargo build\n    - name: tests\n      run: cargo test\n  timeout: 2h\n  env:\n    RUST_LOG: debug\n  image: rust:1\n",
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        let a = &p.workflow.jobs["a"];
        assert_eq!(a.steps.len(), 2);
        assert_eq!(
            (a.steps[1].name.as_str(), a.steps[1].run.as_str()),
            ("tests", "cargo test")
        );
        assert_eq!(a.timeout_secs, Some(7200));
        assert_eq!(a.env["RUST_LOG"], "debug");
        assert_eq!(a.image.as_deref(), Some("rust:1"));
    }

    #[test]
    fn tabs_inside_a_script_are_fine_and_conditions_are_checked_up_front() {
        let p = parse("a:\n  run: |\n    cat <<EOF\n    \tindented with a tab\n    EOF\n");
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        let p = parse("nightly:\n  on: schedule 0 3 * * *\n  if: branch = 'main'\n  run: echo\n");
        assert_eq!(p.problems.len(), 1, "{:?}", p.problems);
        assert_eq!(p.problems[0].line, 3);
        assert!(
            p.problems[0].message.contains("nightly's condition"),
            "{:?}",
            p.problems
        );
    }

    #[test]
    fn broken_yaml_is_one_problem_with_a_place() {
        let p = parse("a: [echo\n");
        assert_eq!(p.problems.len(), 1);
        assert_eq!(p.problems[0].severity, Severity::Error);
        assert!(p.problems[0].line >= 1);
    }

    #[test]
    fn invalid_job_names_self_needs_and_empty_files_are_errors() {
        use Severity::*;
        assert!(parse("").workflow.jobs.is_empty());
        assert!(parse("# just a comment\n").problems.is_empty());
        let p = problems("Bad Name: echo\n");
        assert_eq!(p[0].0, Error);
        assert!(p[0].2.contains("can't name a job"), "{p:?}");
        let p = problems("a:\n  needs: [a]\n  run: echo\n");
        assert!(p.iter().any(|p| p.2.contains("can't need itself")), "{p:?}");
        let long = "a".repeat(101);
        let p = problems(&format!("{long}: echo\n"));
        assert!(p[0].2.contains("can't name a job"), "{p:?}");
    }

    #[test]
    fn run_and_steps_together_and_timeout_bounds_are_errors() {
        let p = problems("a:\n  run: echo\n  steps:\n    - echo again\n");
        assert!(
            p.iter().any(|p| p.2.contains("both “run” and “steps”")),
            "{p:?}"
        );
        let p = problems("a:\n  run: echo\n  timeout: 0\n");
        assert!(p[0].2.contains("not a timeout"), "{p:?}");
        let p = problems("a:\n  run: echo\n  timeout: 25h\n");
        assert!(p[0].2.contains("not a timeout"), "{p:?}");
        let p = parse("a:\n  run: echo\n  timeout: 90s\n");
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.workflow.jobs["a"].timeout_secs, Some(90));
        let p = parse("a:\n  run: echo\n  timeout: 30\n");
        assert_eq!(p.workflow.jobs["a"].timeout_secs, Some(1800));
    }

    #[test]
    fn fail_fast_env_globs_and_matrix_shape_are_checked() {
        use Severity::*;
        let p = parse("fail_fast: false\na: echo\n");
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert!(p.workflow.keep_going);
        assert!(p.workflow.jobs["a"].keep_going);
        let p = parse("fail_fast: true\na: echo\n");
        assert!(!p.workflow.keep_going);
        let p = parse("a: echo\n");
        assert!(p.workflow.cancel_in_progress);
        let p = parse("cancel_in_progress: false\na: echo\n");
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert!(!p.workflow.cancel_in_progress);
        let p = parse("cancel_in_progress: true\na: echo\n");
        assert!(p.workflow.cancel_in_progress);

        let p = parse(
            "matrix_test:\n  matrix:\n    os: [linux]\n  run: echo \"OS is ${{ matrix.os }}\"\n",
        );
        assert!(
            p.problems
                .iter()
                .any(|p| p.severity == Error && p.line == 4 && p.message.contains("$MATRIX_OS")),
            "{:?}",
            p.problems
        );
        let p = parse("a:\n  run: echo '${{ matrix.os }}'\n");
        assert!(
            p.problems.is_empty(),
            "a single-quoted literal must stay allowed: {:?}",
            p.problems
        );
        let p = parse("a:\n  run: echo café\n");
        assert!(
            p.problems.is_empty(),
            "non-ASCII text must not crash the parser: {:?}",
            p.problems
        );
        let p = parse("a:\n  run: echo \"it's ${{ matrix.os }}\"\n");
        assert!(
            p.problems.iter().any(|p| p.message.contains("$MATRIX_OS")),
            "an apostrophe inside double quotes must not hide the expression: {:?}",
            p.problems
        );
        let p = parse("a:\n  matrix:\n    os: [\"${{ github.sha }}\"]\n  run: echo\n");
        assert!(
            p.problems.iter().any(|p| p.severity == Error),
            "a matrix value must not carry a GitHub expression: {:?}",
            p.problems
        );
        let p = parse("a:\n  run: echo\n  cache_inputs: [\"${{ matrix.os }}\"]\n");
        assert!(
            p.problems.iter().any(|p| p.message.contains("$MATRIX_OS")),
            "cache_inputs must not carry a GitHub expression: {:?}",
            p.problems
        );
        let p = parse(
            "a:\n  matrix:\n    node-version: [20]\n  run: echo ${{ matrix.node-version }}\n",
        );
        assert!(
            p.problems
                .iter()
                .any(|p| p.message.contains("$MATRIX_NODE_VERSION")),
            "{:?}",
            p.problems
        );

        let p = problems("a:\n  run: echo\n  env:\n    BAD-NAME: x\n");
        assert!(
            p[0].2.contains("can't name an environment variable"),
            "{p:?}"
        );
        let p = problems("a:\n  run: echo\n  env:\n    OK:\n      nested: x\n");
        assert!(p[0].2.contains("should be text"), "{p:?}");

        let p = problems("a:\n  run: echo\n  paths: ['[']\n");
        assert_eq!(p[0].0, Error);
        assert!(p[0].2.contains("is not a pattern"), "{p:?}");

        let p = problems("a:\n  run: echo\n  matrix: [linux, macos]\n");
        assert!(p[0].2.contains("matrix should list each axis"), "{p:?}");
        let p = problems("a:\n  run: echo\n  matrix:\n    os: [linux]\n    os: [macos]\n");
        assert!(p.iter().any(|p| p.2.contains("defined twice")), "{p:?}");
    }

    #[test]
    fn a_root_that_is_not_a_mapping_is_one_error() {
        let p = parse("- just a list\n");
        assert_eq!(p.problems.len(), 1);
        assert!(p.problems[0].message.contains("Expected"));
        assert!(p.workflow.jobs.is_empty());
    }

    #[test]
    fn cache_inputs_runner_and_secrets_are_read() {
        let p = parse(
            "a:\n  run: echo\n  runner: gpu\n  secrets: [TOKEN]\n  cache: [target]\n  cache_inputs: [clang --version]\n  branches: [main, release/*]\n",
        );
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        let a = &p.workflow.jobs["a"];
        assert_eq!(a.runner.as_deref(), Some("gpu"));
        assert_eq!(a.secrets, ["TOKEN"]);
        assert_eq!(a.cache, ["target"]);
        assert_eq!(a.cache_inputs, ["clang --version"]);
        assert_eq!(
            a.branches.as_deref(),
            Some(&["main".to_owned(), "release/*".to_owned()][..])
        );
    }
}
