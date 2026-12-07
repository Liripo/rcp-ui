//! Desktop bridge for the active Rex terminal and its local file picker.
mod picker;
mod shortcut;
mod transfer;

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
    if let Some(p) = std::env::var_os("ProgramFiles")
        .map(|p| PathBuf::from(p).join("Rex Server").join("rex.exe"))
        .filter(|p| p.is_file())
    {
        return p;
    }
    "rex".into()
}

fn rex(server: &str) -> Command {
    let mut cmd = Command::new(binary());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for key in ["REX_SERVER", "REX_SESSION", "REX_BLOCK", "REX_CLIENT"] {
        cmd.env_remove(key);
    }
    cmd.args(["--autostart=false", "--color", "never"]);
    if !server.is_empty() {
        cmd.args(["-S", server]);
    }
    cmd
}

fn output(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let out = cmd.output().map_err(|e| format!("无法运行 Rex：{e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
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
    let data = output(rex("").args(["hosts", "--json"]))?;
    let hosts: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let known = hosts["hosts"].as_array().is_some_and(|hs| {
        hs.iter()
            .any(|h| h["host"]["label"].as_str() == Some(&pane.server))
    });
    if known && !pane.server.contains(':') {
        Ok(())
    } else {
        Err("Rex 未配对此主机，请在 Remote Hosts 中检查连接".into())
    }
}

fn listing(pane: &Pane, path: &str, prefix: &str) -> Result<Directory, String> {
    let args = serde_json::json!({"files":true,"path":path,"prefix":prefix}).to_string();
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
    let mut entries = reply.entries.unwrap_or_default();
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
    /// Verifies the launch context before connecting to its server.
    pub async fn connect(pane: Pane) -> Result<Directory, String> {
        worker(move || {
            validate(&pane)?;
            listing(&pane, "", "")
        })
        .await
    }
    /// Reads a directory of the connected terminal.
    pub async fn list(pane: Pane, path: String) -> Result<Directory, String> {
        worker(move || listing(&pane, &path, "")).await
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
    /// Copies one entry. The caller serializes jobs and retains their pane.
    pub async fn copy(
        pane: Pane,
        upload: bool,
        local: String,
        directory: String,
        name: String,
        folder: bool,
        existing: String,
    ) -> Result<(), String> {
        worker(move || transfer::copy(&pane, upload, &local, &directory, &name, folder, &existing))
            .await
    }
    /// Last byte count reported by the running copy.
    pub fn progress() -> String {
        transfer::progress()
    }
}
