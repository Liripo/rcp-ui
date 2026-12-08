use super::{Pane, RexDirectory, connection::RUNTIME, rex};
use serde::Serialize;
use std::{io, process::Stdio, sync::LazyLock, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::{Instant, timeout},
};

const DIRECTORY_SCRIPT: &str = r#"
for line in io.stdin:lines() do
  local request = assert(rex.json.decode(line))
  local reply = assert(rex.block.call("com.superlogical.terminal", "list_dir", request))
  local entries = reply.entries
  -- rex.json.encode encodes an empty Lua table as an object, not an array.
  if entries and #entries == 0 then entries = nil end
  local response = { path = reply.path, status = reply.status, entries = entries, truncated = reply.truncated }
  io.stdout:write(assert(rex.json.encode(response)), "\n")
  io.stdout:flush()
end
"#;
const START_TIMEOUT: Duration = Duration::from_secs(10);
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_DELAY: Duration = Duration::from_secs(30);
// Bound reusable responses in case the stream breaks. The one-shot call handles larger listings.
const MAX_REPLY_BYTES: u64 = 4 * 1024 * 1024;

static BOUND: LazyLock<Mutex<Option<BoundTerminal>>> = LazyLock::new(|| Mutex::new(None));

struct BoundTerminal {
    pane: Pane,
    process: Option<LuaProcess>,
    retry_at: Instant,
}

#[derive(Serialize)]
struct ListRequest<'a> {
    path: &'a str,
    prefix: &'a str,
    files: bool,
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

    async fn directory(&mut self, request: &ListRequest<'_>) -> io::Result<RexDirectory> {
        let mut line = serde_json::to_vec(request).map_err(io::Error::other)?;
        line.push(b'\n');
        self.input.write_all(&line).await?;
        self.input.flush().await?;
        line.clear();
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

impl BoundTerminal {
    async fn directory(
        &mut self,
        request: &ListRequest<'_>,
        spawn: impl FnOnce(&Pane) -> io::Result<LuaProcess>,
    ) -> Option<RexDirectory> {
        let (mut process, limit) = match self.process.take() {
            Some(process) => (process, QUERY_TIMEOUT),
            None if self.retry_at <= Instant::now() => match spawn(&self.pane) {
                Ok(process) => (process, START_TIMEOUT),
                Err(_) => {
                    self.retry_at = Instant::now() + RETRY_DELAY;
                    return None;
                }
            },
            None => return None,
        };
        if let Ok(Ok(directory)) = timeout(limit, process.directory(request)).await {
            self.process = Some(process);
            return Some(directory);
        }
        // A timed-out reply could still arrive, so discard the stream before another request.
        process.close().await;
        if limit == START_TIMEOUT {
            self.retry_at = Instant::now() + RETRY_DELAY;
        }
        None
    }
}

pub(super) fn bind(pane: Option<&Pane>) {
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

pub(super) fn query(pane: &Pane, path: &str, prefix: &str, files: bool) -> Option<RexDirectory> {
    let request = ListRequest {
        path,
        prefix,
        files,
    };
    RUNTIME.block_on(async {
        let mut bound = BOUND.lock().await;
        let entry = bound.as_mut().filter(|entry| entry.pane == *pane)?;
        entry
            .directory(&request, |pane| {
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
                LuaProcess::spawn(&mut command)
            })
            .await
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn reuses_the_process_for_listings_and_reconnects_after_a_broken_reply() {
        RUNTIME.block_on(async {
            let mut terminal = BoundTerminal {
                pane: Pane::default(),
                process: None,
                retry_at: Instant::now(),
            };
            let cwd = ListRequest {
                path: "",
                prefix: "/",
                files: false,
            };
            let listing = ListRequest {
                path: r"C:\Demo files\",
                prefix: "report & values",
                files: true,
            };
            let script = r#"
read -r request
[ "$request" = "$CWD_REQUEST" ] || exit 1
printf '%s\n' '{"path":"/first","status":"ok"}'
read -r request
[ "$request" = "$LIST_REQUEST" ] || exit 1
printf '%s\n' '{"path":"/next directory","status":"ok","truncated":true,"entries":[{"name":"report.txt","file":true,"size":11}]}'
read -r request
printf '%s\n' '{"path":"/missing","status":"not_found"}'
read -r request
printf '%s' '{"path":"/unfinished","status":"ok"}'
"#;
            let mut command = Command::new("sh");
            command
                .args(["-c", script])
                .env("CWD_REQUEST", r#"{"path":"","prefix":"/","files":false}"#)
                .env(
                    "LIST_REQUEST",
                    r#"{"path":"C:\\Demo files\\","prefix":"report & values","files":true}"#,
                );
            let first = terminal
                .directory(&cwd, |_| LuaProcess::spawn(&mut command))
                .await
                .unwrap();
            assert_eq!(first.path, "/first");
            assert!(first.entries.is_none());
            let no_spawn = |_: &Pane| panic!("expected the live Lua process to be reused");
            let second = terminal.directory(&listing, no_spawn).await.unwrap();
            assert_eq!(second.path, "/next directory");
            assert!(second.truncated);
            let entries = second.entries.unwrap();
            assert_eq!(entries[0].name, "report.txt");
            assert_eq!(entries[0].size, Some(11));
            let missing = terminal.directory(&cwd, no_spawn).await.unwrap();
            assert_eq!(missing.status, "not_found");
            assert!(terminal.directory(&cwd, no_spawn).await.is_none());

            let recovered = terminal
                .directory(&cwd, |_| {
                    LuaProcess::spawn(Command::new("sh").args([
                        "-c",
                        r#"read -r request; printf '%s\n' '{"path":"/recovered","status":"ok"}'"#,
                    ]))
                })
                .await
                .unwrap();
            assert_eq!(recovered.path, "/recovered");
            terminal.process.take().unwrap().close().await;
        });
    }
}
