use super::{Entry, Pane, connection, sftp::child_name, transfer::remote_path};
use crate::language::tr;
use anyhow::{Result, ensure};
use nsh_core::prelude::*;
use russh_sftp::protocol::FileType;
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct FileProperties {
    /// The kind of directory entry.
    pub kind: String,
    /// Bytes for a regular file.
    pub size: Option<u64>,
    /// Last modification time in seconds since the UNIX epoch.
    pub modified: Option<u64>,
    /// POSIX permission bits as an octal string, when available.
    pub permissions: Option<String>,
    /// Numeric user ID when the filesystem reports it.
    pub uid: Option<u32>,
    /// Numeric group ID when the filesystem reports it.
    pub gid: Option<u32>,
    /// The literal symbolic link's destination.
    pub link_target: Option<String>,
}

fn kind(file: bool, link: bool) -> String {
    if link {
        "symlink"
    } else if file {
        "file"
    } else {
        "folder"
    }
    .into()
}

fn fallback_properties(entry: &Entry) -> FileProperties {
    FileProperties {
        kind: kind(entry.file, entry.symlink),
        size: entry.size,
        modified: None,
        permissions: None,
        uid: None,
        gid: None,
        link_target: None,
    }
}

fn local_properties(path: &Path) -> Result<FileProperties> {
    let metadata = fs::symlink_metadata(path)?;
    let file_type = metadata.file_type();
    #[cfg(unix)]
    let (permissions, uid, gid) = {
        use std::os::unix::fs::MetadataExt;
        (
            Some(metadata.mode()),
            Some(metadata.uid()),
            Some(metadata.gid()),
        )
    };
    #[cfg(not(unix))]
    let (permissions, uid, gid) = (None, None, None);

    Ok(FileProperties {
        kind: if file_type.is_file() || file_type.is_dir() || file_type.is_symlink() {
            kind(file_type.is_file(), file_type.is_symlink())
        } else {
            "special".into()
        },
        size: file_type.is_file().then(|| metadata.len()),
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs()),
        permissions: permissions.map(octal_mode),
        uid,
        gid,
        link_target: file_type
            .is_symlink()
            .then(|| fs::read_link(path).map(|target| target.to_string_lossy().into_owned()))
            .transpose()?,
    })
}

fn octal_mode(mode: u32) -> String {
    format!("{:04o}", mode & 0o7777)
}

fn local_path(directory: &str, name: &str) -> Result<PathBuf> {
    let directory = Path::new(directory);
    ensure!(
        directory.is_absolute(),
        tr!("native.nonAbsoluteLocalDirectory")
    );
    ensure!(
        super::picker::safe_name(name),
        tr!("native.invalidLocalFilename")
    );
    Ok(directory.join(name))
}

pub fn properties(pane: &Pane, directory: &str, entry: &Entry) -> Result<FileProperties, String> {
    let result = if pane.server.is_empty() {
        local_path(directory, &entry.name).and_then(|path| local_properties(&path))
    } else {
        connection::RUNTIME.block_on(async {
            child_name(&entry.name)?;
            let path = remote_path(directory, &entry.name).map_err(anyhow::Error::msg)?;
            let Some(sftp) = connection::session(&pane.server).await? else {
                return Ok(fallback_properties(entry));
            };
            let result = async {
                let attrs = sftp.symlink_metadata(&path).await?;
                let file_type = attrs.file_type();
                let link_target = if file_type.is_symlink() {
                    Some(sftp.read_link(&path).await?.to_string_lossy().into_owned())
                } else {
                    None
                };
                Ok(FileProperties {
                    kind: if file_type == FileType::Other {
                        "special".into()
                    } else {
                        kind(file_type.is_file(), file_type.is_symlink())
                    },
                    size: if file_type.is_file() {
                        attrs.size
                    } else {
                        None
                    },
                    modified: attrs.mtime.map(u64::from),
                    permissions: attrs.permissions.map(octal_mode),
                    uid: attrs.uid,
                    gid: attrs.gid,
                    link_target,
                })
            }
            .await;
            if let Err(error) = &result {
                connection::failed(&pane.server, &sftp, error).await;
            }
            result
        })
    };
    result.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn properties_report_the_link_instead_of_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let directory = dir.path().to_str().unwrap();
        fs::write(dir.path().join("target"), b"contents").unwrap();
        std::os::unix::fs::symlink("target", dir.path().join("link")).unwrap();
        let pane = Pane::default();
        let entry = Entry {
            name: "link".into(),
            ..Entry::default()
        };
        let info = properties(&pane, directory, &entry).unwrap();
        assert_eq!(info.kind, "symlink");
        assert_eq!(info.link_target.as_deref(), Some("target"));
    }
}
