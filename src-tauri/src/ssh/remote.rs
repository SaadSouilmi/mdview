//! `RemoteSource`: read files over SSH/SFTP, zero remote install.
//!
//! russh is async; the `Source` trait is sync. We bridge by giving each
//! connection its own OS thread running a current-thread tokio runtime that
//! owns the russh handle + SFTP session. Sync `Source` calls post a command to
//! that thread and block on a reply channel. This keeps all async confined here
//! and leaves `LocalSource` and the rest of the app untouched.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use russh::client;
use russh_sftp::client::SftpSession;

use super::config::{self, ResolvedHost};
use crate::source::{DirEntry, FileStat, Source, SourceError};

type Reply<T> = Sender<Result<T, SourceError>>;

/// Commands sent from a `RemoteSource` handle to its connection thread.
enum Cmd {
    ReadFile(String, Reply<Vec<u8>>),
    Stat(String, Reply<FileStat>),
    ListDir(String, Reply<Vec<DirEntry>>),
}

/// A handle to a live SSH/SFTP connection running on its own thread.
pub struct RemoteSource {
    tx: Sender<Cmd>,
}

/// russh client handler. Server-key checking is deferred to Phase 8
/// (known_hosts); for now we accept the presented key.
struct Handler;

impl client::Handler for Handler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::ssh_key::PublicKey,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

fn dead() -> SourceError {
    SourceError::Io("ssh connection thread is gone".to_string())
}

impl RemoteSource {
    /// Establish a connection to `alias`, blocking until auth + SFTP are ready.
    pub fn connect(alias: &str) -> Result<RemoteSource, SourceError> {
        let (cmd_tx, cmd_rx) = channel::<Cmd>();
        let (ready_tx, ready_rx) = channel::<Result<(), SourceError>>();
        let alias = alias.to_string();

        std::thread::Builder::new()
            .name(format!("mdview-ssh-{alias}"))
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(SourceError::Io(format!(
                            "failed to start ssh runtime: {e}"
                        ))));
                        return;
                    }
                };

                // `current` holds the live (handle, sftp). The handle must stay
                // alive — dropping it tears down the session. On a connection
                // error we drop it so the next request transparently reconnects.
                let mut current = match rt.block_on(establish(&alias)) {
                    Ok(conn) => Some(conn),
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));

                while let Ok(cmd) = cmd_rx.recv() {
                    rt.block_on(run_command(&mut current, &alias, cmd));
                }
            })
            .map_err(|e| SourceError::Io(format!("failed to spawn ssh thread: {e}")))?;

        // Propagate connection/auth errors to the caller.
        ready_rx.recv().map_err(|_| dead())??;
        Ok(RemoteSource { tx: cmd_tx })
    }

    fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Cmd) -> Result<T, SourceError> {
        let (rtx, rrx) = channel::<Result<T, SourceError>>();
        self.tx.send(make(rtx)).map_err(|_| dead())?;
        rrx.recv().map_err(|_| dead())?
    }
}

impl Source for RemoteSource {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, SourceError> {
        let p = path.to_string();
        self.request(|reply| Cmd::ReadFile(p, reply))
    }

    fn stat(&self, path: &str) -> Result<FileStat, SourceError> {
        let p = path.to_string();
        self.request(|reply| Cmd::Stat(p, reply))
    }

    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, SourceError> {
        let p = path.to_string();
        self.request(|reply| Cmd::ListDir(p, reply))
    }
}

/// Ensure a connection, run the command, and (lazily) reconnect on failure.
async fn run_command(
    current: &mut Option<(client::Handle<Handler>, SftpSession)>,
    alias: &str,
    cmd: Cmd,
) {
    if current.is_none() {
        if let Ok(conn) = establish(alias).await {
            *current = Some(conn);
        }
    }
    match current.as_ref() {
        Some((_handle, sftp)) => {
            // A connection-level error drops the session so the next request
            // re-establishes it; file-level errors (NotFound) leave it intact.
            if handle_cmd(sftp, cmd).await {
                *current = None;
            }
        }
        None => reply_disconnected(cmd, alias),
    }
}

/// Reply to a command when no connection could be (re)established.
fn reply_disconnected(cmd: Cmd, alias: &str) {
    let err = SourceError::Io(format!("not connected to {alias}"));
    match cmd {
        Cmd::ReadFile(_, reply) => {
            let _ = reply.send(Err(err));
        }
        Cmd::Stat(_, reply) => {
            let _ = reply.send(Err(err));
        }
        Cmd::ListDir(_, reply) => {
            let _ = reply.send(Err(err));
        }
    }
}

/// Run one command against the SFTP session and reply.
/// Returns `true` if the error looked like a dead connection (caller reconnects).
async fn handle_cmd(sftp: &SftpSession, cmd: Cmd) -> bool {
    match cmd {
        Cmd::ReadFile(path, reply) => {
            let res = sftp
                .read(path.clone())
                .await
                .map_err(|e| classify(&path, e));
            let dead = matches!(res, Err(SourceError::Io(_)));
            let _ = reply.send(res);
            dead
        }
        Cmd::Stat(path, reply) => {
            let res = sftp
                .metadata(path.clone())
                .await
                .map(|m| FileStat {
                    mtime_ms: m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64),
                    size: m.size.unwrap_or(0),
                    is_dir: m.is_dir(),
                })
                .map_err(|e| classify(&path, e));
            let dead = matches!(res, Err(SourceError::Io(_)));
            let _ = reply.send(res);
            dead
        }
        Cmd::ListDir(path, reply) => {
            let res = sftp
                .read_dir(path.clone())
                .await
                .map(|entries| {
                    let mut out: Vec<DirEntry> = entries
                        .map(|e| DirEntry {
                            name: e.file_name(),
                            is_dir: e.file_type().is_dir(),
                        })
                        .filter(|e| e.name != "." && e.name != "..")
                        .collect();
                    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
                    out
                })
                .map_err(|e| classify(&path, e));
            let dead = matches!(res, Err(SourceError::Io(_)));
            let _ = reply.send(res);
            dead
        }
    }
}

/// Map an SFTP error to a `SourceError`, detecting the common cases by message.
fn classify(path: &str, err: russh_sftp::client::error::Error) -> SourceError {
    let msg = err.to_string();
    let lower = msg.to_lowercase();
    if lower.contains("no such file") || lower.contains("not found") {
        SourceError::NotFound(path.to_string())
    } else if lower.contains("permission denied") {
        SourceError::PermissionDenied(path.to_string())
    } else {
        SourceError::Io(format!("{path}: {msg}"))
    }
}

/// Connect, authenticate, and open the SFTP subsystem.
async fn establish(alias: &str) -> Result<(client::Handle<Handler>, SftpSession), SourceError> {
    let host: ResolvedHost = config::resolve(alias);

    let cfg = Arc::new(client::Config::default());
    let mut handle = client::connect(cfg, (host.hostname.as_str(), host.port), Handler)
        .await
        .map_err(|e| SourceError::Io(format!("can't reach {}: {e}", host.alias)))?;

    let rsa_hash = handle
        .best_supported_rsa_hash()
        .await
        .ok()
        .flatten()
        .flatten();

    let authed = authenticate(&mut handle, &host, rsa_hash).await?;
    if !authed {
        return Err(SourceError::Io(format!(
            "authentication failed for {}",
            host.alias
        )));
    }

    let channel = handle
        .channel_open_session()
        .await
        .map_err(|e| SourceError::Io(format!("failed to open channel: {e}")))?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| SourceError::Io(format!("failed to start sftp: {e}")))?;
    let sftp = SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| SourceError::Io(format!("sftp init failed: {e}")))?;

    Ok((handle, sftp))
}

/// Try ssh-agent first, then identity files (config + common defaults).
async fn authenticate(
    handle: &mut client::Handle<Handler>,
    host: &ResolvedHost,
    rsa_hash: Option<russh::keys::HashAlg>,
) -> Result<bool, SourceError> {
    // 1) ssh-agent
    if let Ok(sock) = std::env::var("SSH_AUTH_SOCK") {
        if let Ok(mut agent) = russh::keys::agent::client::AgentClient::connect_uds(&sock).await {
            if let Ok(identities) = agent.request_identities().await {
                for identity in identities {
                    let pubkey = identity.public_key().into_owned();
                    if let Ok(result) = handle
                        .authenticate_publickey_with(&host.user, pubkey, rsa_hash, &mut agent)
                        .await
                    {
                        if result.success() {
                            return Ok(true);
                        }
                    }
                }
            }
        }
    }

    // 2) Identity files: those from config, else common defaults.
    let mut key_paths = host.identity_files.clone();
    if key_paths.is_empty() {
        if let Some(home) = dirs::home_dir() {
            for name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
                let p = home.join(".ssh").join(name);
                if p.exists() {
                    key_paths.push(p);
                }
            }
        }
    }

    for path in key_paths {
        if let Some(key) = load_key(&path) {
            let with_hash = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), rsa_hash);
            if let Ok(result) = handle.authenticate_publickey(&host.user, with_hash).await {
                if result.success() {
                    return Ok(true);
                }
            }
        }
    }

    Ok(false)
}

/// Load a private key from disk (unencrypted, or via agent for encrypted keys).
fn load_key(path: &PathBuf) -> Option<russh::keys::PrivateKey> {
    russh::keys::load_secret_key(path, None).ok()
}
