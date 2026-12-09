//! Desktop bridge for the active Rex terminal and its local file picker.
mod connection;
mod language;
#[cfg(test)]
mod live_sftp;
mod picker;
mod properties;
mod remove;
mod rename;
mod reveal;
mod sftp;
mod shortcut;
mod terminal_session;
mod transfer;
mod transfer_control;
#[cfg(windows)]
mod window_activation;

use language::tr;
use nsh_core::prelude::*;
use picker::{BatchChoice, Choice, DroppedUpload};
use serde::Deserialize;
use std::{path::PathBuf, process::Command};

#[native_module("rcp-native")]
fn native(registry: &mut Registry) {
    registry.module::<Rex>();
}

/// A terminal pane selected by the Rex shortcut.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Pane {
    /// A configured host label, or an empty string for the local server.
    pub server: String,
    /// The Rex session ID.
    pub session: String,
    /// The Rex block ID.
    pub block: String,
}

/// One item from terminal.list_dir.
#[derive(Clone, Debug, Default, PartialEq, JsObject, Deserialize)]
pub struct Entry {
    /// The basename, exactly as Rex reported it.
    pub name: String,
    /// A file or symlink pointing to a file.
    #[serde(default)]
    pub file: bool,
    /// The entry is a symbolic link.
    #[serde(default)]
    pub symlink: bool,
    /// Size in bytes for a regular file, or null when unavailable.
    #[serde(default)]
    pub size: Option<u64>,
}

/// A directory snapshot.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Directory {
    /// The server's absolute directory.
    pub path: String,
    /// Directory contents, folders first.
    pub entries: Vec<Entry>,
    /// Rex reached its result limit.
    pub truncated: bool,
}

/// The outcome of a transfer that reached a known final state.
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct CopyResult {
    /// `completed`, `cancelled`, `skipped`, `conflict` or `failed`.
    pub state: String,
    /// Progress at completion or the reason an item was skipped or cancelled.
    pub detail: String,
    /// Whether the existing target can be overwritten.
    pub overwrite: bool,
    /// The actual saved path when a download was renamed.
    pub destination: Option<String>,
}

fn copy_result(
    outcome: Result<transfer::CopyOutcome, String>,
    cancelled: bool,
    completed_detail: String,
) -> Result<CopyResult, String> {
    use transfer::CopyOutcome;
    let (state, detail, overwrite, destination) = match outcome {
        Ok(CopyOutcome::Completed) => ("completed", completed_detail, false, None),
        Ok(CopyOutcome::Renamed(path)) => {
            let detail = tr!("native.copyRenamed", path = &path);
            ("completed", detail, false, Some(path))
        }
        Ok(CopyOutcome::Conflict { overwrite }) => (
            "conflict",
            tr!("transfer.destinationExists"),
            overwrite,
            None,
        ),
        Ok(CopyOutcome::Skipped(detail)) => ("skipped", detail, false, None),
        Ok(CopyOutcome::Cancelled) => ("cancelled", tr!("native.cancelledTransfer"), false, None),
        Err(detail) if cancelled => ("cancelled", detail, false, None),
        Err(detail) => return Err(detail),
    };
    Ok(CopyResult {
        state: state.into(),
        detail,
        overwrite,
        destination,
    })
}

fn binary() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let helper = "Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";
        let mut apps = vec![PathBuf::from("/Applications")];
        if let Some(home) = dirs::home_dir() {
            apps.push(home.join("Applications"));
        }
        if let Some(p) = apps
            .into_iter()
            .map(|d| d.join(helper))
            .find(|p| p.is_file())
        {
            return p;
        }
    }
    #[cfg(windows)]
    {
        return windows_binary(
            std::env::var_os("ProgramFiles").as_deref(),
            std::env::var_os("LOCALAPPDATA").as_deref(),
            std::env::var_os("PATH").as_deref(),
        );
    }
    #[cfg(not(windows))]
    "rex".into()
}

#[cfg(windows)]
fn windows_binary(
    program_files: Option<&std::ffi::OsStr>,
    local_appdata: Option<&std::ffi::OsStr>,
    path: Option<&std::ffi::OsStr>,
) -> PathBuf {
    let mut candidates = Vec::new();
    if let Some(root) = local_appdata {
        candidates.push(PathBuf::from(root).join("Superlogical/Rex/bin/rex-server.exe"));
    }
    if let Some(root) = program_files {
        candidates.push(PathBuf::from(root).join("Rex/bin/rex-server.exe"));
        candidates.push(PathBuf::from(root).join("Superlogical/Rex/bin/rex-server.exe"));
    }
    if let Some(path) = path {
        for dir in std::env::split_paths(path) {
            candidates.push(dir.join("rex-server.exe"));
            candidates.push(dir.join("bin/rex-server.exe"));
        }
    }
    if let Some(root) = program_files {
        candidates.push(PathBuf::from(root).join("Rex Server/rex.exe"));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| "rex".into())
}

fn rex(server: &str) -> Command {
    let mut cmd = Command::new(binary());
    configure_process(&mut cmd);
    cmd.args(["--autostart=false", "--color", "never"]);
    if !server.is_empty() {
        cmd.args(["-S", server]);
    }
    cmd
}

fn configure_process(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for key in ["REX_SERVER", "REX_SESSION", "REX_BLOCK", "REX_CLIENT"] {
        cmd.env_remove(key);
    }
}

fn output(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let out = cmd
        .output()
        .map_err(|e| tr!("native.rexStart", error = e))?;
    checked_output(out)
}

fn checked_output(out: std::process::Output) -> Result<Vec<u8>, String> {
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = [stdout.trim(), stderr.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Err(if detail.is_empty() {
            format!("Rex：{}", out.status)
        } else {
            detail
        })
    }
}

fn valid_id(id: &str, kind: &str) -> bool {
    let id = id.strip_prefix(kind).unwrap_or(id);
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn validate(pane: &Pane) -> Result<Option<connection::Host>, String> {
    if !valid_id(&pane.session, "session:") || !valid_id(&pane.block, "block:") {
        return Err(tr!("native.invalidRexSession"));
    }
    if pane.server.is_empty() {
        return Ok(None);
    }
    // -S also accepts network addresses. Only a label already paired in Rex may come from a link.
    connection::paired_host(&pane.server)?
        .map(Some)
        .ok_or_else(|| tr!("native.unpairedHost"))
}

#[derive(Deserialize)]
struct RexDirectory {
    path: String,
    status: String,
    entries: Option<Vec<Entry>>,
    #[serde(default)]
    truncated: bool,
}

impl RexDirectory {
    fn checked(self) -> Result<Self, String> {
        if self.status != "ok" {
            return Err(tr!(
                "native.rexRead",
                path = &self.path,
                status = &self.status
            ));
        }
        Ok(self)
    }
}

fn rex_directory(
    pane: &Pane,
    path: &str,
    prefix: &str,
    files: bool,
) -> Result<RexDirectory, String> {
    if let Some(reply) = terminal_session::query(pane, path, prefix, files) {
        return reply.checked();
    }
    let args = serde_json::json!({"files":files,"path":path,"prefix":prefix}).to_string();
    let bytes = output(rex(&pane.server).args([
        "block",
        "call",
        "-s",
        &pane.session,
        "-b",
        &pane.block,
        "list_dir",
        &args,
    ]))?;
    let reply: RexDirectory =
        serde_json::from_slice(&bytes).map_err(|e| tr!("native.invalidRexDirectory", error = e))?;
    reply.checked()
}

fn terminal_path(pane: &Pane) -> Result<String, String> {
    let path = rex_directory(pane, "", "/", false)?.path;
    if path.is_empty() {
        return Err(tr!("native.missingTerminalDirectory"));
    }
    Ok(path)
}

fn listing(pane: &Pane, path: &str, prefix: &str) -> Result<Directory, String> {
    listing_with_terminal_path(pane, path, prefix, None, || terminal_path(pane))
}

fn listing_with_terminal_path(
    pane: &Pane,
    path: &str,
    prefix: &str,
    validated_host: Option<&connection::Host>,
    resolve_path: impl FnOnce() -> Result<String, String>,
) -> Result<Directory, String> {
    let home_suffix = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\"))
        .or_else(|| (path == "~").then_some(""));
    let local_home;
    let path = if let (true, Some(suffix)) = (pane.server.is_empty(), home_suffix) {
        let home = dirs::home_dir().ok_or_else(|| tr!("native.missingHome"))?;
        local_home = if suffix.is_empty() {
            home
        } else {
            home.join(suffix.trim_start_matches(['/', '\\']))
        };
        local_home
            .to_str()
            .ok_or_else(|| tr!("native.invalidLocalHomeEncoding"))?
    } else {
        path
    };
    if !pane.server.is_empty()
        && let Some(directory) = sftp::listing(&pane.server, prefix, validated_host, || {
            if path.is_empty() {
                resolve_path()
            } else {
                Ok(path.to_owned())
            }
        })?
    {
        return Ok(directory);
    }
    let reply = rex_directory(pane, path, prefix, true)?;
    let mut entries = reply.entries.unwrap_or_default();
    if pane.server.is_empty() {
        for entry in &mut entries {
            if entry.file {
                entry.size = std::fs::metadata(std::path::Path::new(&reply.path).join(&entry.name))
                    .ok()
                    .filter(|metadata| metadata.is_file())
                    .map(|metadata| metadata.len());
            }
        }
    }
    entries.sort_by_cached_key(|e| (e.file, e.name.to_lowercase(), e.name.clone()));
    Ok(Directory {
        path: reply.path,
        truncated: reply.truncated,
        entries,
    })
}

async fn worker<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(job).await.map_err(|e| e.to_string())?
}

/// Reads Rex directories and copies items through Rex.
#[module]
pub struct Rex;

/// The saved key and whether the shortcut targets this app.
#[derive(JsObject)]
pub struct ShortcutState {
    pub key: Option<String>,
    pub configured: bool,
    pub update_error: Option<String>,
}

#[module]
impl Rex {
    /// Completes a user-requested activation after the desktop window is shown.
    pub async fn activate_main_window() -> Result<bool, String> {
        #[cfg(windows)]
        return worker(window_activation::activate).await;
        #[cfg(not(windows))]
        Ok(true)
    }

    /// Sets the language for native dialogs and diagnostics.
    pub fn set_language(language: String) {
        language::select(&language);
    }

    /// Shows the macOS Dock icon while the file panel is open and hides it in the tray.
    pub fn set_dock_icon_visible(visible: bool, cx: &mut ModuleCx) {
        #[cfg(target_os = "macos")]
        drop(cx.run_on_main_thread(move || {
            use objc2::MainThreadMarker;
            use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

            let Some(main_thread) = MainThreadMarker::new() else {
                return;
            };
            let app = NSApplication::sharedApplication(main_thread);
            let current = app.activationPolicy();
            let policy = if visible {
                NSApplicationActivationPolicy::Regular
            } else {
                NSApplicationActivationPolicy::Accessory
            };
            if current != NSApplicationActivationPolicy::Prohibited && current != policy {
                app.setActivationPolicy(policy);
            }
        }));
        #[cfg(not(target_os = "macos"))]
        let _ = (visible, cx);
    }

    /// Closes the app's shared connections at shutdown.
    pub async fn disconnect() {
        let _ = blocking(|| {
            transfer_control::cancel_active();
            terminal_session::bind(None);
            connection::close();
        })
        .await;
    }
    /// Verifies the launch context before connecting to its server.
    pub async fn connect(pane: Pane) -> Result<Directory, String> {
        worker(move || {
            let host = validate(&pane)?;
            terminal_session::bind(Some(&pane));
            let host = host.as_ref();
            if host.and_then(connection::Host::sftp_destination).is_some() {
                return std::thread::scope(|scope| {
                    let terminal = scope.spawn(|| terminal_path(&pane));
                    listing_with_terminal_path(&pane, "", "", host, || {
                        terminal
                            .join()
                            .map_err(|_| tr!("native.terminalDirectoryFailed"))?
                    })
                });
            }
            listing_with_terminal_path(&pane, "", "", host, || terminal_path(&pane))
        })
        .await
    }
    /// Reads a directory of the connected terminal. An empty path uses its current directory.
    pub async fn list(pane: Pane, path: String) -> Result<Directory, String> {
        worker(move || listing(&pane, &path, "")).await
    }
    /// Reads the current working directory reported by the bound Rex terminal.
    pub async fn terminal_directory(pane: Pane) -> Result<String, String> {
        worker(move || terminal_path(&pane)).await
    }
    /// Reads file metadata for the selected directory entry.
    pub async fn file_properties(
        pane: Pane,
        directory: String,
        entry: Entry,
    ) -> Result<properties::FileProperties, String> {
        worker(move || properties::properties(&pane, &directory, &entry)).await
    }
    /// Renames one entry within its directory without replacing an existing entry.
    pub async fn rename(
        pane: Pane,
        directory: String,
        old_name: String,
        new_name: String,
    ) -> Result<(), String> {
        worker(move || rename::entry(&pane, &directory, &old_name, &new_name)).await
    }
    /// Removes the named directory entries and returns the failures, if any.
    pub async fn remove_entries(
        pane: Pane,
        directory: String,
        names: Vec<String>,
    ) -> Result<Vec<String>, String> {
        worker(move || remove::entries(&pane, &directory, names)).await
    }
    /// Opens the desktop's file, folder or Save As dialog. Cancellation returns null.
    pub async fn pick(
        upload: bool,
        folder: bool,
        name: String,
        remembered: String,
    ) -> Result<Option<Choice>, String> {
        worker(move || picker::choose(upload, folder, &name, &remembered)).await
    }
    /// Chooses one destination directory for selected remote entries. Cancellation returns null.
    pub async fn pick_batch_downloads(
        names: Vec<String>,
        remembered: String,
    ) -> Result<Option<BatchChoice>, String> {
        worker(move || picker::choose_batch(names, &remembered)).await
    }
    /// Selects the downloaded file or folder in the local file manager.
    pub async fn reveal_download(path: String) -> Result<(), String> {
        worker(move || reveal::download(std::path::Path::new(&path))).await
    }
    /// Decodes dropped system file URLs and determines each item's type.
    pub async fn dropped_uploads(uris: Vec<String>) -> Result<Vec<DroppedUpload>, String> {
        worker(move || Ok(picker::dropped(uris))).await
    }
    /// The last local directory if it still exists, otherwise the user's Downloads folder.
    pub fn start_directory(remembered: String) -> String {
        picker::start(&remembered)
    }
    /// Lists installed font families for the appearance settings.
    pub async fn installed_fonts() -> Result<Vec<String>, String> {
        worker(|| {
            let mut database = fontdb::Database::new();
            database.load_system_fonts();
            let mut families = database
                .faces()
                .filter_map(|face| face.families.first())
                .map(|(name, _)| name.trim())
                .filter(|name| !name.is_empty() && !name.starts_with('.'))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            families.sort_by_cached_key(|name| name.to_lowercase());
            families.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
            Ok(families)
        })
        .await
    }
    /// Reads the local Rex client's macOS appearance setting, if available.
    pub async fn interface_appearance() -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            worker(|| {
                let value = output(Command::new("/usr/bin/defaults").args([
                    "read",
                    "com.superlogical.rex",
                    "Workspace.appearance",
                ]))?;
                Ok(std::str::from_utf8(&value)
                    .ok()
                    .map(str::trim)
                    .filter(|mode| matches!(*mode, "auto" | "light" | "dark"))
                    .map(str::to_owned))
            })
            .await
            .ok()
            .flatten()
        }
        #[cfg(not(target_os = "macos"))]
        None
    }
    /// Installs the bundled shortcut and reloads the local Rex configuration.
    pub async fn enable_shortcut() -> Result<(), String> {
        worker(shortcut::install).await
    }
    /// Reads the saved Rex shortcut and whether it is configured for this app.
    pub async fn current_shortcut() -> Result<ShortcutState, String> {
        worker(shortcut::current).await
    }
    /// Whether the saved Rex shortcut configuration targets this app window.
    pub async fn shortcut_enabled() -> Result<bool, String> {
        worker(shortcut::enabled).await
    }
    /// Changes the bundled Rex shortcut and reloads it in the local Rex server.
    pub async fn set_shortcut(key: String) -> Result<String, String> {
        worker(move || shortcut::set(&key)).await
    }
    /// Whether the app runs inside a NSH development host.
    pub fn is_development() -> bool {
        shortcut::is_development()
    }
    /// Consumes one shortcut request for this development window.
    pub fn development_link() -> Option<String> {
        shortcut::take_development_link()
    }
    /// Removes this development window's shortcut inbox.
    pub fn close_development() {
        shortcut::close_development();
    }
    /// Copies one entry. The caller serializes jobs and retains their pane.
    pub async fn copy(
        id: u64,
        pane: Pane,
        upload: bool,
        local: String,
        directory: String,
        name: String,
        folder: bool,
        existing: String,
        conflict_policy: String,
    ) -> Result<CopyResult, String> {
        worker(move || {
            let policy = transfer::ConflictPolicy::try_from(conflict_policy.as_str())?;
            transfer_control::run(id, |gate| {
                let result = transfer::copy_job(
                    &pane, upload, &local, &directory, &name, folder, &existing, policy, gate,
                );
                copy_result(result, gate.is_cancelled(), transfer::progress())
            })
        })
        .await
    }
    /// Copies a compatible prefix in one Rex command. Empty slots stay queued. Null means unsupported.
    pub async fn copy_batch(
        id: u64,
        pane: Pane,
        upload: bool,
        directory: String,
        items: Vec<transfer::BatchItem>,
        conflict_policy: String,
    ) -> Result<Option<Vec<Option<CopyResult>>>, String> {
        worker(move || {
            let policy = transfer::ConflictPolicy::try_from(conflict_policy.as_str())?;
            transfer_control::run_batch(id, items.iter().map(|item| item.id), |gate| {
                let results =
                    transfer::copy_batch(&pane, upload, &directory, &items, policy, gate)?;
                let cancelled = gate.finish_batch_items();
                let convert = |outcome| {
                    copy_result(outcome, gate.is_cancelled(), String::new()).unwrap_or_else(
                        |detail| CopyResult {
                            state: "failed".into(),
                            detail,
                            overwrite: false,
                            destination: None,
                        },
                    )
                };
                if cancelled.is_empty() {
                    return Ok(
                        results.map(|results| results.into_iter().map(convert).map(Some).collect())
                    );
                }
                let mut results = results.unwrap_or_default().into_iter();
                Ok(Some(
                    items
                        .iter()
                        .map(|item| {
                            let result = results.next();
                            if cancelled.contains(&item.id) {
                                Some(convert(Ok(transfer::CopyOutcome::Cancelled)))
                            } else {
                                result.map(convert)
                            }
                        })
                        .collect(),
                ))
            })
        })
        .await
    }
    /// Allocates a task identifier unique in this app process.
    pub fn next_transfer_id() -> u64 {
        transfer_control::next_id()
    }
    /// The confirmed SFTP control state, or unavailable for other transports.
    pub fn transfer_state(id: u64) -> String {
        transfer_control::state(id)
    }
    /// Requests pause or resume for the matching active SFTP task.
    pub fn set_transfer_paused(id: u64, paused: bool) -> bool {
        transfer_control::set_paused(id, paused)
    }
    /// Requests cancellation of a SFTP task or staged Rex batch member before publication.
    pub fn cancel_transfer(id: u64) -> bool {
        transfer_control::cancel(id)
    }
    /// Last byte count reported by the running copy.
    pub fn progress() -> String {
        transfer::progress()
    }

    /// Last byte counts and display status reported by the running copy.
    pub fn copy_progress() -> transfer::CopyProgress {
        transfer::copy_progress()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn windows_uses_bundled_cli_instead_of_desktop_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Superlogical/Rex");
        std::fs::create_dir_all(app.join("bin")).unwrap();
        std::fs::write(app.join("rex.exe"), "desktop launcher").unwrap();
        let cli = app.join("bin/rex-server.exe");
        std::fs::write(&cli, "console CLI").unwrap();
        assert_eq!(
            windows_binary(None, Some(dir.path().as_os_str()), None),
            cli
        );
        let path = std::env::join_paths([&app]).unwrap();
        assert_eq!(windows_binary(None, None, Some(&path)), cli);
    }

    #[test]
    fn failed_commands_preserve_stdout_diagnostics() {
        #[cfg(windows)]
        let mut cmd = {
            let mut cmd = Command::new("cmd");
            cmd.args(["/D", "/C", "echo error: Rex SFTP executable not found&echo Error: the configuration has errors 1>&2&exit /b 1"]);
            cmd
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "printf 'error: Rex SFTP executable not found\\n'; printf 'Error: the configuration has errors\\n' >&2; exit 1"]);
            cmd
        };
        let error = output(&mut cmd).unwrap_err();
        assert!(
            error.contains("Rex SFTP executable not found"),
            "Actual error: {error}"
        );
        assert!(error.contains("the configuration has errors"));
    }
}
