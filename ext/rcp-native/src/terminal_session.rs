use super::{Pane, RexDirectory, connection::RUNTIME, rex};
use std::{io, process::Stdio, sync::LazyLock, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::{Instant, timeout},
};

const DIRECTORY_SCRIPT: &str = r#"
for _ in io.stdin:lines() do
  local reply = rex.block.call("com.superlogical.terminal", "list_dir", {
    path = "", files = false, prefix = "/",
  })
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

    async fn directory(&mut self) -> io::Result<RexDirectory> {
        self.input.write_all(b"cwd\n").await?;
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
        if bound.as_ref().map(|entry| &entry.pane) == pane {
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
        if let Ok(Ok(directory)) = timeout(limit, process.directory()).await {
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn reads_one_fresh_reply_per_request_and_rejects_a_partial_reply() {
        RUNTIME.block_on(async {
            let mut process = LuaProcess::spawn(Command::new("sh").arg("-c").arg(
                r#"
read -r request
printf '%s\n' '{"path":"/first","status":"ok"}'
read -r request
printf '%s\n' '{"path":"/next directory","status":"ok"}'
read -r request
printf '%s' '{"path":"/unfinished","status":"ok"}'
"#,
            ))
            .unwrap();
            assert_eq!(process.directory().await.unwrap().path, "/first");
            assert_eq!(process.directory().await.unwrap().path, "/next directory");
            assert!(process.directory().await.is_err());
            process.close().await;
        });
    }
}
