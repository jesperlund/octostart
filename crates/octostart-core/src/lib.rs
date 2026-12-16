//! Platform-independent pieces of Octostart: the app model, category
//! heuristics, fuzzy search and launch history (frecency).
//!
//! Nothing here touches the UI or the OS, so it is unit tested on any host.

mod app;
mod category;
mod history;
mod search;

pub use app::App;
pub use category::{Category, categorize};
pub use history::{History, unix_now};
pub use search::{Hit, Searcher, highlight_ranges};
