//! Non-Windows stand-ins: the window is a normal, always-visible window and
//! there is no global hotkey or tray icon. Apps come from freedesktop
//! `.desktop` files (or a demo list), so the UI can be developed anywhere.

use std::path::{Path, PathBuf};

use futures::channel::mpsc::UnboundedSender;
use gpui::Window;
use octostart_core::App;

use super::{Backdrop, IndexEvent, ShowTimings};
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

    pub fn hide(&self) {}

    pub fn set_backdrop(&self, _window: &Window, _backdrop: Backdrop) {}
}

pub fn animations_enabled() -> bool {
    std::env::var_os("OCTOSTART_NO_ANIMATIONS").is_none()
}

pub fn run_command(target: &str) {
    log::info!("would run {target:?} (Windows-only)");
}

pub fn launch_app(app: &App) {
    log::info!("would launch {} ({})", app.name, app.id);
}

pub struct Indexer;

impl Indexer {
    pub fn rescan(&self) {}
}

pub fn start_indexer(_icon_px: u32, events: UnboundedSender<IndexEvent>) -> Indexer {
    std::thread::spawn(move || {
        let mut apps = desktop_entries();
        if apps.len() < 5 || std::env::var_os("OCTOSTART_DEMO_APPS").is_some() {
            apps = demo_apps();
        }
        apps.extend(octostart_core::settings_pages());
        let _ = events.unbounded_send(IndexEvent::Apps(apps));
    });
    Indexer
}

fn desktop_entries() -> Vec<App> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Some(data) = super::data_dir().and_then(|dir| dir.parent().map(Path::to_path_buf)) {
        dirs.push(data.join("applications"));
    }
    let mut apps = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "desktop")
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Some(app) = parse_desktop_entry(&path, &text)
            {
                apps.push(app);
            }
        }
    }
    apps
}

fn parse_desktop_entry(path: &Path, text: &str) -> Option<App> {
    let mut in_entry = false;
    let (mut name, mut comment, mut exec) = (None, None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Name" => name = Some(value.trim().to_string()),
            "Comment" => comment = Some(value.trim().to_string()),
            "Exec" => exec = Some(value.trim().to_string()),
            "NoDisplay" | "Hidden" if value.trim() == "true" => return None,
            "Type" if value.trim() != "Application" => return None,
            _ => {}
        }
    }
    let exec = exec?;
    let binary = exec
        .split_whitespace()
        .next()?
        .rsplit('/')
        .next()?
        .to_string();
    let id = path.file_stem()?.to_string_lossy().into_owned();
    Some(App::new(id, name?, comment.unwrap_or_default()).with_keyword(binary))
}

/// What a typical Windows machine lists, for screenshots on dev hosts.
fn demo_apps() -> Vec<App> {
    [
        ("explorer", "File Explorer", "explorer.exe"),
        ("edge", "Microsoft Edge", "msedge.exe"),
        ("chrome", "Google Chrome", "chrome.exe"),
        ("firefox", "Firefox", "firefox.exe"),
        ("terminal", "Terminal", ""),
        ("settings", "Settings", ""),
        ("notepad", "Notepad", ""),
        ("calc", "Calculator", ""),
        ("photos", "Photos", ""),
        ("store", "Microsoft Store", ""),
        ("vscode", "Visual Studio Code", "Code.exe"),
        ("vs", "Visual Studio 2022", "devenv.exe"),
        ("cmd", "Command Prompt", "cmd.exe"),
        ("pwsh", "Windows PowerShell", "powershell.exe"),
        ("taskmgr", "Task Manager", "Taskmgr.exe"),
        ("control", "Control Panel", "control.exe"),
        ("regedit", "Registry Editor", "regedit.exe"),
        ("paint", "Paint", ""),
        ("snip", "Snipping Tool", ""),
        ("word", "Word", "WINWORD.EXE"),
        ("excel", "Excel", "EXCEL.EXE"),
        ("outlook", "Outlook (new)", ""),
        ("teams", "Microsoft Teams", ""),
        ("discord", "Discord", "Discord.exe"),
        ("spotify", "Spotify", "Spotify.exe"),
        ("steam", "Steam", "steam.exe"),
        ("xbox", "Xbox", ""),
        ("obs", "OBS Studio", "obs64.exe"),
        ("npp", "Notepad++", "notepad++.exe"),
        ("7zip", "7-Zip File Manager", "7zFM.exe"),
    ]
    .into_iter()
    .map(|(id, name, file)| {
        let app = App::new(id, name, file);
        match file.rsplit_once('.') {
            Some((stem, _)) => app.with_keyword(stem.to_lowercase()),
            None => app,
        }
    })
    .collect()
}
