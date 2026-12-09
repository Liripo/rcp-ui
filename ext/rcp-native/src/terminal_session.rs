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
  local reply, err = rex.call("com.superlogical.terminal.list_dir", {
    session_id = request.session_id,
    block_id = request.block_id,
    args = { path = request.path, files = request.files, prefix = request.prefix },
  })
  if err ~= nil then error(err, 0) end
  local entries = request.files and reply.entries or nil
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
const MAX_PATH_REPLY_BYTES: u64 = 256 * 1024;
// The one-shot call handles listings that exceed this bound.
const MAX_LIST_REPLY_BYTES: u64 = 4 * 1024 * 1024;

static BOUND: LazyLock<Mutex<Option<BoundTerminal>>> = LazyLock::new(|| Mutex::new(None));

struct BoundTerminal {
    pane: Pane,
    process: Option<LuaProcess>,
    retry_at: Instant,
}

#[derive(Serialize)]
struct ListRequest<'a> {
    session_id: &'a str,
    block_id: &'a str,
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
        let limit = if request.files {
            MAX_LIST_REPLY_BYTES
        } else {
            MAX_PATH_REPLY_BYTES
        };
        (&mut self.output)
            .take(limit)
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
        if let (Some(entry), Some(pane)) = (bound.as_mut(), pane)
            && entry.pane.server == pane.server
            && entry.pane.session == pane.session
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

pub(super) fn query(pane: &Pane, path: &str, prefix: &str, files: bool) -> Option<RexDirectory> {
    let request = ListRequest {
        session_id: &pane.session,
        block_id: &pane.block,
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
    fn reuses_one_process_across_panes_in_the_same_session() {
        let _cleanup = Cleanup;
        let first = Pane {
            server: "host".into(),
            session: "first-session".into(),
            block: "first-block".into(),
        };
        let second = Pane {
            block: "second-block".into(),
            ..first.clone()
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
        assert!(query(&first, "", "/", false).is_none());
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
                "switching panes in the same session must keep the query process"
            );
        });

        let other_session = Pane {
            session: "other-session".into(),
            ..second
        };
        bind(Some(&other_session));
        RUNTIME.block_on(async {
            let bound = BOUND.lock().await;
            let entry = bound.as_ref().unwrap();
            assert_eq!(entry.pane, other_session);
            assert!(entry.process.is_none());
        });
        bind(None);
        RUNTIME.block_on(async {
            assert!(BOUND.lock().await.is_none());
        });
    }

    #[cfg(unix)]
    #[test]
    fn reuses_the_process_for_listings_and_reconnects_after_a_broken_reply() {
        RUNTIME.block_on(async {
            let mut terminal = BoundTerminal {
                pane: Pane::default(),
                process: None,
                retry_at: Instant::now(),
            };
            let cwd = ListRequest {
                session_id: "first-session",
                block_id: "first-block",
                path: "",
                prefix: "/",
                files: false,
            };
            let listing = ListRequest {
                session_id: "second-session",
                block_id: "second-block",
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
                .env(
                    "CWD_REQUEST",
                    r#"{"session_id":"first-session","block_id":"first-block","path":"","prefix":"/","files":false}"#,
                )
                .env(
                    "LIST_REQUEST",
                    r#"{"session_id":"second-session","block_id":"second-block","path":"C:\\Demo files\\","prefix":"report & values","files":true}"#,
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

    #[test]
    fn reads_one_fresh_reply_per_request_and_rejects_a_partial_reply() {
        let first = ListRequest {
            session_id: "first-session",
            block_id: "first-block",
            path: "",
            prefix: "/",
            files: false,
        };
        let second = ListRequest {
            session_id: "second-session",
            block_id: "second-block",
            ..first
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
    #[ignore = "requires explicitly selected Rex panes in one session; reads their current directories"]
    fn remote_panes_share_one_query_process() {
        let _cleanup = Cleanup;
        let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
        let first = Pane {
            server: env("RCP_TEST_SERVER"),
            session: env("RCP_TEST_SESSION"),
            block: env("RCP_TEST_BLOCK"),
        };
        let second = Pane {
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
            let directory =
                query(pane, "", "/", false).expect("persistent query must not fall back");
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
