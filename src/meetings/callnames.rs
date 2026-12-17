//! Names for the other side of a call, from what the call app itself shows: who it marks as
//! talking, or the only other person there. Nothing is guessed. When the app shows nothing
//! clear, a line gets no name.

mod parse;
#[cfg(windows)]
mod watch;

#[cfg(windows)]
pub use watch::watch;

use parse::{Reading, flat, norm, speaker_name};
use serde::{Deserialize, Serialize};

/// A reading stands until the next one, but never longer than this, so an app that stopped
/// answering doesn't keep naming someone.
const HOLD_MS: u64 = 2000;
/// A stage can show fewer people than are in the call, such as during a screen share. The most
/// people seen this long before or after a line count as the size of the call.
const CROWD_MS: u64 = 300_000;
/// A mark that stays on a tile while others come and go is not talking. These tell such marks:
/// the time looked at on each side of a line, and the least of it that must have been read.
const STEADY_MS: u64 = 150_000;
const STEADY_LEAST_MS: u64 = 20_000;

/// A stretch of the call during which the app showed the same thing.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Span {
    start: u64,
    end: u64,
    /// Places in `Timeline::names`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    speaking: Vec<u16>,
    people: Vec<u16>,
    /// `speaking` is only the one other person who isn't muted, not a mark of the app.
    #[serde(skip_serializing_if = "is_false")]
    by_mute: bool,
    /// Someone is in the call whose name couldn't be read.
    #[serde(skip_serializing_if = "is_false")]
    more: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Who was talking when, in meeting time.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Timeline {
    names: Vec<String>,
    /// The names the app showed for the person using Hanasu, as places in `names`.
    me: Vec<u16>,
    spans: Vec<Span>,
}

impl Timeline {
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Adds what the call app showed at `ms`. An empty reading means it couldn't be read.
    fn record(&mut self, ms: u64, reading: &Reading) {
        let span = Span {
            start: ms,
            end: ms + HOLD_MS,
            speaking: self.places(&reading.speaking),
            people: self.places(&reading.people),
            by_mute: reading.by_mute,
            more: reading.more,
        };
        let me = self.places(&reading.me);
        self.add_me(me);
        self.push(span);
    }

    /// Adds the timeline of a recording that continued this meeting.
    pub fn extend(&mut self, later: Timeline) {
        let places: Vec<u16> = later.names.iter().map(|name| self.place(name)).collect();
        let moved = |old: &[u16]| {
            let mut new: Vec<u16> = old
                .iter()
                .filter_map(|place| places.get(usize::from(*place)).copied())
                .collect();
            new.sort_unstable();
            new
        };
        self.add_me(moved(&later.me));
        for span in later.spans {
            self.push(Span {
                speaking: moved(&span.speaking),
                people: moved(&span.people),
                ..span
            });
        }
    }

    fn add_me(&mut self, places: Vec<u16>) {
        for place in places {
            if !self.me.contains(&place) {
                self.me.push(place);
            }
        }
    }

    /// Adds a span after the others. It ends the one before it, or continues it when the app
    /// still shows the same thing.
    fn push(&mut self, mut span: Span) {
        if let Some(last) = self.spans.last_mut() {
            span.start = span.start.max(last.start);
            let same = span.start <= last.end
                && span.speaking == last.speaking
                && span.people == last.people
                && (span.by_mute, span.more) == (last.by_mute, last.more);
            if same {
                last.end = last.end.max(span.end);
                return;
            }
            last.end = last.end.min(span.start);
            if last.end <= last.start {
                self.spans.pop();
            }
        }
        if span.end > span.start && !(span.speaking.is_empty() && span.people.is_empty()) {
            self.spans.push(span);
        }
    }

    fn places(&mut self, names: &[String]) -> Vec<u16> {
        let mut places: Vec<u16> = names.iter().map(|name| self.place(name)).collect();
        places.sort_unstable();
        places.dedup();
        places
    }

    fn place(&mut self, name: &str) -> u16 {
        let key = norm(name);
        let place = self.names.iter().position(|known| norm(known) == key);
        place.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        }) as u16
    }

    /// The speaker of each line of the other side, given as its start and end in meeting
    /// milliseconds. `None` when the call app didn't clearly show one person for most of it.
    pub fn names(&self, lines: &[(u64, u64)]) -> Vec<Option<String>> {
        lines
            .iter()
            .map(|(start, end)| {
                let place = self.speaker(*start, (*end).max(start + 1))?;
                speaker_name(self.names.get(usize::from(place))?)
            })
            .collect()
    }

    fn speaker(&self, start: u64, end: u64) -> Option<u16> {
        let steady = self.steady_marks(start.midpoint(end));
        let crowd = self
            .between(start.saturating_sub(CROWD_MS), end + CROWD_MS)
            .map(|(span, _)| self.size(span))
            .max()?;
        let mut times: Vec<(u16, u64)> = Vec::new();
        for (span, time) in self.between(start, end) {
            if let Some(who) = self.who(span, crowd, &steady) {
                add_time(&mut times, who, time);
            }
        }
        let (who, time) = times.into_iter().max_by_key(|(_, time)| *time)?;
        (time * 2 > end - start).then_some(who)
    }

    /// The spans that touch a stretch of time, each with how long it does.
    fn between(&self, start: u64, end: u64) -> impl Iterator<Item = (&Span, u64)> {
        let first = self.spans.partition_point(|span| span.end <= start);
        self.spans[first..]
            .iter()
            .take_while(move |span| span.start < end)
            .map(move |span| {
                let time = span.end.min(end).saturating_sub(span.start.max(start));
                (span, time)
            })
    }

    fn others<'a>(&'a self, places: &'a [u16]) -> impl Iterator<Item = u16> + 'a {
        let others = places.iter().filter(|place| !self.me.contains(place));
        others.copied()
    }

    /// How many people a span showed. The user can be shown under two names, such as "You".
    fn size(&self, span: &Span) -> usize {
        let others = self.others(&span.people).count();
        others + usize::from(others < span.people.len()) + usize::from(span.more)
    }

    /// Who the other side was during a span.
    fn who(&self, span: &Span, crowd: usize, steady: &[u16]) -> Option<u16> {
        // With one other person in the call, its sound can only be theirs. Someone marked who
        // isn't among the people shown means the list is out of date.
        let mut others = self.others(&span.people);
        if crowd == 2
            && !span.more
            && span.people.len() > 1
            && let (Some(other), None) = (others.next(), others.next())
            && self.others(&span.speaking).all(|place| place == other)
        {
            return Some(other);
        }
        if span.by_mute && crowd > self.size(span) {
            return None;
        }
        let mut marked = self
            .others(&span.speaking)
            .filter(|place| !steady.contains(place));
        let who = marked.next()?;
        marked.next().is_none().then_some(who)
    }

    /// People marked nearly all the time around a moment, while two or more are marked most of
    /// that time. One person marked alone for minutes is giving a talk, and stays.
    fn steady_marks(&self, at: u64) -> Vec<u16> {
        let (mut seen, mut crowded) = (0, 0);
        let mut marked: Vec<(u16, u64)> = Vec::new();
        for (span, time) in self.between(at.saturating_sub(STEADY_MS), at + STEADY_MS) {
            if span.people.is_empty() {
                continue;
            }
            seen += time;
            if self.others(&span.speaking).count() > 1 {
                crowded += time;
            }
            for place in self.others(&span.speaking) {
                add_time(&mut marked, place, time);
            }
        }
        if seen < STEADY_LEAST_MS || crowded * 2 < seen {
            return Vec::new();
        }
        marked.retain(|(_, time)| time * 5 >= seen * 4);
        marked.into_iter().map(|(place, _)| place).collect()
    }
}

fn add_time(times: &mut Vec<(u16, u64)>, place: u16, time: u64) {
    match times.iter_mut().find(|(known, _)| *known == place) {
        Some((_, total)) => *total += time,
        None => times.push((place, time)),
    }
}

/// The call apps that can be read.
#[derive(Clone, Copy, Debug, PartialEq)]
enum App {
    Zoom,
    Teams,
    Meet,
}

const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
];

impl App {
    /// From the name `calls.rs` gives a call.
    fn from_call(call: &str) -> Option<Self> {
        match call {
            "Zoom" => Some(Self::Zoom),
            "Microsoft Teams" => Some(Self::Teams),
            "Google Meet" => Some(Self::Meet),
            _ => None,
        }
    }

    /// Whether a window can hold the call, by its program's lowercase name and its title.
    /// A browser counts only while the call's tab is in front.
    fn may_hold_call(self, program: &str, title: &str) -> bool {
        let title = flat(title);
        match self {
            Self::Zoom => {
                program == "zoom.exe"
                    && (title.starts_with("Zoom Meeting")
                        || title.starts_with("Zoom Webinar")
                        || title == "Meeting")
            }
            // Its calendar and chat windows look the same from outside.
            Self::Teams => {
                matches!(program, "ms-teams.exe" | "teams.exe")
                    || (BROWSERS.contains(&program) && title.contains("Microsoft Teams"))
            }
            Self::Meet => BROWSERS.contains(&program) && parse::is_meet_title(&title),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE: &[&str] = &["Alex Morgan", "Dana Smith", "Ann Lee"];
    const PAIR: &[&str] = &["Alex Morgan", "Dana Smith"];

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn reading(people: &[&str], speaking: &[&str]) -> Reading {
        Reading {
            people: owned(people),
            speaking: owned(speaking),
            me: owned(&["Alex Morgan"]),
            ..Reading::default()
        }
    }

    /// A reading every 500 ms in each stretch, all saying the same.
    fn timeline(runs: &[(u64, u64, Reading)]) -> Timeline {
        let mut timeline = Timeline::default();
        for (from, to, reading) in runs {
            for ms in (*from..*to).step_by(500) {
                timeline.record(ms, reading);
            }
        }
        timeline
    }

    fn name(timeline: &Timeline, start: u64, end: u64) -> Option<String> {
        timeline.names(&[(start, end)]).remove(0)
    }

    #[test]
    fn a_line_belongs_to_the_one_marked_for_most_of_it() {
        let whole = timeline(&[(0, 10_000, reading(THREE, &["Dana Smith"]))]);
        assert_eq!(name(&whole, 2000, 6000).as_deref(), Some("Dana Smith"));
        // A line too short to measure belongs to whoever it was when it started.
        assert_eq!(name(&whole, 3000, 3000).as_deref(), Some("Dana Smith"));
        let most = timeline(&[
            (0, 3000, reading(THREE, &["Ann Lee"])),
            (3000, 10_000, reading(THREE, &["Dana Smith"])),
        ]);
        assert_eq!(name(&most, 2000, 7000).as_deref(), Some("Dana Smith"));
        let split = timeline(&[
            (0, 4000, reading(THREE, &["Ann Lee"])),
            (4000, 6000, reading(THREE, &[])),
            (6000, 10_000, reading(THREE, &["Dana Smith"])),
        ]);
        assert_eq!(name(&split, 2000, 8000), None);
    }

    #[test]
    fn unclear_marks_name_nobody() {
        for speaking in [&["Ann Lee", "Dana Smith"][..], &["Alex Morgan"], &[]] {
            let unclear = timeline(&[(0, 10_000, reading(THREE, speaking))]);
            assert_eq!(name(&unclear, 1000, 5000), None, "{speaking:?}");
        }
        assert_eq!(name(&Timeline::default(), 1000, 5000), None);
        // The app stopped answering, or couldn't be read.
        let dana = reading(THREE, &["Dana Smith"]);
        let stopped = timeline(&[(0, 1000, dana.clone())]);
        assert_eq!(name(&stopped, 4000, 8000), None);
        let lost = timeline(&[(0, 2000, dana), (2000, 10_000, Reading::default())]);
        assert_eq!(name(&lost, 0, 6000), None);
    }

    #[test]
    fn the_only_other_person_is_the_speaker() {
        let pair = |speaking: &[&str]| {
            let timeline = timeline(&[(0, 10_000, reading(PAIR, speaking))]);
            name(&timeline, 1000, 5000)
        };
        for speaking in [&[][..], &["Alex Morgan"], &["Dana Smith"]] {
            assert_eq!(pair(speaking).as_deref(), Some("Dana Smith"));
        }
        // Someone outside the list is marked, so the list is out of date.
        assert_eq!(pair(&["Ann Lee"]).as_deref(), Some("Ann Lee"));
        assert_eq!(pair(&["Dana Smith", "Ann Lee"]), None);
        // Which of the two is the user isn't known.
        let unknown = Reading {
            me: Vec::new(),
            ..reading(PAIR, &[])
        };
        let call = timeline(&[(0, 10_000, unknown.clone())]);
        assert_eq!(name(&call, 1000, 5000), None);
        // It is once any reading of the call says so.
        let later = timeline(&[(0, 5000, unknown), (5000, 6000, reading(PAIR, &[]))]);
        assert_eq!(name(&later, 1000, 4000).as_deref(), Some("Dana Smith"));
    }

    #[test]
    fn a_stage_showing_two_of_a_bigger_call_is_no_call_of_two() {
        let two = reading(PAIR, &[]);
        let bigger = timeline(&[
            (0, 60_000, two.clone()),
            (60_000, 61_000, reading(THREE, &[])),
        ]);
        assert_eq!(name(&bigger, 1000, 5000), None);
        let unread = Reading { more: true, ..two };
        assert_eq!(name(&timeline(&[(0, 9000, unread)]), 1000, 5000), None);
        // Who is muted says nothing while someone may be hidden.
        let by_mute = Reading {
            by_mute: true,
            ..reading(THREE, &["Dana Smith"])
        };
        let shown = timeline(&[(0, 9000, by_mute.clone())]);
        assert_eq!(name(&shown, 1000, 5000).as_deref(), Some("Dana Smith"));
        let four = reading(&["Alex Morgan", "Dana Smith", "Ann Lee", "Bo Park"], &[]);
        let hidden = timeline(&[(0, 9000, by_mute), (9000, 10_000, four)]);
        assert_eq!(name(&hidden, 1000, 5000), None);
    }

    #[test]
    fn a_mark_that_never_leaves_a_tile_is_not_talking() {
        let room = &["Theo Lane", "Pia Stone", "Dana Smith", "Ann Lee", "Bo Park"];
        let marks = |speaking: &[&str]| reading(room, speaking);
        let steady = marks(&["Theo Lane", "Pia Stone"]);
        let dana = marks(&["Theo Lane", "Pia Stone", "Dana Smith"]);
        let call = timeline(&[
            (0, 60_000, steady.clone()),
            (60_000, 90_000, dana),
            (90_000, 140_000, steady.clone()),
            (140_000, 146_000, marks(&["Pia Stone"])),
            (146_000, 300_000, steady),
        ]);
        assert_eq!(name(&call, 62_000, 70_000).as_deref(), Some("Dana Smith"));
        assert_eq!(name(&call, 120_000, 130_000), None);
        assert_eq!(name(&call, 140_000, 146_000), None);
        let talk = timeline(&[(0, 300_000, marks(&["Dana Smith"]))]);
        assert_eq!(name(&talk, 100_000, 110_000).as_deref(), Some("Dana Smith"));
        // A few seconds of two marks together can't tell.
        let short = timeline(&[
            (0, 4000, marks(&["Ann Lee", "Dana Smith"])),
            (4000, 8000, marks(&["Dana Smith"])),
        ]);
        assert_eq!(name(&short, 4000, 8000).as_deref(), Some("Dana Smith"));
    }

    #[test]
    fn neighbouring_readings_are_kept_as_one_span() {
        let dana = reading(THREE, &["Dana Smith"]);
        let mut call = timeline(&[(0, 600_000, dana.clone())]);
        // Meeting time stands still during a pause, so a moment can be read twice.
        call.record(599_500, &dana);
        assert_eq!(call.spans.len(), 1);
        assert_eq!((call.spans[0].start, call.spans[0].end), (0, 601_500));
        call.record(600_000, &Reading::default());
        assert_eq!(call.spans[0].end, 600_000);
        call.record(610_000, &dana);
        // The other order of a name is the same person.
        call.record(610_500, &reading(THREE, &["Smith, Dana"]));
        assert_eq!((call.spans.len(), call.names.len()), (2, 3));
        assert!(!call.is_empty() && Timeline::default().is_empty());
    }

    #[test]
    fn a_saved_timeline_can_be_continued() {
        let mut call = timeline(&[(0, 9000, reading(THREE, &["Dana Smith"]))]);
        let three = reading(&["Bo Park", "Alex Morgan", "Ann Lee"], &["Ann Lee"]);
        let two = reading(&["Bo Park", "Ann Lee"], &["Bo Park"]);
        call.extend(timeline(&[(10_000, 19_000, three), (19_000, 29_000, two)]));
        let saved = serde_json::to_string(&call).unwrap();
        let loaded: Timeline = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded, call);
        let named = [Some("Dana Smith"), Some("Ann Lee"), Some("Bo Park")];
        assert_eq!(
            loaded.names(&[(1000, 5000), (11_000, 15_000), (20_000, 25_000)]),
            named.map(|name| name.map(str::to_owned))
        );
        // A damaged file names nobody and doesn't crash.
        let damaged = r#"{"names":["Ann Lee"],"spans":[{"start":5,"end":0},
            {"start":0,"end":9000,"speaking":[7],"people":[8]}]}"#;
        let damaged: Timeline = serde_json::from_str(damaged).unwrap();
        assert_eq!(name(&damaged, 0, 5000), None);
    }

    #[test]
    fn only_windows_that_can_hold_the_call_are_read() {
        let meet = |title| App::Meet.may_hold_call("chrome.exe", title);
        assert!(meet("Meet - abc-defg-hij - Google Chrome"));
        assert!(meet(
            "Meet – abc-defg-hij and 1 more page - Work - Microsoft Edge"
        ));
        assert!(!meet("Meeting notes - Google Chrome"));
        assert!(!App::Meet.may_hold_call("notepad.exe", "Meet - abc-defg-hij"));
        let zoom = |title| App::Zoom.may_hold_call("zoom.exe", title);
        assert!(zoom("Zoom Meeting") && zoom("Meeting") && zoom("Zoom Webinar - 123"));
        assert!(!zoom("Zoom Workplace"));
        let teams = |program, title| App::Teams.may_hold_call(program, title);
        assert!(teams("ms-teams.exe", "Weekly | Microsoft Teams"));
        assert!(teams("msedge.exe", "Weekly | Microsoft Teams - Edge"));
        assert!(!teams("msedge.exe", "Inbox"));
        assert_eq!(App::from_call("Google Meet"), Some(App::Meet));
        assert_eq!(App::from_call("Zoom"), Some(App::Zoom));
        assert_eq!(App::from_call("Microsoft Teams"), Some(App::Teams));
        assert_eq!(App::from_call("Slack"), None);
    }
}
