//! The tools a step uses, measured (HAL-2272). A step in the machine's own shell runs whatever
//! `cargo`, `node` or `git` the machine has, and the repository's files don't say which: a
//! runner whose compiler was upgraded would otherwise reuse yesterday's pass for a build it
//! never ran. So the versions of the well-known tools a step's commands call, and the output of
//! any `cache_inputs:` the job names, are part of its cache key.
//!
//! Versions are asked the tool itself, in the checkout and with the step's environment, so a
//! `rust-toolchain.toml` or a `PATH` the job sets is honoured. A tool that isn't there reads as
//! "not found", which is itself an input: installing it later changes the key.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
};

/// For each command a step may start, what to ask for its version. Several commands share a
/// toolchain (`cargo` builds with `rustc`; `npm` runs on `node`).
fn probes(tool: &str) -> &'static [&'static str] {
    match tool {
        "cargo" | "rustc" | "rustdoc" | "cargo-nextest" => &["rustc --version", "cargo --version"],
        "rustup" => &["rustup --version"],
        "node" | "npm" | "npx" | "corepack" => &["node --version", "npm --version"],
        "pnpm" => &["node --version", "pnpm --version"],
        "yarn" => &["node --version", "yarn --version"],
        "bun" | "bunx" => &["bun --version"],
        "deno" => &["deno --version"],
        "go" | "gofmt" => &["go version"],
        "python" | "python3" | "pip" | "pip3" | "pytest" => &["python3 --version"],
        "uv" | "uvx" => &["uv --version", "python3 --version"],
        "poetry" => &["poetry --version", "python3 --version"],
        "java" | "javac" => &["java -version"],
        "mvn" => &["mvn --version", "java -version"],
        "gradle" => &["gradle --version", "java -version"],
        "ruby" | "gem" | "bundle" | "rake" => &["ruby --version"],
        "dotnet" => &["dotnet --version"],
        "zig" => &["zig version"],
        "git" => &["git --version"],
        "clang" | "clang++" => &["clang --version"],
        "gcc" | "g++" | "cc" | "c++" => &["cc --version"],
        "make" => &["make --version"],
        "cmake" => &["cmake --version"],
        "protoc" => &["protoc --version"],
        "terraform" => &["terraform version"],
        _ => &[],
    }
}

/// The commands a shell script starts: the first word of each command, through `&&`, `||`,
/// `;`, `|`, newlines and `$(…)`, past variable assignments and wrappers (`env`, `time`,
/// `sudo`, `exec`, `nice`), as a bare name (`/usr/bin/git` is `git`). `cargo nextest` counts
/// as `cargo-nextest` too.
pub fn commands(script: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut text = script.replace("$(", "\n").replace('`', "\n");
    for sep in ["&&", "||", ";", "|", "(", ")", "{", "}"] {
        text = text.replace(sep, "\n");
    }
    for part in text.lines() {
        let mut words = part.split_whitespace().filter(|w| !w.starts_with('#'));
        let mut word = words.next();
        while let Some(w) = word {
            let wrapper = matches!(
                w,
                "env" | "time" | "sudo" | "exec" | "nice" | "command" | "!"
            );
            let assignment = w.contains('=') && !w.starts_with('-') && !w.starts_with('=');
            if wrapper || assignment || w.starts_with('-') {
                word = words.next();
                continue;
            }
            break;
        }
        let Some(w) = word else { continue };
        let name = w.rsplit('/').next().unwrap_or(w).trim_matches(['"', '\'']);
        if name.is_empty() || part.trim_start().starts_with('#') {
            continue;
        }
        out.insert(name.to_owned());
        if name == "cargo" && words.next() == Some("nextest") {
            out.insert("cargo-nextest".to_owned());
        }
    }
    out
}

/// What a step's commands and `cache_inputs` measure to: each probe and its answer, one per
/// line, sorted, so the same machine state always gives the same text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measured {
    /// `probe => answer` lines, sorted: what goes in the cache key.
    pub text: String,
    /// The answers shortly (`rustc 1.98.1`), for the line saying why a step was skipped.
    pub summary: Vec<String>,
}

/// Measures tools for one job: each probe runs once per job, however many steps ask.
pub struct Toolbox<'a> {
    root: &'a Path,
    env: &'a BTreeMap<String, String>,
    answers: Mutex<BTreeMap<String, String>>,
}

impl<'a> Toolbox<'a> {
    pub fn new(root: &'a Path, env: &'a BTreeMap<String, String>) -> Toolbox<'a> {
        Toolbox {
            root,
            env,
            answers: Mutex::new(BTreeMap::new()),
        }
    }

    /// The tools `script` calls, and the job's `cache_inputs` commands, measured.
    pub fn measure(&self, script: &str, cache_inputs: &[String]) -> Measured {
        let mut asks: BTreeSet<String> = commands(script)
            .iter()
            .flat_map(|c| probes(c).iter().map(|p| (*p).to_owned()))
            .collect();
        asks.extend(
            cache_inputs
                .iter()
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty()),
        );
        let mut lines = Vec::new();
        let mut summary = Vec::new();
        for ask in asks {
            let answer = self.answer(&ask);
            summary.push(short(&answer));
            lines.push(format!("{ask} => {answer}"));
        }
        summary.dedup();
        Measured {
            text: lines.join("\n"),
            summary,
        }
    }

    fn answer(&self, ask: &str) -> String {
        if let Some(a) = self.answers.lock().expect("tool answers").get(ask) {
            return a.clone();
        }
        let a = run(self.root, self.env, ask);
        self.answers
            .lock()
            .expect("tool answers")
            .insert(ask.to_owned(), a.clone());
        a
    }
}

/// Runs `ask` in the shell, in `root` with `env`: its first line of output (stdout, else
/// stderr: `java -version` writes there), or why it gave none.
fn run(root: &Path, env: &BTreeMap<String, String>, ask: &str) -> String {
    let out = Command::new("sh")
        .args(["-c", ask])
        .current_dir(root)
        .envs(env)
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(o) => {
            let first = |b: &[u8]| {
                String::from_utf8_lossy(b)
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_owned)
            };
            match first(&o.stdout).or_else(|| first(&o.stderr)) {
                Some(l) if o.status.success() || o.status.code() != Some(127) => l,
                _ => "not found".to_owned(),
            }
        }
        Err(e) => format!("could not run: {e}"),
    }
}

/// `rustc 1.98.1 (abc 2026-09-28)` → `rustc 1.98.1`: the first two words.
fn short(answer: &str) -> String {
    answer
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripts_commands_are_its_first_words() {
        let c = commands(
            "cargo nextest run --workspace && RUST_LOG=x env FOO=1 /usr/bin/git status\n\
             cd apps/site; bun install | tee log\n# a comment\nV=$(node --version) echo $V",
        );
        let want: BTreeSet<String> = [
            "cargo",
            "cargo-nextest",
            "git",
            "cd",
            "bun",
            "tee",
            "node",
            "echo",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(c, want);
    }

    #[test]
    fn a_tools_version_and_the_jobs_inputs_are_measured_once_and_sorted() {
        let dir = std::env::temp_dir().join(format!("lorx-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = BTreeMap::new();
        let tb = Toolbox::new(&dir, &env);
        let m = tb.measure("git status", &["echo built-with 7".to_owned()]);
        let lines: Vec<&str> = m.text.lines().collect();
        assert_eq!(lines.len(), 2, "{}", m.text);
        assert_eq!(lines[0], "echo built-with 7 => built-with 7");
        assert!(
            lines[1].starts_with("git --version => git version "),
            "{}",
            m.text
        );
        assert!(
            m.summary.iter().any(|s| s.starts_with("git version")),
            "{m:?}"
        );
        // A tool that isn't installed is an input too.
        let m = tb.measure("", &["definitely-not-a-lorx-tool --version".to_owned()]);
        assert_eq!(m.text, "definitely-not-a-lorx-tool --version => not found");
        // Nothing well known, nothing declared: nothing measured.
        assert_eq!(tb.measure("echo hi && cd x", &[]), Measured::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
