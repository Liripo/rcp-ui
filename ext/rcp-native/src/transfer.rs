use super::{Pane, listing, rex};
use std::{
    io::{BufReader, Read},
    path::Path,
    process::Stdio,
    sync::Mutex,
};

static PROGRESS: Mutex<String> = Mutex::new(String::new());
pub fn progress() -> String {
    PROGRESS.lock().unwrap().clone()
}
pub(super) fn report(detail: String) {
    *PROGRESS.lock().unwrap() = detail;
}

pub(super) fn rex_copy(pane: &Pane, source: &str, dest: &str, folder: bool) -> Result<(), String> {
    let mut cmd = rex(&pane.server);
    cmd.args(["cp", "-s", &pane.session, "--progress"]);
    if folder {
        cmd.arg("-r");
    }
    let mut child = cmd
        .args(["--", source, dest])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(child.stderr.take().ok_or("Rex 标准错误流不可用")?);
    let mut chunk = [0u8; 4096];
    let mut line = Vec::new();
    let mut last = String::new();
    let mut consume = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).trim().to_owned();
        if !text.is_empty() {
            if text.contains(" / ") {
                *PROGRESS.lock().unwrap() = text.clone();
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

fn remote_path(dir: &str, name: &str) -> Result<String, String> {
    let drive = dir.as_bytes().get(1) == Some(&b':') && dir.as_bytes()[0].is_ascii_alphabetic();
    if drive || dir.starts_with("\\\\") {
        if name.contains('\\') {
            return Err("无效的 Windows 文件名".into());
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
        return Err("需要 Rex 返回的绝对路径".into());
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
    PROGRESS.lock().unwrap().clear();
    let local = Path::new(local);
    if !local.is_absolute() || name.is_empty() || name.contains('/') || name == "." || name == ".."
    {
        return Err("文件路径无效".into());
    }
    let remote = remote_path(directory, name)?;
    if upload {
        if local.file_name().and_then(|s| s.to_str()) != Some(name) {
            return Err("上传文件名不匹配".into());
        }
        let found = listing(pane, directory, name)?;
        if found.truncated
            || found
                .entries
                .iter()
                .any(|e| e.name.to_lowercase() == name.to_lowercase())
        {
            return Err("同名项已存在或无法确认，已跳过上传".into());
        }
        if super::sftp::copy(&pane.server, true, local, &remote, folder, gate)? {
            return Ok(());
        }
        return rex_copy(
            pane,
            local.to_str().ok_or("路径编码无效")?,
            &format!(":{remote}"),
            folder,
        );
    }
    let dest = local;
    let parent = dest.parent().ok_or("无效下载目标")?;
    if existing.is_empty() && dest.symlink_metadata().is_ok() {
        return Err("本地已有同名项，已跳过下载".into());
    }
    let staging = tempfile::Builder::new()
        .prefix(".rcp-ui-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let staged = staging.path().join("payload");
    if !super::sftp::copy(&pane.server, false, &staged, &remote, folder, gate)? {
        rex_copy(
            pane,
            &format!(":{}", literal(&remote)),
            staged.to_str().ok_or("路径编码无效")?,
            folder,
        )?;
    }
    super::connection::RUNTIME
        .block_on(gate.checkpoint())
        .map_err(|e| e.to_string())?;
    let saved = if existing.is_empty() {
        rename_no_replace(&staged, dest)
    } else {
        if folder || super::picker::stamp(dest)? != existing {
            return Err("目标文件在选择后已改变，已保留现有文件".into());
        }
        std::fs::rename(&staged, dest)
    };
    saved.map_err(|e| format!("无法保存 {}：{e}", dest.display()))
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
