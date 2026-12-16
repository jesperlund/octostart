//! Platform glue. The real implementation is Windows-only; other hosts get a
//! no-op fallback so the UI can be built and run for development.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod fallback;
#[cfg(not(windows))]
pub use fallback::*;

/// Updates from the app index thread.
pub enum IndexEvent {
    /// The complete, current app list (replaces the previous one).
    Apps(Vec<octostart_core::App>),
    /// Icons for some apps, by app id (none on the dev fallback).
    #[cfg_attr(not(windows), allow(dead_code))]
    Icons(Vec<(String, std::sync::Arc<gpui::RenderImage>)>),
}

/// Per-user data (launch history): `%LOCALAPPDATA%\octostart` on Windows,
/// `$XDG_DATA_HOME/octostart` elsewhere.
pub fn data_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(xdg)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".local/share")
    };
    Some(base.join("octostart"))
}

/// Where the time goes when the panel is shown, for the footer readout.
#[derive(Debug, Default, Clone, Copy)]
pub struct ShowTimings {
    /// Positioning (SetWindowPos).
    pub place: std::time::Duration,
    /// ShowWindow.
    pub show: std::time::Duration,
    /// Taking the foreground and keyboard focus.
    pub focus: std::time::Duration,
}

/// Which DWM system backdrop sits behind the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// `DWMSBT_TRANSIENTWINDOW`: what the native Start menu and flyouts use.
    Acrylic,
    /// `DWMSBT_MAINWINDOW`.
    Mica,
    /// `DWMSBT_TABBEDWINDOW`.
    MicaAlt,
    /// No backdrop; the theme paints an opaque background.
    Solid,
}

impl Backdrop {
    pub fn next(self) -> Self {
        match self {
            Self::Acrylic => Self::Mica,
            Self::Mica => Self::MicaAlt,
            Self::MicaAlt => Self::Solid,
            Self::Solid => Self::Acrylic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Acrylic => "Acrylic",
            Self::Mica => "Mica",
            Self::MicaAlt => "Mica Alt",
            Self::Solid => "Solid",
        }
    }
}

/// The signed-in user's display name, falling back to the login name.
pub fn user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "User".into())
}

/// Logs to stderr, or on Windows release builds (which have no console) to
/// `%LOCALAPPDATA%\octostart\octostart.log`.
pub fn init_logging() {
    let mut builder = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("octostart=info"),
    );
    if let Some(file) = log_file() {
        builder.target(env_logger::Target::Pipe(Box::new(file)));
    }
    builder.init();
}

fn log_file() -> Option<std::fs::File> {
    if !(cfg!(windows) && !cfg!(debug_assertions)) {
        return None;
    }
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::File::create(dir.join("octostart.log")).ok()
}
