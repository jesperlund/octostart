//! Fuzzy search (nucleo, the matcher behind Helix's picker) blended with
//! frecency, plus the empty-query listings for each sidebar category.

use std::cmp::Ordering;
use std::ops::Range;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::{App, Category, History};

/// How many apps the Favorites view shows.
const FAVORITES: usize = 12;

/// Until Start pins can be imported, Favorites starts out with these (by
/// name, case-insensitive), and launch history takes over from there.
const DEFAULT_FAVORITES: &[&str] = &[
    "file explorer",
    "microsoft edge",
    "google chrome",
    "firefox",
    "terminal",
    "settings",
    "notepad",
    "calculator",
    "photos",
    "microsoft store",
    "visual studio code",
    "outlook (new)",
    "outlook",
];

/// Most a launch history can add to a fuzzy score. A typical three-letter
/// match scores 50–90, so history reorders similar matches without letting a
/// favourite beat a clearly better match.
const MAX_FRECENCY_BONUS: f32 = 40.;
/// Bonus when the name starts with the query as typed.
const PREFIX_BONUS: u32 = 16;

/// One result row: which app, how well it matched, and which characters of
/// its name matched (char indices, sorted, for highlighting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub app: usize,
    pub score: u32,
    pub indices: Vec<u32>,
}

impl Hit {
    fn plain(app: usize) -> Self {
        Self {
            app,
            score: 0,
            indices: Vec::new(),
        }
    }
}

pub struct Searcher {
    matcher: Matcher,
    chars: Vec<char>,
}

impl Default for Searcher {
    fn default() -> Self {
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        Self {
            matcher: Matcher::new(config),
            chars: Vec::new(),
        }
    }
}

impl Searcher {
    /// Results for `query` across all apps, best first. An empty query lists
    /// `category` instead.
    pub fn search(
        &mut self,
        apps: &[App],
        query: &str,
        category: Category,
        history: &History,
        now: u64,
    ) -> Vec<Hit> {
        let query = query.trim();
        if query.is_empty() {
            return browse(apps, category, history, now);
        }
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let lowercase_query = query.to_lowercase();
        let mut hits: Vec<(Hit, f32)> = Vec::new();
        let mut indices = Vec::new();

        for (ix, app) in apps.iter().enumerate() {
            indices.clear();
            let name_score = pattern.indices(
                Utf32Str::new(&app.name, &mut self.chars),
                &mut self.matcher,
                &mut indices,
            );
            // Keywords (cmd, taskmgr, ...) count a bit less and highlight nothing.
            let keyword_score = app
                .keywords
                .iter()
                .filter_map(|keyword| {
                    pattern.score(Utf32Str::new(keyword, &mut self.chars), &mut self.matcher)
                })
                .max()
                .map(|score| score * 3 / 4);

            let (mut score, highlight) = match (name_score, keyword_score) {
                (Some(name), Some(keyword)) if keyword > name => (keyword, false),
                (Some(name), _) => (name, true),
                (None, Some(keyword)) => (keyword, false),
                (None, None) => continue,
            };
            if app.name.to_lowercase().starts_with(&lowercase_query) {
                score += PREFIX_BONUS;
            }
            let frecency = history.frecency(&app.id, now);
            score += frecency_bonus(frecency);

            let mut hit = Hit {
                app: ix,
                score,
                indices: Vec::new(),
            };
            if highlight {
                indices.sort_unstable();
                indices.dedup();
                hit.indices = indices.clone();
            }
            hits.push((hit, frecency));
        }

        hits.sort_by(|(a, a_frecency), (b, b_frecency)| {
            b.score
                .cmp(&a.score)
                .then_with(|| {
                    b_frecency
                        .partial_cmp(a_frecency)
                        .unwrap_or(Ordering::Equal)
                })
                .then_with(|| apps[a.app].name.len().cmp(&apps[b.app].name.len()))
                .then_with(|| by_name(&apps[a.app], &apps[b.app]))
        });
        hits.into_iter().map(|(hit, _)| hit).collect()
    }
}

fn frecency_bonus(frecency: f32) -> u32 {
    ((frecency.max(0.) + 1.).ln() * 6.).min(MAX_FRECENCY_BONUS) as u32
}

/// Empty-query listing: Favorites by frecency (topped up with defaults),
/// everything else alphabetically.
fn browse(apps: &[App], category: Category, history: &History, now: u64) -> Vec<Hit> {
    if category != Category::Favorites {
        let mut listed: Vec<usize> = (0..apps.len())
            .filter(|&ix| category.contains(apps[ix].category))
            .collect();
        // Settings pages keep the Settings app's own order (System, Bluetooth
        // & devices, ...); everything else is alphabetical.
        if category != Category::Settings {
            listed.sort_by(|&a, &b| by_name(&apps[a], &apps[b]));
        }
        return listed.into_iter().map(Hit::plain).collect();
    }

    let mut used: Vec<(usize, f32)> = apps
        .iter()
        .enumerate()
        .map(|(ix, app)| (ix, history.frecency(&app.id, now)))
        .filter(|(_, frecency)| *frecency > 0.)
        .collect();
    used.sort_by(|(a, a_frecency), (b, b_frecency)| {
        b_frecency
            .partial_cmp(a_frecency)
            .unwrap_or(Ordering::Equal)
            .then_with(|| by_name(&apps[*a], &apps[*b]))
    });
    let mut favorites: Vec<usize> = used.into_iter().map(|(ix, _)| ix).collect();
    favorites.truncate(FAVORITES);

    for default in DEFAULT_FAVORITES {
        if favorites.len() >= FAVORITES {
            break;
        }
        if let Some(ix) = apps
            .iter()
            .position(|app| app.name.eq_ignore_ascii_case(default))
            .filter(|ix| !favorites.contains(ix))
        {
            favorites.push(ix);
        }
    }
    favorites.into_iter().map(Hit::plain).collect()
}

fn by_name(a: &App, b: &App) -> Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.id.cmp(&b.id))
}

/// Turns matched char indices into merged byte ranges of `text`, for styling.
pub fn highlight_ranges(text: &str, indices: &[u32]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut wanted = indices.iter().copied().peekable();
    for (char_ix, (byte_ix, c)) in text.char_indices().enumerate() {
        let Some(&next) = wanted.peek() else {
            break;
        };
        if next as usize != char_ix {
            continue;
        }
        wanted.next();
        let range = byte_ix..byte_ix + c.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => ranges.push(range),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn apps() -> Vec<App> {
        vec![
            App::new("explorer", "File Explorer", ""),
            App::new("edge", "Microsoft Edge", ""),
            App::new("cmd", "Command Prompt", ""),
            App::new("code", "Visual Studio Code", ""),
            App::new("vs", "Visual Studio 2022", ""),
            App::new("calc", "Calculator", ""),
            App::new("notepad", "Notepad", ""),
            App::new("npp", "Notepad++", ""),
            App::new("settings", "Settings", ""),
            App::new("steam", "Steam", ""),
        ]
    }

    fn names(apps: &[App], hits: &[Hit]) -> Vec<String> {
        hits.iter().map(|hit| apps[hit.app].name.clone()).collect()
    }

    #[test]
    fn fuzzy_matches_and_ranks_prefixes_first() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let hits = searcher.search(&apps, "note", Category::All, &History::default(), NOW);
        assert_eq!(names(&apps, &hits)[..2], ["Notepad", "Notepad++"]);

        let hits = searcher.search(&apps, "vsc", Category::All, &History::default(), NOW);
        assert_eq!(names(&apps, &hits)[0], "Visual Studio Code");
    }

    #[test]
    fn keywords_find_apps_by_their_short_names() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let hits = searcher.search(&apps, "cmd", Category::All, &History::default(), NOW);
        assert_eq!(names(&apps, &hits)[0], "Command Prompt");
        assert!(hits[0].indices.is_empty(), "keyword hits highlight nothing");
    }

    #[test]
    fn history_breaks_ties_between_similar_matches() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let mut history = History::default();
        for _ in 0..8 {
            history.record("vs", NOW);
        }
        let hits = searcher.search(&apps, "visual", Category::All, &history, NOW);
        assert_eq!(names(&apps, &hits)[0], "Visual Studio 2022");
    }

    #[test]
    fn indices_cover_the_matched_characters() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let hits = searcher.search(&apps, "calc", Category::All, &History::default(), NOW);
        let calculator = &apps[hits[0].app];
        assert_eq!(calculator.name, "Calculator");
        assert_eq!(
            highlight_ranges(&calculator.name, &hits[0].indices),
            vec![0..4]
        );
    }

    #[test]
    fn highlight_ranges_merge_and_handle_multibyte_text() {
        assert_eq!(highlight_ranges("café crème", &[2, 3, 5]), vec![2..5, 6..7]);
        assert_eq!(highlight_ranges("abc", &[]), Vec::<Range<usize>>::new());
    }

    #[test]
    fn empty_query_lists_categories_alphabetically() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let hits = searcher.search(&apps, " ", Category::Utilities, &History::default(), NOW);
        assert_eq!(names(&apps, &hits), ["Calculator", "Notepad", "Notepad++"]);
        let all = searcher.search(&apps, "", Category::All, &History::default(), NOW);
        assert_eq!(all.len(), apps.len());
    }

    #[test]
    fn favorites_prefer_history_then_defaults() {
        let apps = apps();
        let mut searcher = Searcher::default();
        let mut history = History::default();
        history.record("steam", NOW);
        let hits = searcher.search(&apps, "", Category::Favorites, &history, NOW);
        let names = names(&apps, &hits);
        assert_eq!(names[0], "Steam");
        assert_eq!(names[1..4], ["File Explorer", "Microsoft Edge", "Settings"]);
    }
}
