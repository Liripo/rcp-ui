use super::{
    ConflictPolicy, CopyOutcome, CopyProgress, LocalKind, literal, local_kind, publish_local,
    remote_path, report, rex_copy_sources,
};
use crate::{Pane, connection, language::tr, picker, transfer_control::Gate};
use nsh_core::prelude::JsObject;
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

const BATCH_LIMIT: usize = 32;
// Leave room for argument quoting and the destination on Windows.
const SOURCE_ARGS_LIMIT: usize = 12 * 1024;

/// The local path and server basename of one regular file in a batch.
#[derive(Debug, Clone, PartialEq, Eq, JsObject)]
pub struct BatchItem {
    /// The transfer-queue ID used to cancel this item before publication.
    pub id: u64,
    /// The absolute local source or destination path.
    pub local: String,
    /// The basename in the terminal directory.
    pub name: String,
}

struct Candidate {
    id: u64,
    source: String,
    staged: PathBuf,
    destination: PathBuf,
}

/// Returns the outcomes for a prefix, or `None` when the transport cannot batch.
/// An empty prefix leaves every item for the individual copy path.
pub fn copy_batch(
    pane: &Pane,
    upload: bool,
    directory: &str,
    items: &[BatchItem],
    policy: ConflictPolicy,
    gate: &Gate,
) -> Result<Option<Vec<Result<CopyOutcome, String>>>, String> {
    report(CopyProgress::default());
    let local_server = pane.server.is_empty();
    // The remote Rex upload path has no private staging directory we can publish from.
    if upload && !local_server {
        return Ok(None);
    }
    if items.len() < 2 || policy == ConflictPolicy::Rename {
        return Ok(Some(Vec::new()));
    }
    if !local_server
        && !matches!(
            connection::RUNTIME.block_on(connection::session(&pane.server)),
            Ok(None)
        )
    {
        return Ok(None);
    }
    let parent = if upload {
        Path::new(directory)
    } else {
        let Some(parent) = Path::new(&items[0].local).parent() else {
            return Ok(Some(Vec::new()));
        };
        parent
    };
    if !parent.is_absolute() {
        return Ok(Some(Vec::new()));
    }
    let Ok(staging) = tempfile::Builder::new()
        .prefix(".rcp-ui-")
        .tempdir_in(parent)
    else {
        return Ok(Some(Vec::new()));
    };
    let prefix = candidates(
        local_server,
        upload,
        directory,
        items,
        parent,
        staging.path(),
    );
    if prefix.len() < 2
        || prefix
            .iter()
            .any(|candidate| fs::remove_file(&candidate.staged).is_err())
    {
        return Ok(Some(Vec::new()));
    }
    let Some(destination) = staging_destination(upload, directory, staging.path()) else {
        return Ok(Some(Vec::new()));
    };

    let copy = rex_copy_sources(
        pane,
        prefix.iter().map(|candidate| candidate.source.as_str()),
        &destination,
        false,
    );
    if gate.is_cancelled() {
        return Err(tr!("native.cancelledTransfer"));
    }
    if copy.is_err()
        || prefix
            .iter()
            .any(|candidate| !regular_file(&candidate.staged))
    {
        // The entire transfer was private. Individual copies isolate the error
        // and let the unaffected siblings proceed.
        return Ok(Some(Vec::new()));
    }
    connection::RUNTIME
        .block_on(gate.begin_commit())
        .map_err(|error| error.to_string())?;
    Ok(Some(publish(prefix, policy, gate)))
}

fn candidates(
    local_server: bool,
    upload: bool,
    directory: &str,
    items: &[BatchItem],
    parent: &Path,
    staging: &Path,
) -> Vec<Candidate> {
    let mut prefix = Vec::new();
    let mut source_args_bytes = 0;
    for item in items.iter().take(BATCH_LIMIT) {
        let local = Path::new(&item.local);
        if !local.is_absolute()
            || !picker::safe_name(&item.name)
            || local.file_name().and_then(|name| name.to_str()) != Some(&item.name)
            || (!upload && local.parent() != Some(parent))
        {
            break;
        }
        let in_terminal = Path::new(directory).join(&item.name);
        let (source, destination) = if upload {
            if !regular_file(local) {
                break;
            }
            (item.local.clone(), in_terminal)
        } else {
            if local_server && !regular_file(&in_terminal) {
                break;
            }
            let Ok(remote) = remote_path(directory, &item.name) else {
                break;
            };
            (format!(":{}", literal(&remote)), local.to_path_buf())
        };
        // Leave existing targets to the individual path so its conflict policy
        // and prompts run in queue order.
        if !matches!(local_kind(&destination), Ok(None)) {
            break;
        }
        source_args_bytes += source.len() + 3;
        if source_args_bytes > SOURCE_ARGS_LIMIT {
            break;
        }
        let staged = staging.join(&item.name);
        // Use the destination filesystem's actual filename equality, including
        // case and Unicode normalization, before giving Rex multiple sources.
        if OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .is_err()
        {
            break;
        }
        prefix.push(Candidate {
            id: item.id,
            source,
            staged,
            destination,
        });
    }
    prefix
}

fn staging_destination(upload: bool, directory: &str, staging: &Path) -> Option<String> {
    if upload {
        let basename = staging.file_name()?.to_str()?;
        let remote = remote_path(directory, basename).ok()?;
        Some(format!(":{remote}/"))
    } else {
        staging.to_str().map(str::to_owned)
    }
}

fn regular_file(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_file())
}

fn publish(
    prefix: Vec<Candidate>,
    policy: ConflictPolicy,
    gate: &Gate,
) -> Vec<Result<CopyOutcome, String>> {
    let mut results = Vec::with_capacity(prefix.len());
    for candidate in prefix {
        if gate.skip_batch_item(candidate.id) {
            results.push(Ok(CopyOutcome::Cancelled));
            continue;
        }
        let result = publish_local(
            &candidate.staged,
            &candidate.destination,
            LocalKind::Leaf,
            policy,
        );
        let conflict = matches!(result, Ok(CopyOutcome::Conflict { .. }));
        results.push(result);
        if conflict {
            break;
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(directory: &Path, names: &[&str]) -> Vec<BatchItem> {
        names
            .iter()
            .enumerate()
            .map(|(index, name)| BatchItem {
                id: index as u64 + 1,
                local: directory.join(name).to_str().unwrap().to_owned(),
                name: (*name).to_owned(),
            })
            .collect()
    }

    #[test]
    fn preflight_keeps_the_prefix_before_an_existing_target() {
        let source = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir_in(dest.path()).unwrap();
        let names = ["first", "second", "conflict", "last"];
        for name in names {
            fs::write(source.path().join(name), name).unwrap();
        }
        fs::write(dest.path().join("conflict"), "original").unwrap();
        let prefix = candidates(
            true,
            true,
            dest.path().to_str().unwrap(),
            &items(source.path(), &names),
            dest.path(),
            staging.path(),
        );
        assert_eq!(prefix.len(), 2);
        assert!(!dest.path().join("first").exists());
        assert_eq!(fs::read(dest.path().join("conflict")).unwrap(), b"original");
        assert!(!staging.path().join("last").exists());
    }

    #[test]
    fn publication_preserves_cancelled_files_and_stops_at_a_late_conflict() {
        let dest = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir_in(dest.path()).unwrap();
        let prefix = ["first", "cancelled", "conflict", "next"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let staged = staging.path().join(name);
                fs::write(&staged, name).unwrap();
                Candidate {
                    id: index as u64 + 1,
                    source: String::new(),
                    staged,
                    destination: dest.path().join(name),
                }
            })
            .collect();
        fs::write(dest.path().join("cancelled"), "kept").unwrap();
        fs::write(dest.path().join("conflict"), "racing writer").unwrap();
        let gate = Gate::for_batch(1..=4);
        connection::RUNTIME.block_on(gate.begin_commit()).unwrap();
        assert!(gate.cancel_batch_item(2));
        assert_eq!(
            publish(prefix, ConflictPolicy::Ask, &gate),
            vec![
                Ok(CopyOutcome::Completed),
                Ok(CopyOutcome::Cancelled),
                Ok(CopyOutcome::Conflict { overwrite: true }),
            ]
        );
        assert!(!gate.cancel_batch_item(1));
        assert_eq!(fs::read(dest.path().join("first")).unwrap(), b"first");
        assert_eq!(fs::read(dest.path().join("cancelled")).unwrap(), b"kept");
        assert_eq!(
            fs::read(dest.path().join("conflict")).unwrap(),
            b"racing writer"
        );
        assert!(!dest.path().join("next").exists());
    }

    #[test]
    #[ignore = "requires a running local Rex session; see README"]
    fn local_rex_roundtrip_batched_files() {
        let pane = Pane {
            server: String::new(),
            session: std::env::var("RCP_TEST_SESSION").expect("RCP_TEST_SESSION"),
            block: std::env::var("RCP_TEST_BLOCK").expect("RCP_TEST_BLOCK"),
        };
        crate::validate(&pane).unwrap();
        let source = tempfile::tempdir().unwrap();
        let terminal_directory = tempfile::tempdir().unwrap();
        let download_directory = tempfile::tempdir().unwrap();
        let directory = terminal_directory.path().to_str().unwrap();
        let names = ["空 格 [1].txt", "second.txt"];
        for name in names {
            fs::write(source.path().join(name), name).unwrap();
        }
        for (upload, local) in [(true, source.path()), (false, download_directory.path())] {
            assert_eq!(
                copy_batch(
                    &pane,
                    upload,
                    directory,
                    &items(local, &names),
                    ConflictPolicy::Ask,
                    &Gate::for_batch([1, 2]),
                )
                .unwrap(),
                Some(vec![Ok(CopyOutcome::Completed), Ok(CopyOutcome::Completed)])
            );
        }
        for name in names {
            assert_eq!(
                fs::read(download_directory.path().join(name)).unwrap(),
                name.as_bytes()
            );
        }
    }
}
