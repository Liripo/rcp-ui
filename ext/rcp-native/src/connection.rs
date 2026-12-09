use super::{output, rex};
use crate::language::tr;
use anyhow::{Context, Result, bail};
use russh_sftp::client::{Config, SftpSession};
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{Read, Seek},
    process::Stdio,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    runtime::Runtime,
    sync::Mutex,
};

pub static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().expect("SFTP runtime"));
static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct Session {
    sftp: Arc<SftpSession>,
    child: Child,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

#[derive(Deserialize)]
struct Hosts {
    hosts: Vec<HostEntry>,
}
#[derive(Deserialize)]
struct HostEntry {
    host: Host,
}
#[derive(Deserialize)]
pub(super) struct Host {
    label: String,
    #[serde(default)]
    endpoints: Vec<String>,
}

fn hosts() -> Result<Hosts> {
    let data = output(rex("").args(["hosts", "--json"])).map_err(anyhow::Error::msg)?;
    serde_json::from_slice(&data).context(tr!("native.invalidRexHostResponse"))
}

pub(super) fn paired_host(server: &str) -> std::result::Result<Option<Host>, String> {
    hosts()
        .map(|h| {
            h.hosts
                .into_iter()
                .map(|entry| entry.host)
                .find(|host| !server.contains(':') && host.label == server)
        })
        .map_err(|e| format!("{e:#}"))
}

impl Host {
    pub(super) fn sftp_destination(&self) -> Option<String> {
        // Preserve Rex's endpoint selection for other host configurations.
        let [endpoint] = self.endpoints.as_slice() else {
            return None;
        };
        destination(endpoint)
    }
}

fn destination(endpoint: &str) -> Option<String> {
    let authority = endpoint.strip_prefix("ssh://")?.split('/').next()?;
    (!authority.is_empty()
        && !authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control()))
    .then(|| format!("ssh://{authority}"))
}

pub async fn session(server: &str) -> Result<Option<Arc<SftpSession>>> {
    session_with_host(server, None).await
}

pub(super) async fn session_with_host(
    server: &str,
    validated_host: Option<&Host>,
) -> Result<Option<Arc<SftpSession>>> {
    if server.is_empty() {
        return Ok(None);
    }
    let mut sessions = SESSIONS.lock().await;
    if let Some(existing) = sessions.get_mut(server) {
        if existing.child.try_wait()?.is_none() {
            return Ok(Some(existing.sftp.clone()));
        }
        sessions.remove(server);
    }
    let destination = match validated_host.filter(|host| host.label == server) {
        Some(host) => host.sftp_destination(),
        None => hosts()?
            .hosts
            .into_iter()
            .find(|entry| entry.host.label == server)
            .context(tr!("native.unknownRexHost"))?
            .host
            .sftp_destination(),
    };
    let Some(destination) = destination else {
        return Ok(None);
    };
    let mut errors = tempfile::tempfile()?;
    let mut command = Command::new("ssh");
    super::configure_process(command.as_std_mut());
    command
        .args([
            "-T",
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oConnectTimeout=10",
            "-oServerAliveInterval=15",
            "-oServerAliveCountMax=2",
            "-oControlMaster=no",
            "-oControlPath=none",
            "-s",
            "--",
            &destination,
            "sftp",
        ])
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(errors.try_clone()?));
    let mut child = command.spawn().context(tr!("native.sshStart"))?;
    let reader = child.stdout.take().context(tr!("native.sshOutput"))?;
    let writer = child.stdin.take().context(tr!("native.sshInput"))?;
    let config = Config {
        max_concurrent_reads: 32,
        max_concurrent_writes: 32,
        ..Config::default()
    };
    let opened = tokio::time::timeout(
        Duration::from_secs(15),
        SftpSession::new_with_config(tokio::io::join(reader, writer), config),
    )
    .await;
    let sftp = match opened {
        Ok(Ok(sftp)) => Arc::new(sftp),
        failure => {
            let _ = child.kill().await;
            let mut detail = String::new();
            if errors.rewind().is_ok() {
                let _ = errors.read_to_string(&mut detail);
            }
            let reason = match failure {
                Err(_) => tr!("native.sftpTimeout"),
                Ok(Err(e)) => e.to_string(),
                Ok(Ok(_)) => unreachable!(),
            };
            bail!(tr!(
                "native.sshConnect",
                reason = reason,
                detail = detail.trim()
            ));
        }
    };
    sessions.insert(
        server.into(),
        Session {
            sftp: sftp.clone(),
            child,
        },
    );
    Ok(Some(sftp))
}

#[cfg(test)]
pub fn prepare(server: &str) -> std::result::Result<(), String> {
    RUNTIME
        .block_on(session(server))
        .map(|_| ())
        .map_err(|e| format!("{e:#}"))
}

pub async fn failed(server: &str, session: &Arc<SftpSession>, error: &anyhow::Error) {
    use russh_sftp::{client::error::Error, protocol::StatusCode};
    let disconnected = error.chain().any(|e| match e.downcast_ref::<Error>() {
        Some(
            Error::IO(_) | Error::Timeout | Error::UnexpectedBehavior(_) | Error::UnexpectedPacket,
        ) => true,
        Some(Error::Status(s)) => matches!(
            s.status_code,
            StatusCode::NoConnection | StatusCode::ConnectionLost
        ),
        _ => false,
    });
    if disconnected {
        let mut sessions = SESSIONS.lock().await;
        if sessions
            .get(server)
            .is_some_and(|cached| Arc::ptr_eq(&cached.sftp, session))
        {
            if let Some(mut stale) = sessions.remove(server) {
                let _ = stale.sftp.close().await;
                let _ = stale.child.kill().await;
            }
        }
    }
}

pub fn close() {
    RUNTIME.block_on(async {
        let sessions = std::mem::take(&mut *SESSIONS.lock().await);
        for (_, mut session) in sessions {
            let _ = session.sftp.close().await;
            let _ = session.child.kill().await;
        }
    });
}

#[cfg(test)]
pub fn interrupt(server: &str) {
    RUNTIME.block_on(async {
        let mut sessions = SESSIONS.lock().await;
        sessions
            .get_mut(server)
            .expect("open SFTP session")
            .child
            .kill()
            .await
            .unwrap();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ssh_destination_preserves_aliases_ports_and_ipv6() {
        assert_eq!(destination("ssh://cpu"), Some("ssh://cpu".into()));
        assert_eq!(
            destination("ssh://alice@[::1]:2222/run/rex.sock"),
            Some("ssh://alice@[::1]:2222".into())
        );
        assert_eq!(destination("https://host:7297"), None);
        assert_eq!(destination("ssh://bad host"), None);
    }
}
