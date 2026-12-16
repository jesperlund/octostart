//! Platform-independent pieces of Octostart: the app model, category
//! heuristics, fuzzy search, launch history (frecency) and the table of
//! Windows Settings pages.
//!
//! Nothing here touches the UI or the OS, so it is unit tested on any host.

mod app;
mod category;
mod history;
mod search;
mod settings;

pub use app::{App, Kind};
pub use category::{Category, categorize};
pub use history::{History, unix_now};
pub use search::{Hit, Searcher, highlight_ranges};
pub use settings::settings_pages;
