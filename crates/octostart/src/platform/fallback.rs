//! Non-Windows stand-ins: the window is a normal, always-visible window and
//! there is no global hotkey or tray icon.

use futures::channel::mpsc::UnboundedSender;
use gpui::Window;

use super::{Backdrop, ShowTimings};
use crate::Signal;

/// Resident (hidden-until-hotkey) mode is only available on Windows.
pub const RESIDENT: bool = false;

pub fn acquire_single_instance() -> bool {
    true
}

pub fn start_input_thread(_tx: UnboundedSender<Signal>) {
    log::warn!("no global Win key hook on this platform; running as a normal window");
}

pub struct PanelWindow;

impl PanelWindow {
    pub fn new(_window: &Window) -> Self {
        Self
    }

    pub fn show(&self) -> ShowTimings {
        ShowTimings::default()
    }

    pub fn prewarm(&self) {}

    pub fn cloak(&self) {}

    pub fn hide(&self) {}

    pub fn set_backdrop(&self, _window: &Window, _backdrop: Backdrop) {}
}

pub fn animations_enabled() -> bool {
    std::env::var_os("OCTOSTART_NO_ANIMATIONS").is_none()
}

pub fn launch(target: &str) {
    log::info!("would launch {target:?} (launching is Windows-only)");
}
