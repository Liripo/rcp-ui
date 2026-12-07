use super::{Pane, picker, sftp, transfer};
use std::path::Path;

fn local(directory: &Path, old: &str, new: &str) -> Result<(), String> {
    if !directory.is_absolute() || !picker::safe_name(old) || !picker::safe_name(new) {
        return Err("本机不支持此文件名称".into());
    }
    transfer::rename_no_replace(&directory.join(old), &directory.join(new)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "已存在同名文件或文件夹".into()
        } else {
            e.to_string()
        }
    })
}

pub fn entry(pane: &Pane, directory: &str, old: &str, new: &str) -> Result<(), String> {
    super::validate(pane)?;
    for name in [old, new] {
        sftp::child_name(name).map_err(|e| e.to_string())?;
        if name.chars().any(char::is_control) {
            return Err("名称不能包含控制字符".into());
        }
    }
    if old == new {
        return Ok(());
    }
    if pane.server.is_empty() {
        local(Path::new(directory), old, new)
    } else {
        if !directory.starts_with('/') {
            return Err("需要远端目录的绝对路径".into());
        }
        sftp::rename(&pane.server, directory, old, new)
    }
}

#[test]
fn local_rename_handles_files_directories_and_conflicts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(root.join("old.md"), "original").unwrap();
    local(root, "old.md", "新 名称.md").unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("新 名称.md")).unwrap(),
        "original"
    );
    std::fs::write(root.join("exists.md"), "keep").unwrap();
    assert!(local(root, "新 名称.md", "exists.md").is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("exists.md")).unwrap(),
        "keep"
    );
    assert!(root.join("新 名称.md").is_file());
    assert!(local(root, "新 名称.md", "../outside.md").is_err());
    std::fs::create_dir(root.join("old-dir")).unwrap();
    local(root, "old-dir", "新 目录").unwrap();
    assert!(root.join("新 目录").is_dir());
}
