//! Windows implementation: Win key hook, tray icon and panel window control.

mod hook;
mod panel;
mod tray;

use futures::channel::mpsc::UnboundedSender;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, TranslateMessage, UnhookWindowsHookEx,
};
use windows::core::w;

pub use panel::{PanelWindow, animations_enabled};

use crate::Signal;

/// The window is created hidden and summoned by the Win key.
pub const RESIDENT: bool = true;

/// Returns false if another Octostart is already running in this session.
pub fn acquire_single_instance() -> bool {
    // The handle is intentionally leaked: the mutex must live as long as the process.
    match unsafe { CreateMutexW(None, true, w!(r"Local\octostart-single-instance")) } {
        Ok(_) => (unsafe { GetLastError() }) != ERROR_ALREADY_EXISTS,
        Err(error) => {
            log::warn!("single-instance mutex failed: {error}");
            true
        }
    }
}

/// Starts the thread that owns the keyboard hook and the tray icon. Both need
/// a Win32 message loop, and keeping them off the GPUI thread means a busy
/// frame can never delay the hook (which Windows would then remove).
pub fn start_input_thread(tx: UnboundedSender<Signal>) {
    std::thread::Builder::new()
        .name("octostart-input".into())
        .spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);

            let hook = match hook::install(tx) {
                Ok(hook) => Some(hook),
                Err(error) => {
                    log::error!("failed to install keyboard hook: {error}");
                    None
                }
            };
            let _tray = tray::create()
                .inspect_err(|error| log::error!("failed to create tray icon: {error}"))
                .ok();

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if let Some(hook) = hook {
                let _ = UnhookWindowsHookEx(hook);
            }
        })
        .expect("failed to spawn input thread");
}

/// Starts an app, document or URI the way the Run dialog would (`start`).
pub fn launch(target: &str) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Spike-only: real launching (ShellExecuteEx / IShellItem activation) comes
    // with the app index.
    let result = std::process::Command::new("cmd")
        // raw_arg: cmd.exe does not understand Rust's \" escaping. Targets are
        // fixed spike entries, never user input.
        .raw_arg(format!(r#"/C start "" {target}"#))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Err(error) = result {
        log::error!("failed to launch {target:?}: {error}");
    }
}
