use crate::{ShortcutState, language::tr};
use serde::Deserialize;
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const BINDINGS: &str = include_str!("../../../integration/rcp_ui.lua");
const DEV_INBOX_BINDINGS: &str = include_str!("../../../integration/rcp_ui.dev-inbox.lua");
const DEV_REMOTE_BINDINGS: &str = include_str!("../../../integration/rcp_ui.dev-remote.lua");
const V0_4_BINDINGS: &str = include_str!("../../../integration/rcp_ui.v0.4.0.lua");
const V0_2_BINDINGS: &str = include_str!("../../../integration/rcp_ui.v0.2.0.lua");
const LEGACY_BINDINGS: &str = include_str!("../../../integration/rcp_ui.legacy.lua");
const MARKER: &str = "require(\"rcp_ui\") -- Liripo/rcp-ui";
const DEFAULT_SHORTCUT: &str = "ctrl+shift+j";
const SHORTCUT_FIELD: &str = "  shortcut = ";
static CONFIG_UPDATE: Mutex<()> = Mutex::new(());
static DEV_INBOX: Mutex<Option<DevelopmentInbox>> = Mutex::new(None);

fn development_inbox_root() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.nsh/shortcut-inbox"
    ))
}

struct DevelopmentInbox {
    path: PathBuf,
    next_heartbeat: Instant,
}

impl DevelopmentInbox {
    fn start(root: &Path, port: u16) -> Result<Self, String> {
        let path = root.join(format!("{port}-{}", std::process::id()));
        let mut inbox = Self {
            path,
            next_heartbeat: Instant::now(),
        };
        inbox.remove_files();
        fs::create_dir_all(&inbox.path).map_err(|e| e.to_string())?;
        inbox.refresh_heartbeat()?;
        inbox.select(root)?;
        Ok(inbox)
    }

    fn refresh_heartbeat(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if now >= self.next_heartbeat {
            self.next_heartbeat = now + Duration::from_secs(2);
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| e.to_string())?;
            write_atomic(&self.path.join("ready"), &epoch.as_secs().to_string())?;
        }
        Ok(())
    }

    fn select(&self, root: &Path) -> Result<(), String> {
        let name = self
            .path
            .file_name()
            .expect("development inbox has a directory name");
        write_atomic(&root.join("active"), &name.to_string_lossy())
    }

    fn remove_files(&self) {
        for file in ["pending", "pending.tmp", "reading", "ready"] {
            let _ = fs::remove_file(self.path.join(file));
        }
    }
}

impl Drop for DevelopmentInbox {
    fn drop(&mut self) {
        self.remove_files();
        let _ = fs::remove_dir(&self.path);
    }
}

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

fn development_inbox(select: bool) -> Result<Option<PathBuf>, String> {
    let Some(port) = development_port(env::args()) else {
        return Ok(None);
    };
    let root = development_inbox_root();
    let mut state = DEV_INBOX.lock().unwrap();
    if let Some(inbox) = state.as_mut() {
        inbox.refresh_heartbeat()?;
        if select {
            inbox.select(root)?;
        }
        return Ok(Some(inbox.path.clone()));
    }
    let inbox = state.insert(DevelopmentInbox::start(root, port)?);
    Ok(Some(inbox.path.clone()))
}

pub fn take_development_link() -> Option<String> {
    let inbox = development_inbox(false).ok()??;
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
    drop(DEV_INBOX.lock().unwrap().take());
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
    [
        BINDINGS,
        DEV_INBOX_BINDINGS,
        DEV_REMOTE_BINDINGS,
        V0_4_BINDINGS,
        V0_2_BINDINGS,
        LEGACY_BINDINGS,
    ]
    .into_iter()
    .any(|stock| {
        let stock = stock.replace("\r\n", "\n");
        contents == stock || contents == stock.replace("launch.shortcut or ", "")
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

pub fn current() -> Result<ShortcutState, String> {
    let _guard = CONFIG_UPDATE.lock().unwrap();
    let path = config_path()?;
    let mut state = current_at(&path, is_development().then(development_inbox_root))?;
    if state.configured && state.key.is_some() {
        let module = read(&config_dir(&path)?.join("rcp_ui.lua"))?;
        if module.is_some_and(|module| {
            stock_module(&module) && module.replace("\r\n", "\n") != BINDINGS.replace("\r\n", "\n")
        }) {
            state.update_error = (|| {
                let inbox = development_inbox(false)?;
                configure(&path, inbox.as_deref(), None, || validate_and_reload(&path))
            })()
            .err();
        }
    }
    Ok(state)
}

fn current_at(path: &Path, development_root: Option<&Path>) -> Result<ShortcutState, String> {
    let dir = config_dir(path)?;
    let module = read(&dir.join("rcp_ui.lua"))?;
    if module
        .as_deref()
        .is_some_and(|module| !stock_module(module))
    {
        return Ok(ShortcutState {
            key: None,
            configured: true,
            update_error: None,
        });
    }
    let launch = read(&dir.join("rcp_ui_launch.lua"))?;
    let loads_shortcut = read(path)?.is_some_and(|init| {
        init.lines().any(|line| {
            let statement = line.split_once("--").map_or(line, |(code, _)| code);
            matches!(
                statement.trim().trim_end_matches(';'),
                "require(\"rcp_ui\")" | "require('rcp_ui')"
            )
        })
    });
    let configured = loads_shortcut
        && module.as_deref().is_some_and(|module| {
            if !module.contains("rcp_ui_launch") {
                return development_root.is_none();
            }
            launch
                .as_deref()
                .is_some_and(|launch| launch_targets(launch, development_root))
        });
    let key = saved_shortcut(launch.as_deref().unwrap_or_default())?;
    Ok(ShortcutState {
        key: Some(key),
        configured,
        update_error: None,
    })
}

fn launch_targets(launch: &str, development_root: Option<&Path>) -> bool {
    let Some(body) = launch.trim().strip_prefix("return") else {
        return false;
    };
    if !body.trim_start().starts_with('{') || !body.ends_with('}') {
        return false;
    }
    let fields = || launch.lines().filter_map(|line| line.split_once('='));
    if let Some(root) = development_root {
        let expected = lua_string(&root.to_string_lossy());
        fields().any(|(name, value)| {
            name.trim() == "inbox_root" && value.trim().trim_end_matches(',') == expected
        })
    } else {
        !fields().any(|(name, _)| matches!(name.trim(), "inbox" | "inbox_root"))
    }
}

pub fn enabled() -> Result<bool, String> {
    let state = current()?;
    Ok(state.configured && state.update_error.is_none())
}

fn shortcut_literal(key: &str) -> Result<String, String> {
    if key.is_empty() || key.chars().any(char::is_control) {
        return Err(tr!("native.missingShortcut"));
    }
    // With control characters excluded, JSON and Lua share the same string escapes.
    serde_json::to_string(key).map_err(|e| e.to_string())
}

fn launch_config(inbox: Option<&Path>, managed: bool, key: &str) -> Result<String, String> {
    let mut launch = String::from("return {\n");
    if let Some(inbox) = inbox {
        let (field, path) = if managed {
            ("inbox_root", config_dir(inbox)?)
        } else {
            ("inbox", inbox)
        };
        let path = lua_string(&path.to_string_lossy());
        launch.push_str(&format!("  {field} = {path},\n"));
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
    let new_launch = launch_config(inbox, managed, &key)?;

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
    let inbox = development_inbox(true)?;
    configure(path, inbox.as_deref(), key, || validate_and_reload(path))
}

fn validate_and_reload(path: &Path) -> Result<(), String> {
    check_config(path).map_err(|e| {
        tr!(
            "native.existingRexConfigInvalid",
            path = path.display(),
            error = e
        )
    })?;
    run_config(super::rex("").args(["config", "reload", "--json"]))
        .map_err(|e| tr!("native.rexReloadFailed", error = e))
}

fn configure(
    path: &Path,
    inbox: Option<&Path>,
    key: Option<&str>,
    validate_and_reload: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let changes = config_changes(path, inbox, key)?;
    fs::create_dir_all(config_dir(path)?).map_err(|e| e.to_string())?;
    apply_changes(&changes, validate_and_reload)
}

#[cfg(test)]
fn configure_for_test(path: &Path, inbox: Option<&Path>, key: Option<&str>) {
    configure(path, inbox, key, || Ok(())).unwrap();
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
    let state = current_at(&path, None).unwrap();
    assert_eq!(state.key, None);
    assert!(state.configured);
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
        current_at(&path, None).unwrap().key.as_deref(),
        Some(DEFAULT_SHORTCUT)
    );
}

#[test]
fn reenable_restores_deleted_shortcut_files_before_validation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    let launch = dir.path().join("rcp_ui_launch.lua");
    configure_for_test(&path, None, Some("ctrl+k"));

    for (deleted, expected_key) in [(&module, "ctrl+k"), (&launch, DEFAULT_SHORTCUT)] {
        fs::remove_file(deleted).unwrap();
        configure(&path, None, None, || {
            assert!(module.is_file());
            assert!(launch.is_file());
            let state = current_at(&path, None)?;
            assert_eq!(state.key.as_deref(), Some(expected_key));
            assert!(state.configured);
            assert_eq!(
                fs::read_to_string(&path).unwrap().matches(MARKER).count(),
                1
            );
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn shortcut_status_tracks_missing_files_and_the_current_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let launch = dir.path().join("rcp_ui_launch.lua");
    let missing = current_at(&path, None).unwrap();
    assert!(!missing.configured);
    assert_eq!(missing.key.as_deref(), Some(DEFAULT_SHORTCUT));

    configure_for_test(&path, None, Some("ctrl+k"));
    let windows_launch = fs::read_to_string(&launch).unwrap().replace("\n", "\r\n");
    fs::write(&launch, windows_launch).unwrap();
    assert!(current_at(&path, None).unwrap().configured);
    let root = dir.path().join("shortcut-inbox");
    assert!(!current_at(&path, Some(&root)).unwrap().configured);

    fs::write(&launch, "").unwrap();
    assert!(!current_at(&path, None).unwrap().configured);
    configure_for_test(&path, Some(&root.join("8790-1")), Some("ctrl+k"));
    let development = current_at(&path, Some(&root)).unwrap();
    assert!(development.configured);
    assert_eq!(development.key.as_deref(), Some("ctrl+k"));
    assert!(
        !current_at(&path, Some(&dir.path().join("another-project")))
            .unwrap()
            .configured
    );
    assert!(!current_at(&path, None).unwrap().configured);

    fs::write(&path, "-- The require was removed\n").unwrap();
    assert!(!current_at(&path, Some(&root)).unwrap().configured);
    configure_for_test(&path, Some(&root.join("8790-1")), None);
    fs::remove_file(dir.path().join("rcp_ui.lua")).unwrap();
    let missing = current_at(&path, Some(&root)).unwrap();
    assert_eq!(missing.key.as_deref(), Some("ctrl+k"));
    assert!(!missing.configured);
}

#[test]
fn upgrading_an_existing_shortcut_preserves_its_key_and_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    let root = dir.path().join("shortcut-inbox");
    let inbox = root.join("8790-1");
    configure_for_test(&path, Some(&inbox), Some("ctrl+k"));
    for old_bindings in [DEV_INBOX_BINDINGS, DEV_REMOTE_BINDINGS] {
        fs::write(&module, old_bindings).unwrap();

        let previous = current_at(&path, Some(&root)).unwrap();
        assert!(previous.configured);
        assert_eq!(previous.key.as_deref(), Some("ctrl+k"));
        let changes = config_changes(&path, Some(&inbox), None).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, module);
        assert_eq!(changes[0].new, BINDINGS);
    }
}

#[test]
fn custom_shortcut_upgrades_the_previous_module_and_survives_reenable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, V0_2_BINDINGS.replace("launch.shortcut or ", "")).unwrap();
    configure_for_test(&path, None, Some("Ctrl+Alt+[KeyK]"));
    assert_eq!(fs::read_to_string(module).unwrap(), BINDINGS);
    configure_for_test(&path, Some(dir.path()), None);
    assert_eq!(
        current_at(&path, None).unwrap().key.as_deref(),
        Some("Ctrl+Alt+[KeyK]")
    );
    configure_for_test(&path, None, Some(DEFAULT_SHORTCUT));
    assert_eq!(
        current_at(&path, None).unwrap().key.as_deref(),
        Some(DEFAULT_SHORTCUT)
    );
}

#[test]
fn development_shortcut_keeps_one_binding_across_host_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let launch = dir.path().join("rcp_ui_launch.lua");
    let module = dir.path().join("rcp_ui.lua");
    let root = dir.path().join("shortcut-inbox");
    let first = DevelopmentInbox::start(&root, 8790).unwrap();
    let released = V0_4_BINDINGS.replace("\r\n", "\n").replace("\n", "\r\n");
    fs::write(&module, released).unwrap();
    fs::write(
        &launch,
        "return {\n  inbox = \"old\",\n  shortcut = \"ctrl+k\",\n}\n",
    )
    .unwrap();

    configure_for_test(&path, Some(&first.path), None);
    assert_eq!(fs::read_to_string(&module).unwrap(), BINDINGS);
    let saved = fs::read_to_string(&launch).unwrap();
    assert!(saved.contains(&format!(
        "inbox_root = {}",
        lua_string(&root.to_string_lossy())
    )));
    let state = current_at(&path, Some(&root)).unwrap();
    assert_eq!(state.key.as_deref(), Some("ctrl+k"));
    assert!(state.configured);
    assert!(!current_at(&path, None).unwrap().configured);

    let second = DevelopmentInbox::start(&root, 8791).unwrap();
    let first_path = first.path.clone();
    drop(first);
    assert!(!first_path.exists());
    assert_eq!(
        fs::read_to_string(root.join("active")).unwrap(),
        second.path.file_name().unwrap().to_str().unwrap()
    );
    assert!(second.path.join("ready").is_file());
    assert_eq!(fs::read_to_string(&launch).unwrap(), saved);
    assert!(
        config_changes(&path, Some(&second.path), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn previous_release_binding_upgrades_and_preserves_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    let module = dir.path().join("rcp_ui.lua");
    fs::write(&module, V0_4_BINDINGS).unwrap();
    fs::write(
        dir.path().join("rcp_ui_launch.lua"),
        launch_config(None, true, "ctrl+alt+k").unwrap(),
    )
    .unwrap();
    fs::write(&path, format!("{MARKER}\n")).unwrap();
    let previous = current_at(&path, None).unwrap();
    assert_eq!(previous.key.as_deref(), Some("ctrl+alt+k"));
    assert!(previous.configured);
    configure_for_test(&path, None, None);
    assert_eq!(fs::read_to_string(module).unwrap(), BINDINGS);
    let installed = current_at(&path, None).unwrap();
    assert_eq!(installed.key.as_deref(), Some("ctrl+alt+k"));
    assert!(installed.configured);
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
    assert_eq!(
        current_at(&path, None).unwrap().key.as_deref(),
        Some("ctrl+shift+k")
    );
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
