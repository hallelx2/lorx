//! git over SSH (HAL-1432): `git clone git@<host>:<owner>/<repo>.git`, fetch and push, signed
//! in with a key registered on the account for `auth`.
//!
//! An embedded server (russh), not the machine's sshd: nothing here can run anything but git.
//! - **Who.** The user name must be `git`. Only public-key authentication is offered, and a
//!   key counts only if it is registered on an enabled account for git over SSH. A signing-only
//!   key is refused.
//! - **What.** A channel may run exactly one command, `git-upload-pack` or `git-receive-pack`
//!   on a repository path. Shells, terminals, subsystems (sftp), forwarding and agents are
//!   refused. A shell request gets a greeting that says who the key belongs to, as other
//!   hosts do, and closes.
//! - **Checks.** The same as over HTTPS: `authz::permit` decides (a repository the key's
//!   account cannot see is "not found", like one that does not exist), git runs with the same
//!   per-request configuration (hidden refs, fsck, size limit, Lorx's hooks), pushes go
//!   through the same receive hooks with the key as the principal, and the same concurrency
//!   slots and time limit apply.
//! - **Processes.** Each git runs in its own process group, killed when its channel or
//!   connection ends, when it runs past `git.max_duration_secs`, or when the server stops (and,
//!   should the server die, by the parent-death signal and the orphan sweep).
//!
//! The host key is `<data>/ssh_host_ed25519_key`, made on first start.

use std::{collections::HashMap, net::SocketAddr, process::Stdio, sync::Arc, time::Duration};

use russh::{
    Channel, ChannelId, MethodKind, MethodSet,
    keys::{HashAlg, PrivateKey, PublicKey},
    server::{Auth, ChannelOpenHandle, Handle, Handler, Msg, Server, Session},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc,
};

use crate::{
    authz::{Action, Area, Principal, Resource, permit},
    git,
    state::AppState,
};

/// Bytes of a client's input held for git before the connection stops reading more.
const INPUT_BUFFER_CHUNKS: usize = 256;

/// Starts listening when `ssh.listen` is set. Returns where.
pub async fn start(state: AppState) -> anyhow::Result<Option<SocketAddr>> {
    let Some(listen) = state.config.ssh.listen else {
        return Ok(None);
    };
    let key = host_key(&state).await?;
    let listener = TcpListener::bind(listen)
        .await
        .map_err(|e| anyhow::anyhow!("binding git over SSH on {listen}: {e}"))?;
    let addr = listener.local_addr()?;
    let _ = state.ssh_addr.set(addr);
    let config = Arc::new(russh::server::Config {
        server_id: russh::SshId::Standard("SSH-2.0-Lorx".into()),
        methods: MethodSet::from(&[MethodKind::PublicKey][..]),
        keys: vec![key],
        // Failed attempts take a second; a connection gets a few tries (one per key the
        // client offers) before it is dropped.
        auth_rejection_time: Duration::from_secs(1),
        auth_rejection_time_initial: Some(Duration::ZERO),
        max_auth_attempts: 6,
        // A live client answers keepalives, so a dead one is noticed within 90 s. A clone
        // that sends nothing while a large pack arrives is still alive.
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    });
    let shutdown = state.shutdown.clone();
    let mut server = GitSsh { state };
    tokio::spawn(async move {
        let running = server.run_on_socket(config, &listener);
        let handle = running.handle();
        tokio::select! {
            res = running => {
                if let Err(e) = res {
                    tracing::error!(error = %e, "the SSH server stopped");
                }
            }
            () = shutdown.cancelled() => handle.shutdown("the server is stopping".into()),
        }
    });
    tracing::info!(address = %addr, "git over SSH is listening");
    Ok(Some(addr))
}

/// The host key, made on first start. Written to a unique file and linked into place, so two
/// servers starting at once agree on one key and nobody ever reads a half-written file.
async fn host_key(state: &AppState) -> anyhow::Result<PrivateKey> {
    let path = state.data.ssh_host_key();
    if !tokio::fs::try_exists(&path).await? {
        let seed: [u8; 32] = rand::random();
        let key = PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(
            &seed,
        ));
        let text = key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .map_err(|e| anyhow::anyhow!("encoding the SSH host key: {e}"))?;
        let tmp = state.data.tmp().join(format!(
            "ssh_host_key.{}.{}",
            std::process::id(),
            hex::encode(rand::random::<[u8; 8]>())
        ));
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            std::io::Write::write_all(&mut f, text.as_bytes())?;
            f.sync_all()?;
        }
        match tokio::fs::hard_link(&tmp, &path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    russh::keys::load_secret_key(&path, None)
        .map_err(|e| anyhow::anyhow!("reading the SSH host key {}: {e}", path.display()))
}

/// What git over SSH may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    UploadPack,
    ReceivePack,
}

impl Service {
    fn program(self) -> &'static str {
        match self {
            Service::UploadPack => "upload-pack",
            Service::ReceivePack => "receive-pack",
        }
    }
}

/// Reads the command a client asks to run: `git-upload-pack '<owner>/<repo>.git'` and the like,
/// as git sends it (`git upload-pack` too; the path quoted or not, with or without a leading
/// `/`, `.git` or a trailing `/`). `Err` is the message to show.
pub fn parse_command(command: &str) -> Result<(Service, String, String), String> {
    let command = command.trim();
    let (program, rest) = command
        .split_once(char::is_whitespace)
        .ok_or_else(unsupported)?;
    let (program, rest) = if program == "git" {
        rest.trim_start()
            .split_once(char::is_whitespace)
            .map(|(p, r)| (format!("git-{p}"), r))
            .ok_or_else(unsupported)?
    } else {
        (program.to_owned(), rest)
    };
    let service = match program.as_str() {
        "git-upload-pack" => Service::UploadPack,
        "git-receive-pack" => Service::ReceivePack,
        "git-upload-archive" => {
            return Err(
                "git archive --remote is not supported. Clone the repository instead.".into(),
            );
        }
        _ => return Err(unsupported()),
    };
    let path = unquote(rest.trim()).ok_or_else(unsupported)?;
    let path = path.trim_start_matches('/').trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    match path.split('/').collect::<Vec<_>>().as_slice() {
        [owner, name] if !owner.is_empty() && !name.is_empty() => {
            Ok((service, (*owner).to_owned(), (*name).to_owned()))
        }
        _ => Err(format!(
            "{path:?} is not a repository path. Use <owner>/<repository>.git."
        )),
    }
}

fn unsupported() -> String {
    "Lorx only runs git here: clone, fetch and push over SSH.".into()
}

/// A shell word as git quotes it: `'…'`, with `'` itself written `'\''`; or a bare word.
fn unquote(s: &str) -> Option<String> {
    if !s.starts_with('\'') {
        return (!s.contains(['\'', '"', ' ', '\\'])).then(|| s.to_owned());
    }
    let mut out = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        let body = rest.strip_prefix('\'')?;
        let end = body.find('\'')?;
        out.push_str(&body[..end]);
        rest = &body[end + 1..];
        if let Some(r) = rest.strip_prefix("\\'") {
            out.push('\'');
            rest = r;
        } else if !rest.is_empty() {
            return None;
        }
    }
    Some(out)
}

#[derive(Clone)]
struct GitSsh {
    state: AppState,
}

impl Server for GitSsh {
    type Handler = Connection;

    fn new_client(&mut self, peer: Option<SocketAddr>) -> Connection {
        Connection {
            state: self.state.clone(),
            peer,
            principal: None,
            protocol: HashMap::new(),
            running: HashMap::new(),
        }
    }

    fn handle_session_error(&mut self, error: russh::Error) {
        tracing::debug!(error = %error, "an SSH connection ended with an error");
    }
}

/// One running git: where the client's input goes, and its process group.
struct Running {
    input: Option<mpsc::Sender<Vec<u8>>>,
    pgid: Option<u32>,
}

pub struct Connection {
    state: AppState,
    peer: Option<SocketAddr>,
    principal: Option<Principal>,
    /// `GIT_PROTOCOL` per channel, from the client's environment request.
    protocol: HashMap<ChannelId, String>,
    running: HashMap<ChannelId, Running>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        for (_, r) in self.running.drain() {
            kill_group(r.pgid);
        }
    }
}

fn kill_group(pgid: Option<u32>) {
    if let Some(pid) = pgid.and_then(|p| i32::try_from(p).ok()) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(pid),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
}

impl Connection {
    /// The registered key with this fingerprint, if it may sign in, and its account.
    async fn key_owner(&self, key: &PublicKey) -> Option<(lorx_core::User, lorx_db::SshKey)> {
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let found = match self.state.store.ssh_key_by_fingerprint(&fingerprint).await {
            Ok(k) => k,
            Err(e) => {
                tracing::error!(error = %e, "looking up an SSH key failed");
                return None;
            }
        }?;
        if !found.usage.authenticates() {
            return None;
        }
        let user = self
            .state
            .store
            .user_by_id(&found.user_id)
            .await
            .ok()
            .flatten()?;
        user.disabled_at.is_none().then_some((user, found))
    }

    /// Tells the client something on stderr and ends the channel with `status`.
    async fn refuse(session: &mut Session, channel: ChannelId, message: &str, status: u32) {
        let handle = session.handle();
        let line = format!("{message}\r\n");
        tokio::spawn(async move {
            let _ = handle.extended_data(channel, 1, line.into_bytes()).await;
            let _ = handle.exit_status_request(channel, status).await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
    }

    async fn start_git(
        &mut self,
        channel: ChannelId,
        command: &str,
        session: &mut Session,
    ) -> Result<(), String> {
        let Some(principal) = self.principal.clone() else {
            return Err("Not signed in.".into());
        };
        let user = principal
            .user()
            .cloned()
            .expect("an SSH principal has a user");
        let (service, owner, name) = parse_command(command)?;
        let not_found = || {
            format!(
                "Repository {owner}/{name} not found, or {} cannot {} it.",
                user.username,
                if service == Service::ReceivePack {
                    "push to"
                } else {
                    "read"
                }
            )
        };
        let repo = match self.state.store.repo_by_slug(&owner, &name).await {
            Ok(Some(r)) => r,
            Ok(None) => return Err(not_found()),
            Err(e) => {
                tracing::error!(error = %e, "looking up a repository for SSH failed");
                return Err("Lorx could not look that repository up. Try again.".into());
            }
        };
        let action = match service {
            Service::UploadPack => Action::Read(Area::Code),
            Service::ReceivePack => Action::Write(Area::Code),
        };
        if permit(&principal, action, &Resource::Repo(&repo)).is_err() {
            // Readable but not writable is still worth saying plainly.
            if service == Service::ReceivePack
                && permit(&principal, Action::Read(Area::Code), &Resource::Repo(&repo)).is_ok()
            {
                return Err(format!("{} cannot push to {owner}/{name}.", user.username));
            }
            return Err(not_found());
        }
        let receiving = service == Service::ReceivePack;
        if receiving && !self.state.hooks.installed() {
            tracing::error!(dir = %self.state.hooks.dir.display(), "receive hooks are missing; refusing pushes");
            return Err("Pushes are unavailable: the server cannot check them right now.".into());
        }
        let limits = &self.state.config.git;
        let Some(slot) = self
            .state
            .git_slots
            .take(&format!("user:{}", user.id), limits.max_per_client)
        else {
            return Err("Too many git requests at once; try again shortly.".into());
        };
        let push = receiving.then(|| self.state.hooks.register(repo.clone(), principal.clone()));

        let mut cmd = git::command(None);
        cmd.arg(service.program());
        if service == Service::UploadPack {
            // Only the directory given, never `<dir>/.git`; and a client that stops answering
            // is let go. (receive-pack takes neither flag and never looks further.)
            cmd.arg("--strict")
                .arg(format!("--timeout={}", limits.idle_timeout_secs.max(1)));
        }
        cmd.arg(self.state.data.repo(&repo.id))
            .env("GIT_COMMITTER_NAME", &user.username)
            .env(
                "GIT_COMMITTER_EMAIL",
                crate::repos::noreply_email(&self.state, &user.username),
            )
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let settings = crate::git_http::transport_settings(&self.state);
        cmd.env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (i, (k, v)) in settings.iter().enumerate() {
            cmd.env(format!("GIT_CONFIG_KEY_{i}"), k)
                .env(format!("GIT_CONFIG_VALUE_{i}"), v);
        }
        if let Some(p) = self.protocol.get(&channel) {
            cmd.env("GIT_PROTOCOL", p);
        }
        if let Some(reg) = &push {
            cmd.env(crate::hooks::ENV_SOCKET, &self.state.hooks.socket)
                .env(crate::hooks::ENV_TOKEN, &reg.token)
                .env(
                    crate::hooks::ENV_MAX_REFS,
                    self.state.config.git.max_ref_updates.to_string(),
                );
        }
        let mut child = cmd.spawn().map_err(|e| {
            tracing::error!(error = %e, "could not start git over SSH");
            "The git service is unavailable.".to_owned()
        })?;
        let pgid = child.id();

        // Client → git, through a bounded buffer so the connection never waits on git: git
        // may be busy writing its answer, which this same connection has to carry.
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(INPUT_BUFFER_CHUNKS);
        let mut stdin = child.stdin.take().expect("piped stdin");
        tokio::spawn(async move {
            while let Some(chunk) = rx.recv().await {
                if stdin.write_all(&chunk).await.is_err() {
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });

        // git → client, stdout as data and stderr as extended data; then the exit status.
        let handle = session.handle();
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let deadline = Duration::from_secs(limits.max_duration_secs.max(1));
        let state = self.state.clone();
        let repo_name = format!("{owner}/{name}");
        let username = user.username.clone();
        let key_id = match &principal {
            Principal::SshKey { key, .. } => Some(key.id.clone()),
            _ => None,
        };
        tokio::spawn(async move {
            let _slot = slot;
            let out = forward(&handle, channel, &mut stdout, None);
            let err = forward(&handle, channel, &mut stderr, Some(1));
            let waited = tokio::time::timeout(deadline, async {
                let (_, _, status) = tokio::join!(out, err, child.wait());
                status
            })
            .await;
            let code = match waited {
                Ok(Ok(status)) => status.code().map_or(1, |c| c as u32),
                Ok(Err(e)) => {
                    tracing::error!(error = %e, "waiting for git over SSH failed");
                    1
                }
                Err(_) => {
                    tracing::warn!(repo = %repo_name, "stopping git over SSH: it ran too long");
                    kill_group(pgid);
                    let _ = child.wait().await;
                    let _ = handle
                        .extended_data(
                            channel,
                            1,
                            b"Lorx stopped this request: it ran too long.\r\n".to_vec(),
                        )
                        .await;
                    1
                }
            };
            if let Some(reg) = push {
                crate::hooks::finish_push(&state, reg).await;
            }
            if let Some(id) = key_id
                && let Err(e) = state.store.touch_ssh_key(&id).await
            {
                tracing::warn!(error = %e, "recording an SSH key's use failed");
            }
            tracing::info!(repo = %repo_name, user = %username, service = service.program(), status = code, "git over SSH");
            let _ = handle.exit_status_request(channel, code).await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
        self.running.insert(
            channel,
            Running {
                input: Some(tx),
                pgid,
            },
        );
        Ok(())
    }
}

/// Copies a git output stream to the channel until it ends.
async fn forward(
    handle: &Handle,
    channel: ChannelId,
    from: &mut (impl tokio::io::AsyncRead + Unpin),
    ext: Option<u32>,
) {
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let n = match from.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let chunk = buf[..n].to_vec();
        let sent = match ext {
            None => handle.data(channel, chunk).await,
            Some(code) => handle.extended_data(channel, code, chunk).await,
        };
        if sent.is_err() {
            return;
        }
    }
}

impl Handler for Connection {
    type Error = russh::Error;

    async fn auth_publickey_offered(
        &mut self,
        user: &str,
        key: &PublicKey,
    ) -> Result<Auth, Self::Error> {
        // Unknown keys are turned away before the client proves it holds them.
        if user != "git" || self.key_owner(key).await.is_none() {
            return Ok(Auth::reject());
        }
        Ok(Auth::Accept)
    }

    async fn auth_publickey(&mut self, user: &str, key: &PublicKey) -> Result<Auth, Self::Error> {
        if user != "git" {
            return Ok(Auth::reject());
        }
        match self.key_owner(key).await {
            Some((user, key)) => {
                tracing::debug!(user = %user.username, key = %key.fingerprint, peer = ?self.peer, "signed in over SSH");
                self.principal = Some(Principal::SshKey { user, key });
                Ok(Auth::Accept)
            }
            None => Ok(Auth::reject()),
        }
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn env_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        value: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // Only the protocol version git asks for (`version=2`), nothing that could change what
        // git does beyond that.
        let plain = value.len() <= 64
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"=:.-_".contains(&b));
        if name == "GIT_PROTOCOL" && plain {
            self.protocol.insert(channel, value.to_owned());
            session.channel_success(channel)?;
        } else {
            session.channel_failure(channel)?;
        }
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.running.contains_key(&channel) {
            session.channel_failure(channel)?;
            return Ok(());
        }
        let command = String::from_utf8_lossy(data).into_owned();
        match self.start_git(channel, &command, session).await {
            Ok(()) => session.channel_success(channel)?,
            Err(message) => {
                session.channel_success(channel)?;
                Self::refuse(session, channel, &message, 128).await;
            }
        }
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let who = self
            .principal
            .as_ref()
            .and_then(|p| p.user())
            .map(|u| u.username.clone())
            .unwrap_or_default();
        session.channel_success(channel)?;
        Self::refuse(
            session,
            channel,
            &format!(
                "Hi {who}! You've signed in to Lorx with this key, but Lorx does not provide shell access."
            ),
            1,
        )
        .await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _col_width: u32,
        _row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(channel)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        _name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_failure(channel)?;
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(Running {
            input: Some(tx), ..
        }) = self.running.get(&channel)
        {
            // Full: git is not reading. Wait for it rather than hold unbounded input.
            let _ = tx.send(data.to_vec()).await;
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        // The client has sent everything: close git's input.
        if let Some(r) = self.running.get_mut(&channel) {
            r.input = None;
        }
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(r) = self.running.remove(&channel) {
            kill_group(r.pgid);
        }
        self.protocol.remove(&channel);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_as_git_sends_them() {
        let ok = |c: &str| parse_command(c).unwrap();
        let want = |s| (s, "anna".to_owned(), "app".to_owned());
        assert_eq!(
            ok("git-upload-pack 'anna/app.git'"),
            want(Service::UploadPack)
        );
        assert_eq!(
            ok("git-upload-pack '/anna/app.git'"),
            want(Service::UploadPack)
        );
        assert_eq!(
            ok("git-receive-pack 'anna/app'"),
            want(Service::ReceivePack)
        );
        assert_eq!(
            ok("git upload-pack 'anna/app.git/'"),
            want(Service::UploadPack)
        );
        assert_eq!(
            ok("git-upload-pack anna/app.git"),
            want(Service::UploadPack)
        );
        assert_eq!(
            ok("git-upload-pack 'it'\\''s/app.git'"),
            (Service::UploadPack, "it's".to_owned(), "app".to_owned())
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for c in [
            "",
            "ls",
            "bash -c 'rm -rf /'",
            "git-upload-pack",
            "git-upload-pack 'anna'",
            "git-upload-pack 'a/b/c.git'",
            "git-upload-pack 'anna/app.git'; rm -rf /",
            "git-upload-pack 'anna/app.git' 'x'",
            "git-upload-pack \"anna/app.git\"",
            "git-upload-archive 'anna/app.git'",
            "git-shell",
            "git config --global core.pager evil",
        ] {
            assert!(parse_command(c).is_err(), "{c:?} should be refused");
        }
    }
}
