use super::{Directory, Entry, connection, transfer_control::Gate};
use anyhow::{Context, Result, bail, ensure};
use russh_sftp::{
    client::{SftpSession, error::Error},
    protocol::{FileAttributes, FileType, OpenFlags, StatusCode},
};
use std::{
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(super) fn child_name(name: &str) -> Result<&str> {
    let mut parts = Path::new(name).components();
    ensure!(
        !name.contains(['/', '\\', '\0'])
            && matches!(parts.next(), Some(Component::Normal(_)))
            && parts.next().is_none(),
        "无效的远端文件名"
    );
    Ok(name)
}

fn join(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), name)
}

pub fn listing(
    server: &str,
    path: &str,
    prefix: &str,
) -> std::result::Result<Option<Directory>, String> {
    connection::RUNTIME
        .block_on(async {
            let Some(sftp) = connection::session(server).await? else {
                return Ok(None);
            };
            let result: Result<Directory> = async {
                let mut entries = Vec::new();
                for entry in sftp.read_dir(path).await? {
                    let name = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("文件名不是 UTF-8"))?;
                    child_name(&name)?;
                    if !name.starts_with(prefix) {
                        continue;
                    }
                    let symlink = entry.file_type().is_symlink();
                    let attributes = if symlink {
                        match sftp.metadata(join(path, &name)).await {
                            Ok(metadata) => Some(metadata),
                            Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                                None
                            }
                            Err(e) => return Err(e.into()),
                        }
                    } else {
                        Some(entry.metadata())
                    };
                    let file = attributes
                        .as_ref()
                        .is_none_or(|attrs| !attrs.file_type().is_dir());
                    let size = if file {
                        attributes.and_then(|attrs| attrs.size)
                    } else {
                        None
                    };
                    entries.push(Entry {
                        name,
                        file,
                        symlink,
                        size,
                    });
                }
                entries.sort_by_cached_key(|e| (e.file, e.name.to_lowercase(), e.name.clone()));
                Ok(Directory {
                    path: path.into(),
                    entries,
                    truncated: false,
                })
            }
            .await;
            if let Err(error) = &result {
                connection::failed(server, &sftp, error).await;
            }
            result.map(Some)
        })
        .map_err(|e| format!("{e:#}"))
}

pub fn rename(
    server: &str,
    directory: &str,
    old: &str,
    new: &str,
) -> std::result::Result<(), String> {
    connection::RUNTIME
        .block_on(async {
            let sftp = connection::session(server)
                .await?
                .context("此连接不支持重命名，请使用 SSH/SFTP 连接")?;
            let source = join(directory, old);
            let target = join(directory, new);
            let result: Result<()> = async {
                match sftp.symlink_metadata(&target).await {
                    Ok(_) => bail!("已存在同名文件或文件夹"),
                    Err(Error::Status(status)) if status.status_code == StatusCode::NoSuchFile => {}
                    Err(error) => return Err(error.into()),
                }
                // The standard rename, unlike posix_rename, never replaces a destination.
                sftp.rename(source, target).await?;
                Ok(())
            }
            .await;
            if let Err(error) = &result {
                connection::failed(server, &sftp, error).await;
            }
            result
        })
        .map_err(|e| format!("{e:#}"))
}

enum Kind {
    File,
    Directory,
    Link { target: String, directory: bool },
}

struct Item {
    local: PathBuf,
    remote: String,
    kind: Kind,
    attributes: FileAttributes,
}

async fn remote_inventory(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    folder: bool,
    gate: &Gate,
) -> Result<Vec<Item>> {
    let root = sftp.metadata(remote).await?;
    ensure!(root.file_type().is_dir() == folder, "远端文件类型已改变");
    let mut pending = vec![(remote.to_owned(), local.to_owned(), root)];
    let mut items = Vec::new();
    while let Some((remote, local, attributes)) = pending.pop() {
        gate.checkpoint().await?;
        let kind = match attributes.file_type() {
            FileType::File => Kind::File,
            FileType::Dir => {
                for entry in sftp.read_dir(&remote).await? {
                    let name = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("文件名不是 UTF-8"))?;
                    child_name(&name)?;
                    pending.push((join(&remote, &name), local.join(&name), entry.metadata()));
                }
                Kind::Directory
            }
            FileType::Symlink => {
                let target = sftp
                    .read_link(&remote)
                    .await?
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("符号链接目标不是 UTF-8"))?;
                let directory = match sftp.metadata(&remote).await {
                    Ok(metadata) => metadata.file_type().is_dir(),
                    Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => false,
                    Err(e) => return Err(e.into()),
                };
                Kind::Link { target, directory }
            }
            _ => bail!("不支持传输特殊文件：{remote}"),
        };
        items.push(Item {
            local,
            remote,
            kind,
            attributes,
        });
    }
    Ok(items)
}

fn local_attributes(metadata: &std::fs::Metadata) -> FileAttributes {
    let seconds = |time: std::io::Result<std::time::SystemTime>| {
        time.ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|t| u32::try_from(t.as_secs()).ok())
    };
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        Some(metadata.permissions().mode())
    };
    #[cfg(not(unix))]
    let permissions = None;
    FileAttributes {
        size: Some(metadata.len()),
        permissions,
        atime: seconds(metadata.accessed()),
        mtime: seconds(metadata.modified()),
        ..FileAttributes::empty()
    }
}

fn local_inventory(local: &Path, remote: &str, folder: bool) -> Result<Vec<Item>> {
    let root = std::fs::metadata(local)?;
    ensure!(root.is_dir() == folder, "本地文件类型已改变");
    let mut pending = vec![(local.to_owned(), remote.to_owned(), root)];
    let mut items = Vec::new();
    while let Some((local, remote, metadata)) = pending.pop() {
        let kind = if metadata.is_dir() {
            for entry in std::fs::read_dir(&local)? {
                let entry = entry?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("文件名不是 UTF-8"))?;
                child_name(&name)?;
                pending.push((
                    entry.path(),
                    join(&remote, &name),
                    std::fs::symlink_metadata(entry.path())?,
                ));
            }
            Kind::Directory
        } else if metadata.is_symlink() {
            let target = std::fs::read_link(&local)?
                .into_os_string()
                .into_string()
                .map_err(|_| anyhow::anyhow!("符号链接目标不是 UTF-8"))?;
            Kind::Link {
                target,
                directory: std::fs::metadata(&local).is_ok_and(|m| m.is_dir()),
            }
        } else if metadata.is_file() {
            Kind::File
        } else {
            bail!("不支持传输特殊文件：{}", local.display());
        };
        items.push(Item {
            local,
            remote,
            kind,
            attributes: local_attributes(&metadata),
        });
    }
    Ok(items)
}

struct Progress {
    bytes: u64,
    total: u64,
    entries: usize,
    count: usize,
}
impl Progress {
    fn new(items: &[Item]) -> Self {
        Self {
            bytes: 0,
            total: items
                .iter()
                .filter(|i| matches!(i.kind, Kind::File))
                .map(|i| i.attributes.len())
                .sum(),
            entries: 0,
            count: items.len(),
        }
    }
    fn report(&self) {
        super::transfer::report(format!(
            "{} B / {} B, {} / {} 项",
            self.bytes, self.total, self.entries, self.count
        ));
    }
}

async fn stream(
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    expected: u64,
    progress: &mut Progress,
    gate: &Gate,
) -> Result<()> {
    let mut buffer = vec![0; 256 * 1024];
    let mut copied = 0u64;
    loop {
        gate.checkpoint().await?;
        let n = reader.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        writer.write_all(&buffer[..n]).await?;
        copied += n as u64;
        progress.bytes += n as u64;
        progress.report();
    }
    writer.flush().await?;
    ensure!(copied == expected, "源文件在传输时发生变化");
    Ok(())
}

fn local_metadata(item: &Item) -> Result<()> {
    #[cfg(unix)]
    if let Some(mode) = item.attributes.permissions {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&item.local, std::fs::Permissions::from_mode(mode & 0o777))?;
    }
    let mut times = std::fs::FileTimes::new();
    if let Some(mtime) = item.attributes.mtime {
        times = times.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(mtime.into()));
    }
    if let Some(atime) = item.attributes.atime {
        times = times.set_accessed(UNIX_EPOCH + std::time::Duration::from_secs(atime.into()));
    }
    std::fs::set_times(&item.local, times)?;
    Ok(())
}

fn local_link(target: &str, local: &Path, _directory: bool) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, local)
    }
    #[cfg(windows)]
    {
        if _directory {
            std::os::windows::fs::symlink_dir(target, local)
        } else {
            std::os::windows::fs::symlink_file(target, local)
        }
    }
}

async fn download(
    sftp: &SftpSession,
    remote: &str,
    local: &Path,
    folder: bool,
    gate: &Gate,
) -> Result<()> {
    let items = remote_inventory(sftp, remote, local, folder, gate).await?;
    let mut progress = Progress::new(&items);
    progress.report();
    for item in &items {
        gate.checkpoint().await?;
        match &item.kind {
            Kind::Directory => std::fs::create_dir(&item.local)?,
            Kind::Link { target, directory } => local_link(target, &item.local, *directory)?,
            Kind::File => {
                let mut input = sftp.open(&item.remote).await?;
                let mut output = tokio::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&item.local)
                    .await?;
                stream(
                    &mut input,
                    &mut output,
                    item.attributes.len(),
                    &mut progress,
                    gate,
                )
                .await?;
                input.close().await?;
            }
        }
        progress.entries += 1;
        progress.report();
    }
    for item in items
        .iter()
        .rev()
        .filter(|i| !matches!(i.kind, Kind::Link { .. }))
    {
        gate.checkpoint().await?;
        local_metadata(item)?;
    }
    Ok(())
}

async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    folder: bool,
    gate: &Gate,
) -> Result<()> {
    match sftp.symlink_metadata(remote).await {
        Ok(_) => bail!("同名项已存在，已跳过上传"),
        Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => {}
        Err(e) => return Err(e.into()),
    }
    let token = tempfile::Builder::new().prefix(".rcp-ui-").tempdir()?;
    let parent = remote.rsplit_once('/').context("远端路径无效")?.0;
    let stage = join(
        parent,
        token
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .context("临时路径编码无效")?,
    );
    let payload = join(&stage, "payload");
    let items = local_inventory(local, &payload, folder)?;
    let mut progress = Progress::new(&items);
    sftp.create_dir(&stage).await?;
    let mut created = Vec::new();
    let result: Result<()> = async {
        sftp.set_metadata(
            &stage,
            FileAttributes {
                permissions: Some(0o700),
                ..FileAttributes::empty()
            },
        )
        .await?;
        for item in &items {
            gate.checkpoint().await?;
            match &item.kind {
                Kind::Directory => {
                    sftp.create_dir(&item.remote).await?;
                    created.push(item);
                }
                Kind::Link { target, .. } => {
                    // OpenSSH's wire order is target, then link name (PROTOCOL section 4.1).
                    sftp.symlink(target, &item.remote).await?;
                    created.push(item);
                }
                Kind::File => {
                    let mut input = tokio::fs::File::open(&item.local).await?;
                    let mut output = sftp
                        .open_with_flags(
                            &item.remote,
                            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
                        )
                        .await?;
                    created.push(item);
                    stream(
                        &mut input,
                        &mut output,
                        item.attributes.len(),
                        &mut progress,
                        gate,
                    )
                    .await?;
                    output.close().await?;
                }
            }
            progress.entries += 1;
            progress.report();
        }
        for item in items
            .iter()
            .rev()
            .filter(|i| !matches!(i.kind, Kind::Link { .. }))
        {
            gate.checkpoint().await?;
            let mut metadata = item.attributes.clone();
            metadata.size = None;
            sftp.set_metadata(&item.remote, metadata).await?;
        }
        // Standard SFTP rename preserves an existing destination; posix_rename would replace it.
        gate.checkpoint().await?;
        sftp.rename(&payload, remote).await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        for item in created.into_iter().rev() {
            let _ = if matches!(item.kind, Kind::Directory) {
                sftp.remove_dir(&item.remote).await
            } else {
                sftp.remove_file(&item.remote).await
            };
        }
    }
    let cleanup = sftp.remove_dir(&stage).await;
    if let Err(error) = result {
        if cleanup.is_err() {
            return Err(error.context(format!("上传失败，临时目录未能清理：{stage}")));
        }
        return Err(error);
    }
    cleanup.context("文件已上传，但无法清理临时目录")?;
    Ok(())
}

pub fn copy(
    server: &str,
    upload_file: bool,
    local: &Path,
    remote: &str,
    folder: bool,
    gate: &Gate,
) -> std::result::Result<bool, String> {
    connection::RUNTIME
        .block_on(async {
            let Some(sftp) = connection::session(server).await? else {
                return Ok(false);
            };
            gate.enable_pause();
            let result = if upload_file {
                upload(&sftp, local, remote, folder, gate).await
            } else {
                download(&sftp, remote, local, folder, gate).await
            };
            if let Err(error) = &result {
                connection::failed(server, &sftp, error).await;
            }
            result?;
            Ok::<_, anyhow::Error>(true)
        })
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_pauses_and_resumes_at_the_same_offset() {
        use std::{
            pin::Pin,
            sync::{Arc, Mutex},
            task::{Context, Poll},
            time::Duration,
        };
        struct PausingWriter {
            bytes: Arc<Mutex<Vec<u8>>>,
            gate: Arc<Gate>,
            paused_once: bool,
        }
        impl AsyncWrite for PausingWriter {
            fn poll_write(
                mut self: Pin<&mut Self>,
                _: &mut Context<'_>,
                data: &[u8],
            ) -> Poll<std::io::Result<usize>> {
                self.bytes.lock().unwrap().extend_from_slice(data);
                if !self.paused_once {
                    self.paused_once = true;
                    assert!(self.gate.set_paused(true));
                }
                Poll::Ready(Ok(data.len()))
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
                Poll::Ready(Ok(()))
            }
            fn poll_shutdown(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Poll::Ready(Ok(()))
            }
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let payload = vec![0xa5; 768 * 1024];
            let expected = payload.clone();
            let gate = Arc::new(Gate::new());
            gate.enable_pause();
            let received = Arc::new(Mutex::new(Vec::new()));
            let mut writer = PausingWriter {
                bytes: received.clone(),
                gate: gate.clone(),
                paused_once: false,
            };
            let writing = {
                let gate = gate.clone();
                tokio::spawn(async move {
                    let mut input = payload.as_slice();
                    let mut progress = Progress {
                        bytes: 0,
                        total: payload.len() as u64,
                        entries: 0,
                        count: 1,
                    };
                    stream(
                        &mut input,
                        &mut writer,
                        payload.len() as u64,
                        &mut progress,
                        &gate,
                    )
                    .await
                    .unwrap();
                    writer.shutdown().await.unwrap();
                    progress.bytes
                })
            };
            tokio::time::timeout(Duration::from_secs(1), async {
                while gate.state() != "paused" {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(received.lock().unwrap().len(), 256 * 1024);
            assert!(!writing.is_finished());
            gate.set_paused(false);
            assert_eq!(writing.await.unwrap(), expected.len() as u64);
            assert_eq!(*received.lock().unwrap(), expected);
        });
    }

    #[test]
    fn remote_children_cannot_escape_the_selected_directory() {
        for name in ["", ".", "..", "/tmp/x", "a/b", "a\\b", "a\0b"] {
            assert!(child_name(name).is_err(), "{name:?}");
        }
        assert!(child_name("空 格 [1].md").is_ok());
    }
}
