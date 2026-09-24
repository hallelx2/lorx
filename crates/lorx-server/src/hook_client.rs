//! `lorx hook pre-receive` and `lorx hook post-receive`: what git runs as the receive hooks.
//! See [`crate::hooks`] for the server's side.
//!
//! The hook reads git's ref updates from stdin, works out which branch updates are
//! fast-forwards (it runs inside git's quarantine, so it can see the objects being pushed, and
//! the server cannot), sends everything to the server over the Unix socket named in the
//! environment, prints the server's messages for the person pushing, and exits 0 to accept.
//!
//! pre-receive fails closed: if the server cannot be reached or answers nonsense, the push is
//! refused. post-receive runs after git has moved the refs, so it never fails the push; the
//! server reconciles whatever it did not hear about.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::{Command, Stdio},
    time::Duration,
};

use lorx_core::is_zero_oid;

use crate::hooks::{
    ENV_MAX_REFS, ENV_SOCKET, ENV_TOKEN, HookRequest, HookResponse, OUTSIDE_LORX, PROTOCOL, Update,
};

/// Runs the hook `name` and returns the process exit code.
pub fn run(name: &str) -> i32 {
    let pre = match name {
        "pre-receive" => true,
        "post-receive" => false,
        _ => {
            eprintln!("lorx hook: unknown hook {name:?}");
            return 1;
        }
    };
    match run_inner(name, pre) {
        Ok(code) => code,
        Err(message) => {
            if pre {
                eprintln!("{message}");
                1
            } else {
                // The refs have moved already; the server will reconcile.
                0
            }
        }
    }
}

fn run_inner(name: &str, pre: bool) -> Result<i32, String> {
    let (Ok(socket), Ok(token)) = (std::env::var(ENV_SOCKET), std::env::var(ENV_TOKEN)) else {
        return Err(OUTSIDE_LORX.into());
    };
    let max: usize = std::env::var(ENV_MAX_REFS)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let mut updates = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|_| "Lorx could not read the pushed refs.".to_owned())?;
        let mut parts = line.splitn(3, ' ');
        let (Some(old), Some(new), Some(r)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if pre && updates.len() >= max {
            // Stop before doing any work for a push the server will refuse anyway.
            return Err(format!(
                "This push changes more than {max} refs. Push them in smaller batches."
            ));
        }
        let ancestor = if pre
            && (r.starts_with("refs/heads/") || r.starts_with("refs/notes/"))
            && !is_zero_oid(old)
            && !is_zero_oid(new)
        {
            is_ancestor(old, new)
        } else {
            None
        };
        updates.push(Update {
            old: old.to_owned(),
            new: new.to_owned(),
            ref_name: r.to_owned(),
            ancestor,
        });
    }
    let request = HookRequest {
        protocol: PROTOCOL,
        token,
        hook: name.to_owned(),
        updates,
    };
    let unreachable =
        || "Lorx could not check this push (the server did not answer). Try again.".to_owned();
    let mut conn = UnixStream::connect(&socket).map_err(|_| unreachable())?;
    // Only the server, running as this same user, may answer for a push.
    let peer = nix::sys::socket::getsockopt(&conn, nix::sys::socket::sockopt::PeerCredentials)
        .map_err(|_| unreachable())?;
    if peer.uid() != nix::unistd::geteuid().as_raw() {
        return Err(
            "Lorx could not check this push (the hook socket belongs to another user).".into(),
        );
    }
    // The server answers quickly: it reads the database, never git.
    let _ = conn.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = conn.set_write_timeout(Some(Duration::from_secs(30)));
    let mut body = serde_json::to_vec(&request).map_err(|_| unreachable())?;
    body.push(b'\n');
    conn.write_all(&body).map_err(|_| unreachable())?;
    let mut line = String::new();
    BufReader::new(conn)
        .read_line(&mut line)
        .map_err(|_| unreachable())?;
    let response: HookResponse = serde_json::from_str(&line).map_err(|_| unreachable())?;
    let mut err = std::io::stderr().lock();
    for m in &response.messages {
        let _ = writeln!(err, "{m}");
    }
    Ok(if response.ok { 0 } else { 1 })
}

/// Whether `old` is an ancestor of `new`, or None if git could not say (a missing object).
fn is_ancestor(old: &str, new: &str) -> Option<bool> {
    // git set GIT_DIR and the quarantine's object directories for us; inherit them.
    let status = Command::new("git")
        .args(["merge-base", "--is-ancestor", old, new])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    match status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}
