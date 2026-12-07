use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const BINDINGS: &str = include_str!("../../../integration/rcp_ui.lua");
const MARKER: &str = "require(\"rcp_ui\") -- Liripo/rcp-ui";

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

fn configure(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or("无效配置路径")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let module = parent.join("rcp_ui.lua");
    // An existing, edited module belongs to the user.
    if !module.exists() {
        let mut temp = NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        temp.write_all(BINDINGS.as_bytes())
            .map_err(|e| e.to_string())?;
        temp.persist_noclobber(&module).map_err(|e| e.to_string())?;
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

pub fn install() -> Result<(), String> {
    configure(&config_path()?)?;
    super::output(super::rex("").args(["config", "reload"])).map(|_| ())
}

#[test]
fn install_preserves_existing_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("init.lua");
    fs::write(&path, "-- my settings").unwrap();
    configure(&path).unwrap();
    configure(&path).unwrap();
    let result = fs::read_to_string(&path).unwrap();
    assert!(result.starts_with("-- my settings\n"));
    assert_eq!(result.matches(MARKER).count(), 1);
}
