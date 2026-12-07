use serde::Deserialize;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use tempfile::NamedTempFile;

const BINDINGS: &str = include_str!("../../../integration/rcp_ui.lua");
const LEGACY_BINDINGS: &str = include_str!("../../../integration/rcp_ui.legacy.lua");
const MARKER: &str = "require(\"rcp_ui\") -- Liripo/rcp-ui";
static DEV_INBOX: Mutex<Option<PathBuf>> = Mutex::new(None);

fn development_port(args: impl IntoIterator<Item = String>) -> Option<u16> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let server = if arg == "--dev-server" {
            args.next()?
        } else if let Some(server) = arg.strip_prefix("--dev-server=") {
            server.to_owned()
        } else {
            continue;
        };
        return ["ws://127.0.0.1:", "ws://localhost:", "ws://[::1]:"]
            .iter()
            .find_map(|prefix| server.strip_prefix(prefix))?
            .strip_suffix("/ws")?
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0);
    }
    None
}

pub fn is_development() -> bool {
    development_port(env::args()).is_some()
}

fn development_inbox() -> Result<Option<PathBuf>, String> {
    let Some(port) = development_port(env::args()) else {
        return Ok(None);
    };
    let mut inbox = DEV_INBOX.lock().unwrap();
    if inbox.is_none() {
        // Keep the address across the native host restarts of one dev session.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.nsh/shortcut-inbox")
            .join(port.to_string());
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        for file in ["pending", "pending.tmp", "reading"] {
            let _ = fs::remove_file(path.join(file));
        }
        *inbox = Some(path);
    }
    Ok(inbox.clone())
}

pub fn take_development_link() -> Option<String> {
    let inbox = development_inbox().ok()??;
    take_link(&inbox).ok().flatten()
}

fn take_link(inbox: &Path) -> std::io::Result<Option<String>> {
    let reading = inbox.join("reading");
    match fs::rename(inbox.join("pending"), &reading) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let link = fs::read_to_string(&reading);
    fs::remove_file(reading)?;
    link.map(Some)
}

pub fn close_development() {
    if let Some(path) = DEV_INBOX.lock().unwrap().take() {
        for file in ["pending", "pending.tmp", "reading"] {
            let _ = fs::remove_file(path.join(file));
        }
        let _ = fs::remove_dir(path);
    }
}

fn lua_string(value: &str) -> String {
    let mut result = String::from("\"");
    for byte in value.bytes() {
        // Lua 5.1 has decimal byte escapes, rather than JSON's Unicode escapes.
        result.push_str(&format!("\\{byte:03}"));
    }
    result.push('"');
    result
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let mut temp =
        NamedTempFile::new_in(path.parent().ok_or("无效配置路径")?).map_err(|e| e.to_string())?;
    temp.write_all(contents.as_bytes())
        .map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn config_path() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("REX_CONFIG") {
        return Ok(path.into());
    }
    #[cfg(windows)]
    let base = dirs::config_dir();
    #[cfg(not(windows))]
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|p| p.join(".config")));
    base.map(|p| p.join("rex").join("init.lua"))
        .ok_or("无法确定 Rex 配置目录".into())
}

fn read(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn configure(path: &Path, inbox: Option<&Path>) -> Result<(), String> {
    let parent = path.parent().ok_or("无效配置路径")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let launch = match inbox {
        Some(path) => format!(
            "return {{ inbox = {} }}\n",
            lua_string(&path.to_string_lossy())
        ),
        None => "return {}\n".into(),
    };
    write_atomic(&parent.join("rcp_ui_launch.lua"), &launch)?;
    let module = parent.join("rcp_ui.lua");
    // An existing, edited module belongs to the user.
    if !module.exists()
        || read(&module)?.replace("\r\n", "\n") == LEGACY_BINDINGS.replace("\r\n", "\n")
    {
        write_atomic(&module, BINDINGS)?;
    }
    let old = read(path)?;
    if old.lines().any(|line| line.trim() == MARKER) {
        return Ok(());
    }
    let mut init = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    init.write_all(format!("\n{MARKER}\n").as_bytes())
        .map_err(|e| e.to_string())
}

fn config_errors(stdout: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Report {
        diagnostics: Vec<Diagnostic>,
    }
    #[derive(Deserialize)]
    struct Diagnostic {
        severity: String,
        message: String,
    }
    let report: Report = serde_json::from_slice(stdout).ok()?;
    let errors = report
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == "error")
        .map(|d| d.message)
        .collect::<Vec<_>>();
    (!errors.is_empty()).then(|| errors.join("\n"))
}

fn run_config(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("无法运行 Rex：{e}"))?;
    if let Some(errors) = config_errors(&out.stdout) {
        return Err(errors);
    }
    super::checked_output(out).map(|_| ())
}

pub fn install() -> Result<(), String> {
    install_at(&config_path()?)
}

fn install_at(path: &Path) -> Result<(), String> {
    if path.exists() {
        run_config(super::rex("").args(["config", "check", "--json"]).arg(path))
            .map_err(|e| format!("Rex 现有配置有错误，请先修复 {}：\n{e}", path.display()))?;
    }
    let inbox = development_inbox()?;
    configure(path, inbox.as_deref())
        .map_err(|e| format!("无法写入快捷键配置 {}：{e}", path.display()))?;
    run_config(super::rex("").args(["config", "reload", "--json"])).map_err(|e| {
        format!(
            "快捷键配置已写入 {}，但 Rex 重载失败：\n{e}",
            path.display()
        )
    })
}

#[test]
fn install_preserves_existing_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    fs::write(&path, "-- my settings").unwrap();
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, "-- custom shortcut").unwrap();
    configure(&path, None).unwrap();
    configure(&path, None).unwrap();
    let result = fs::read_to_string(&path).unwrap();
    assert!(result.starts_with("-- my settings\n"));
    assert_eq!(result.matches(MARKER).count(), 1);
    assert_eq!(fs::read_to_string(module).unwrap(), "-- custom shortcut");
}

#[test]
fn stock_shortcut_upgrades_and_switches_back_to_installed_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, LEGACY_BINDINGS.replace("\n", "\r\n")).unwrap();
    configure(&path, Some(dir.path())).unwrap();
    assert_eq!(fs::read_to_string(&module).unwrap(), BINDINGS);
    let launch = dir.path().join("rcp_ui_launch.lua");
    assert!(fs::read_to_string(&launch).unwrap().contains("inbox"));
    configure(&path, None).unwrap();
    assert_eq!(fs::read_to_string(launch).unwrap(), "return {}\n");
}

#[test]
fn development_inbox_consumes_complete_links_once() {
    let dir = tempfile::tempdir().unwrap();
    let link = "rcp-ui://browse?session=one&block=two";
    fs::write(dir.path().join("pending.tmp"), "partial").unwrap();
    assert_eq!(take_link(dir.path()).unwrap(), None);
    fs::write(dir.path().join("pending"), link).unwrap();
    assert_eq!(take_link(dir.path()).unwrap().as_deref(), Some(link));
    assert_eq!(take_link(dir.path()).unwrap(), None);
}

#[test]
fn development_session_uses_only_local_host_ports() {
    let parse = |args: &[&str]| development_port(args.iter().map(|s| s.to_string()));
    assert_eq!(
        parse(&["app", "--dev-server", "ws://127.0.0.1:8790/ws"]),
        Some(8790)
    );
    assert_eq!(
        parse(&["app", "--dev-server=ws://[::1]:8791/ws"]),
        Some(8791)
    );
    assert_eq!(parse(&["app"]), None);
    assert_eq!(parse(&["app", "--dev-server", "ws://remote:8790/ws"]), None);
    assert_eq!(parse(&["app", "--dev-server"]), None);
}

#[test]
fn configuration_errors_show_only_actionable_diagnostics() {
    let json = br#"{"path":"init.lua","resume_rules":["unrelated details"],"diagnostics":[{"severity":"warning","message":"warning"},{"severity":"error","message":"Rex SFTP executable not found; run the installer"}]}"#;
    assert_eq!(
        config_errors(json).as_deref(),
        Some("Rex SFTP executable not found; run the installer")
    );
    assert_eq!(config_errors(br#"{"diagnostics":[]}"#), None);
}

#[test]
#[ignore = "requires the installed Rex CLI"]
fn invalid_existing_config_is_not_modified() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let original = "error('broken existing Rex setting')\n";
    fs::write(&path, original).unwrap();
    let error = install_at(&path).unwrap_err();
    assert!(error.contains("broken existing Rex setting"), "{error}");
    assert!(error.contains(path.to_str().unwrap()), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(!dir.path().join("rcp_ui.lua").exists());
}

#[test]
#[ignore = "requires a running local Rex server; writes shortcut configuration"]
fn local_shortcut_install() {
    install().unwrap();
    install().unwrap();
    let path = config_path().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap().matches(MARKER).count(), 1);
}
