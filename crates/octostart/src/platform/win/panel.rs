//! Direct Win32 control of the GPUI-owned launcher window: placement,
//! show/hide, foreground activation and the DWM backdrop.

use std::ffi::c_void;

use gpui::{Window, WindowBackgroundAppearance};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, HWND_TOPMOST,
    SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SetForegroundWindow, SetWindowPos, ShowWindow,
};
use windows::core::w;

use crate::platform::Backdrop;
use crate::{PANEL_HEIGHT, PANEL_WIDTH};

/// Gap between the panel and the taskbar / screen edge, in logical pixels.
const MARGIN: f32 = 12.;

pub struct PanelWindow {
    hwnd: HWND,
}

impl PanelWindow {
    pub fn new(window: &Window) -> Self {
        let handle = HasWindowHandle::window_handle(window).expect("GPUI window has a handle");
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            unreachable!("GPUI on Windows always uses Win32 windows");
        };
        let hwnd = HWND(raw.hwnd.get() as *mut c_void);
        unsafe {
            // Dark tint for Acrylic/Mica until theming lands.
            set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &1u32);
            set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND);
            // Let the system backdrop show through the whole client area,
            // not just the (non-existent) frame.
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            if let Err(error) = DwmExtendFrameIntoClientArea(hwnd, &margins) {
                log::warn!("DwmExtendFrameIntoClientArea failed: {error}");
            }
        }
        Self { hwnd }
    }

    pub fn set_backdrop(&self, window: &Window, backdrop: Backdrop) {
        // GPUI only clears to transparent for non-opaque appearances; it sets
        // Mica, which we then override with the exact backdrop type.
        window.set_background_appearance(if backdrop.is_translucent() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        });
        let kind: DWM_SYSTEMBACKDROP_TYPE = match backdrop {
            Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
            Backdrop::Mica => DWMSBT_MAINWINDOW,
            Backdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
            Backdrop::Solid => DWMSBT_NONE,
        };
        unsafe { set_attribute(self.hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind) };
    }

    /// Positions the panel on the monitor under the cursor, shows it and takes focus.
    pub fn show(&self) {
        unsafe {
            if let Some(rect) = target_rect() {
                let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
                // Twice on purpose: if the first move crosses to a monitor with a
                // different DPI, GPUI handles WM_DPICHANGED and applies Windows'
                // suggested rect; the second call restores our exact placement.
                for _ in 0..2 {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        rect.left,
                        rect.top,
                        w,
                        h,
                        SWP_NOACTIVATE,
                    );
                }
            }
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            bring_to_foreground(self.hwnd);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

unsafe fn set_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute,
            value as *const T as *const c_void,
            size_of::<T>() as u32,
        )
    };
    if let Err(error) = result {
        log::warn!("DwmSetWindowAttribute({}) failed: {error}", attribute.0);
    }
}

/// Windows only lets a process take the foreground under certain conditions.
/// The hook's injected mask keys usually satisfy them; if not, temporarily
/// attach to the foreground thread's input queue, which always works.
unsafe fn bring_to_foreground(hwnd: HWND) {
    unsafe {
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            let _ = SetFocus(Some(hwnd));
            return;
        }
        let foreground = GetForegroundWindow();
        let foreground_thread = GetWindowThreadProcessId(foreground, None);
        let this_thread = GetCurrentThreadId();
        let attached = foreground_thread != 0
            && foreground_thread != this_thread
            && AttachThreadInput(this_thread, foreground_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(this_thread, foreground_thread, false);
        }
        if GetForegroundWindow() != hwnd {
            log::warn!("could not bring the launcher to the foreground");
        }
    }
}

/// Where the panel goes, in physical pixels: on the monitor under the cursor,
/// next to the taskbar, aligned like the taskbar's icons (left or centered).
unsafe fn target_rect() -> Option<RECT> {
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).ok()?;
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.;

        let w = (PANEL_WIDTH * scale).round() as i32;
        let h = (PANEL_HEIGHT * scale).round() as i32;
        let margin = (MARGIN * scale).round() as i32;
        let (work, full) = (info.rcWork, info.rcMonitor);

        // The taskbar is on whichever edge the work area was shrunk from.
        let x = if work.left > full.left {
            work.left + margin
        } else if work.right < full.right {
            work.right - w - margin
        } else if taskbar_centered() {
            work.left + (work.right - work.left - w) / 2
        } else {
            work.left + margin
        };
        let y = if work.top > full.top {
            work.top + margin
        } else {
            work.bottom - h - margin
        };
        Some(RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        })
    }
}

/// Windows 11's "Taskbar alignment" setting. Missing value means centered (the default).
fn taskbar_centered() -> bool {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("TaskbarAl"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status != ERROR_SUCCESS || value != 0
}
