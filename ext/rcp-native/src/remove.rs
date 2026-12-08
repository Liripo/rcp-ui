use super::{Pane, connection, picker, sftp, transfer};
use crate::language::tr;
use anyhow::{Context, Result};
use russh_sftp::client::SftpSession;
use std::{fs, path::Path};

fn local(path: &Path) -> std::io::Result<()> {
    let kind = path.symlink_metadata()?.file_type();
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if kind.is_symlink_dir() {
            return fs::remove_dir(path);
        }
    }
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

async fn remote(session: &SftpSession, path: String) -> Result<()> {
    let mut pending = vec![(path, false)];
    while let Some((path, visited)) = pending.pop() {
        if visited {
            session.remove_dir(&path).await?;
        } else if session.symlink_metadata(&path).await?.file_type().is_dir() {
            let children = session.read_dir(&path).await?;
            pending.push((path.clone(), true));
            for child in children {
                let name = child
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!(tr!("native.invalidFilenameEncoding")))?;
                sftp::child_name(&name)?;
                pending.push((
                    transfer::remote_path(&path, &name).map_err(anyhow::Error::msg)?,
                    false,
                ));
            }
        } else {
            session.remove_file(&path).await?;
        }
    }
    Ok(())
}

pub fn entries(
    pane: &Pane,
    directory: &str,
    names: Vec<String>,
) -> std::result::Result<Vec<String>, String> {
    super::validate(pane)?;
    for name in &names {
        sftp::child_name(name).map_err(|error| error.to_string())?;
    }
    if pane.server.is_empty() {
        let directory = Path::new(directory);
        if !directory.is_absolute() || !names.iter().all(|name| picker::safe_name(name)) {
            return Err(tr!("native.invalidLocalFilePath"));
        }
        return Ok(names
            .into_iter()
            .filter_map(|name| {
                local(&directory.join(&name))
                    .err()
                    .map(|error| format!("{name}：{error}"))
            })
            .collect());
    }
    let paths = names
        .iter()
        .map(|name| transfer::remote_path(directory, name))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    connection::RUNTIME
        .block_on(async {
            let session = connection::session(&pane.server)
                .await?
                .context(tr!("native.unsupportedDelete"))?;
            let mut failures = Vec::new();
            for (name, path) in names.into_iter().zip(paths) {
                if let Err(error) = remote(&session, path).await {
                    connection::failed(&pane.server, &session, &error).await;
                    failures.push(format!("{name}：{error:#}"));
                }
            }
            Ok::<_, anyhow::Error>(failures)
        })
        .map_err(|error| format!("{error:#}"))
}
