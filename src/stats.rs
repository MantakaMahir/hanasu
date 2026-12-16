//! Usage totals kept on this computer: words and time per day, and per app
//! while history is on. Nothing here leaves the device.

use crate::library::Entry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, Month, OffsetDateTime, UtcOffset};

const TYPING_WORDS_PER_MINUTE: f64 = 40.0;
const MAX_APPS: usize = 200;
const SHOWN_APPS: usize = 8;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Usage {
    pub dictations: u64,
    pub words: u64,
    pub audio_ms: u64,
}

impl Usage {
    fn add(&mut self, words: u64, audio_ms: u64) {
        self.dictations += 1;
        self.words += words;
        self.audio_ms += audio_ms;
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Stats {
    /// Keyed by local date, "YYYY-MM-DD".
    pub days: BTreeMap<String, Usage>,
    /// Keyed by the app's name, such as `slack.exe`. Empty while history is off.
    pub apps: BTreeMap<String, Usage>,
    /// The dashboard's time zone, so days follow the user's calendar.
    pub utc_offset_minutes: i32,
    /// Set once earlier history has been counted.
    pub seeded: bool,
}

fn day_key(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

fn parse_day(key: &str) -> Option<Date> {
    let mut parts = key.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
    let day = parts.next()?.parse().ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

impl Stats {
    fn offset(&self) -> UtcOffset {
        UtcOffset::from_whole_seconds(self.utc_offset_minutes.saturating_mul(60))
            .unwrap_or(UtcOffset::UTC)
    }

    pub fn today(&self) -> Date {
        OffsetDateTime::now_utc().to_offset(self.offset()).date()
    }

    pub fn record(&mut self, words: usize, audio_ms: u64, app: Option<&str>) {
        let words = words as u64;
        self.days
            .entry(day_key(self.today()))
            .or_default()
            .add(words, audio_ms);
        if let Some(app) = app.filter(|app| !app.is_empty() && app.len() <= 256)
            && (self.apps.contains_key(app) || self.apps.len() < MAX_APPS)
        {
            self.apps
                .entry(app.into())
                .or_default()
                .add(words, audio_ms);
        }
    }

    /// Counts dictations saved before stats existed, once.
    pub fn seed(&mut self, history: &[Entry]) {
        if self.seeded {
            return;
        }
        self.seeded = true;
        let offset = self.offset();
        for entry in history {
            if let Ok(created) = OffsetDateTime::parse(&entry.created_at, &Rfc3339) {
                self.days
                    .entry(day_key(created.to_offset(offset).date()))
                    .or_default()
                    .add(entry.words as u64, entry.audio_ms);
            }
        }
    }

    pub fn clear(&mut self) {
        self.days.clear();
        self.apps.clear();
    }

    pub fn total(&self) -> Usage {
        self.days
            .values()
            .fold(Usage::default(), |total, day| Usage {
                dictations: total.dictations + day.dictations,
                words: total.words + day.words,
                audio_ms: total.audio_ms + day.audio_ms,
            })
    }

    pub fn summary(&self) -> Summary {
        self.summary_on(self.today())
    }

    fn summary_on(&self, today: Date) -> Summary {
        let total = self.total();
        let days: Vec<Date> = self.days.keys().filter_map(|key| parse_day(key)).collect();
        let mut longest = 0;
        let mut run = 0;
        let mut previous: Option<Date> = None;
        for &day in &days {
            run = if previous.is_some_and(|before| before + Duration::days(1) == day) {
                run + 1
            } else {
                1
            };
            longest = longest.max(run);
            previous = Some(day);
        }
        // A streak stays alive until a whole day passes without dictation.
        let mut streak = 0;
        let mut day = if self.days.contains_key(&day_key(today)) {
            Some(today)
        } else {
            today.previous_day()
        };
        while let Some(current) = day.filter(|day| self.days.contains_key(&day_key(*day))) {
            streak += 1;
            day = current.previous_day();
        }
        let mut apps: Vec<_> = self.apps.iter().collect();
        apps.sort_by(|a, b| b.1.words.cmp(&a.1.words).then(a.0.cmp(b.0)));
        let app_words: u64 = self.apps.values().map(|usage| usage.words).sum();
        Summary {
            metrics: Metrics::new(total.words, total.audio_ms),
            dictations: total.dictations,
            streak,
            longest_streak: longest,
            active_days: days.len(),
            today_words: self.days.get(&day_key(today)).map_or(0, |day| day.words),
            apps: apps
                .into_iter()
                .take(SHOWN_APPS)
                .map(|(app, usage)| AppShare {
                    app: app.clone(),
                    dictations: usage.dictations,
                    words: usage.words,
                    percent: (usage.words * 100).checked_div(app_words).unwrap_or(0) as u8,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct Metrics {
    pub words: u64,
    pub words_per_minute: u64,
    pub saved_minutes: f64,
}

impl Metrics {
    pub fn new(words: u64, audio_ms: u64) -> Self {
        let minutes = audio_ms as f64 / 60_000.0;
        Self {
            words,
            words_per_minute: if audio_ms == 0 {
                0
            } else {
                (words as f64 / minutes).round() as u64
            },
            saved_minutes: (words as f64 / TYPING_WORDS_PER_MINUTE - minutes).max(0.0),
        }
    }
}

#[derive(Serialize)]
pub struct AppShare {
    app: String,
    dictations: u64,
    words: u64,
    percent: u8,
}

#[derive(Serialize)]
pub struct Summary {
    #[serde(flatten)]
    pub metrics: Metrics,
    dictations: u64,
    streak: u32,
    longest_streak: u32,
    active_days: usize,
    today_words: u64,
    apps: Vec<AppShare>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        parse_day(text).unwrap()
    }

    #[test]
    fn streaks_count_consecutive_days_and_survive_until_a_day_is_missed() {
        let mut stats = Stats::default();
        for day in [
            "2026-01-01",
            "2026-01-02",
            "2026-01-03",
            "2026-02-10",
            "2026-02-11",
        ] {
            stats.days.insert(day.into(), Usage::default());
        }
        let summary = stats.summary_on(date("2026-02-12"));
        assert_eq!(summary.streak, 2);
        assert_eq!(summary.longest_streak, 3);
        assert_eq!(summary.active_days, 5);
        assert_eq!(stats.summary_on(date("2026-02-11")).streak, 2);
        assert_eq!(stats.summary_on(date("2026-02-13")).streak, 0);
    }

    #[test]
    fn records_words_time_and_apps_then_clears() {
        let mut stats = Stats::default();
        stats.record(30, 30_000, Some("slack.exe"));
        stats.record(10, 15_000, None);
        stats.record(60, 45_000, Some("code.exe"));
        let summary = stats.summary();
        assert_eq!(summary.metrics.words, 100);
        assert_eq!(summary.metrics.words_per_minute, 67);
        assert_eq!(summary.dictations, 3);
        assert_eq!(summary.today_words, 100);
        assert_eq!(summary.streak, 1);
        assert_eq!(summary.apps[0].app, "code.exe");
        assert_eq!(summary.apps[0].percent, 66);
        assert_eq!(summary.apps[1].percent, 33);
        stats.clear();
        assert_eq!(stats.summary().metrics.words, 0);
        assert!(stats.summary().apps.is_empty());
    }

    #[test]
    fn earlier_history_is_counted_once_in_the_local_day() {
        let mut library = crate::library::Library::default();
        library.record(
            "one two three".into(),
            3000,
            crate::library::Style::Verbatim,
            false,
        );
        library.history[0].created_at = "2026-03-01T23:30:00Z".into();
        let mut stats = Stats {
            utc_offset_minutes: 6 * 60,
            ..Stats::default()
        };
        stats.seed(&library.history);
        stats.seed(&library.history);
        assert_eq!(stats.days["2026-03-02"].words, 3);
        assert_eq!(stats.total().dictations, 1);
    }

    #[test]
    fn metrics_estimate_time_saved_against_typing() {
        let metrics = Metrics::new(400, 120_000);
        assert_eq!(metrics.words_per_minute, 200);
        assert_eq!(metrics.saved_minutes, 8.0);
        assert_eq!(Metrics::new(0, 0).words_per_minute, 0);
    }
}
