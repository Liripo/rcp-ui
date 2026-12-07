use nsh_core::prelude::*;
use rfd::FileDialog;
use std::{
    fs,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Confirmed paths and the local directory to use next time.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Choice {
    /// Local upload sources, or the exact download destination.
    pub paths: Vec<String>,
    /// Directory displayed when the picker was confirmed.
    pub directory: String,
    /// Existing file the native Save dialog approved replacing.
    pub existing: String,
}

pub fn downloads() -> Option<PathBuf> {
    dirs::download_dir().or_else(|| dirs::home_dir().map(|p| p.join("Downloads")))
}

fn initial_dir(remembered: &str, fallback: Option<PathBuf>) -> Option<PathBuf> {
    let dir = Path::new(remembered);
    if dir.is_absolute() && dir.is_dir() {
        Some(dir.into())
    } else {
        fallback
    }
}

pub fn start(remembered: &str) -> String {
    initial_dir(remembered, downloads())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn stamp(path: &Path) -> Result<String, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.file_type().is_file() {
        return Err("目标已存在，且不是普通文件".into());
    }
    let modified = meta
        .modified()
        .map_err(|e| e.to_string())?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    Ok(format!("{}:{modified}", meta.len()))
}

pub(super) fn safe_name(name: &str) -> bool {
    matches!(Path::new(name).components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(part)] if *part == std::ffi::OsStr::new(name))
        && !(cfg!(windows)
            && (name.contains([':', '*', '?', '"', '<', '>', '|']) || name.ends_with(['.', ' '])))
}

pub fn choose(
    upload: bool,
    folder: bool,
    name: &str,
    remembered: &str,
) -> Result<Option<Choice>, String> {
    let mut dialog = FileDialog::new();
    if let Some(path) = initial_dir(remembered, downloads()) {
        dialog = dialog.set_directory(path);
    }
    let paths: Vec<PathBuf>;
    let directory: PathBuf;
    if upload {
        paths = if folder {
            dialog
                .set_title("选择要上传的文件夹")
                .pick_folder()
                .into_iter()
                .collect()
        } else {
            dialog
                .set_title("选择要上传的文件")
                .pick_files()
                .unwrap_or_default()
        };
        let Some(first) = paths.first() else {
            return Ok(None);
        };
        directory = first.parent().ok_or("无法上传卷根目录")?.into();
    } else if folder {
        if !safe_name(name) {
            return Err("本机不支持此文件夹名称".into());
        }
        let Some(parent) = dialog.set_title("选择下载到的文件夹").pick_folder() else {
            return Ok(None);
        };
        paths = vec![parent.join(name)];
        directory = parent;
    } else {
        let suggested = if safe_name(name) { name } else { "download" };
        let Some(path) = dialog
            .set_title("文件另存为")
            .set_file_name(suggested)
            .save_file()
        else {
            return Ok(None);
        };
        directory = path.parent().ok_or("无效保存目录")?.into();
        paths = vec![path];
    }
    let existing = if !upload && !folder {
        stamp(&paths[0])?
    } else {
        String::new()
    };
    let as_string = |p: PathBuf| {
        p.into_os_string()
            .into_string()
            .map_err(|_| "路径编码无效".to_string())
    };
    Ok(Some(Choice {
        paths: paths.into_iter().map(as_string).collect::<Result<_, _>>()?,
        directory: as_string(directory)?,
        existing,
    }))
}

#[test]
fn missing_or_non_directory_history_falls_back_to_downloads() {
    let tmp = tempfile::tempdir().unwrap();
    let fallback = Some(tmp.path().join("Downloads"));
    let old = tmp.path().join("previous");
    std::fs::create_dir(&old).unwrap();
    assert_eq!(
        initial_dir(old.to_str().unwrap(), fallback.clone()),
        Some(old.clone())
    );
    std::fs::remove_dir(&old).unwrap();
    assert_eq!(
        initial_dir(old.to_str().unwrap(), fallback.clone()),
        fallback
    );
    std::fs::write(&old, "file").unwrap();
    assert_eq!(
        initial_dir(old.to_str().unwrap(), fallback.clone()),
        fallback
    );
    assert_eq!(initial_dir("", fallback.clone()), fallback);
}
