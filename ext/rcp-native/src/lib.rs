//! Desktop bridge for the active Rex terminal and its local file picker.
mod connection;
#[cfg(test)]
mod live_sftp;
mod picker;
mod rename;
mod sftp;
mod shortcut;
mod transfer;
mod transfer_control;

use nsh_core::prelude::*;
use picker::Choice;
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
    let out = cmd.output().map_err(|e| format!("无法运行 Rex：{e}"))?;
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

fn validate(pane: &Pane) -> Result<(), String> {
    if !valid_id(&pane.session, "session:") || !valid_id(&pane.block, "block:") {
        return Err("无效的 Rex 会话链接".into());
    }
    if pane.server.is_empty() {
        return Ok(());
    }
    // -S also accepts network addresses. Only a label already paired in Rex may come from a link.
    if connection::known(&pane.server)? {
        Ok(())
    } else {
        Err("Rex 未配对此主机，请在 Remote Hosts 中检查连接".into())
    }
}

fn listing(pane: &Pane, path: &str, prefix: &str) -> Result<Directory, String> {
    let args = serde_json::json!({"files":true,"path":path,"prefix":prefix}).to_string();
    if !path.is_empty() {
        if let Some(directory) = sftp::listing(&pane.server, path, prefix)? {
            return Ok(directory);
        }
    }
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
    #[derive(Deserialize)]
    struct Reply {
        path: String,
        status: String,
        entries: Option<Vec<Entry>>,
        truncated: bool,
    }
    let reply: Reply =
        serde_json::from_slice(&bytes).map_err(|e| format!("Rex 目录响应无效：{e}"))?;
    if reply.status != "ok" {
        return Err(format!("无法读取 {} ({})", reply.path, reply.status));
    }
    if let Some(directory) = sftp::listing(&pane.server, &reply.path, prefix)? {
        return Ok(directory);
    }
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

#[module]
impl Rex {
    /// Closes the app's shared SFTP sessions at shutdown.
    pub fn disconnect() {
        transfer_control::cancel_active();
        connection::close();
    }
    /// Verifies the launch context before connecting to its server.
    pub async fn connect(pane: Pane) -> Result<Directory, String> {
        worker(move || {
            validate(&pane)?;
            let snapshot = listing(&pane, "", "")?;
            connection::prepare(&pane.server)?;
            Ok(snapshot)
        })
        .await
    }
    /// Reads a directory of the connected terminal.
    pub async fn list(pane: Pane, path: String) -> Result<Directory, String> {
        worker(move || listing(&pane, &path, "")).await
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
    /// Opens the desktop's file, folder or Save As dialog. Cancellation returns null.
    pub async fn pick(
        upload: bool,
        folder: bool,
        name: String,
        remembered: String,
    ) -> Result<Option<Choice>, String> {
        worker(move || picker::choose(upload, folder, &name, &remembered)).await
    }
    /// The last local directory if it still exists, otherwise the user's Downloads folder.
    pub fn start_directory(remembered: String) -> String {
        picker::start(&remembered)
    }
    /// Installs the bundled shortcut and reloads the local Rex configuration.
    pub async fn enable_shortcut() -> Result<(), String> {
        worker(shortcut::install).await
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
    ) -> Result<(), String> {
        worker(move || {
            transfer_control::run(id, |gate| {
                transfer::copy_with_control(
                    &pane, upload, &local, &directory, &name, folder, &existing, gate,
                )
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
    /// Last byte count reported by the running copy.
    pub fn progress() -> String {
        transfer::progress()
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
