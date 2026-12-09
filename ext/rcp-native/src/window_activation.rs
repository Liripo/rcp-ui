use std::{ptr, sync::Mutex, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId},
    UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
    },
};
use windows_sys::core::BOOL;

static ACTIVATION: Mutex<()> = Mutex::new(());

struct InputAttachment(u32, u32);

impl InputAttachment {
    fn new(from: u32, to: u32) -> Option<Self> {
        if from == to || to == 0 {
            return None;
        }
        // Both IDs come from live windows or this thread's USER message queue.
        (unsafe { AttachThreadInput(from, to, 1) } != 0).then_some(Self(from, to))
    }
}

impl Drop for InputAttachment {
    fn drop(&mut self) {
        // Undo only an attachment this request successfully made.
        unsafe { AttachThreadInput(self.0, self.1, 0) };
    }
}

fn main_window() -> HWND {
    unsafe extern "system" fn find(window: HWND, param: LPARAM) -> BOOL {
        let mut process = 0;
        // EnumWindows supplies a live handle; param points to the local result below.
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process == GetCurrentProcessId() && IsWindowVisible(window) != 0 {
                let mut title = [0u16; 32];
                let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
                if title[..length as usize]
                    .iter()
                    .copied()
                    .eq("RCP UI".encode_utf16())
                {
                    *(param as *mut HWND) = window;
                    return 0;
                }
            }
        }
        1
    }

    let mut window = ptr::null_mut();
    // The result outlives this synchronous enumeration. Only this process is considered.
    unsafe { EnumWindows(Some(find), &mut window as *mut HWND as LPARAM) };
    window
}

pub fn activate() -> Result<bool, String> {
    let _guard = ACTIVATION.lock().map_err(|e| e.to_string())?;
    // Window.focus() is committed on the UI thread after the JS callback returns.
    let mut window = main_window();
    for _ in 0..25 {
        if !window.is_null() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
        window = main_window();
    }
    if window.is_null() {
        return Ok(false);
    }

    // The handles are this process's main window and the current foreground window.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        if SetForegroundWindow(window) != 0 {
            return Ok(true);
        }
        let foreground = GetForegroundWindow();
        let current_thread = GetCurrentThreadId();
        let foreground_thread = GetWindowThreadProcessId(foreground, ptr::null_mut());
        let window_thread = GetWindowThreadProcessId(window, ptr::null_mut());
        let _foreground_input = InputAttachment::new(current_thread, foreground_thread);
        let _window_input = InputAttachment::new(current_thread, window_thread);
        SetForegroundWindow(window);
        Ok(GetForegroundWindow() == window)
    }
}
