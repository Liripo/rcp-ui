use super::{Pane, listing, rex};
use crate::language::tr;
use nsh_core::prelude::JsObject;
use std::{
    io::{BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
};

mod batch;
pub(super) use batch::{BatchItem, copy_batch};

/// The latest copy status, with byte counts when the transport exposes them.
#[derive(Clone, Debug, Default, JsObject)]
pub struct CopyProgress {
    pub detail: String,
    pub bytes: Option<u64>,
    pub total: Option<u64>,
}

static PROGRESS: Mutex<CopyProgress> = Mutex::new(CopyProgress {
    detail: String::new(),
    bytes: None,
    total: None,
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    Ask,
    Skip,
    Overwrite,
    Rename,
}

impl TryFrom<&str> for ConflictPolicy {
    type Error = String;

    fn try_from(value: &str) -> Result<Self, String> {
        match value {
            "ask" => Ok(Self::Ask),
            "skip" => Ok(Self::Skip),
            "overwrite" => Ok(Self::Overwrite),
            "rename" => Ok(Self::Rename),
            _ => Err(tr!("native.invalidConflictPolicy")),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CopyOutcome {
    Completed,
    Renamed(String),
    Conflict { overwrite: bool },
    Skipped(String),
    Cancelled,
}

impl ConflictPolicy {
    pub(super) fn conflict(self, overwrite: bool) -> Option<CopyOutcome> {
        match self {
            Self::Ask => Some(CopyOutcome::Conflict { overwrite }),
            Self::Skip => Some(CopyOutcome::Skipped(tr!("transfer.destinationExists"))),
            Self::Overwrite if !overwrite => Some(CopyOutcome::Skipped(tr!("native.targetType"))),
            Self::Overwrite | Self::Rename => None,
        }
    }
}

pub fn progress() -> String {
    PROGRESS.lock().unwrap().detail.clone()
}

pub(super) fn copy_progress() -> CopyProgress {
    PROGRESS.lock().unwrap().clone()
}

pub(super) fn report(progress: CopyProgress) {
    *PROGRESS.lock().unwrap() = progress;
}

pub(super) fn rex_copy(pane: &Pane, source: &str, dest: &str, folder: bool) -> Result<(), String> {
    rex_copy_sources(pane, [source], dest, folder)
}

fn rex_copy_sources<'a>(
    pane: &Pane,
    sources: impl IntoIterator<Item = &'a str>,
    dest: &str,
    folder: bool,
) -> Result<(), String> {
    let mut cmd = rex(&pane.server);
    cmd.args(["cp", "-s", &pane.session, "--progress"]);
    if folder {
        cmd.arg("-r");
    }
    let mut child = cmd
        .arg("--")
        .args(sources)
        .arg(dest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(child.stderr.take().ok_or_else(|| tr!("native.rexStderr"))?);
    let mut chunk = [0u8; 4096];
    let mut line = Vec::new();
    let mut last = String::new();
    let mut consume = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).trim().to_owned();
        if !text.is_empty() {
            if text.contains(" / ") {
                report(CopyProgress {
                    detail: text.clone(),
                    ..CopyProgress::default()
                });
            }
            last = text;
        }
        line.clear();
    };
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        for &c in &chunk[..n] {
            if c == b'\n' || c == b'\r' {
                consume(&mut line);
            } else if line.len() < 16384 {
                line.push(c);
            }
        }
    }
    consume(&mut line);
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(if last.is_empty() {
            format!("rex cp: {status}")
        } else {
            last
        })
    }
}

pub(super) fn remote_path(dir: &str, name: &str) -> Result<String, String> {
    let drive = dir.as_bytes().get(1) == Some(&b':') && dir.as_bytes()[0].is_ascii_alphabetic();
    if drive || dir.starts_with("\\\\") {
        if name.contains('\\') {
            return Err(tr!("native.invalidWindowsFilename"));
        }
        let normalized = dir.replace('\\', "/");
        let root = if drive {
            format!("/{normalized}")
        } else {
            normalized
        };
        return Ok(format!("{}/{}", root.trim_end_matches('/'), name));
    }
    if !dir.starts_with('/') {
        return Err(tr!("native.absoluteRexPath"));
    }
    Ok(format!("{}/{}", dir.trim_end_matches('/'), name))
}

// Rex expands server-source patterns even when argv bypasses the shell.
fn literal(path: &str) -> String {
    let mut s = String::new();
    for c in path.chars() {
        match c {
            '*' => s.push_str("[*]"),
            '?' => s.push_str("[?]"),
            '[' => s.push_str("[[]"),
            '\\' => s.push_str("\\\\"),
            c => s.push(c),
        }
    }
    s
}

#[cfg(target_os = "macos")]
pub(super) fn rename_no_replace(source: &Path, dest: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let src = CString::new(source.as_os_str().as_bytes())?;
    let dst = CString::new(dest.as_os_str().as_bytes())?;
    // Both NUL-terminated buffers live through the call. RENAME_EXCL never replaces a target.
    if unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(windows)]
pub(super) fn rename_no_replace(source: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(src: *const u16, dst: *const u16) -> i32;
    }
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (src, dst) = (wide(source), wide(dest));
    // MoveFileW fails if the destination exists, for files and directories.
    if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
pub fn copy(
    pane: &Pane,
    upload: bool,
    local: &str,
    directory: &str,
    name: &str,
    folder: bool,
    existing: &str,
) -> Result<(), String> {
    copy_with_control(
        pane,
        upload,
        local,
        directory,
        name,
        folder,
        existing,
        &super::transfer_control::Gate::new(),
    )
}

#[cfg(test)]
pub fn copy_with_control(
    pane: &Pane,
    upload: bool,
    local: &str,
    directory: &str,
    name: &str,
    folder: bool,
    existing: &str,
    gate: &super::transfer_control::Gate,
) -> Result<(), String> {
    copy_job(
        pane,
        upload,
        local,
        directory,
        name,
        folder,
        existing,
        ConflictPolicy::Ask,
        gate,
    )
    .and_then(|result| match result {
        CopyOutcome::Completed | CopyOutcome::Renamed(_) => Ok(()),
        _ => Err(tr!("transfer.destinationExists")),
    })
}

pub fn copy_job(
    pane: &Pane,
    upload: bool,
    local: &str,
    directory: &str,
    name: &str,
    folder: bool,
    existing: &str,
    policy: ConflictPolicy,
    gate: &super::transfer_control::Gate,
) -> Result<CopyOutcome, String> {
    report(CopyProgress::default());
    let local = Path::new(local);
    if !local.is_absolute()
        || name.is_empty()
        || name.contains(['/', '\0'])
        || name == "."
        || name == ".."
    {
        return Err(tr!("native.invalidFilePath"));
    }
    let remote = remote_path(directory, name)?;
    if !upload {
        return copy_to_local(local, folder, existing, policy, gate, |staged| {
            if super::sftp::copy(&pane.server, false, staged, &remote, folder, policy, gate)?
                .is_none()
            {
                rex_copy(
                    pane,
                    &format!(":{}", literal(&remote)),
                    staged
                        .to_str()
                        .ok_or_else(|| tr!("native.invalidPathEncoding"))?,
                    folder,
                )?;
            }
            Ok(())
        });
    }
    if local.file_name().and_then(|s| s.to_str()) != Some(name) || policy == ConflictPolicy::Rename
    {
        return Err(tr!("native.invalidUpload"));
    }
    if pane.server.is_empty() {
        let dest = Path::new(directory).join(name);
        if folder {
            let parent = dest
                .parent()
                .ok_or_else(|| tr!("native.invalidUploadDestination"))?
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let source = local.canonicalize().map_err(|e| e.to_string())?;
            if parent.starts_with(source) {
                return Err(tr!("native.uploadIntoSource"));
            }
        }
        return copy_to_local(&dest, folder, "", policy, gate, |staged| {
            let stage_dir = staged
                .parent()
                .ok_or_else(|| tr!("native.invalidUploadStaging"))?;
            let stage_name = stage_dir
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| tr!("native.invalidPathEncoding"))?;
            let remote_stage = remote_path(directory, &format!("{stage_name}/payload"))?;
            rex_copy(
                pane,
                local
                    .to_str()
                    .ok_or_else(|| tr!("native.invalidPathEncoding"))?,
                &format!(":{remote_stage}"),
                folder,
            )
        });
    }
    if let Some(outcome) =
        super::sftp::copy(&pane.server, true, local, &remote, folder, policy, gate)?
    {
        return Ok(outcome);
    }
    let found = listing(pane, directory, name)?;
    if found
        .entries
        .iter()
        .any(|e| e.name.to_lowercase() == name.to_lowercase())
    {
        return policy
            .conflict(false)
            .ok_or(tr!("native.unsupportedUploadOverwrite"));
    }
    if found.truncated {
        return Err(tr!("native.preservedUnknownDestination"));
    }
    rex_copy(
        pane,
        local
            .to_str()
            .ok_or_else(|| tr!("native.invalidPathEncoding"))?,
        &format!(":{remote}"),
        folder,
    )
    .map(|()| CopyOutcome::Completed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalKind {
    Directory,
    Leaf,
}

fn local_kind(path: &Path) -> Result<Option<LocalKind>, String> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() => Ok(Some(LocalKind::Directory)),
        Ok(metadata) if metadata.is_file() || metadata.is_symlink() => Ok(Some(LocalKind::Leaf)),
        Ok(_) => Err(tr!("native.unsupportedFileType", path = path.display())),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(tr!(
            "native.fileInspectFailed",
            path = path.display(),
            error = err
        )),
    }
}

fn copy_to_local(
    dest: &Path,
    folder: bool,
    existing: &str,
    policy: ConflictPolicy,
    gate: &super::transfer_control::Gate,
    transfer: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<CopyOutcome, String> {
    let parent = dest
        .parent()
        .ok_or_else(|| tr!("native.invalidDownloadDirectory"))?;
    let kind = if folder {
        LocalKind::Directory
    } else {
        LocalKind::Leaf
    };
    let confirmed = !existing.is_empty();
    if !confirmed
        && let Some(target) = local_kind(dest)?
        && let Some(outcome) = policy.conflict(target == kind)
    {
        return Ok(outcome);
    }
    let staging = tempfile::Builder::new()
        .prefix(".rcp-ui-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let staged = staging.path().join("payload");
    transfer(&staged)?;
    super::connection::RUNTIME
        .block_on(gate.begin_commit())
        .map_err(|e| e.to_string())?;
    if confirmed {
        if folder || super::picker::stamp(dest)? != existing {
            return Err(tr!("native.downloadDestinationChanged"));
        }
        replace_local_file(&staged, dest)?;
        Ok(CopyOutcome::Completed)
    } else {
        publish_local(&staged, dest, kind, policy)
    }
}

fn publish_local(
    source: &Path,
    dest: &Path,
    kind: LocalKind,
    policy: ConflictPolicy,
) -> Result<CopyOutcome, String> {
    let rename_error = match rename_no_replace(source, dest) {
        Ok(()) => return Ok(CopyOutcome::Completed),
        Err(error) => error,
    };
    let Some(target) = local_kind(dest)? else {
        return Err(tr!(
            "native.saveFailed",
            path = dest.display(),
            error = rename_error
        ));
    };
    if let Some(outcome) = policy.conflict(target == kind) {
        return Ok(outcome);
    }
    if policy == ConflictPolicy::Rename {
        return keep_both(source, dest, kind);
    }
    if kind == LocalKind::Directory {
        merge_local_directory(source, dest)?;
    } else {
        replace_local_file(source, dest)?;
    }
    Ok(CopyOutcome::Completed)
}

fn keep_both(source: &Path, dest: &Path, kind: LocalKind) -> Result<CopyOutcome, String> {
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| tr!("native.invalidSaveName"))?;
    let (stem, extension) = if kind == LocalKind::Leaf {
        (
            dest.file_stem().and_then(|s| s.to_str()).unwrap_or(name),
            dest.extension().and_then(|s| s.to_str()),
        )
    } else {
        (name, None)
    };
    for number in 2..=10_000 {
        let candidate = dest.with_file_name(match extension {
            Some(extension) => format!("{stem} ({number}).{extension}"),
            None => format!("{stem} ({number})"),
        });
        match rename_no_replace(source, &candidate) {
            Ok(()) => {
                return Ok(CopyOutcome::Renamed(
                    candidate.to_string_lossy().into_owned(),
                ));
            }
            Err(_) if local_kind(&candidate)?.is_some() => continue,
            Err(error) => {
                return Err(tr!(
                    "native.saveFailed",
                    path = candidate.display(),
                    error = error
                ));
            }
        }
    }
    Err(tr!("native.noSaveName"))
}

fn replace_local_file(source: &Path, dest: &Path) -> Result<(), String> {
    std::fs::rename(source, dest)
        .map_err(|error| tr!("native.saveFailed", path = dest.display(), error = error))
}

fn merge_local_directory(source: &Path, dest: &Path) -> Result<(), String> {
    let mut directories = vec![(source.to_path_buf(), dest.to_path_buf())];
    let mut moves: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    while let Some((source, dest)) = directories.pop() {
        for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let source = entry.path();
            let dest = dest.join(entry.file_name());
            let kind = local_kind(&source)?.ok_or_else(|| tr!("native.stagedItemMissing"))?;
            match local_kind(&dest)? {
                None => moves.push((source, dest, false)),
                Some(target) if kind != target => {
                    return Err(tr!("native.typePreventsMerge", path = dest.display()));
                }
                Some(LocalKind::Directory) => directories.push((source, dest)),
                Some(LocalKind::Leaf) => moves.push((source, dest, true)),
            }
        }
    }
    for (source, dest, replace) in moves {
        if replace {
            replace_local_file(&source, &dest)?;
        } else {
            rename_no_replace(&source, &dest)
                .map_err(|error| tr!("native.saveFailed", path = dest.display(), error = error))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drive_and_posix_paths_are_independent_of_client_os() {
        assert_eq!(remote_path("D:\\data", "x").unwrap(), "/D:/data/x");
        assert_eq!(remote_path("/", "x").unwrap(), "/x");
        assert_eq!(literal("/a*/[b]?"), "/a[*]/[[]b][?]");
    }
    #[test]
    fn download_never_replaces_an_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&a, "new").unwrap();
        std::fs::write(&b, "old").unwrap();
        assert!(rename_no_replace(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(b).unwrap(), "old");
    }

    #[test]
    fn batch_download_skips_existing_and_late_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let staged = tmp.path().join("staged");
        let dest = tmp.path().join("file");
        std::fs::write(&staged, "new").unwrap();
        std::fs::write(&dest, "old").unwrap();
        let skipped = CopyOutcome::Skipped("目标已存在同名项".into());
        assert_eq!(
            publish_local(&staged, &dest, LocalKind::Leaf, ConflictPolicy::Skip),
            Ok(skipped)
        );
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");
        assert!(staged.exists());
        let outcome = copy_job(
            &Pane::default(),
            false,
            dest.to_str().unwrap(),
            "/unused",
            "file",
            false,
            "",
            ConflictPolicy::Skip,
            &super::super::transfer_control::Gate::new(),
        );
        assert_eq!(outcome, Ok(CopyOutcome::Skipped("目标已存在同名项".into())));
    }

    #[test]
    fn overwrite_merges_directories_and_keep_both_preserves_the_target() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("stage");
        let dest = tmp.path().join("docs");
        for folder in [&source, &dest] {
            std::fs::create_dir_all(folder.join("reports")).unwrap();
        }
        std::fs::write(source.join("reports/latest.txt"), "new").unwrap();
        std::fs::write(dest.join("reports/latest.txt"), "old").unwrap();
        std::fs::write(dest.join("keep.txt"), "keep").unwrap();
        assert_eq!(
            publish_local(&source, &dest, LocalKind::Directory, ConflictPolicy::Ask),
            Ok(CopyOutcome::Conflict { overwrite: true }),
        );
        assert_eq!(
            publish_local(
                &source,
                &dest,
                LocalKind::Directory,
                ConflictPolicy::Overwrite
            ),
            Ok(CopyOutcome::Completed),
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("keep.txt")).unwrap(),
            "keep"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("reports/latest.txt")).unwrap(),
            "new"
        );
        let staged = tmp.path().join("renamed");
        std::fs::write(&staged, "second copy").unwrap();
        std::fs::write(dest.join("keep (2).txt"), "also keep").unwrap();
        let alternative = dest.join("keep (3).txt");
        assert_eq!(
            publish_local(
                &staged,
                &dest.join("keep.txt"),
                LocalKind::Leaf,
                ConflictPolicy::Rename
            ),
            Ok(CopyOutcome::Renamed(
                alternative.to_string_lossy().into_owned()
            )),
        );
        assert_eq!(std::fs::read_to_string(alternative).unwrap(), "second copy");
        assert_eq!(
            std::fs::read_to_string(dest.join("keep.txt")).unwrap(),
            "keep"
        );
        let staged = tmp.path().join("new-download");
        std::fs::write(&staged, "new file").unwrap();
        let new_file = dest.join("new.txt");
        assert_eq!(
            publish_local(&staged, &new_file, LocalKind::Leaf, ConflictPolicy::Rename),
            Ok(CopyOutcome::Completed)
        );
        assert_eq!(std::fs::read_to_string(new_file).unwrap(), "new file");
    }

    #[test]
    fn failed_staging_preserves_an_existing_download() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("file.txt");
        std::fs::write(&dest, "original").unwrap();
        let outcome = copy_to_local(
            &dest,
            false,
            "",
            ConflictPolicy::Overwrite,
            &super::super::transfer_control::Gate::new(),
            |stage| {
                std::fs::write(stage, "partial data").unwrap();
                Err("transfer interrupted".into())
            },
        );
        assert!(outcome.is_err());
        assert_eq!(std::fs::read_to_string(dest).unwrap(), "original");
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// Runs against an explicitly named local Rex pane, using temporary paths on this Mac/PC.
    #[test]
    #[ignore = "requires a running local Rex session; see README"]
    fn local_rex_roundtrip() {
        let pane = Pane {
            server: String::new(),
            session: std::env::var("RCP_TEST_SESSION").expect("RCP_TEST_SESSION"),
            block: std::env::var("RCP_TEST_BLOCK").expect("RCP_TEST_BLOCK"),
        };
        super::super::validate(&pane).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let remote = tmp.path().join("server");
        let downloads = tmp.path().join("downloads");
        for dir in [&remote, &downloads] {
            std::fs::create_dir(dir).unwrap();
        }
        let dir = remote.to_str().unwrap();

        for (name, folder) in [("空 格 [1].bin", false), ("目录 [x]", true)] {
            let dst = downloads.join(if folder { name } else { "另存为 [2].bin" });
            let local = dst.to_str().unwrap();
            let src = tmp.path().join(name);
            let payload = if folder {
                std::fs::create_dir(&src).unwrap();
                src.join("inside.bin")
            } else {
                src.clone()
            };
            let bytes = vec![0xa5; 256 * 1024];
            std::fs::write(payload, &bytes).unwrap();
            copy(&pane, true, src.to_str().unwrap(), dir, name, folder, "").unwrap();
            assert!(
                listing(&pane, dir, "")
                    .unwrap()
                    .entries
                    .iter()
                    .any(|e| e.name == name && e.file != folder)
            );
            copy(&pane, false, local, dir, name, folder, "").unwrap();
            let dest = dst.clone();
            assert_eq!(
                std::fs::read(if folder {
                    dest.join("inside.bin")
                } else {
                    dest
                })
                .unwrap(),
                bytes
            );
            assert!(copy(&pane, true, src.to_str().unwrap(), dir, name, folder, "").is_err());
            assert!(copy(&pane, false, local, dir, name, folder, "").is_err());
            if !folder {
                let stamp = crate::picker::stamp(&dst).unwrap();
                std::fs::write(&dst, "changed").unwrap();
                assert!(copy(&pane, false, local, dir, name, false, &stamp).is_err());
                assert_eq!(std::fs::read(&dst).unwrap(), b"changed");
                let confirmed = crate::picker::stamp(&dst).unwrap();
                copy(&pane, false, local, dir, name, false, &confirmed).unwrap();
                assert_eq!(std::fs::read(&dst).unwrap(), bytes);
            }
        }
    }
}
