use crate::language::tr;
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

/// One selected remote name and its checked destination in a batch.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct BatchDownload {
    /// The remote entry's original name.
    pub name: String,
    /// A local destination, or null when the filename cannot be used locally.
    pub path: Option<String>,
    /// Why the entry cannot be saved, if applicable.
    pub detail: String,
}

/// The one directory the user chose for all selected downloads.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct BatchChoice {
    /// Directory displayed when the picker was confirmed.
    pub directory: String,
    /// The destination and validation result for each requested entry.
    pub items: Vec<BatchDownload>,
}

/// A file manager drop resolved to a local source.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct DroppedUpload {
    /// The display name of the dropped item.
    pub name: String,
    /// The decoded local path, or null when the item is unreadable.
    pub path: Option<String>,
    /// Whether the dropped item is a folder.
    pub folder: bool,
    /// Why the item cannot be uploaded, if applicable.
    pub detail: String,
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
        return Err(tr!("native.destinationNotRegularFile"));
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
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(part)) if part == std::ffi::OsStr::new(name))
        && components.next().is_none()
        && !name.contains('\0')
        && (!cfg!(windows) || safe_windows_name(name))
}

fn safe_windows_name(name: &str) -> bool {
    if name.contains(|c| matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') || c < '\u{20}')
        || name.ends_with(['.', ' '])
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn dialog(remembered: &str) -> FileDialog {
    let dialog = FileDialog::new();
    match initial_dir(remembered, downloads()) {
        Some(path) => dialog.set_directory(path),
        None => dialog,
    }
}

fn as_string(path: PathBuf) -> Result<String, String> {
    path.into_os_string()
        .into_string()
        .map_err(|_| tr!("native.invalidPathEncoding"))
}

pub fn choose(
    upload: bool,
    folder: bool,
    name: &str,
    remembered: &str,
) -> Result<Option<Choice>, String> {
    let dialog = dialog(remembered);
    let paths: Vec<PathBuf>;
    let directory: PathBuf;
    if upload {
        paths = if folder {
            dialog
                .set_title(tr!("native.pickUploadFolders"))
                .pick_folders()
                .unwrap_or_default()
        } else {
            dialog
                .set_title(tr!("native.pickUploadFiles"))
                .pick_files()
                .unwrap_or_default()
        };
        let Some(first) = paths.first() else {
            return Ok(None);
        };
        directory = first
            .parent()
            .ok_or_else(|| tr!("native.uploadAtVolumeRoot"))?
            .into();
    } else if folder {
        if !safe_name(name) {
            return Err(tr!("native.unsupportedLocalFolder"));
        }
        let Some(parent) = dialog
            .set_title(tr!("native.pickDownloadFolder"))
            .pick_folder()
        else {
            return Ok(None);
        };
        paths = vec![parent.join(name)];
        directory = parent;
    } else {
        let suggested = if safe_name(name) { name } else { "download" };
        let Some(path) = dialog
            .set_title(tr!("native.pickSaveFile"))
            .set_file_name(suggested)
            .save_file()
        else {
            return Ok(None);
        };
        directory = path
            .parent()
            .ok_or_else(|| tr!("native.invalidDownloadDirectory"))?
            .into();
        paths = vec![path];
    }
    let existing = if !upload && !folder {
        stamp(&paths[0])?
    } else {
        String::new()
    };
    Ok(Some(Choice {
        paths: paths.into_iter().map(as_string).collect::<Result<_, _>>()?,
        directory: as_string(directory)?,
        existing,
    }))
}

pub fn choose_batch(names: Vec<String>, remembered: &str) -> Result<Option<BatchChoice>, String> {
    let Some(parent) = dialog(remembered)
        .set_title(tr!("native.pickBatchFolder"))
        .pick_folder()
    else {
        return Ok(None);
    };
    let items = names
        .into_iter()
        .map(|name| batch_download(&parent, name))
        .collect();
    Ok(Some(BatchChoice {
        directory: as_string(parent)?,
        items,
    }))
}

fn batch_download(parent: &Path, name: String) -> BatchDownload {
    let result = if safe_name(&name) {
        as_string(parent.join(&name))
    } else {
        Err(tr!("native.skippedUnsupportedName"))
    };
    match result {
        Ok(path) => BatchDownload {
            name,
            path: Some(path),
            detail: String::new(),
        },
        Err(detail) => BatchDownload {
            name,
            path: None,
            detail,
        },
    }
}

pub fn dropped(uris: Vec<String>) -> Vec<DroppedUpload> {
    uris.into_iter().map(|uri| dropped_upload(&uri)).collect()
}

fn dropped_upload(uri: &str) -> DroppedUpload {
    let mut item = DroppedUpload {
        name: tr!("native.droppedItem"),
        path: None,
        folder: false,
        detail: String::new(),
    };
    let result = (|| {
        let url = url::Url::parse(uri).map_err(|_| tr!("native.invalidDropPath"))?;
        if url.scheme() != "file" || url.query().is_some() || url.fragment().is_some() {
            return Err(tr!("native.invalidDropPath"));
        }
        let path = url
            .to_file_path()
            .map_err(|_| tr!("native.invalidDropPath"))?;
        item.name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| tr!("native.invalidDropName"))?
            .to_owned();
        let metadata =
            fs::metadata(&path).map_err(|error| tr!("native.dropAccessError", error = error))?;
        if !metadata.is_file() && !metadata.is_dir() {
            return Err(tr!("native.unsupportedUploadType"));
        }
        item.folder = metadata.is_dir();
        as_string(path)
    })();
    match result {
        Ok(path) => item.path = Some(path),
        Err(detail) => item.detail = detail,
    }
    item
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

#[test]
fn batch_destinations_use_only_a_single_safe_filename() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["../escape", "nested/file", ".", "a\0b"] {
        assert!(batch_download(temp.path(), name.into()).path.is_none());
    }
    for name in ["con.txt", "Lpt¹.log", "example. ", "log:stream"] {
        assert!(!safe_windows_name(name));
    }
    let choice = batch_download(temp.path(), "文件 #1.txt".into());
    assert_eq!(
        choice.path,
        temp.path().join("文件 #1.txt").to_str().map(str::to_owned)
    );
}

#[test]
fn dropped_urls_decode_names_and_distinguish_files_from_folders() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("文件 #1.txt");
    fs::write(&path, "sample").unwrap();
    let file = dropped_upload(url::Url::from_file_path(&path).unwrap().as_str());
    assert_eq!(file.name, "文件 #1.txt");
    assert_eq!(file.path.as_deref(), path.to_str());
    assert!(!file.folder);
    let folder = dropped_upload(url::Url::from_directory_path(temp.path()).unwrap().as_str());
    assert_eq!(Path::new(folder.path.as_ref().unwrap()), temp.path());
    assert!(folder.folder);
    assert!(
        dropped_upload("https://example.test/file.txt")
            .path
            .is_none()
    );
}
