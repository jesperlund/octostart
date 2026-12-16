//! Octostart spike: a resident GPUI launcher panel, shown and hidden by a bare
//! Win key tap, with a Windows 11 Acrylic/Mica backdrop and a tray icon.
//!
//! On non-Windows hosts it runs as a normal, always-visible window so the UI
//! can be developed and screenshotted anywhere.

// Release builds on Windows have no console window; debug builds keep one for logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod launcher;
mod motion;
mod platform;

use std::time::Instant;

use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, Bounds, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, px, size,
};

use launcher::Launcher;

/// Messages from the input/tray thread to the UI thread.
#[derive(Debug, Clone, Copy)]
pub enum Signal {
    /// Win key tapped (or tray icon clicked). `at` is when the input arrived,
    /// so the panel can report its own show latency.
    Toggle {
        at: Instant,
    },
    Quit,
}

pub const PANEL_WIDTH: f32 = 620.;
pub const PANEL_HEIGHT: f32 = 560.;

fn main() {
    platform::init_logging();

    if !platform::acquire_single_instance() {
        log::info!("octostart is already running");
        return;
    }

    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Signal>();
    platform::start_input_thread(tx);

    gpui_platform::application().run(move |cx: &mut App| {
        // Honour Windows' "Animation effects" accessibility setting.
        cx.set_reduce_motion(!platform::animations_enabled());

        let bounds = Bounds::centered(None, size(px(PANEL_WIDTH), px(PANEL_HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            // Resident mode: create the window up front, hidden, so showing it
            // later is just ShowWindow + focus (no window or swapchain creation).
            show: !platform::RESIDENT,
            focus: !platform::RESIDENT,
            // PopUp on Windows = WS_EX_TOOLWINDOW | WS_EX_TOPMOST: no taskbar
            // button, no Alt+Tab entry, always on top.
            kind: if platform::RESIDENT {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            // GPUI caps inactive windows at ~30 fps unless there is high-rate
            // input. The open animation starts before Windows has finished
            // activating the panel, so that cap made it stutter (while hover,
            // which counts as high-rate input, stayed smooth). The panel only
            // draws while open, so it can always run at full rate.
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: if platform::RESIDENT {
                // Makes GPUI clear to transparent; the exact DWM backdrop
                // (Acrylic by default) is applied in `platform`.
                WindowBackgroundAppearance::MicaBackdrop
            } else {
                WindowBackgroundAppearance::Opaque
            },
            app_id: Some("octostart".into()),
            ..Default::default()
        };

        let open = cx.open_window(options, |window, cx| cx.new(|cx| Launcher::new(window, cx)));

        cx.spawn(async move |cx| {
            let handle = match open.await {
                Ok(handle) => handle,
                Err(error) => {
                    log::error!("failed to open the launcher window: {error:#}");
                    cx.update(|cx| cx.quit());
                    return;
                }
            };
            while let Some(signal) = rx.next().await {
                let result = handle.update(cx, |launcher, window, cx| match signal {
                    Signal::Toggle { at } => launcher.toggle(at, window, cx),
                    Signal::Quit => cx.quit(),
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
}
