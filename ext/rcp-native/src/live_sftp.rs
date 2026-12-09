use super::{Pane, connection, listing, transfer};
use std::{path::Path, sync::Arc, time::Instant};

struct RemoteFixture {
    session: Arc<russh_sftp::client::SftpSession>,
    path: String,
}

struct ConnectionCleanup;
impl Drop for ConnectionCleanup {
    fn drop(&mut self) {
        connection::close();
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires an explicitly selected SSH Rex pane; reads its current directory"]
fn remote_connections_close_after_abrupt_exit() {
    use std::{
        process::{Child, Command},
        thread,
        time::Duration,
    };

    const READY_FILE: &str = "RCP_TEST_CONNECTION_CHILD_READY";

    if let Some(ready) = std::env::var_os(READY_FILE) {
        let pane = Pane {
            server: std::env::var("RCP_TEST_SERVER").unwrap(),
            session: std::env::var("RCP_TEST_SESSION").unwrap(),
            block: std::env::var("RCP_TEST_BLOCK").unwrap(),
        };
        assert!(
            super::validate(&pane)
                .unwrap()
                .and_then(|host| host.sftp_destination())
                .is_some(),
            "test requires a single SSH endpoint"
        );
        super::terminal_session::bind(Some(&pane));
        listing(&pane, "", "").unwrap();
        assert!(super::terminal_session::query(&pane, "", "/", false).is_some());
        std::fs::write(ready, []).unwrap();
        loop {
            thread::park();
        }
    }

    struct TestProcess(Child);
    impl Drop for TestProcess {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn processes() -> Vec<(u32, u32)> {
        let list = Command::new("ps")
            .args(["-ax", "-o", "pid=,ppid=,stat="])
            .output()
            .unwrap();
        assert!(list.status.success(), "ps failed");
        String::from_utf8_lossy(&list.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.parse().ok()?;
                let parent = fields.next()?.parse().ok()?;
                // A zombie has exited and holds no connection.
                (!fields.next()?.starts_with('Z')).then_some((pid, parent))
            })
            .collect()
    }

    let temp = tempfile::tempdir().unwrap();
    let ready = temp.path().join("ready");
    let mut test = TestProcess(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "live_sftp::remote_connections_close_after_abrupt_exit",
            ])
            .env(READY_FILE, &ready)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(25);
    while !ready.exists() {
        assert!(
            test.0.try_wait().unwrap().is_none(),
            "test app exited before connecting"
        );
        assert!(Instant::now() < deadline, "test app did not connect");
        thread::sleep(Duration::from_millis(50));
    }

    let app = test.0.id();
    let running = processes();
    let mut owned = vec![app];
    let mut cursor = 0;
    while let Some(&parent) = owned.get(cursor) {
        owned.extend(
            running
                .iter()
                .filter_map(|&(pid, ppid)| (ppid == parent).then_some(pid)),
        );
        cursor += 1;
    }
    assert!(owned.len() >= 3, "Rex and SFTP children must both be alive");
    test.0.kill().unwrap();
    test.0.wait().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while processes().iter().any(|(pid, _)| owned.contains(pid)) {
        assert!(
            Instant::now() < deadline,
            "connection processes survived a forced exit"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

impl Drop for RemoteFixture {
    fn drop(&mut self) {
        connection::RUNTIME.block_on(async {
            // Only the fixed entries created by this test are removed.
            for suffix in [
                "目录 [x]/空目录",
                "目录 [x]/inside.bin",
                "目录 [x]/.hidden",
                "目录 [x]/inside-link.bin",
                "目录 [x]",
                "空 格 [1].md",
                "file-link.md",
                "folder-link",
                "rename-source/child.md",
                "rename-target/child.md",
                "rename-source",
                "rename-target",
            ] {
                let path = format!("{}/{suffix}", self.path);
                let _ = self.session.remove_file(&path).await;
                let _ = self.session.remove_dir(&path).await;
            }
            let _ = self.session.remove_dir(&self.path).await;
        });
    }
}

#[test]
#[ignore = "requires an explicitly selected SSH Rex pane; creates an isolated /tmp fixture"]
fn remote_sftp_pause_resume_preserves_data_and_staging() {
    use std::time::Duration;
    let _cleanup = ConnectionCleanup;
    let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let pane = Pane {
        server: env("RCP_TEST_SERVER"),
        session: env("RCP_TEST_SESSION"),
        block: env("RCP_TEST_BLOCK"),
    };
    super::validate(&pane).unwrap();
    let session = connection::RUNTIME
        .block_on(connection::session(&pane.server))
        .unwrap()
        .unwrap();
    let local = tempfile::tempdir().unwrap();
    let remote = format!(
        "/tmp/rcp-ui-pause-{}",
        local.path().file_name().unwrap().to_str().unwrap()
    );
    connection::RUNTIME
        .block_on(session.create_dir(&remote))
        .unwrap();
    let fixture = RemoteFixture {
        session: session.clone(),
        path: remote.clone(),
    };
    let original = local.path().join("rename-source");
    let downloaded = local.path().join("downloaded");
    let bytes: Vec<u8> = (0..512 * 1024).map(|i| (i % 251) as u8).collect();
    std::fs::write(&original, &bytes).unwrap();
    for upload in [true, false] {
        let id = super::transfer_control::next_id();
        let local_path = if upload { &original } else { &downloaded };
        let worker = {
            let pane = pane.clone();
            let directory = remote.clone();
            let local_path = local_path.to_str().unwrap().to_owned();
            std::thread::spawn(move || {
                super::transfer_control::run(id, |gate| {
                    gate.enable_pause();
                    assert!(super::transfer_control::set_paused(id, true));
                    transfer::copy_with_control(
                        &pane,
                        upload,
                        &local_path,
                        &directory,
                        "rename-source",
                        false,
                        "",
                        gate,
                    )
                })
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while super::transfer_control::state(id) != "paused"
            && !worker.is_finished()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let paused = super::transfer_control::state(id) == "paused";
        let unpublished = if upload {
            connection::RUNTIME
                .block_on(session.symlink_metadata(format!("{remote}/rename-source")))
                .is_err()
        } else {
            !downloaded.exists()
        };
        let before = transfer::progress();
        std::thread::sleep(Duration::from_millis(30));
        let after = transfer::progress();
        super::transfer_control::set_paused(id, false);
        worker.join().unwrap().unwrap();
        assert!(paused, "the copy completed without acknowledging pause");
        assert!(unpublished, "a paused copy published its destination");
        assert_eq!(before, after, "a paused copy kept advancing progress");
    }
    assert_eq!(std::fs::read(downloaded).unwrap(), bytes);
    assert_eq!(
        connection::RUNTIME
            .block_on(session.read_dir(&remote))
            .unwrap()
            .count(),
        1
    );
    drop(fixture);
    assert!(
        connection::RUNTIME
            .block_on(session.symlink_metadata(&remote))
            .is_err()
    );
}

#[test]
#[ignore = "requires an explicitly selected SSH Rex pane; creates an isolated /tmp fixture"]
fn remote_rename_preserves_conflicts_and_directory_contents() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let _cleanup = ConnectionCleanup;
    let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let pane = Pane {
        server: env("RCP_TEST_SERVER"),
        session: env("RCP_TEST_SESSION"),
        block: env("RCP_TEST_BLOCK"),
    };
    let session = connection::RUNTIME
        .block_on(connection::session(&pane.server))
        .unwrap()
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = format!(
        "/tmp/rcp-ui-rename-{}",
        temp.path().file_name().unwrap().to_str().unwrap()
    );
    connection::RUNTIME
        .block_on(session.create_dir(&path))
        .unwrap();
    let fixture = RemoteFixture {
        session: session.clone(),
        path: path.clone(),
    };
    let put = |name: &str, bytes: &[u8]| {
        connection::RUNTIME.block_on(async {
            let mut file = session.create(format!("{path}/{name}")).await.unwrap();
            file.write_all(bytes).await.unwrap();
            file.shutdown().await.unwrap();
        })
    };
    let get = |name: &str| {
        connection::RUNTIME.block_on(async {
            let mut file = session.open(format!("{path}/{name}")).await.unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
    };
    put("rename-source", b"original");
    super::rename::entry(&pane, &path, "rename-source", "rename-target").unwrap();
    assert_eq!(get("rename-target"), b"original");
    let snapshot = super::sftp::listing(&pane.server, "", None, || Ok(path.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(
        snapshot
            .entries
            .iter()
            .find(|entry| entry.name == "rename-target")
            .unwrap()
            .size,
        Some(8)
    );
    put("rename-source", b"keep");
    assert!(super::rename::entry(&pane, &path, "rename-source", "rename-target").is_err());
    assert_eq!(get("rename-source"), b"keep");
    assert_eq!(get("rename-target"), b"original");
    connection::RUNTIME.block_on(async {
        session
            .remove_file(format!("{path}/rename-source"))
            .await
            .unwrap();
        session
            .remove_file(format!("{path}/rename-target"))
            .await
            .unwrap();
        session
            .create_dir(format!("{path}/rename-source"))
            .await
            .unwrap();
    });
    put("rename-source/child.md", b"inside");
    super::rename::entry(&pane, &path, "rename-source", "rename-target").unwrap();
    assert_eq!(get("rename-target/child.md"), b"inside");
    let snapshot = super::sftp::listing(&pane.server, "", None, || Ok(path.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(
        snapshot
            .entries
            .iter()
            .find(|entry| entry.name == "rename-target")
            .unwrap()
            .size,
        None
    );
    drop(fixture);
    assert!(
        connection::RUNTIME
            .block_on(session.symlink_metadata(&path))
            .is_err()
    );
}

fn copy(
    pane: &Pane,
    upload: bool,
    local: &Path,
    dir: &str,
    name: &str,
    folder: bool,
    existing: &str,
) {
    transfer::copy(
        pane,
        upload,
        local.to_str().unwrap(),
        dir,
        name,
        folder,
        existing,
    )
    .unwrap();
}

#[test]
#[ignore = "requires an explicitly selected SSH Rex pane and remote README; see README"]
fn remote_sftp_roundtrip_and_timing() {
    let _cleanup = ConnectionCleanup;
    let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let pane = Pane {
        server: env("RCP_TEST_SERVER"),
        session: env("RCP_TEST_SESSION"),
        block: env("RCP_TEST_BLOCK"),
    };
    let directory = env("RCP_TEST_DIRECTORY");
    let name = env("RCP_TEST_FILE");
    let output = std::path::PathBuf::from(env("RCP_TEST_OUTPUT"));
    std::fs::create_dir_all(&output).unwrap();
    super::validate(&pane).unwrap();
    connection::close();

    let start = Instant::now();
    let cold = output.join("sftp-cold.md");
    copy(&pane, false, &cold, &directory, &name, false, "");
    let cold_ms = start.elapsed().as_secs_f64() * 1000.;
    let expected = std::fs::read(&cold).unwrap();
    assert!(!expected.is_empty());
    let session = connection::RUNTIME
        .block_on(connection::session(&pane.server))
        .unwrap()
        .unwrap();

    let warm = output.join("rex-warm.md");
    transfer::rex_copy(
        &pane,
        &format!(":{directory}/{name}"),
        warm.to_str().unwrap(),
        false,
    )
    .unwrap();
    assert_eq!(std::fs::read(warm).unwrap(), expected);
    let mut runs = Vec::new();
    for i in 0..5 {
        for legacy in if i % 2 == 0 {
            [true, false]
        } else {
            [false, true]
        } {
            let kind = if legacy { "rex" } else { "sftp" };
            let dest = output.join(format!("{kind}-{i}.md"));
            let start = Instant::now();
            if legacy {
                let stage = tempfile::Builder::new()
                    .prefix(".rcp-ui-")
                    .tempdir_in(&output)
                    .unwrap();
                let payload = stage.path().join("payload");
                transfer::rex_copy(
                    &pane,
                    &format!(":{directory}/{name}"),
                    payload.to_str().unwrap(),
                    false,
                )
                .unwrap();
                std::fs::rename(payload, &dest).unwrap();
            } else {
                copy(&pane, false, &dest, &directory, &name, false, "");
            }
            let ms = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(std::fs::read(&dest).unwrap(), expected);
            let row = serde_json::json!({"kind":kind,"run":i,"ms":ms,"bytes":expected.len()});
            println!("{row}");
            runs.push(row);
        }
    }
    let reused = connection::RUNTIME
        .block_on(connection::session(&pane.server))
        .unwrap()
        .unwrap();
    assert!(
        Arc::ptr_eq(&session, &reused),
        "downloads must reuse the same SFTP session"
    );
    assert!(
        listing(&pane, &directory, &name)
            .unwrap()
            .entries
            .iter()
            .any(|e| e.name == name && e.file)
    );
    let missing = output.join("missing.md");
    assert!(
        transfer::copy(
            &pane,
            false,
            missing.to_str().unwrap(),
            &directory,
            ".rcp-ui-missing-file",
            false,
            ""
        )
        .is_err()
    );
    assert!(!missing.exists());

    connection::interrupt(&pane.server);
    connection::prepare(&pane.server).unwrap();
    let reconnected = connection::RUNTIME
        .block_on(connection::session(&pane.server))
        .unwrap()
        .unwrap();
    assert!(
        !Arc::ptr_eq(&session, &reconnected),
        "dead connections must be replaced"
    );
    let after = output.join("reconnected.md");
    copy(&pane, false, &after, &directory, &name, false, "");
    assert_eq!(std::fs::read(after).unwrap(), expected);

    let temp = tempfile::tempdir().unwrap();
    let remote = format!(
        "/tmp/rcp-ui-test-{}",
        temp.path().file_name().unwrap().to_str().unwrap()
    );
    connection::RUNTIME
        .block_on(reconnected.create_dir(&remote))
        .unwrap();
    let fixture = RemoteFixture {
        session: reconnected.clone(),
        path: remote.clone(),
    };
    let bytes = vec![0xa5; 256 * 1024];
    let file = temp.path().join("空 格 [1].md");
    std::fs::write(&file, &bytes).unwrap();
    let folder = temp.path().join("目录 [x]");
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir(folder.join("空目录")).unwrap();
    std::fs::write(folder.join("inside.bin"), &bytes).unwrap();
    std::fs::write(folder.join(".hidden"), []).unwrap();
    #[cfg(unix)]
    let nested_link = std::os::unix::fs::symlink("inside.bin", folder.join("inside-link.bin"));
    #[cfg(windows)]
    let nested_link =
        std::os::windows::fs::symlink_file("inside.bin", folder.join("inside-link.bin"));
    let nested_link_supported = match nested_link {
        Ok(()) => true,
        Err(error) if error.raw_os_error() == Some(1314) => false,
        Err(error) => panic!("cannot create test symlink: {error}"),
    };
    for (source, folder) in [(&file, false), (&folder, true)] {
        let name = source.file_name().unwrap().to_str().unwrap();
        copy(&pane, true, source, &remote, name, folder, "");
        assert!(
            transfer::copy(
                &pane,
                true,
                source.to_str().unwrap(),
                &remote,
                name,
                folder,
                ""
            )
            .is_err()
        );
        let dest = temp.path().join(if folder {
            "download-folder"
        } else {
            "download.md"
        });
        copy(&pane, false, &dest, &remote, name, folder, "");
        assert_eq!(
            std::fs::read(if folder {
                dest.join("inside.bin")
            } else {
                dest.clone()
            })
            .unwrap(),
            bytes
        );
        assert!(
            transfer::copy(
                &pane,
                false,
                dest.to_str().unwrap(),
                &remote,
                name,
                folder,
                ""
            )
            .is_err()
        );
        if folder {
            assert!(dest.join("空目录").is_dir());
            assert!(std::fs::read(dest.join(".hidden")).unwrap().is_empty());
            if nested_link_supported {
                assert!(
                    std::fs::symlink_metadata(dest.join("inside-link.bin"))
                        .unwrap()
                        .is_symlink()
                );
                assert_eq!(std::fs::read(dest.join("inside-link.bin")).unwrap(), bytes);
            }
        } else {
            let stamp = super::picker::stamp(&dest).unwrap();
            std::fs::write(&dest, "changed").unwrap();
            assert!(
                transfer::copy(
                    &pane,
                    false,
                    dest.to_str().unwrap(),
                    &remote,
                    name,
                    false,
                    &stamp
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&dest).unwrap(), b"changed");
            let stamp = super::picker::stamp(&dest).unwrap();
            copy(&pane, false, &dest, &remote, name, false, &stamp);
            assert_eq!(std::fs::read(dest).unwrap(), bytes);
        }
    }
    assert!(
        !listing(&pane, &remote, "")
            .unwrap()
            .entries
            .iter()
            .any(|e| e.name.starts_with(".rcp-ui-"))
    );
    connection::RUNTIME.block_on(async {
        reconnected
            .symlink("空 格 [1].md", format!("{remote}/file-link.md"))
            .await
            .unwrap();
        reconnected
            .symlink("目录 [x]", format!("{remote}/folder-link"))
            .await
            .unwrap();
    });
    let links = listing(&pane, &remote, "").unwrap();
    assert!(
        links
            .entries
            .iter()
            .any(|e| e.name == "file-link.md" && e.file && e.symlink)
    );
    assert!(
        links
            .entries
            .iter()
            .any(|e| e.name == "folder-link" && !e.file && e.symlink)
    );
    let link_dest = temp.path().join("download-link.md");
    copy(&pane, false, &link_dest, &remote, "file-link.md", false, "");
    assert_eq!(std::fs::read(link_dest).unwrap(), bytes);
    connection::RUNTIME.block_on(async {
        let source = format!("{remote}/rename-source");
        let target = format!("{remote}/rename-target");
        reconnected.write(&source, b"new").await.unwrap();
        reconnected.write(&target, b"existing").await.unwrap();
        assert!(reconnected.rename(&source, &target).await.is_err());
        assert_eq!(reconnected.read(&target).await.unwrap(), b"existing");
    });
    let results = serde_json::json!({"file":format!("{directory}/{name}"),"bytes":expected.len(),"cold_sftp_ms":cold_ms,
        "runs":runs,"failures":0,"checks":["identical bytes","same session reused","reconnect after child exit","file/folder roundtrip","Unicode/brackets","hidden/empty files and directories","duplicate protection","changed destination protection","missing source leaves no output","no remote staging remains"]});
    drop(fixture);
    let removed = connection::RUNTIME.block_on(reconnected.symlink_metadata(&remote));
    assert!(
        matches!(removed, Err(russh_sftp::client::error::Error::Status(s)) if s.status_code == russh_sftp::protocol::StatusCode::NoSuchFile)
    );
    std::fs::write(
        output.join("results.json"),
        serde_json::to_vec_pretty(&results).unwrap(),
    )
    .unwrap();
    println!("RESULTS {}", output.join("results.json").display());
}

#[test]
#[ignore = "diagnostic request timings after the remote download benchmark"]
fn remote_sftp_request_profile() {
    let _cleanup = ConnectionCleanup;
    let env = |key| std::env::var(key).unwrap_or_else(|_| panic!("missing {key}"));
    let server = env("RCP_TEST_SERVER");
    let remote = format!("{}/{}", env("RCP_TEST_DIRECTORY"), env("RCP_TEST_FILE"));
    let output = std::path::PathBuf::from(env("RCP_TEST_OUTPUT"));
    connection::RUNTIME.block_on(async {
        use tokio::io::AsyncReadExt;
        let start = Instant::now();
        let session = connection::session(&server).await.unwrap().unwrap();
        let setup_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        session.metadata(&remote).await.unwrap();
        let metadata_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let mut file = session.open(&remote).await.unwrap();
        let open_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await.unwrap();
        let read_ms = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        file.close().await.unwrap();
        let close_ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(bytes, std::fs::read(output.join("sftp-cold.md")).unwrap());
        let profile = serde_json::json!({"setup_ms":setup_ms,"metadata_ms":metadata_ms,
            "open_ms":open_ms,"read_ms":read_ms,"close_ms":close_ms,"bytes":bytes.len()});
        std::fs::write(
            output.join("profile.json"),
            serde_json::to_vec_pretty(&profile).unwrap(),
        )
        .unwrap();
        println!("{profile}");
    });
}
