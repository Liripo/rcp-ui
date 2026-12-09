use crate::language::tr;
use std::{fs, io, path::Path};

pub(super) fn download(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(tr!("native.invalidFilePath"));
    }
    let result = fs::symlink_metadata(path).and_then(|_| select_item(path));
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(tr!("native.revealMissing", path = path.display()))
        }
        Err(error) => Err(tr!(
            "native.revealFailed",
            path = path.display(),
            error = error
        )),
    }
}

#[cfg(target_os = "macos")]
fn select_item(path: &Path) -> io::Result<()> {
    let result = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .output()?;
    if result.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    let detail = stderr.trim();
    Err(io::Error::other(if detail.is_empty() {
        result.status.to_string()
    } else {
        detail.to_owned()
    }))
}

#[cfg(windows)]
fn select_item(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName},
    };

    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Keep the COM calls and the PIDL allocation on this worker thread.
    let result = unsafe {
        let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if initialized < 0 && initialized != RPC_E_CHANGED_MODE {
            return Err(io::Error::from_raw_os_error(initialized));
        }
        let mut item = null_mut();
        let parsed = SHParseDisplayName(name.as_ptr(), null_mut(), &mut item, 0, null_mut());
        let result = if parsed < 0 {
            parsed
        } else {
            // With zero child IDs, Explorer opens the parent and selects this item.
            SHOpenFolderAndSelectItems(item, 0, null(), 0)
        };
        CoTaskMemFree(item.cast());
        if initialized >= 0 {
            CoUninitialize();
        }
        result
    };
    if result < 0 {
        Err(io::Error::from_raw_os_error(result))
    } else {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn select_item(_path: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
