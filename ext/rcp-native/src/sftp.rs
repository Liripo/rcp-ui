use super::{
    Directory, Entry, connection,
    transfer::{ConflictPolicy, CopyOutcome},
    transfer_control::Gate,
};
use crate::language::tr;
use anyhow::{Context, Result, bail, ensure};
use futures_util::{StreamExt, TryStreamExt, stream};
use russh_sftp::{
    client::{SftpSession, error::Error},
    protocol::{FileAttributes, FileType, OpenFlags, StatusCode},
};
use std::{
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const LINK_METADATA_CONCURRENCY: usize = 8;

pub(super) fn child_name(name: &str) -> Result<&str> {
    let mut parts = Path::new(name).components();
    ensure!(
        !name.contains(['/', '\\', '\0'])
            && matches!(parts.next(), Some(Component::Normal(_)))
            && parts.next().is_none(),
        tr!("native.invalidRemoteFilename")
    );
    Ok(name)
}

fn join(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), name)
}

async fn read_entries(sftp: &SftpSession, path: &str, prefix: &str) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    // Only links need requests. Keep their original positions and report errors in directory order.
    let links = sftp.read_dir(path).await?.filter_map(|entry| {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!(tr!("native.invalidFilenameEncoding")))
            .and_then(|name| {
                child_name(&name)?;
                Ok(name)
            });
        let name = match name {
            Ok(name) => name,
            Err(error) => return Some(Err(error)),
        };
        if !name.starts_with(prefix) {
            return None;
        }
        let kind = entry.file_type();
        let symlink = kind.is_symlink();
        let file = !kind.is_dir();
        let link = symlink.then(|| Ok((entries.len(), join(path, &name))));
        entries.push(Entry {
            name,
            file,
            symlink,
            size: if file && !symlink {
                entry.metadata().size
            } else {
                None
            },
        });
        link
    });
    let targets = stream::iter(links)
        .map(|link| async move {
            let (index, target) = link?;
            let (file, size) = match sftp.metadata(target).await {
                Ok(attrs) if attrs.file_type().is_dir() => (false, None),
                Ok(attrs) => (true, attrs.size),
                Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => (true, None),
                Err(error) => return Err(error.into()),
            };
            Ok::<_, anyhow::Error>((index, file, size))
        })
        .buffered(LINK_METADATA_CONCURRENCY)
        .try_collect::<Vec<_>>()
        .await?;
    for (index, file, size) in targets {
        entries[index].file = file;
        entries[index].size = size;
    }
    Ok(entries)
}

pub(super) fn listing(
    server: &str,
    prefix: &str,
    validated_host: Option<&connection::Host>,
    resolve_path: impl FnOnce() -> std::result::Result<String, String>,
) -> std::result::Result<Option<Directory>, String> {
    let Some(sftp) = connection::RUNTIME
        .block_on(connection::session_with_host(server, validated_host))
        .map_err(|e| format!("{e:#}"))?
    else {
        return Ok(None);
    };
    let requested_path = resolve_path()?;
    connection::RUNTIME
        .block_on(async {
            let result: Result<Directory> = async {
                let path = requested_path.as_str();
                let home_suffix = path
                    .strip_prefix("~/")
                    .or_else(|| path.strip_prefix("~\\"))
                    .or_else(|| (path == "~").then_some(""));
                let resolved;
                let path = if let Some(suffix) = home_suffix {
                    let home =
                        sftp.canonicalize(".").await?.into_string().map_err(|_| {
                            anyhow::anyhow!(tr!("native.invalidRemoteHomeEncoding"))
                        })?;
                    resolved = if suffix.is_empty() {
                        home
                    } else {
                        join(&home, suffix.trim_start_matches(['/', '\\']))
                    };
                    resolved.as_str()
                } else {
                    path
                };
                let canonical;
                let path = if path.split('/').any(|part| part == "." || part == "..") {
                    canonical = sftp.canonicalize(path).await?.into_string().map_err(|_| {
                        anyhow::anyhow!(tr!("native.invalidRemoteDirectoryEncoding"))
                    })?;
                    canonical.as_str()
                } else {
                    path
                };
                let mut entries = read_entries(&sftp, path, prefix).await?;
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
                .context(tr!("native.unsupportedRename"))?;
            let source = join(directory, old);
            let target = join(directory, new);
            let result: Result<()> = async {
                match sftp.symlink_metadata(&target).await {
                    Ok(_) => bail!(tr!("native.renameConflict")),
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
    ensure!(
        root.file_type().is_dir() == folder,
        tr!("native.remoteTypeChanged")
    );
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
                        .map_err(|_| anyhow::anyhow!(tr!("native.invalidFilenameEncoding")))?;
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
                    .map_err(|_| anyhow::anyhow!(tr!("native.invalidLinkTargetEncoding")))?;
                let directory = match sftp.metadata(&remote).await {
                    Ok(metadata) => metadata.file_type().is_dir(),
                    Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => false,
                    Err(e) => return Err(e.into()),
                };
                Kind::Link { target, directory }
            }
            _ => bail!(tr!("native.specialTransferType", path = remote)),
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
    ensure!(root.is_dir() == folder, tr!("native.localTypeChanged"));
    let mut pending = vec![(local.to_owned(), remote.to_owned(), root)];
    let mut items = Vec::new();
    while let Some((local, remote, metadata)) = pending.pop() {
        let kind = if metadata.is_dir() {
            for entry in std::fs::read_dir(&local)? {
                let entry = entry?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!(tr!("native.invalidFilenameEncoding")))?;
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
                .map_err(|_| anyhow::anyhow!(tr!("native.invalidLinkTargetEncoding")))?;
            Kind::Link {
                target,
                directory: std::fs::metadata(&local).is_ok_and(|m| m.is_dir()),
            }
        } else if metadata.is_file() {
            Kind::File
        } else {
            bail!(tr!("native.specialTransferType", path = local.display()));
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
        super::transfer::report(super::transfer::CopyProgress {
            detail: tr!(
                "native.transferProgress",
                bytes = self.bytes,
                total = self.total,
                entries = self.entries,
                count = self.count
            ),
            bytes: Some(self.bytes),
            total: Some(self.total),
        });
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
    ensure!(copied == expected, tr!("native.sourceChanged"));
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
                let transferred = stream(
                    &mut input,
                    &mut output,
                    item.attributes.len(),
                    &mut progress,
                    gate,
                )
                .await;
                let closed = input.close().await;
                transferred?;
                closed?;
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

async fn remote_kind(sftp: &SftpSession, path: &str) -> Result<Option<FileType>> {
    match sftp.symlink_metadata(path).await {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(Error::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn compatible_target(kind: FileType, folder: bool) -> bool {
    if folder {
        kind.is_dir()
    } else {
        kind.is_file() || kind.is_symlink()
    }
}

async fn replace_remote_file(
    sftp: &SftpSession,
    source: &str,
    dest: &str,
    backup: &str,
) -> Result<()> {
    if sftp.posix_rename(source, dest).await? {
        return Ok(());
    }
    // Move the old item out of the way only when the replacement is ready.
    sftp.rename(dest, backup).await?;
    if let Err(error) = sftp.rename(source, dest).await {
        if sftp.rename(backup, dest).await.is_err() {
            return Err(
                anyhow::Error::new(error).context(tr!("native.originalFileBackup", path = backup))
            );
        }
        return Err(error.into());
    }
    sftp.remove_file(backup)
        .await
        .context(tr!("native.backupCleanupFailed"))?;
    Ok(())
}

async fn merge_remote_directory(
    sftp: &SftpSession,
    source: &str,
    dest: &str,
    backup: &str,
) -> Result<()> {
    let mut directories = vec![(source.to_owned(), dest.to_owned())];
    let mut moves = Vec::new();
    while let Some((source, dest)) = directories.pop() {
        for entry in sftp.read_dir(&source).await? {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!(tr!("native.invalidFilenameEncoding")))?;
            let child = child_name(&name)?;
            let source = join(&source, child);
            let dest = join(&dest, child);
            let folder = entry.file_type().is_dir();
            match remote_kind(sftp, &dest).await? {
                None => moves.push((source, dest, false)),
                Some(kind) if !compatible_target(kind, folder) => {
                    bail!(tr!("native.typePreventsMerge", path = dest))
                }
                Some(_) if folder => directories.push((source, dest)),
                Some(_) => moves.push((source, dest, true)),
            }
        }
    }
    for (source, dest, replace) in moves {
        if replace {
            replace_remote_file(sftp, &source, &dest, backup).await?;
        } else {
            sftp.rename(&source, &dest).await?;
        }
    }
    Ok(())
}

async fn publish_remote(
    sftp: &SftpSession,
    payload: &str,
    remote: &str,
    folder: bool,
    policy: ConflictPolicy,
    backup: &str,
) -> Result<CopyOutcome> {
    let rename_error = match sftp.rename(payload, remote).await {
        Ok(()) => return Ok(CopyOutcome::Completed),
        Err(error) => error,
    };
    let Some(kind) = remote_kind(sftp, remote).await? else {
        return Err(rename_error.into());
    };
    if let Some(outcome) = policy.conflict(compatible_target(kind, folder)) {
        return Ok(outcome);
    }
    if folder {
        merge_remote_directory(sftp, payload, remote, backup).await?;
    } else {
        replace_remote_file(sftp, payload, remote, backup).await?;
    }
    Ok(CopyOutcome::Completed)
}

async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote: &str,
    folder: bool,
    policy: ConflictPolicy,
    gate: &Gate,
) -> Result<CopyOutcome> {
    if let Some(kind) = remote_kind(sftp, remote).await?
        && let Some(outcome) = policy.conflict(compatible_target(kind, folder))
    {
        return Ok(outcome);
    }
    let token = tempfile::Builder::new().prefix(".rcp-ui-").tempdir()?;
    let parent = remote
        .rsplit_once('/')
        .context(tr!("native.invalidRemotePath"))?
        .0;
    let stage = join(
        parent,
        token
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .context(tr!("native.invalidTemporaryPath"))?,
    );
    let payload = join(&stage, "payload");
    let items = local_inventory(local, &payload, folder)?;
    let mut progress = Progress::new(&items);
    gate.checkpoint().await?;
    sftp.create_dir(&stage).await?;
    let mut created = Vec::new();
    let result: Result<CopyOutcome> = async {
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
                    let transferred = stream(
                        &mut input,
                        &mut output,
                        item.attributes.len(),
                        &mut progress,
                        gate,
                    )
                    .await;
                    let closed = output.close().await;
                    transferred?;
                    closed?;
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
        gate.begin_commit().await?;
        publish_remote(
            sftp,
            &payload,
            remote,
            folder,
            policy,
            &join(&stage, "previous"),
        )
        .await
    }
    .await;
    if result.is_err()
        || remote_kind(sftp, &payload)
            .await
            .is_ok_and(|kind| kind.is_some())
    {
        for item in &created {
            if matches!(item.kind, Kind::Directory) {
                let _ = sftp
                    .set_metadata(
                        &item.remote,
                        FileAttributes {
                            permissions: Some(0o700),
                            ..FileAttributes::empty()
                        },
                    )
                    .await;
            }
        }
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
            return Err(error.context(tr!("native.stagingCleanupFailed", path = stage)));
        }
        return Err(error);
    }
    cleanup.context(tr!("native.uploadCleanupFailed"))?;
    result
}

pub fn copy(
    server: &str,
    upload_file: bool,
    local: &Path,
    remote: &str,
    folder: bool,
    policy: ConflictPolicy,
    gate: &Gate,
) -> std::result::Result<Option<CopyOutcome>, String> {
    connection::RUNTIME
        .block_on(async {
            let Some(sftp) = connection::session(server).await? else {
                return Ok(None);
            };
            gate.enable_pause();
            gate.checkpoint().await?;
            let result = if upload_file {
                upload(&sftp, local, remote, folder, policy, gate).await
            } else {
                download(&sftp, remote, local, folder, gate)
                    .await
                    .map(|()| CopyOutcome::Completed)
            };
            if let Err(error) = &result {
                connection::failed(server, &sftp, error).await;
            }
            result.map(Some)
        })
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn openssh_asks_then_merges_without_removing_unrelated_files() {
        use std::{fs, process::Stdio};
        connection::RUNTIME.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("incoming");
            let dest = root.path().join("existing");
            for folder in [&source, &dest] {
                fs::create_dir_all(folder.join("reports")).unwrap();
            }
            fs::write(source.join("reports/latest.txt"), "new").unwrap();
            fs::write(dest.join("reports/latest.txt"), "old").unwrap();
            fs::write(dest.join("keep.txt"), "keep").unwrap();
            let mut child = tokio::process::Command::new("/usr/libexec/sftp-server")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let sftp = SftpSession::new(tokio::io::join(
                child.stdout.take().unwrap(),
                child.stdin.take().unwrap(),
            ))
            .await
            .unwrap();
            let path = dest.to_str().unwrap();
            let first = upload(
                &sftp,
                &source,
                path,
                true,
                ConflictPolicy::Ask,
                &Gate::new(),
            )
            .await
            .unwrap();
            assert_eq!(first, CopyOutcome::Conflict { overwrite: true });
            assert_eq!(
                fs::read_to_string(dest.join("reports/latest.txt")).unwrap(),
                "old"
            );
            let second = upload(
                &sftp,
                &source,
                path,
                true,
                ConflictPolicy::Overwrite,
                &Gate::new(),
            )
            .await
            .unwrap();
            assert_eq!(second, CopyOutcome::Completed);
            assert_eq!(
                fs::read_to_string(dest.join("reports/latest.txt")).unwrap(),
                "new"
            );
            assert_eq!(fs::read_to_string(dest.join("keep.txt")).unwrap(), "keep");
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
            let _ = child.kill().await;
        });
    }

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
