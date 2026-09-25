//! `bit repo create | list`: repositories on a Lorx host, with the sign-in from `bit auth login`.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::{api, auth};

pub struct CreateOptions<'a> {
    pub host: &'a str,
    pub name: &'a str,
    pub public: bool,
    pub description: Option<&'a str>,
    /// A git checkout to connect to the new repository and, with `push`, to push.
    pub source: &'a Path,
    pub remote: &'a str,
    pub push: bool,
}

pub(crate) fn signed_in(host: &str) -> Result<(String, String)> {
    let Some(c) = auth::fresh_credential(host)? else {
        bail!("not signed in to {host}: run `bit auth login {host}` first");
    };
    let token = c.secret().to_owned();
    let Some(me) = api::whoami(host, &token)? else {
        bail!("the sign-in for {host} is no longer valid: run `bit auth login {host}` again");
    };
    Ok((token, me))
}

fn git(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .context("running git")?;
    Ok(out)
}

pub fn create(o: CreateOptions<'_>) -> Result<()> {
    let (token, me) = signed_in(o.host)?;
    // Only a checkout can be connected: say so before creating anything.
    if o.push && !git(o.source, &["rev-parse", "--git-dir"])?.status.success() {
        bail!(
            "{} is not a git checkout, so there is nothing to push",
            o.source.display()
        );
    }
    let repo = api::create_repo(
        o.host,
        &token,
        o.name,
        if o.public { "public" } else { "private" },
        o.description,
    )?;
    let full = repo["full_name"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{me}/{}", o.name));
    let https = repo["clone_urls"]["https"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}/{full}.git", o.host));
    println!(
        "Created {full} ({}).",
        if o.public { "public" } else { "private" }
    );
    println!("  HTTPS  {https}");
    if let Some(ssh) = repo["clone_urls"]["ssh"].as_str() {
        println!("  SSH    {ssh}");
    }
    if !git(o.source, &["rev-parse", "--git-dir"])?.status.success() {
        return Ok(());
    }
    // Connect the checkout: a remote of that name is pointed here, or added.
    let has = git(o.source, &["remote", "get-url", o.remote])?
        .status
        .success();
    let set = if has {
        git(o.source, &["remote", "set-url", o.remote, &https])?
    } else {
        git(o.source, &["remote", "add", o.remote, &https])?
    };
    if !set.status.success() {
        bail!(
            "could not set the remote {}: {}",
            o.remote,
            String::from_utf8_lossy(&set.stderr).trim()
        );
    }
    println!("Remote {} → {https}", o.remote);
    if !o.push {
        println!(
            "Push with: git push {} --all && git push {} --tags",
            o.remote, o.remote
        );
        return Ok(());
    }
    // Every branch, then every tag; git's own progress shows.
    for what in ["--all", "--tags"] {
        let status = Command::new("git")
            .arg("-C")
            .arg(o.source)
            .args(["push", o.remote, what])
            .status()
            .context("running git push")?;
        if !status.success() {
            bail!("git push {} {what} failed", o.remote);
        }
    }
    println!("Pushed every branch and tag to {full}.");
    Ok(())
}

pub fn list(host: &str, owner: Option<&str>) -> Result<()> {
    let (token, me) = signed_in(host)?;
    let owner = owner.unwrap_or(&me);
    let repos = api::user_repos(host, &token, owner)?;
    if repos.is_empty() {
        println!("{owner} has no repositories you can see.");
        return Ok(());
    }
    let width = repos
        .iter()
        .map(|r| r["name"].as_str().unwrap_or_default().len())
        .max()
        .unwrap_or(0);
    for r in &repos {
        let name = r["name"].as_str().unwrap_or_default();
        let vis = r["visibility"].as_str().unwrap_or_default();
        let desc = r["description"].as_str().unwrap_or_default();
        println!("{name:width$}  {vis:7}  {desc}");
    }
    Ok(())
}
