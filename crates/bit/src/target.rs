//! Which Lorx repository a command is about, and the git calls bit makes in the checkout.
//!
//! The repository is `--repo owner/name`, or the current checkout's remote whose URL is on a Lorx
//! host bit knows: `https://host/owner/repo.git` (any credentials in the URL ignored),
//! `ssh://git@host[:port]/owner/repo.git` or `git@host:owner/repo.git`.


use anyhow::{Context, Result, bail};
use lorx_core::RepoSlug;

use crate::hosts::{self, Hosts};

/// The repository a command acts on.
#[derive(Debug, Clone)]
pub struct Target {
    /// The Lorx host's base URL.
    pub host: String,
    pub owner: String,
    pub name: String,
    /// The git remote in this checkout that points at it, if there is one.
    pub remote: Option<String>,
}

impl Target {
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// `/repos/{owner}/{name}`, for API paths.
    pub fn api(&self) -> String {
        format!("/repos/{}/{}", self.owner, self.name)
    }

    /// The remote to fetch and push with: its name, or the repository's URL when this checkout
    /// has no remote for it.
    pub fn fetch_source(&self) -> String {
        self.remote
            .clone()
            .unwrap_or_else(|| format!("{}/{}/{}.git", self.host, self.owner, self.name))
    }
}

/// Runs git and returns its trimmed standard output, or its error output as the error.
pub fn git_out(args: &[&str]) -> Result<String> {
    let out = crate::setup::git()?
        .args(args)
        .output()
        .context("running git")?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

/// Runs git, succeeding or not, quietly.
pub fn git_ok(args: &[&str]) -> bool {
    let Ok(mut git) = crate::setup::git() else {
        return false;
    };
    git.args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Runs git with its output shown to the user.
pub fn git_show(args: &[&str]) -> Result<()> {
    let status = crate::setup::git()?
        .args(args)
        .status()
        .context("running git")?;
    if !status.success() {
        bail!("git {} failed", args.join(" "));
    }
    Ok(())
}

pub fn in_checkout() -> bool {
    git_out(&["rev-parse", "--is-inside-work-tree"]).is_ok_and(|s| s == "true")
}

/// The checked-out branch, or `None` on a detached HEAD.
pub fn current_branch() -> Option<String> {
    git_out(&["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()
}

pub fn local_branch_sha(branch: &str) -> Option<String> {
    git_out(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("refs/heads/{branch}^{{commit}}"),
    ])
    .ok()
}

/// This checkout's remotes and their URLs, `origin` first, then by name.
fn remotes() -> Vec<(String, String)> {
    let Ok(names) = git_out(&["remote"]) else {
        return Vec::new();
    };
    let mut names: Vec<String> = names.lines().map(str::to_owned).collect();
    names.sort_by_key(|n| (n != "origin", n.clone()));
    names
        .into_iter()
        .filter_map(|n| {
            let url = git_out(&["remote", "get-url", &n]).ok()?;
            Some((n, url))
        })
        .collect()
}

/// A git remote URL as (host part, owner, name). The host part is `scheme://authority` for
/// http(s) URLs and the bare host name for SSH.
#[derive(Debug, PartialEq)]
pub struct RemoteUrl {
    pub http_base: Option<String>,
    pub ssh_host: Option<String>,
    pub owner: String,
    pub name: String,
}

fn owner_and_name(path: &str) -> Option<(String, String)> {
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    Some((owner.to_owned(), name.to_owned()))
}

/// The host of an authority (`user@host:port`, `[::1]:22`), lower-cased, without user or port.
fn bare_host(authority: &str) -> String {
    let a = authority.rsplit('@').next().unwrap_or(authority);
    let h = if let Some(rest) = a.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        a.split(':').next().unwrap_or("")
    };
    h.to_ascii_lowercase()
}

pub fn parse_remote_url(url: &str) -> Option<RemoteUrl> {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (owner, name) = owner_and_name(path)?;
        let scheme = scheme.to_ascii_lowercase();
        return match scheme.as_str() {
            "http" | "https" => {
                let authority = authority.rsplit('@').next().unwrap_or(authority);
                let mut base = format!("{scheme}://{}", authority.to_ascii_lowercase());
                for default in [("https", ":443"), ("http", ":80")] {
                    if scheme == default.0
                        && let Some(b) = base.strip_suffix(default.1)
                    {
                        base = b.to_owned();
                    }
                }
                Some(RemoteUrl {
                    http_base: Some(base),
                    ssh_host: None,
                    owner,
                    name,
                })
            }
            "ssh" | "git+ssh" | "ssh+git" => Some(RemoteUrl {
                http_base: None,
                ssh_host: Some(bare_host(authority)),
                owner,
                name,
            }),
            _ => None,
        };
    }
    // scp-like: [user@]host:owner/repo.git (a ':' before any '/').
    let colon = url.find(':')?;
    if url[..colon].contains('/') {
        return None;
    }
    let (owner, name) = owner_and_name(&url[colon + 1..])?;
    Some(RemoteUrl {
        http_base: None,
        ssh_host: Some(bare_host(&url[..colon])),
        owner,
        name,
    })
}

impl RemoteUrl {
    /// Whether this URL is on the Lorx host whose base URL is `host`.
    pub fn on(&self, host: &str) -> bool {
        if let Some(b) = &self.http_base {
            return b == host;
        }
        let authority = host.split_once("://").map_or(host, |(_, a)| a);
        self.ssh_host.as_deref() == Some(bare_host(authority).as_str())
    }
}

/// The hosts to look for in remotes: the one asked for (`--host`, `LORX_HOST`), else every host
/// bit is signed in to (the default first), then the public Lorx and the local development server.
fn candidate_hosts(host: Option<&str>) -> Result<Vec<String>> {
    if host.is_some() || std::env::var("LORX_HOST").is_ok_and(|h| !h.is_empty()) {
        return Ok(vec![hosts::resolve(host)?]);
    }
    Ok(signed_in_then_local(&Hosts::load()?))
}

/// Every host signed in to, the default first, then the public Lorx and the local server.
fn signed_in_then_local(all: &Hosts) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(all.default.clone());
    for h in all.hosts.keys() {
        if !out.contains(h) {
            out.push(h.clone());
        }
    }
    // Then the public Lorx (a public repository cloned signed out) and the local server, by
    // name: resolve(None) answers the default host whenever one is set.
    for h in [hosts::PUBLIC, hosts::LOCAL] {
        if !out.iter().any(|o| o == h) {
            out.push(h.to_owned());
        }
    }
    out
}

/// The repository to act on: `--repo`, or this checkout's remote on a Lorx host.
pub fn resolve(repo: Option<&RepoSlug>, host: Option<&str>) -> Result<Target> {
    let remotes = remotes();
    if let Some(slug) = repo {
        let host = hosts::resolve(host)?;
        let remote = remotes
            .iter()
            .find(|(_, url)| {
                parse_remote_url(url).is_some_and(|u| {
                    u.on(&host)
                        && u.owner.eq_ignore_ascii_case(&slug.owner)
                        && u.name.eq_ignore_ascii_case(&slug.name)
                })
            })
            .map(|(n, _)| n.clone());
        return Ok(Target {
            host,
            owner: slug.owner.clone(),
            name: slug.name.clone(),
            remote,
        });
    }
    // Without --repo the repository comes from this checkout's remotes, which takes git.
    crate::setup::git()?;
    if !in_checkout() {
        bail!(
            "not in a git checkout: run this inside one, or name the repository with --repo owner/name"
        );
    }
    let hosts = candidate_hosts(host)?;
    for h in &hosts {
        for (remote, url) in &remotes {
            if let Some(u) = parse_remote_url(url)
                && u.on(h)
            {
                return Ok(Target {
                    host: h.clone(),
                    owner: u.owner,
                    name: u.name,
                    remote: Some(remote.clone()),
                });
            }
        }
    }
    if remotes.is_empty() {
        bail!("this checkout has no remotes: name the repository with --repo owner/name");
    }
    let list = remotes
        .iter()
        .map(|(n, u)| format!("{n} ({u})"))
        .collect::<Vec<_>>()
        .join(", ");
    bail!(
        "no remote of this checkout is on {}: {list}. Name the repository with --repo owner/name, or the host with --host",
        hosts.join(" or ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_and_local_servers_are_tried_after_signed_in_hosts() {
        let none = Hosts {
            default: None,
            hosts: Default::default(),
        };
        assert_eq!(
            signed_in_then_local(&none),
            vec![hosts::PUBLIC.to_owned(), hosts::LOCAL.to_owned()]
        );
        let with_default = Hosts {
            default: Some("https://lorx.dev".into()),
            hosts: Default::default(),
        };
        assert_eq!(
            signed_in_then_local(&with_default),
            vec![
                "https://lorx.dev".to_owned(),
                hosts::PUBLIC.to_owned(),
                hosts::LOCAL.to_owned()
            ]
        );
    }

    fn p(url: &str) -> Option<(Option<String>, Option<String>, String, String)> {
        parse_remote_url(url).map(|u| (u.http_base, u.ssh_host, u.owner, u.name))
    }

    #[test]
    fn remote_urls_name_host_owner_and_repo() {
        assert_eq!(
            p("https://git.lorx.space/anna/app.git"),
            Some((
                Some("https://git.lorx.space".into()),
                None,
                "anna".into(),
                "app".into()
            ))
        );
        assert_eq!(
            p("https://x-token:secret@Git.Lorx.space:443/anna/app"),
            Some((
                Some("https://git.lorx.space".into()),
                None,
                "anna".into(),
                "app".into()
            ))
        );
        assert_eq!(
            p("http://127.0.0.1:4040/anna/app.git/"),
            Some((
                Some("http://127.0.0.1:4040".into()),
                None,
                "anna".into(),
                "app".into()
            ))
        );
        assert_eq!(
            p("git@git.lorx.space:anna/app.git"),
            Some((
                None,
                Some("git.lorx.space".into()),
                "anna".into(),
                "app".into()
            ))
        );
        assert_eq!(
            p("ssh://git@git.lorx.space:2222/anna/app.git"),
            Some((
                None,
                Some("git.lorx.space".into()),
                "anna".into(),
                "app".into()
            ))
        );
        assert_eq!(p("https://github.com/anna/app/extra"), None);
        assert_eq!(p("/srv/git/app.git"), None);
        assert_eq!(p("file:///srv/anna/app.git"), None);
    }

    #[test]
    fn remotes_match_their_host() {
        let https = parse_remote_url("https://git.lorx.space/anna/app.git").unwrap();
        assert!(https.on("https://git.lorx.space"));
        assert!(!https.on("https://lorx.space"));
        let ssh = parse_remote_url("git@git.lorx.space:anna/app.git").unwrap();
        assert!(ssh.on("https://git.lorx.space"));
        assert!(!ssh.on("https://github.com"));
        let local = parse_remote_url("http://127.0.0.1:4040/anna/app.git").unwrap();
        assert!(local.on("http://127.0.0.1:4040"));
        assert!(!local.on("http://127.0.0.1:4041"));
    }
}
