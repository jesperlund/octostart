//! Launch history and frecency, Firefox style: every app keeps a launch count
//! and its most recent launch times; its score is the count times the average
//! recency weight of those samples. Frequent and recent beats either alone,
//! and old habits fade without ever being forgotten outright.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// How many recent launch times are kept per app.
const SAMPLES: usize = 10;
const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    apps: HashMap<String, Launches>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Launches {
    count: u32,
    /// Unix seconds, oldest first.
    recent: Vec<u64>,
}

impl History {
    /// Reads the history file. A missing or unreadable file gives an empty
    /// history: losing it only resets the ranking.
    pub fn load(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                log::warn!(
                    "ignoring corrupt launch history {}: {error}",
                    path.display()
                );
                Self::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                log::warn!("cannot read launch history {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("history serializes")
    }

    /// Writes `json` (from [`History::to_json`]) atomically: to a temporary
    /// file first, then renamed over the old one.
    pub fn save_json(json: &[u8], path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, json)?;
        std::fs::rename(&temporary, path)
    }

    pub fn record(&mut self, id: &str, now: u64) {
        let launches = self.apps.entry(id.to_string()).or_default();
        launches.count = launches.count.saturating_add(1);
        launches.recent.push(now);
        if launches.recent.len() > SAMPLES {
            let excess = launches.recent.len() - SAMPLES;
            launches.recent.drain(..excess);
        }
    }

    pub fn launch_count(&self, id: &str) -> u32 {
        self.apps.get(id).map_or(0, |launches| launches.count)
    }

    /// 0 for never-launched apps; grows with use, decays with age.
    pub fn frecency(&self, id: &str, now: u64) -> f32 {
        let Some(launches) = self.apps.get(id) else {
            return 0.;
        };
        if launches.recent.is_empty() {
            return 0.;
        }
        let total: f32 = launches
            .recent
            .iter()
            .map(|&at| recency_weight(now.saturating_sub(at)))
            .sum();
        launches.count as f32 * total / launches.recent.len() as f32
    }
}

fn recency_weight(age_seconds: u64) -> f32 {
    match age_seconds / DAY {
        0..4 => 100.,
        4..14 => 70.,
        14..31 => 50.,
        31..90 => 30.,
        _ => 10.,
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn unknown_apps_score_zero() {
        assert_eq!(History::default().frecency("nope", NOW), 0.);
    }

    #[test]
    fn frequent_beats_rare_and_recent_beats_old() {
        let mut history = History::default();
        for _ in 0..5 {
            history.record("frequent", NOW - DAY);
        }
        history.record("rare", NOW - DAY);
        history.record("old", NOW - 200 * DAY);
        history.record("old", NOW - 200 * DAY);
        history.record("recent", NOW);
        history.record("recent", NOW);

        let score = |id| history.frecency(id, NOW);
        assert!(score("frequent") > score("rare"));
        assert!(score("recent") > score("old"));
        assert_eq!(history.launch_count("frequent"), 5);
    }

    #[test]
    fn keeps_only_recent_samples() {
        let mut history = History::default();
        for i in 0..25 {
            history.record("app", NOW + i);
        }
        assert_eq!(history.apps["app"].recent.len(), SAMPLES);
        assert_eq!(history.apps["app"].recent[0], NOW + 15);
        assert_eq!(history.launch_count("app"), 25);
    }

    #[test]
    fn round_trips_through_a_file() {
        let dir = std::env::temp_dir().join(format!("octostart-test-{}", std::process::id()));
        let path = dir.join("history.json");
        let mut history = History::default();
        history.record("app", NOW);
        History::save_json(&history.to_json(), &path).unwrap();
        let loaded = History::load(&path);
        assert_eq!(loaded.launch_count("app"), 1);
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(History::load(&path).launch_count("app"), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
