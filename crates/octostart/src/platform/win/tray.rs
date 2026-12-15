//! Notification-area icon. Lives on the input thread, whose message loop also
//! drives the tray's hidden window.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::hook;
use crate::Signal;

pub fn create() -> anyhow_like::Result<TrayIcon> {
    let open = MenuItem::new("Open launcher", true, None);
    let intercept = CheckMenuItem::new(
        "Replace Start menu (Win key)",
        true,
        hook::ENABLED.load(Ordering::Relaxed),
        None,
    );
    let quit = MenuItem::new("Quit Octostart", true, None);

    let menu = Menu::new();
    menu.append(&open)?;
    menu.append(&intercept)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit)?;

    let (open_id, intercept_id, quit_id) =
        (open.id().clone(), intercept.id().clone(), quit.id().clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == open_id {
            hook::send(Signal::Toggle { at: Instant::now() });
        } else if event.id == intercept_id {
            // muda flips the check mark itself; mirror it in the hook flag.
            let enabled = !hook::ENABLED.fetch_xor(true, Ordering::Relaxed);
            log::info!(
                "Win key interception {}",
                if enabled { "on" } else { "off" }
            );
        } else if event.id == quit_id {
            hook::send(Signal::Quit);
        }
    })));

    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            hook::send(Signal::Toggle { at: Instant::now() });
        }
    }));

    let tray = TrayIconBuilder::new()
        .with_tooltip("Octostart")
        .with_icon(icon())
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    Ok(tray)
}

/// A 32×32 placeholder icon: a rounded blue tile with a 2×2 grid.
fn icon() -> Icon {
    const N: usize = 32;
    let mut rgba = vec![0u8; N * N * 4];
    let radius = 7.0f32;
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded-rect coverage.
            let cx = fx.clamp(radius, N as f32 - radius);
            let cy = fy.clamp(radius, N as f32 - radius);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let alpha = (radius + 0.5 - d).clamp(0.0, 1.0);
            if alpha == 0.0 {
                continue;
            }
            // 2×2 grid of white squares, each 8 px, inset 7 px, 2 px apart.
            let in_cell = |v: usize| (7..15).contains(&v) || (17..25).contains(&v);
            let (r, g, b) = if in_cell(x) && in_cell(y) {
                (0xff, 0xff, 0xff)
            } else {
                (0x3b, 0x82, 0xf6)
            };
            let i = (y * N + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[r, g, b, (alpha * 255.0) as u8]);
        }
    }
    Icon::from_rgba(rgba, N as u32, N as u32).expect("valid icon dimensions")
}

/// Minimal boxed-error result so tray-icon and muda errors both convert with `?`.
mod anyhow_like {
    pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
}
