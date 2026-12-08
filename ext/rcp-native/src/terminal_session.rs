use super::{Pane, RexDirectory, connection::RUNTIME, rex};
use std::{io, process::Stdio, sync::LazyLock, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::{Instant, timeout},
};

const DIRECTORY_SCRIPT: &str = r#"
for line in io.stdin:lines() do
  local request = rex.json.decode(line)
  local reply, err = rex.call("com.superlogical.terminal.list_dir", {
    session_id = request.session_id,
    block_id = request.block_id,
    args = { path = "", files = false, prefix = "/" },
  })
  if err ~= nil then error(err, 0) end
  io.stdout:write(rex.json.encode({ path = reply.path, status = reply.status }), "\n")
  io.stdout:flush()
end
"#;
const START_TIMEOUT: Duration = Duration::from_secs(10);
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_REPLY_BYTES: u64 = 256 * 1024;

static BOUND: LazyLock<Mutex<Option<BoundTerminal>>> = LazyLock::new(|| Mutex::new(None));

struct BoundTerminal {
    pane: Pane,
    process: Option<LuaProcess>,
    retry_at: Instant,
}

struct LuaProcess {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl LuaProcess {
    fn spawn(command: &mut Command) -> io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("missing stdin"))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing stdout"))?;
        Ok(Self {
            child,
            input,
            output: BufReader::new(output),
        })
    }

    async fn directory(&mut self, pane: &Pane) -> io::Result<RexDirectory> {
        let mut request = serde_json::to_vec(&serde_json::json!({
            "session_id": pane.session,
            "block_id": pane.block,
        }))
        .map_err(io::Error::other)?;
        request.push(b'\n');
        self.input.write_all(&request).await?;
        self.input.flush().await?;
        let mut line = Vec::new();
        (&mut self.output)
            .take(MAX_REPLY_BYTES)
            .read_until(b'\n', &mut line)
            .await?;
        if line.last() != Some(&b'\n') {
            return Err(io::Error::other("incomplete Rex directory response"));
        }
        serde_json::from_slice(&line).map_err(io::Error::other)
    }

    async fn close(self) {
        let Self {
            mut child, input, ..
        } = self;
        drop(input);
        if timeout(Duration::from_millis(200), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
    }
}

pub(super) fn bind(pane: Option<&Pane>) {
    let pane = pane.filter(|pane| !pane.server.is_empty());
    RUNTIME.block_on(async {
        let mut bound = BOUND.lock().await;
        if let (Some(entry), Some(pane)) = (bound.as_mut(), pane)
            && entry.pane.server == pane.server
        {
            entry.pane = pane.clone();
            return;
        }
        if let Some(process) = bound.take().and_then(|entry| entry.process) {
            process.close().await;
        }
        *bound = pane.map(|pane| BoundTerminal {
            pane: pane.clone(),
            process: None,
            retry_at: Instant::now(),
        });
    });
}

pub(super) fn query(pane: &Pane) -> Option<RexDirectory> {
    if pane.server.is_empty() {
        return None;
    }
    RUNTIME.block_on(async {
        let mut bound = BOUND.lock().await;
        let entry = bound.as_mut().filter(|entry| entry.pane == *pane)?;
        let (mut process, limit) = match entry.process.take() {
            Some(process) => (process, QUERY_TIMEOUT),
            None if entry.retry_at <= Instant::now() => {
                let mut command = Command::from(rex(&pane.server));
                command.args([
                    "do",
                    "-s",
                    &pane.session,
                    "-b",
                    &pane.block,
                    "-e",
                    DIRECTORY_SCRIPT,
                ]);
                match LuaProcess::spawn(&mut command) {
                    Ok(process) => (process, START_TIMEOUT),
                    Err(_) => {
                        entry.retry_at = Instant::now() + RETRY_DELAY;
                        return None;
                    }
                }
            }
            None => return None,
        };
        if let Ok(Ok(directory)) = timeout(limit, process.directory(pane)).await {
            entry.process = Some(process);
            return Some(directory);
        }
        // A timed-out reply could still arrive, so discard the stream before another request.
        process.close().await;
        if limit == START_TIMEOUT {
            entry.retry_at = Instant::now() + RETRY_DELAY;
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            bind(None);
        }
    }

    #[test]
    fn reuses_one_process_across_panes_on_the_same_host() {
        let _cleanup = Cleanup;
        let first = Pane {
            server: "host".into(),
            session: "first-session".into(),
            block: "first-block".into(),
        };
        let second = Pane {
            server: first.server.clone(),
            session: "second-session".into(),
            block: "second-block".into(),
        };
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("powershell.exe");
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "while ($null -ne [Console]::In.ReadLine()) {}",
            ]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "cat >/dev/null"]);
            command
        };
        super::super::configure_process(command.as_std_mut());
        let process_id = RUNTIME.block_on(async {
            let process = LuaProcess::spawn(&mut command).unwrap();
            let process_id = process.child.id();
            *BOUND.lock().await = Some(BoundTerminal {
                pane: first.clone(),
                process: Some(process),
                retry_at: Instant::now(),
            });
            process_id
        });

        bind(Some(&second));
        assert!(query(&first).is_none());
        RUNTIME.block_on(async {
            let bound = BOUND.lock().await;
            let entry = bound.as_ref().unwrap();
            assert_eq!(entry.pane, second);
            assert_eq!(
                entry
                    .process
                    .as_ref()
                    .and_then(|process| process.child.id()),
                process_id,
                "switching panes on the same host must keep the query process"
            );
        });

        let other_host = Pane {
            server: "other-host".into(),
            ..second
        };
        bind(Some(&other_host));
        RUNTIME.block_on(async {
            let bound = BOUND.lock().await;
            let entry = bound.as_ref().unwrap();
            assert_eq!(entry.pane, other_host);
            assert!(entry.process.is_none());
        });
        bind(None);
        RUNTIME.block_on(async {
            assert!(BOUND.lock().await.is_none());
        });
    }

    #[test]
    fn reads_one_fresh_reply_per_request_and_rejects_a_partial_reply() {
        let first = Pane {
            session: "first-session".into(),
            block: "first-block".into(),
            ..Pane::default()
        };
        let second = Pane {
            session: "second-session".into(),
            block: "second-block".into(),
            ..Pane::default()
        };
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("powershell.exe");
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                r#"
$request = [Console]::In.ReadLine() | ConvertFrom-Json
if ($request.session_id -ne 'first-session' -or $request.block_id -ne 'first-block') { exit 1 }
[Console]::Out.WriteLine('{"path":"/first","status":"ok"}')
$request = [Console]::In.ReadLine() | ConvertFrom-Json
if ($request.session_id -ne 'second-session' -or $request.block_id -ne 'second-block') { exit 1 }
[Console]::Out.WriteLine('{"path":"/next directory","status":"ok"}')
$null = [Console]::In.ReadLine()
[Console]::Out.Write('{"path":"/unfinished","status":"ok"}')
"#,
            ]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args([
                "-c",
                r#"
read -r request
case "$request" in *'"session_id":"first-session"'*) ;; *) exit 1;; esac
case "$request" in *'"block_id":"first-block"'*) ;; *) exit 1;; esac
printf '%s\n' '{"path":"/first","status":"ok"}'
read -r request
case "$request" in *'"session_id":"second-session"'*) ;; *) exit 1;; esac
case "$request" in *'"block_id":"second-block"'*) ;; *) exit 1;; esac
printf '%s\n' '{"path":"/next directory","status":"ok"}'
read -r request
printf '%s' '{"path":"/unfinished","status":"ok"}'
"#,
            ]);
            command
        };
        super::super::configure_process(command.as_std_mut());
        RUNTIME.block_on(async {
            let mut process = LuaProcess::spawn(&mut command).unwrap();
            assert_eq!(process.directory(&first).await.unwrap().path, "/first");
            assert_eq!(
                process.directory(&second).await.unwrap().path,
                "/next directory"
            );
            assert!(process.directory(&first).await.is_err());
            process.close().await;
        });
    }

    #[test]
    #[ignore = "requires explicitly selected Rex panes; reads their current directories"]
    fn remote_panes_share_one_query_process() {
        let _cleanup = Cleanup;
        let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
        let first = Pane {
            server: env("RCP_TEST_SERVER"),
            session: env("RCP_TEST_SESSION"),
            block: env("RCP_TEST_BLOCK"),
        };
        let second = Pane {
            session: std::env::var("RCP_TEST_OTHER_SESSION").unwrap_or(first.session.clone()),
            block: env("RCP_TEST_OTHER_BLOCK"),
            ..first.clone()
        };
        let panes = [&first, &second];
        let expected = panes.map(|pane| {
            super::super::validate(pane).unwrap();
            super::super::rex_directory(pane, "", "/", false)
                .unwrap()
                .path
        });
        let mut process_id = None;
        for run in 0..6 {
            let index = run % panes.len();
            let pane = panes[index];
            let started = std::time::Instant::now();
            bind(Some(pane));
            let directory = query(pane).expect("persistent query must not fall back");
            let elapsed = started.elapsed();
            let directory = directory.checked().unwrap();
            assert_eq!(directory.path, expected[index]);
            let current_id = RUNTIME.block_on(async {
                let bound = BOUND.lock().await;
                bound
                    .as_ref()
                    .and_then(|entry| entry.process.as_ref())
                    .and_then(|process| process.child.id())
                    .expect("query process must remain alive")
            });
            if let Some(process_id) = process_id {
                assert_eq!(current_id, process_id, "switching panes restarted Rex");
            } else {
                process_id = Some(current_id);
            }
            println!(
                "{}",
                serde_json::json!({
                    "run": run,
                    "block": pane.block,
                    "process_id": current_id,
                    "path": directory.path,
                    "ms": elapsed.as_secs_f64() * 1000.,
                })
            );
        }
    }
}
