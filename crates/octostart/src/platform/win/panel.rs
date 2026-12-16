//! Direct Win32 control of the GPUI-owned launcher window: placement,
//! show/hide, foreground activation and the backdrop material.
//!
//! Backdrops: the DWM system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`) did not
//! render behind this borderless, tool-window popup on real hardware: the
//! panel came out plain see-through. Acrylic therefore uses the accent policy
//! (`SetWindowCompositionAttribute`, `ACCENT_ENABLE_ACRYLICBLURBEHIND`), the
//! same path GPUI's `Blurred` uses and that works on popups. Mica has no accent
//! equivalent, so it stays on the system backdrop, re-applied on every show.
//!
//! Mica still did not render after that. DWM appears to skip system backdrops
//! on tool windows (`WS_EX_TOOLWINDOW`, which GPUI's PopUp kind uses to stay
//! out of the taskbar and Alt+Tab). So for Mica the tool-window style is
//! dropped, and a hidden owner window keeps the panel out of both instead:
//! owned windows get neither a taskbar button nor an Alt+Tab entry.
//!
//! Showing and hiding: DWM's own window transitions are disabled (they
//! animated the panel on top of ours and left a fading glass ghost after
//! closing). The window is never cloaked: GPUI does not draw cloaked or
//! hidden windows, so the launcher draws an empty frame first and only then
//! hides the window; the next show starts from that empty frame.

use std::cell::Cell;
use std::ffi::c_void;
use std::time::Instant;

use gpui::{Window, WindowBackgroundAppearance};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetCursorPos,
    GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, HWND_TOPMOST,
    SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    WINDOW_EX_STYLE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, s, w};

use crate::platform::{Backdrop, ShowTimings};
use crate::{PANEL_HEIGHT, PANEL_WIDTH};

/// Gap between the panel and the taskbar / screen edge, in logical pixels.
const MARGIN: f32 = 12.;

/// Where the window waits while prewarming: on no monitor.
const OFF_SCREEN: i32 = -32000;

/// Acrylic tint as (r, g, b, a): close to the dark Start menu's.
const ACRYLIC_TINT: (u8, u8, u8, u8) = (0x1c, 0x1c, 0x20, 0xb4);

pub struct PanelWindow {
    hwnd: HWND,
    /// Hidden window that owns the panel (see the module docs).
    owner: Option<HWND>,
    backdrop: Cell<Backdrop>,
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
            // Our own motion only: no DWM fade/zoom on show and hide.
            set_attribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &BOOL::from(true));
        }
        let owner = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("octostart-owner"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }
        .inspect_err(|error| log::warn!("failed to create owner window: {error}"))
        .ok();
        if let Some(owner) = owner {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize) };
        }
        Self {
            hwnd,
            owner,
            backdrop: Cell::new(Backdrop::Solid),
        }
    }

    pub fn set_backdrop(&self, window: &Window, backdrop: Backdrop) {
        self.backdrop.set(backdrop);
        // GPUI clears its swapchain to transparent for any non-opaque
        // appearance, and applies its own material for it; ours goes on top.
        window.set_background_appearance(match backdrop {
            Backdrop::Acrylic => WindowBackgroundAppearance::Blurred,
            Backdrop::Mica => WindowBackgroundAppearance::MicaBackdrop,
            Backdrop::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
            Backdrop::Solid => WindowBackgroundAppearance::Opaque,
        });
        unsafe { self.apply_backdrop() };
    }

    unsafe fn apply_backdrop(&self) {
        let backdrop = self.backdrop.get();
        let mica = matches!(backdrop, Backdrop::Mica | Backdrop::MicaAlt);
        unsafe { self.set_tool_window(!mica || self.owner.is_none()) };
        let (system, accent, extend) = match backdrop {
            Backdrop::Acrylic => (DWMSBT_NONE, Some(ACRYLIC_TINT), 0),
            Backdrop::Mica => (DWMSBT_MAINWINDOW, None, -1),
            Backdrop::MicaAlt => (DWMSBT_TABBEDWINDOW, None, -1),
            Backdrop::Solid => (DWMSBT_NONE, None, 0),
        };
        unsafe {
            set_accent(self.hwnd, accent);
            set_attribute(self.hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &system);
            // The system backdrop only shows through the "frame"; extend it
            // over the whole client area for Mica, and nowhere otherwise.
            let margins = MARGINS {
                cxLeftWidth: extend,
                cxRightWidth: extend,
                cyTopHeight: extend,
                cyBottomHeight: extend,
            };
            if let Err(error) = DwmExtendFrameIntoClientArea(self.hwnd, &margins) {
                log::warn!("DwmExtendFrameIntoClientArea failed: {error}");
            }
        }
    }

    unsafe fn set_tool_window(&self, tool_window: bool) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let wanted = if tool_window {
                style | WS_EX_TOOLWINDOW.0 as isize
            } else {
                style & !(WS_EX_TOOLWINDOW.0 as isize)
            };
            if wanted != style {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, wanted);
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            log::info!(
                "panel styles: style={:#x} exstyle={:#x} owner={:?}",
                GetWindowLongPtrW(self.hwnd, GWL_STYLE),
                GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE),
                self.owner.map(|owner| owner.0),
            );
        }
    }

    /// Positions the panel on the monitor under the cursor, shows it and takes focus.
    pub fn show(&self) -> ShowTimings {
        let start = Instant::now();
        let mut timings = ShowTimings::default();
        unsafe {
            self.place();
            timings.place = start.elapsed();
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            timings.show = start.elapsed() - timings.place;
            bring_to_foreground(self.hwnd);
            // DWM can drop a system backdrop set while the window was hidden.
            if matches!(self.backdrop.get(), Backdrop::Mica | Backdrop::MicaAlt) {
                self.apply_backdrop();
            }
            timings.focus = start.elapsed() - timings.place - timings.show;
        }
        timings
    }

    /// Shows the window far off-screen, without activating it, so GPUI
    /// creates its swapchain and draws (shaping text, rasterizing glyphs and
    /// uploading icons) before the user opens the panel. Off-screen rather
    /// than cloaked, because GPUI skips drawing cloaked windows.
    pub fn prewarm(&self) {
        unsafe {
            let Some(rect) = target_rect() else {
                return;
            };
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                OFF_SCREEN,
                OFF_SCREEN,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    /// Hides the window; focus returns to the previous app.
    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    unsafe fn place(&self) {
        let Some(rect) = (unsafe { target_rect() }) else {
            return;
        };
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        // Twice on purpose: if the first move crosses to a monitor with a
        // different DPI, GPUI handles WM_DPICHANGED and applies Windows'
        // suggested rect; the second call restores our exact placement.
        for _ in 0..2 {
            let _ = unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    rect.left,
                    rect.top,
                    w,
                    h,
                    SWP_NOACTIVATE,
                )
            };
        }
    }
}

/// Whether Windows' "Animation effects" setting is on.
pub fn animations_enabled() -> bool {
    let mut enabled = BOOL::from(true);
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut BOOL as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_err() || enabled.as_bool()
}

/// `SetWindowCompositionAttribute(WCA_ACCENT_POLICY)`: undocumented but stable
/// since Windows 10 1803. `Some(tint)` enables acrylic blur-behind, `None`
/// disables the accent.
unsafe fn set_accent(hwnd: HWND, tint: Option<(u8, u8, u8, u8)>) {
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct CompositionAttributeData {
        attribute: u32,
        data: *mut c_void,
        size: usize,
    }
    type SetWindowCompositionAttribute =
        unsafe extern "system" fn(HWND, *mut CompositionAttributeData) -> BOOL;
    const WCA_ACCENT_POLICY: u32 = 0x13;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(proc) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            log::warn!("SetWindowCompositionAttribute is unavailable");
            return;
        };
        let set: SetWindowCompositionAttribute = std::mem::transmute(proc);
        let (r, g, b, a) = tint.unwrap_or_default();
        let mut policy = AccentPolicy {
            state: if tint.is_some() {
                ACCENT_ENABLE_ACRYLICBLURBEHIND
            } else {
                ACCENT_DISABLED
            },
            flags: 0,
            // ABGR.
            gradient_color: u32::from_le_bytes([r, g, b, a]),
            animation_id: 0,
        };
        let mut data = CompositionAttributeData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy as *mut AccentPolicy as *mut c_void,
            size: size_of::<AccentPolicy>(),
        };
        if !set(hwnd, &mut data).as_bool() {
            log::warn!("SetWindowCompositionAttribute failed");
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
