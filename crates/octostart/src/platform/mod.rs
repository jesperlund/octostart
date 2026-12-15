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

    pub fn is_translucent(self) -> bool {
        self != Self::Solid
    }
}

/// The signed-in user's display name, falling back to the login name.
pub fn user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "User".into())
}
