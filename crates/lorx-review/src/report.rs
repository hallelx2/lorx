//! What a review of two commits reports, in one shape for every caller (HAL-2269): `bit review
//! --json`, the CI `review` job and the server's review API serialise this, so the pages that show
//! a review read exactly what the engine found. Also how the packages a change touches are found,
//! from their manifests, given a way to read a file at the head.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Package, Review};

/// One review of a change: what was compared, what it cost, and the review itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Report {
    /// The commit compared against; `None` when there was nothing before (a root commit).
    pub base: Option<String>,
    /// What was reviewed: a commit, or `working tree` / `staged changes` from `bit review`.
    pub head: String,
    /// Files a language pack reads that differ between the two.
    pub files: usize,
    /// File versions read (a modified file has two: before and after).
    pub versions: usize,
    /// Of those, how many came from the fact cache.
    pub from_cache: usize,
    pub ms: u64,
    #[serde(flatten)]
    pub review: Review,
}

/// The packages the changed files belong to: for each, the nearest `Cargo.toml` with a
/// `[package]`, or `package.json`, above it, and whether it is marked never published
/// (`publish = false`, `publish.workspace = true` under a workspace that says so, or
/// `"private": true`). `read` gives a file's text at the head, `None` when it isn't there.
pub fn packages(paths: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<Package> {
    let workspace_internal =
        read("Cargo.toml").is_some_and(|t| cargo_publish_false(&t, "[workspace.package]"));
    let mut found: Vec<Package> = Vec::new();
    let mut seen = BTreeSet::new();
    for path in paths {
        let mut at = parent(path);
        while let Some(dir) = at {
            if !seen.insert(dir.to_string()) {
                break;
            }
            let join = |f: &str| {
                if dir.is_empty() {
                    f.to_string()
                } else {
                    format!("{dir}/{f}")
                }
            };
            if let Some(toml) = read(&join("Cargo.toml"))
                && toml.contains("[package]")
            {
                let internal = cargo_publish_false(&toml, "[package]")
                    || (toml.contains("publish.workspace = true") && workspace_internal);
                found.push(Package {
                    root: dir.to_string(),
                    name: toml_name(&toml).unwrap_or_default(),
                    internal,
                });
                break;
            }
            if let Some(json) = read(&join("package.json"))
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&json)
            {
                found.push(Package {
                    root: dir.to_string(),
                    name: v["name"].as_str().unwrap_or_default().to_string(),
                    internal: v["private"].as_bool() == Some(true),
                });
                break;
            }
            at = parent(dir);
        }
    }
    found
}

/// The directory holding `path` (`""` for the root), `None` above the root.
fn parent(path: &str) -> Option<&str> {
    if path.is_empty() {
        return None;
    }
    Some(path.rsplit_once('/').map_or("", |(d, _)| d))
}

/// Whether a Cargo.toml section says `publish = false` (or an empty registry list).
fn cargo_publish_false(toml: &str, section: &str) -> bool {
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == section;
            continue;
        }
        if inside
            && let Some(v) = line.strip_prefix("publish")
            && let Some(v) = v.trim_start().strip_prefix('=')
        {
            let v = v.trim();
            return v == "false" || v.replace(' ', "") == "[]";
        }
    }
    false
}

fn toml_name(toml: &str) -> Option<String> {
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[package]";
            continue;
        }
        if inside && let Some(v) = line.strip_prefix("name") {
            let v = v.trim_start().strip_prefix('=')?.trim();
            return Some(v.trim_matches('"').to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_come_from_the_nearest_manifest_and_say_whether_they_are_published() {
        let files = |p: &str| -> Option<String> {
            match p {
                "Cargo.toml" => Some("[workspace]\n[workspace.package]\npublish = false\n".into()),
                "crates/core/Cargo.toml" => {
                    Some("[package]\nname = \"core\"\npublish.workspace = true\n".into())
                }
                "crates/open/Cargo.toml" => Some("[package]\nname = \"open\"\n".into()),
                "web/package.json" => Some(r#"{"name": "web", "private": true}"#.into()),
                _ => None,
            }
        };
        let got = packages(
            &[
                "crates/core/src/lib.rs".into(),
                "crates/core/src/deep/mod.rs".into(),
                "crates/open/src/lib.rs".into(),
                "web/src/api.ts".into(),
                "README.md".into(),
            ],
            files,
        );
        let by: Vec<(&str, &str, bool)> = got
            .iter()
            .map(|p| (p.root.as_str(), p.name.as_str(), p.internal))
            .collect();
        assert_eq!(
            by,
            [
                ("crates/core", "core", true),
                ("crates/open", "open", false),
                ("web", "web", true),
            ]
        );
    }
}
