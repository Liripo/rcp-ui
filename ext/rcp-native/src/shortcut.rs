use crate::language::tr;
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
const PREVIOUS_BINDINGS: &str = include_str!("../../../integration/rcp_ui.v0.2.0.lua");
const LEGACY_BINDINGS: &str = include_str!("../../../integration/rcp_ui.legacy.lua");
const MARKER: &str = "require(\"rcp_ui\") -- Liripo/rcp-ui";
const DEFAULT_SHORTCUT: &str = "ctrl+shift+j";
const SHORTCUT_FIELD: &str = "  shortcut = ";
static CONFIG_UPDATE: Mutex<()> = Mutex::new(());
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
    let mut temp = NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| tr!("native.invalidConfigPath"))?,
    )
    .map_err(|e| e.to_string())?;
    temp.write_all(contents.as_bytes())
        .map_err(|e| e.to_string())?;
    if let Ok(metadata) = fs::metadata(path) {
        temp.as_file()
            .set_permissions(metadata.permissions())
            .map_err(|e| e.to_string())?;
    }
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
        .ok_or(tr!("native.rexConfigDirectory"))
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn stock_module(contents: &str) -> bool {
    let contents = contents.replace("\r\n", "\n");
    [BINDINGS, PREVIOUS_BINDINGS, LEGACY_BINDINGS]
        .into_iter()
        .any(|bindings| {
            let bindings = bindings.replace("\r\n", "\n");
            contents == bindings || contents == bindings.replace("launch.shortcut or ", "")
        })
}

fn config_dir(path: &Path) -> Result<&Path, String> {
    path.parent()
        .map(|dir| {
            if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            }
        })
        .ok_or_else(|| tr!("native.invalidConfigPath"))
}

fn saved_shortcut(launch: &str) -> Result<String, String> {
    if let Some(value) = launch
        .lines()
        .find_map(|line| line.strip_prefix(SHORTCUT_FIELD))
    {
        return serde_json::from_str(value.trim_end_matches(','))
            .map_err(|e| tr!("native.readShortcutFailed", error = e));
    }
    Ok(DEFAULT_SHORTCUT.into())
}

pub fn current() -> Result<Option<String>, String> {
    let _guard = CONFIG_UPDATE.lock().unwrap();
    current_at(&config_path()?)
}

fn current_at(path: &Path) -> Result<Option<String>, String> {
    let dir = config_dir(path)?;
    if read(&dir.join("rcp_ui.lua"))?.is_some_and(|module| !stock_module(&module)) {
        return Ok(None);
    }
    let launch = read(&dir.join("rcp_ui_launch.lua"))?.unwrap_or_default();
    saved_shortcut(&launch).map(Some)
}

pub fn enabled() -> Result<bool, String> {
    let _guard = CONFIG_UPDATE.lock().unwrap();
    enabled_at(&config_path()?, development_inbox()?.as_deref())
}

fn enabled_at(path: &Path, inbox: Option<&Path>) -> Result<bool, String> {
    if !read(path)?.is_some_and(|init| init.lines().any(|line| line.trim() == MARKER)) {
        return Ok(false);
    }
    let dir = config_dir(path)?;
    let Some(module) = read(&dir.join("rcp_ui.lua"))? else {
        return Ok(false);
    };
    if stock_module(&module) && module.replace("\r\n", "\n") != BINDINGS.replace("\r\n", "\n") {
        return Ok(false);
    }
    let Some(launch) = read(&dir.join("rcp_ui_launch.lua"))? else {
        return Ok(false);
    };
    let expected = launch_config(inbox, &saved_shortcut(&launch)?)?;
    Ok(launch.replace("\r\n", "\n") == expected)
}

fn shortcut_literal(key: &str) -> Result<String, String> {
    if key.is_empty() || key.chars().any(char::is_control) {
        return Err(tr!("native.missingShortcut"));
    }
    // With control characters excluded, JSON and Lua share the same string escapes.
    serde_json::to_string(key).map_err(|e| e.to_string())
}

fn launch_config(inbox: Option<&Path>, key: &str) -> Result<String, String> {
    let mut launch = String::from("return {\n");
    if let Some(inbox) = inbox {
        let path = lua_string(&inbox.to_string_lossy());
        launch.push_str(&format!("  inbox = {path},\n"));
    }
    launch.push_str(&format!(
        "{SHORTCUT_FIELD}{},\n}}\n",
        shortcut_literal(key)?
    ));
    Ok(launch)
}

struct ConfigChange {
    path: PathBuf,
    old: Option<String>,
    new: String,
}

fn config_changes(
    path: &Path,
    inbox: Option<&Path>,
    key: Option<&str>,
) -> Result<Vec<ConfigChange>, String> {
    let parent = config_dir(path)?;
    let module_path = parent.join("rcp_ui.lua");
    let launch_path = parent.join("rcp_ui_launch.lua");
    let module = read(&module_path)?;
    let launch = read(&launch_path)?;
    let init = read(path)?;
    let managed = module.as_deref().is_none_or(stock_module);
    if !managed && key.is_some() {
        return Err(tr!(
            "native.customShortcutConfig",
            path = module_path.display()
        ));
    }

    // Preserve the saved key when switching between installed and development windows.
    let key = match key {
        Some(key) => key.to_owned(),
        None => saved_shortcut(launch.as_deref().unwrap_or_default())?,
    };
    let new_launch = launch_config(inbox, &key)?;

    let mut changes = Vec::new();
    if launch.as_deref() != Some(&new_launch) {
        changes.push(ConfigChange {
            path: launch_path,
            old: launch,
            new: new_launch,
        });
    }
    if managed && module.as_deref() != Some(BINDINGS) {
        changes.push(ConfigChange {
            path: module_path,
            old: module,
            new: BINDINGS.into(),
        });
    }
    let original = init.as_deref().unwrap_or_default();
    if !original.lines().any(|line| line.trim() == MARKER) {
        // Keep a symlinked init.lua in place, as when appending to it.
        let target = if init.is_some() {
            path.canonicalize().map_err(|e| e.to_string())?
        } else {
            path.to_path_buf()
        };
        let new = format!("{original}\n{MARKER}\n");
        changes.push(ConfigChange {
            path: target,
            old: init,
            new,
        });
    }
    Ok(changes)
}

fn apply_changes(
    changes: &[ConfigChange],
    reload: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut applied = Vec::new();
    let result = (|| {
        for change in changes {
            write_atomic(&change.path, &change.new).map_err(|e| {
                tr!(
                    "native.writeShortcutFailed",
                    path = change.path.display(),
                    error = e
                )
            })?;
            applied.push(change);
        }
        reload()
    })();
    if let Err(mut error) = result {
        for change in applied.into_iter().rev() {
            let undo = match &change.old {
                Some(old) => write_atomic(&change.path, old),
                None => fs::remove_file(&change.path).map_err(|e| e.to_string()),
            };
            if let Err(undo) = undo {
                error.push_str(&tr!(
                    "native.restoreShortcutFailed",
                    path = change.path.display(),
                    error = undo
                ));
            }
        }
        return Err(error);
    }
    Ok(())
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
    let out = cmd
        .output()
        .map_err(|e| tr!("native.rexStart", error = e))?;
    if let Some(errors) = config_errors(&out.stdout) {
        return Err(errors);
    }
    super::checked_output(out).map(|_| ())
}

pub fn install() -> Result<(), String> {
    install_at(&config_path()?, None)
}

pub fn set(key: &str) -> Result<String, String> {
    let key = key.trim();
    let binding = format!("rex.bind({}, \"rcp_ui\")\n", shortcut_literal(key)?);
    let mut probe = NamedTempFile::new().map_err(|e| e.to_string())?;
    probe
        .write_all(binding.as_bytes())
        .map_err(|e| e.to_string())?;
    check_config(probe.path()).map_err(|e| tr!("native.shortcutUnsupported", error = e))?;
    install_at(&config_path()?, Some(key))?;
    Ok(key.into())
}

fn check_config(path: &Path) -> Result<(), String> {
    run_config(super::rex("").args(["config", "check", "--json"]).arg(path))
}

fn install_at(path: &Path, key: Option<&str>) -> Result<(), String> {
    let _guard = CONFIG_UPDATE.lock().unwrap();
    if path.exists() {
        check_config(path).map_err(|e| {
            tr!(
                "native.existingRexConfigInvalid",
                path = path.display(),
                error = e
            )
        })?;
    }
    let inbox = development_inbox()?;
    let changes = config_changes(path, inbox.as_deref(), key)?;
    fs::create_dir_all(config_dir(path)?).map_err(|e| e.to_string())?;
    apply_changes(&changes, || {
        run_config(super::rex("").args(["config", "reload", "--json"]))
            .map_err(|e| tr!("native.rexReloadFailed", error = e))
    })
}

#[cfg(test)]
fn configure_for_test(path: &Path, inbox: Option<&Path>, key: Option<&str>) {
    let changes = config_changes(path, inbox, key).unwrap();
    apply_changes(&changes, || Ok(())).unwrap();
}

#[test]
fn enabled_shortcut_tracks_the_saved_launch_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let first = dir.path().join("8790");
    let second = dir.path().join("8791");
    assert_eq!(
        current_at(&path).unwrap().as_deref(),
        Some(DEFAULT_SHORTCUT)
    );
    assert!(!enabled_at(&path, None).unwrap());

    configure_for_test(&path, None, Some("ctrl+alt+k"));
    assert!(enabled_at(&path, None).unwrap());
    assert!(!enabled_at(&path, Some(&first)).unwrap());

    configure_for_test(&path, Some(&first), None);
    assert!(enabled_at(&path, Some(&first)).unwrap());
    assert!(!enabled_at(&path, Some(&second)).unwrap());
    assert!(!enabled_at(&path, None).unwrap());
    assert_eq!(current_at(&path).unwrap().as_deref(), Some("ctrl+alt+k"));

    configure_for_test(&path, None, None);
    let launch = dir.path().join("rcp_ui_launch.lua");
    fs::write(
        &launch,
        fs::read_to_string(&launch).unwrap().replace("\n", "\r\n"),
    )
    .unwrap();
    assert!(enabled_at(&path, None).unwrap());
    assert!(!enabled_at(&path, Some(&first)).unwrap());
}

#[test]
fn incomplete_or_outdated_configuration_is_not_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    configure_for_test(&path, None, None);

    fs::write(&path, "-- shortcut removed\n").unwrap();
    assert!(!enabled_at(&path, None).unwrap());
    configure_for_test(&path, None, None);
    fs::remove_file(dir.path().join("rcp_ui.lua")).unwrap();
    assert!(!enabled_at(&path, None).unwrap());
    configure_for_test(&path, None, None);
    fs::write(dir.path().join("rcp_ui.lua"), LEGACY_BINDINGS).unwrap();
    assert!(!enabled_at(&path, None).unwrap());
    configure_for_test(&path, None, None);
    fs::remove_file(dir.path().join("rcp_ui_launch.lua")).unwrap();
    assert!(!enabled_at(&path, None).unwrap());
}

#[test]
fn install_preserves_existing_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    fs::write(&path, "-- my settings").unwrap();
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, "-- custom shortcut").unwrap();
    configure_for_test(&path, None, None);
    configure_for_test(&path, None, None);
    let result = fs::read_to_string(&path).unwrap();
    assert!(result.starts_with("-- my settings\n"));
    assert_eq!(result.matches(MARKER).count(), 1);
    assert_eq!(fs::read_to_string(module).unwrap(), "-- custom shortcut");
    assert_eq!(current_at(&path).unwrap(), None);
    assert!(enabled_at(&path, None).unwrap());
    assert!(config_changes(&path, None, Some("ctrl+k")).is_err());
}

#[test]
fn stock_shortcut_upgrades_and_switches_back_to_installed_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    let legacy_crlf = LEGACY_BINDINGS.replace("\r\n", "\n").replace("\n", "\r\n");
    fs::write(&module, legacy_crlf).unwrap();
    configure_for_test(&path, Some(dir.path()), None);
    assert_eq!(fs::read_to_string(&module).unwrap(), BINDINGS);
    let launch = dir.path().join("rcp_ui_launch.lua");
    assert!(fs::read_to_string(&launch).unwrap().contains("inbox"));
    configure_for_test(&path, None, None);
    assert!(!fs::read_to_string(launch).unwrap().contains("inbox"));
    assert_eq!(
        current_at(&path).unwrap().as_deref(),
        Some(DEFAULT_SHORTCUT)
    );
}

#[test]
fn custom_shortcut_upgrades_the_previous_module_and_survives_reenable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    fs::write(
        &module,
        PREVIOUS_BINDINGS.replace("launch.shortcut or ", ""),
    )
    .unwrap();
    configure_for_test(&path, None, Some("Ctrl+Alt+[KeyK]"));
    assert_eq!(fs::read_to_string(module).unwrap(), BINDINGS);
    configure_for_test(&path, Some(dir.path()), None);
    assert_eq!(
        current_at(&path).unwrap().as_deref(),
        Some("Ctrl+Alt+[KeyK]")
    );
    configure_for_test(&path, None, Some(DEFAULT_SHORTCUT));
    assert_eq!(
        current_at(&path).unwrap().as_deref(),
        Some(DEFAULT_SHORTCUT)
    );
}

#[test]
fn previous_release_binding_upgrades_and_preserves_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, PREVIOUS_BINDINGS).unwrap();
    fs::write(
        dir.path().join("rcp_ui_launch.lua"),
        launch_config(Some(dir.path()), "ctrl+alt+k").unwrap(),
    )
    .unwrap();
    assert_eq!(current_at(&path).unwrap().as_deref(), Some("ctrl+alt+k"));
    configure_for_test(&path, Some(dir.path()), None);
    assert_eq!(fs::read_to_string(module).unwrap(), BINDINGS);
    assert_eq!(current_at(&path).unwrap().as_deref(), Some("ctrl+alt+k"));
    assert!(enabled_at(&path, Some(dir.path())).unwrap());
}

#[test]
fn failed_reload_restores_the_previous_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    fs::write(&path, "-- my settings\n").unwrap();
    let changes = config_changes(&path, None, Some("ctrl+k")).unwrap();
    let reload = || Err("reload failed".into());
    assert_eq!(
        apply_changes(&changes, reload).unwrap_err(),
        "reload failed"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "-- my settings\n");
    assert!(!dir.path().join("rcp_ui.lua").exists());
    assert!(!dir.path().join("rcp_ui_launch.lua").exists());

    configure_for_test(&path, None, Some("ctrl+shift+k"));
    let changes = config_changes(&path, None, Some("ctrl+k")).unwrap();
    assert!(apply_changes(&changes, reload).is_err());
    assert_eq!(current_at(&path).unwrap().as_deref(), Some("ctrl+shift+k"));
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
    let error = install_at(&path, None).unwrap_err();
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
