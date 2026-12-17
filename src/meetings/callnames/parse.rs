//! What a call app's window says about who is in the call and who is talking, read from a copy
//! of its accessibility tree. Every rule fails towards reading nothing, so a changed app costs
//! names and doesn't give wrong ones.

use super::App;

/// What an element is, as far as the rules below care.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Role {
    Button,
    Image,
    Input,
    ListItem,
    List,
    MenuItem,
    /// A tool bar, menu bar or title bar.
    Bar,
    Text,
    TreeItem,
    /// A window or a web page.
    Page,
    #[default]
    Other,
}

impl Role {
    /// From a UI Automation control type.
    pub fn from_control_type(id: i32) -> Self {
        match id {
            50000 | 50031 => Self::Button,
            50006 => Self::Image,
            50003 | 50004 => Self::Input,
            50007 | 50029 => Self::ListItem,
            50008 | 50023 | 50028 | 50036 => Self::List,
            50011 => Self::MenuItem,
            50010 | 50021 | 50037 => Self::Bar,
            50020 => Self::Text,
            50024 => Self::TreeItem,
            50030 | 50032 => Self::Page,
            _ => Self::Other,
        }
    }
}

/// One element of a window.
#[derive(Debug, Default)]
pub struct Node {
    pub role: Role,
    pub name: String,
    /// Its help text, when that says something else than its name.
    pub help: String,
    pub id: String,
    /// The classes of a page's element, separated by spaces.
    pub class: String,
    /// A toast, banner or other live area of a page.
    pub live: bool,
    pub children: Vec<Node>,
}

impl Node {
    fn has_class(&self, class: &str) -> bool {
        self.class.split_whitespace().any(|own| own == class)
    }

    fn words(&self) -> impl Iterator<Item = &str> {
        [self.name.as_str(), self.help.as_str()]
            .into_iter()
            .filter(|words| !words.is_empty())
    }

    /// What it says: its name, else its help text.
    fn label(&self) -> &str {
        self.words().next().unwrap_or_default()
    }
}

pub struct Window {
    pub title: String,
    pub tree: Node,
}

/// What the call app shows at one moment. `people` includes the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub speaking: Vec<String>,
    pub people: Vec<String>,
    pub me: Vec<String>,
    /// `speaking` is only the one other person who isn't muted, not a mark of the app.
    pub by_mute: bool,
    /// Someone is in the call whose name couldn't be read.
    pub more: bool,
}

/// What the call app shows now. `own_name` is the user's name on this computer. It tells their
/// own tile where the app doesn't.
pub fn read(app: App, windows: &[Window], own_name: Option<&str>) -> Reading {
    let own = |name: &str| own_name.is_some_and(|own| same_person(name, own));
    let mut reading = match app {
        App::Zoom => read_zoom(windows, &own),
        App::Teams => read_teams(windows, &own),
        App::Meet => read_meet(windows),
    };
    let known = reading.people.iter().filter(|name| own(name));
    reading.me.extend(known.cloned());
    for names in [&mut reading.speaking, &mut reading.people, &mut reading.me] {
        let mut seen = Vec::new();
        names.retain(|name| {
            let key = norm(name);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        });
    }
    reading
}

/// Visits an element and everything under it, with the elements above each one.
fn walk<'a>(node: &'a Node, visit: &mut dyn FnMut(&'a Node, &[&'a Node])) {
    fn step<'a>(
        node: &'a Node,
        above: &mut Vec<&'a Node>,
        visit: &mut dyn FnMut(&'a Node, &[&'a Node]),
    ) {
        visit(node, above);
        above.push(node);
        for child in &node.children {
            step(child, above, visit);
        }
        above.pop();
    }
    step(node, &mut Vec::new(), visit);
}

fn any(node: &Node, test: &dyn Fn(&Node) -> bool) -> bool {
    test(node) || node.children.iter().any(|child| any(child, test))
}

// Names and words.

/// Text with full-width forms, unusual spaces and direction marks made plain, and trimmed.
pub fn flat(text: &str) -> String {
    let invisible = |c: &char| matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = text
        .chars()
        .filter(|c| !invisible(c))
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '\u{a0}' | '\u{202f}' | '\u{3000}' => ' ',
            _ => c,
        })
        .collect();
    plain.trim().to_owned()
}

fn low(text: &str) -> String {
    flat(text).to_lowercase()
}

fn is_one_of(text: &str, words: &[&str]) -> bool {
    words.contains(&low(text).as_str())
}

fn has_word(text: &str, words: &[&str]) -> bool {
    low(text)
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| words.contains(&word))
}

/// A name for comparing only. Work directories write "Okafor, Riley" where others write
/// "Riley Okafor", so that form is turned around.
pub fn norm(name: &str) -> String {
    let lower = low(name);
    let name = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((family, given)) = name.split_once(',') else {
        return name;
    };
    let (family, given) = (family.trim(), given.trim());
    let plain = |part: &str| !part.is_empty() && part.split(' ').count() <= 3;
    let suffixes = ["jr", "sr", "ii", "iii", "iv", "phd", "md", "esq"];
    let suffix = suffixes.contains(&given.trim_end_matches('.'));
    if plain(family) && plain(given) && !suffix && !given.contains(',') && !name.contains('@') {
        format!("{given} {family}")
    } else {
        name
    }
}

/// Whether two names are the same, also when one is written together, like "alexmorgan".
fn same_person(name: &str, own: &str) -> bool {
    let squash = |text: &str| norm(text).replace([' ', '.', '_', '-'], "");
    norm(name) == norm(own) || squash(name) == squash(own)
}

fn has_letter(text: &str) -> bool {
    text.contains(char::is_alphabetic)
}

/// A name that can be shown as a speaker. Call apps show captions near names, so anything that
/// reads like a sentence is refused. Initials, suffixes and dotted names are fine.
pub fn speaker_name(name: &str) -> Option<String> {
    let name = flat(name);
    let sentence = |word: &str| {
        let word = word.trim_end_matches(',');
        let stem = word.trim_end_matches('.');
        let initials = stem.split('.').all(|part| part.chars().count() == 1);
        let titles = ["dr", "prof", "mr", "mrs", "ms", "jr", "sr", "st"];
        (word.ends_with('.') && !initials && !is_one_of(stem, &titles))
            || word.starts_with('.')
            || word.contains("..")
            || word.contains(|c| ";:!?؛؟۔。।॥…".contains(c))
    };
    let shown = name.chars().count() <= 60
        && has_letter(&name)
        && !name.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        && low(&name) != "you"
        && name.split_whitespace().count() <= 6
        && !name.split_whitespace().any(sentence);
    shown.then_some(name)
}

/// When nobody is marked: a muted person can't be heard, so with exactly one other person not
/// muted the sound is theirs. Needs at least two others, each known to be muted or not.
fn only_unmuted<'a>(reading: &mut Reading, others: impl Iterator<Item = (&'a str, Option<bool>)>) {
    let mut states: Vec<(String, &str, bool)> = Vec::new();
    for (name, muted) in others {
        let (key, Some(muted)) = (norm(name), muted) else {
            return;
        };
        match states.iter().find(|(known, ..)| *known == key) {
            Some((.., known)) if *known != muted => return,
            Some(_) => {}
            None => states.push((key, name, muted)),
        }
    }
    let mut open = states.iter().filter(|(.., muted)| !muted);
    if reading.speaking.is_empty()
        && states.len() > 1
        && let (Some((_, name, _)), None) = (open.next(), open.next())
    {
        reading.speaking.push((*name).to_owned());
        reading.by_mute = true;
    }
}

// Zoom. Each video tile reads "Name, Computer audio unmuted, Video off", with "Active speaker"
// at the end for the one talking, which Zoom shows only with three or more people in the call.
// The participants panel, when open, marks the user with "(me)". The small floating window says
// "Talking: Name".

const ZOOM_UNMUTED: usize = 0;
const ZOOM_MUTED: usize = 1;
const ZOOM_ACTIVE: usize = 2;
const ZOOM_TALKING: usize = 3;
const ZOOM_LIST: usize = 4;
const ZOOM_ME: usize = 5;
/// Zoom's words by language, in the order above.
const ZOOM: &[[&str; 6]] = &[
    [
        "Computer audio unmuted",
        "Computer audio muted",
        "Active speaker",
        "Talking",
        "Participants list",
        "me",
    ],
    [
        "Bei Computeraudio Stummschaltung deaktiviert",
        "Bei Computeraudio Stummschaltung aktiviert",
        "Aktiver Sprecher",
        "Sprechen",
        "Teilnehmerliste",
        "ich",
    ],
    [
        "Audio de la computadora no silenciado",
        "Audio de la computadora silenciado",
        "Orador activo",
        "Hablando",
        "Lista de participantes",
        "yo",
    ],
    [
        "Son de l'ordinateur rétabli",
        "Ordinateur mis en sourdine",
        "Intervenant actif",
        "La parole est à",
        "Liste des participants",
        "moi",
    ],
    [
        "Audio computer attivato",
        "Audio computer disattivato",
        "Oratore attivo",
        "Conversazione in corso",
        "Elenco dei partecipanti",
        "io",
    ],
    [
        "Áudio do computador ativado",
        "Áudio do computador desativado",
        "Orador ativo",
        "Falando",
        "Lista de participantes",
        "eu",
    ],
    [
        "Computeraudio ingeschakeld",
        "Computeraudio gedempt",
        "Actieve spreker",
        "Aan het spreken",
        "Deelnemerslijst",
        "ik",
    ],
    [
        "Datorljudet aktiverades",
        "Datorljudet inaktiverades",
        "Aktiv talare",
        "Talar",
        "Deltagarlista",
        "jag",
    ],
    [
        "ミュート解除されたコンピュータ オーディオ",
        "ミュートされたコンピュータ オーディオ",
        "アクティブ スピーカー",
        "発言中",
        "参加者リスト",
        "自分",
    ],
    [
        "电脑音频开启",
        "电脑音频静音",
        "当前演讲者",
        "正在发言",
        "参会者列表",
        "我",
    ],
];

/// Whether text is one of Zoom's words, in any language.
fn zoom_word(text: &str, word: usize) -> bool {
    let text = low(text);
    ZOOM.iter().any(|words| words[word].to_lowercase() == text)
}

/// A name without the tags Zoom puts after it, and whether they say it is the user:
/// "Ana Ruiz (Host, me)".
fn zoom_name(text: &str) -> (String, bool) {
    let mut name = flat(text);
    let mut me = false;
    loop {
        name.truncate(name.trim_end_matches([' ', ',']).len());
        let Some(start) = name.rfind('(').filter(|_| name.ends_with(')')) else {
            return (name, me);
        };
        let tags: Vec<&str> = name[start + 1..name.len() - 1].split([',', '、']).collect();
        let own = tags.iter().any(|tag| zoom_word(tag, ZOOM_ME));
        let known = |tag: &&str| {
            zoom_word(tag, ZOOM_ME)
                || is_one_of(tag, &["host", "co-host", "guest", "interpreter"])
                || low(tag).starts_with("participant id:")
        };
        if !tags.iter().all(known) {
            return (name, me);
        }
        me |= own;
        name.truncate(start);
    }
}

#[derive(Debug, PartialEq)]
struct ZoomTile {
    name: String,
    me: bool,
    talking: bool,
    /// `None` when the tile doesn't say, such as for someone on a phone.
    muted: Option<bool>,
}

/// Zoom writes the audio state straight after the name, so everything from it on is status,
/// whatever it says ("Reaction: Raise hand").
fn zoom_tile(text: &str) -> Option<ZoomTile> {
    let text = flat(text);
    let fields: Vec<&str> = text.split([',', '、']).map(str::trim).collect();
    let is_state = |field: &&str| {
        let lower = field.to_lowercase();
        [ZOOM_UNMUTED, ZOOM_MUTED, ZOOM_ACTIVE]
            .iter()
            .any(|word| zoom_word(field, *word))
            || lower.starts_with("no audio")
            || lower.starts_with("telephone")
    };
    let state = 1 + fields.iter().skip(1).position(is_state)?;
    let (name, me) = zoom_name(&fields[..state].join(", "));
    let muted = if zoom_word(fields[state], ZOOM_UNMUTED) {
        Some(false)
    } else {
        zoom_word(fields[state], ZOOM_MUTED).then_some(true)
    };
    has_letter(&name).then(|| ZoomTile {
        name,
        me,
        talking: fields[state..]
            .iter()
            .any(|field| zoom_word(field, ZOOM_ACTIVE)),
        muted,
    })
}

fn read_zoom(windows: &[Window], own: &dyn Fn(&str) -> bool) -> Reading {
    let mut reading = Reading::default();
    let mut tiles: Vec<ZoomTile> = Vec::new();
    let is_captions = |node: &Node| {
        let words = format!("{} {}", node.id, node.label()).to_lowercase();
        words.contains("caption") || words.contains("transcript")
    };
    let is_list = |node: &Node| {
        node.role == Role::List && node.words().any(|words| zoom_word(words, ZOOM_LIST))
    };
    for window in windows {
        walk(&window.tree, &mut |node, above| {
            if node.role == Role::Input
                || is_captions(node)
                || above.iter().any(|node| is_captions(node))
            {
                return;
            }
            if node.role == Role::Text {
                let text = flat(node.label());
                if let Some((label, name)) = text.split_once(':')
                    && zoom_word(label, ZOOM_TALKING)
                {
                    let name = speaker_name(&zoom_name(name).0);
                    reading.speaking.extend(name);
                }
            } else if let Some(tile) = node.words().find_map(zoom_tile) {
                tiles.push(tile);
            } else if node.role == Role::ListItem && above.iter().any(|node| is_list(node)) {
                // A row of the participants panel. Its first text is the name.
                let mut text = String::new();
                walk(node, &mut |part, _| {
                    if text.is_empty() && part.role == Role::Text {
                        text = part.label().to_owned();
                    }
                });
                let (name, me) = zoom_name(if text.is_empty() { node.label() } else { &text });
                if has_letter(&name) {
                    if me {
                        reading.me.push(name.clone());
                    }
                    reading.people.push(name);
                }
            }
        });
    }
    for tile in &tiles {
        reading.people.push(tile.name.clone());
        if tile.talking {
            reading.speaking.push(tile.name.clone());
        }
        if tile.me {
            reading.me.push(tile.name.clone());
        }
    }
    let me: Vec<String> = reading.me.iter().map(|name| norm(name)).collect();
    let mine = |tile: &&ZoomTile| me.contains(&norm(&tile.name)) || own(&tile.name);
    if tiles.iter().any(|tile| mine(&tile)) {
        let others = tiles.iter().filter(|tile| !mine(tile));
        only_unmuted(&mut reading, others.map(|tile| (&*tile.name, tile.muted)));
    }
    reading
}

// Google Meet. It marks nobody in words: each tile shows the person's name as text, and the tile
// of the one talking gets a class. Google can rename that class in any release. Then nobody is
// marked, and only a call of two gets names. A tile is the element seven levels above a name.

const MEET_TALKING: &str = "v5h6Xc";
const MEET_TILE_UP: usize = 7;

/// Meet's own words that stand alone like a name.
const MEET_WORDS: &[&str] = &[
    "meet",
    "reframe",
    "captions",
    "chat",
    "people",
    "activities",
    "host controls",
    "present",
    "raise hand",
    "reactions",
    "recaptcha",
    "upgrade",
    "in the meeting",
    "contributors",
    "waiting to join",
    "raised hands",
    "hands raised",
    "viewers",
    "meeting host",
    "host",
    "co-host",
    "admit",
    "deny",
    "am",
    "pm",
];
/// Lowercase words inside real names, as in "Ana María de la Cruz".
const PARTICLES: &[&str] = &[
    "de", "del", "della", "der", "den", "di", "da", "das", "do", "dos", "du", "la", "le", "van",
    "von", "ter", "ten", "y", "e", "bin", "binti", "al", "el", "ibn", "zu",
];

/// "Meet - abc-defg-hij" has the word and "Meeting notes" doesn't.
pub fn is_meet_title(title: &str) -> bool {
    has_word(title, &["meet"])
}

/// A tile's name and whether Meet says it is the user. `None` for anything else Meet writes in
/// a box of its own: sentences, times, a shared tab's title and control labels.
fn meet_name(text: &str) -> Option<(String, bool)> {
    let mut name = flat(text);
    let mut me = low(&name) == "you";
    if name.ends_with(')')
        && let Some(start) = name.rfind('(')
    {
        let tag = &name[start..];
        let own = has_word(tag, &["you"]);
        if own || has_word(tag, &["presenting", "presentation"]) {
            me |= own;
            name.truncate(name[..start].trim_end().len());
        }
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    let code = name.split('-').map(str::len).eq([3, 4, 3])
        && name.chars().all(|c| c == '-' || c.is_ascii_lowercase());
    let separated = [" - ", " – ", " — ", " | "];
    // "Jr." and initials end with a period too.
    let last = words.last().map_or(0, |word| word.chars().count());
    let lowercase = |word: &&str| word.starts_with(char::is_lowercase) && !PARTICLES.contains(word);
    let refused = !(2..=60).contains(&name.chars().count())
        || !has_letter(&name)
        || name.contains(|c: char| c.is_numeric() || "?!…:/⌘".contains(c))
        || name.contains("..")
        || (name.ends_with('.') && last > 3)
        || is_one_of(&name, MEET_WORDS)
        || code
        || separated.iter().any(|mark| name.contains(mark))
        || words.len() > 5
        || (words.len() > 1 && words.iter().any(lowercase));
    (!refused).then_some((name, me))
}

fn read_meet(windows: &[Window]) -> Reading {
    let mut reading = Reading::default();
    for window in windows.iter().filter(|window| is_meet_title(&window.title)) {
        // The meeting's own name stands alone on the page too.
        let title = flat(&window.title).replace(['–', '—'], "-");
        let title: Vec<String> = title.split(" - ").map(low).collect();
        let is_hidden = |node: &Node| {
            let words = ["chat", "message", "messages", "captions"];
            node.live || (node.role != Role::Page && has_word(node.label(), &words))
        };
        let mut tiles: Vec<(&Node, Vec<(String, bool)>)> = Vec::new();
        walk(&window.tree, &mut |node, above| {
            if node.role != Role::Text
                || above.len() < MEET_TILE_UP
                || above.iter().any(|node| is_hidden(node))
            {
                return;
            }
            let text = flat(node.label());
            // "3 others" stands for the people who don't fit on the stage.
            if let Some((count, "others" | "other" | "more")) = text.split_once(' ')
                && count.trim_start_matches('+').parse::<u32>().is_ok()
            {
                reading.more = true;
            }
            let Some(name) = meet_name(&text).filter(|(name, _)| !title.contains(&low(name)))
            else {
                return;
            };
            let root = above[above.len() - MEET_TILE_UP];
            match tiles.iter_mut().find(|(tile, _)| std::ptr::eq(*tile, root)) {
                Some((_, names)) => names.push(name),
                None => tiles.push((root, vec![name])),
            }
        });
        // A box that holds several names is no tile.
        tiles.retain(|(_, names)| names.iter().all(|name| norm(&name.0) == norm(&names[0].0)));
        for (tile, names) in &tiles {
            let name = &names[0].0;
            reading.people.push(name.clone());
            if names.iter().any(|(_, me)| *me) {
                reading.me.push(name.clone());
            }
            if any(tile, &|node| node.has_class(MEET_TALKING)) {
                reading.speaking.push(name.clone());
            }
        }
        // A mark outside every tile belongs to someone whose name couldn't be read.
        let is_tile = |node: &Node| tiles.iter().any(|(tile, _)| std::ptr::eq(*tile, node));
        walk(&window.tree, &mut |node, above| {
            reading.more |= node.has_class(MEET_TALKING)
                && !above.iter().any(|node| is_tile(node))
                && !any(node, &is_tile);
        });
    }
    reading
}

// Microsoft Teams. Each video tile is a menu item that starts with the person's name and ends
// with Teams' own words, and usually holds a text with just the name. While someone talks, the
// last child of their tile has a class of its own. That shape is the same in every language.
// Where words are needed they are English and German, and other languages read as nothing.

const TEAMS_TALKING: &str = "vdi-frame-occlusion";
const TEAMS_HANG_UP: &str = "hangup-button";
/// Menus and cards that open over the call.
const TEAMS_POPUPS: &str = "fluent-default-layer-host";
/// Only a call of two has these.
const TEAMS_ONE_TO_ONE: &[&str] = &[
    "hold-button",
    "transfer-button",
    "consultative-transfer-button",
];
const TEAMS_ROSTER_ROW: &str = "calling-roster-item-";
const TEAMS_ROSTER_NAME: &str = "roster-avatar-img-";
const TEAMS_LISTS: &[&str] = &[
    "participants",
    "attendees",
    "people",
    "in this meeting",
    "in the meeting",
    "teilnehmer",
    "teilnehmende",
    "personen",
    "in dieser besprechung",
];
const TEAMS_ROLES: &[&str] = &[
    "organizer",
    "co-organizer",
    "presenter",
    "guest",
    "external",
    "attendee",
    "host",
    "co-host",
    "interpreter",
    "organisator",
    "organisatorin",
    "mitorganisator",
    "mitorganisatorin",
    "referent",
    "referentin",
    "gast",
    "extern",
    "teilnehmer",
    "teilnehmerin",
    "moderator",
    "moderatorin",
    "dolmetscher",
    "dolmetscherin",
];
const TEAMS_MUTED: &[&str] = &[
    "muted",
    "mic off",
    "microphone off",
    "mic is off",
    "microphone is off",
    "stummgeschaltet",
    "mikrofon aus",
    "mikrofon ist aus",
];
const TEAMS_UNMUTED: &[&str] = &[
    "unmuted",
    "mic on",
    "microphone on",
    "mic is on",
    "microphone is on",
    "nicht stummgeschaltet",
    "stummschaltung aufgehoben",
    "mikrofon an",
    "mikrofon ein",
    "mikrofon ist an",
    "mikrofon ist ein",
];
const TEAMS_TALKS: &[&str] = &[
    "speaking",
    "talking",
    "active speaker",
    "spricht",
    "spricht gerade",
];
/// How a tile with no name inside it ends.
const TEAMS_HINTS: &[&str] = &[
    "context menu is available",
    "has context menu",
    "kontextmenü ist verfügbar",
];
const TEAMS_SELF: &[&str] = &["you", "me", "sie", "du", "ich"];
/// The controls only a call window has. Calendar and chat windows have none.
const TEAMS_CONTROLS: &[&str] = &[
    "leave",
    "leave call",
    "hang up",
    "end call",
    "mute mic",
    "unmute mic",
];

/// Whether a Teams window is a call, and not its calendar or chat.
pub fn is_teams_call(tree: &Node) -> bool {
    any(tree, &|node| {
        // "Leave (Ctrl+Shift+H)"
        let is_control = |label: &str| {
            let label = label.split('(').next().unwrap_or_default();
            is_one_of(label, TEAMS_CONTROLS)
        };
        node.id == TEAMS_HANG_UP
            || (matches!(node.role, Role::Button | Role::MenuItem) && node.words().any(is_control))
    })
}

/// A name without the brackets Teams puts after it, and whether they say it is the user.
fn teams_name(text: &str) -> (String, bool) {
    let mut name = flat(text);
    let mut me = false;
    while name.ends_with(')')
        && let Some(start) = name.rfind('(')
    {
        let tag = &name[start + 1..name.len() - 1];
        let own = is_one_of(tag, TEAMS_SELF);
        if !own && !is_one_of(tag, TEAMS_ROLES) {
            break;
        }
        me |= own;
        name.truncate(name[..start].trim_end().len());
    }
    let end = name.trim_end_matches([',', '.', ':', ';', ' ']).len();
    name.truncate(end);
    (name, me)
}

fn name_like(text: &str) -> bool {
    (2..=60).contains(&text.chars().count())
        && has_letter(text)
        && !text.contains(|c: char| c == '+' || c.is_numeric())
}

fn fields(text: &str) -> Vec<&str> {
    let fields = text.split(',').map(str::trim);
    fields.filter(|field| !field.is_empty()).collect()
}

fn says(fields: &[&str], words: &[&str]) -> bool {
    fields.iter().any(|field| is_one_of(field, words))
}

#[derive(Debug)]
struct TeamsTile {
    name: String,
    me: bool,
    talking: bool,
    muted: Option<bool>,
}

impl TeamsTile {
    /// `status` is what the tile says after the name. Teams mentions the microphone there only
    /// when it is off.
    fn new(name: String, me: bool, status: &[&str]) -> Self {
        Self {
            name,
            me,
            talking: says(status, TEAMS_TALKS),
            muted: (!status.is_empty()).then(|| says(status, TEAMS_MUTED)),
        }
    }
}

/// The user's own tile, which starts with words that differ by language ("Myself video, Name,
/// ..."). It is known by the user's name among them. Without that it is left out, so it never
/// counts as someone else.
fn own_tile(node: &Node, own: &dyn Fn(&str) -> bool) -> Option<TeamsTile> {
    let label = flat(node.label());
    let fields = fields(&label);
    let place = fields.iter().position(|field| own(&teams_name(field).0))?;
    let name = teams_name(fields[place]).0;
    (fields.len() > 2).then(|| TeamsTile::new(name, true, &fields[place + 1..]))
}

/// The status words Teams can put before a name, such as a weak connection.
fn is_badge(field: &str) -> bool {
    has_word(field, &["network", "connection", "netzwerk", "verbindung"])
        || low(field).ends_with("indicator")
        || is_one_of(
            field,
            &["raised hand", "hand raised", "pinned", "spotlighted"],
        )
}

/// The person of a video tile. `alone` allows a tile that says nothing but the name.
fn teams_tile(node: &Node, alone: bool, own: &dyn Fn(&str) -> bool) -> Option<TeamsTile> {
    let full = flat(node.label());
    let mut label = full.as_str();
    let mut myself = false;
    while let Some((first, rest)) = label.split_once(',') {
        let own_video = is_one_of(first, &["myself video"]);
        if !own_video && !is_badge(first) {
            break;
        }
        myself |= own_video;
        label = rest.trim_start();
    }
    // Everything said inside the tile, and the plain texts among it.
    let (mut inner, mut texts) = (Vec::new(), Vec::new());
    for child in &node.children {
        walk(child, &mut |part, _| {
            for words in part.words().map(flat) {
                if part.role == Role::Text && !texts.contains(&words) {
                    texts.push(words.clone());
                }
                inner.push(words);
            }
        });
    }
    let words = fields(label);
    let (hint, before) = words.split_last()?;
    // Two texts that are both among the tile's words are a name and a badge, and which is which
    // can't be told.
    let among = texts.iter().filter(|text| before.contains(&text.as_str()));
    if among.count() < 2 {
        for text in &texts {
            if let Some(tile) = named_tile(label, text, &inner, alone, myself, own) {
                return Some(tile);
            }
        }
    }
    // No text with the name inside: it is the first of the tile's words, when they end the way
    // a tile's do. A text that starts them but runs on is no name.
    let runs_on = |text: &String| !text.is_empty() && label.starts_with(text.as_str());
    if texts.iter().any(runs_on) || before.len() < 2 || !is_one_of(hint, TEAMS_HINTS) {
        return own_tile(node, own);
    }
    let (name, tagged) = teams_name(before[0]);
    let says_you = texts.iter().any(|text| {
        let tag = text.strip_prefix('(').and_then(|tag| tag.strip_suffix(')'));
        tag.is_some_and(|tag| is_one_of(tag, TEAMS_SELF))
    });
    let me = myself || tagged || says_you || own(&name);
    name_like(&name).then(|| TeamsTile::new(name, me, &words[1..]))
}

/// A tile read by a text inside it that is the name its label starts with.
fn named_tile(
    label: &str,
    text: &str,
    inner: &[String],
    alone: bool,
    myself: bool,
    own: &dyn Fn(&str) -> bool,
) -> Option<TeamsTile> {
    // The user's own tile holds "Name, Ich" and reads "Name, ...".
    let short = text.rsplit_once(',').filter(|(name, tag)| {
        let tag = tag.trim();
        let rest = label.strip_prefix(name);
        !label.starts_with(text)
            && (1..=5).contains(&tag.chars().count())
            && tag.chars().all(char::is_alphabetic)
            && rest.is_some_and(|rest| rest.starts_with(','))
    });
    let head = short.map_or(text, |(name, _)| name);
    let mut rest = label.strip_prefix(head)?;
    if rest.is_empty() && !alone {
        return None;
    }
    // "Jonas Weber (Contoso GmbH), ..."
    if let Some(bracket) = rest.trim_start().strip_prefix('(')
        && let Some((_, after)) = bracket.split_once(')')
        && after.trim_start().starts_with(',')
    {
        rest = after;
    }
    // What follows is Teams' words after a comma, or another text of the tile run together with
    // the name, such as a guest's badge.
    let rest = rest.trim();
    let run = rest.split(',').next().unwrap_or_default().trim();
    let known = |text: &str| inner.iter().any(|words| words == text);
    if !rest.is_empty() && !rest.starts_with(',') && !known(rest) && !known(run) {
        return None;
    }
    let (name, tagged) = teams_name(head);
    let me = myself || short.is_some() || tagged || own(&name);
    name_like(&name).then(|| TeamsTile::new(name, me, &fields(rest)))
}

/// The person in a row of the People panel, by Teams' own ids. The row's words must start with
/// the same name.
fn roster_name(node: &Node, above: &[&Node]) -> Option<String> {
    if !node.id.starts_with(TEAMS_ROSTER_NAME) {
        return None;
    }
    let mut name = flat(node.words().last().unwrap_or_default());
    walk(node, &mut |part, _| {
        if name.is_empty() && part.role == Role::Text {
            name = flat(part.label());
        }
    });
    let row = above
        .iter()
        .rfind(|node| node.id.starts_with(TEAMS_ROSTER_ROW))?;
    let row = flat(row.label());
    let rest = row.strip_prefix(name.as_str())?;
    (name_like(&name) && (rest.is_empty() || rest.starts_with(','))).then_some(name)
}

/// Whether an element is in a row of a list named Participants, Attendees or People. A chat or
/// calendar line that reads like such a row is never a person.
fn in_roster(node: &Node, above: &[&Node]) -> bool {
    let is_row = |node: &Node| matches!(node.role, Role::ListItem | Role::TreeItem);
    let is_list = |node: &Node| {
        let label = low(node.label());
        let label = label.strip_prefix("meeting ").unwrap_or(&label);
        node.role == Role::List
            && TEAMS_LISTS.iter().any(|list| {
                let rest = label.strip_prefix(list);
                rest.is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
            })
    };
    (is_row(node) || above.iter().any(|node| is_row(node)))
        && above.iter().any(|node| is_list(node))
}

/// A row of the People panel: "Dana Smith, Organizer, Unmuted".
fn teams_row(label: &str) -> Option<TeamsTile> {
    let label = flat(label);
    let fields = fields(&label);
    let is_state = |field: &&str| {
        let camera = ["video", "camera", "kamera"];
        camera.iter().any(|word| low(field).starts_with(word))
            || is_one_of(field, TEAMS_MUTED)
            || is_one_of(field, TEAMS_UNMUTED)
    };
    let state = fields.iter().position(is_state);
    let mut end = state.unwrap_or(fields.len());
    while end > 1 && is_one_of(fields[end - 1], TEAMS_ROLES) {
        end -= 1;
    }
    let (name, me) = teams_name(&fields[..end].join(", "));
    // Without a state only "(You)" tells a person from a heading.
    ((state.is_some() || me) && name_like(&name)).then(|| TeamsTile::new(name, me, &fields[end..]))
}

/// The other person's name from the title of a call of two: "Anna Becker | Microsoft Teams".
fn teams_title(title: &str) -> Option<String> {
    let title = flat(title);
    let (name, rest) = title.split_once('|')?;
    let (name, _) = teams_name(name);
    (rest.trim().starts_with("Microsoft Teams")
        && name_like(&name)
        && !name.contains([':', '/', '@'])
        && name.split_whitespace().count() <= 5)
        .then_some(name)
}

fn read_teams(windows: &[Window], own: &dyn Fn(&str) -> bool) -> Reading {
    let mut reading = Reading::default();
    for window in windows {
        let call = any(&window.tree, &|node| node.id == TEAMS_HANG_UP);
        let one_to_one = any(&window.tree, &|node| {
            TEAMS_ONE_TO_ONE.contains(&node.id.as_str())
        });
        let mut tiles: Vec<TeamsTile> = Vec::new();
        // What a video's own words say about the microphone, under every name among them.
        let mut videos: Vec<(String, bool)> = Vec::new();
        walk(&window.tree, &mut |node, above| {
            if node.id == TEAMS_POPUPS || above.iter().any(|node| node.id == TEAMS_POPUPS) {
                return;
            }
            let stage = call && !above.iter().any(|node| node.role == Role::Bar);
            let tile = match node.role {
                Role::MenuItem => teams_tile(node, stage, own),
                Role::Image if stage => {
                    let label = flat(node.label());
                    let fields = fields(&label);
                    let muted = says(&fields, TEAMS_MUTED);
                    if muted != says(&fields, TEAMS_UNMUTED) {
                        videos.extend(fields.iter().map(|field| (norm(field), muted)));
                    }
                    own_tile(node, own)
                }
                _ => None,
            };
            if let Some(mut tile) = tile {
                let last = node.children.last();
                tile.talking |= last.is_some_and(|last| last.has_class(TEAMS_TALKING));
                tiles.push(tile);
            } else if stage && node.role == Role::MenuItem && fields(node.label()).len() > 2 {
                reading.more = true;
            }
            reading.people.extend(roster_name(node, above));
            if in_roster(node, above) {
                tiles_into(&mut reading, node.words().filter_map(teams_row));
            }
        });
        for tile in &mut tiles {
            let key = norm(&tile.name);
            if let Some((_, muted)) = videos.iter().find(|(name, _)| *name == key) {
                tile.muted = Some(*muted);
            }
        }
        let me: Vec<String> = {
            let tiles = tiles.iter().filter(|tile| tile.me).map(|tile| &tile.name);
            tiles.chain(&reading.me).map(|name| norm(name)).collect()
        };
        let others: Vec<(String, Option<bool>)> = tiles
            .iter()
            .filter(|tile| !me.contains(&norm(&tile.name)))
            .map(|tile| (tile.name.clone(), tile.muted))
            .collect();
        tiles_into(&mut reading, tiles.into_iter());
        if !call || !reading.speaking.is_empty() {
            continue;
        }
        if one_to_one {
            // One other person, so the sound is theirs. A title and a tile that disagree name
            // nobody.
            let same = |name: &str, other: &str| norm(name) == norm(other);
            let titled = teams_title(&window.title).filter(|name| !me.contains(&norm(name)));
            let other = match titled {
                Some(name) => (others.is_empty() || others.iter().any(|(o, _)| same(o, &name)))
                    .then_some(name),
                None => others
                    .first()
                    .filter(|(first, _)| others.iter().all(|(name, _)| same(name, first)))
                    .map(|(name, _)| name.clone()),
            };
            reading.people.extend(other.clone());
            reading.speaking.extend(other);
        } else if !reading.more {
            only_unmuted(
                &mut reading,
                others.iter().map(|(name, muted)| (name.as_str(), *muted)),
            );
        }
    }
    reading
}

fn tiles_into(reading: &mut Reading, tiles: impl Iterator<Item = TeamsTile>) {
    for tile in tiles {
        if tile.talking {
            reading.speaking.push(tile.name.clone());
        }
        if tile.me {
            reading.me.push(tile.name.clone());
        }
        reading.people.push(tile.name);
    }
}

/// Trees as the apps gave them in real calls, with made-up names.
#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: Role, name: &str, children: Vec<Node>) -> Node {
        Node {
            role,
            name: name.into(),
            children,
            ..Node::default()
        }
    }

    fn text(name: &str) -> Node {
        node(Role::Text, name, vec![])
    }

    fn group(children: Vec<Node>) -> Node {
        node(Role::Other, "", children)
    }

    fn with_id(id: &str, node: Node) -> Node {
        Node {
            id: id.into(),
            ..node
        }
    }

    fn with_class(class: &str, node: Node) -> Node {
        Node {
            class: class.into(),
            ..node
        }
    }

    fn window(title: &str, children: Vec<Node>) -> Window {
        Window {
            title: title.into(),
            tree: node(Role::Page, title, children),
        }
    }

    fn check(reading: &Reading, speaking: &[&str], people: &[&str], me: &[&str]) {
        assert_eq!(reading.speaking, speaking, "speaking in {reading:?}");
        assert_eq!(reading.people, people, "people in {reading:?}");
        assert_eq!(reading.me, me, "me in {reading:?}");
    }

    #[test]
    fn names_are_told_from_sentences() {
        for name in [
            "Dana Smith",
            "J. R. Smith",
            "Sam Lee, Jr.",
            "ana.ruiz",
            "李雷",
        ] {
            assert_eq!(speaker_name(name).as_deref(), Some(name));
        }
        for other in ["You", "Ready?", "We can sign it.", "a: b", "123", "..."] {
            assert_eq!(speaker_name(other), None, "{other}");
        }
        assert_eq!(norm("Okafor , Riley"), norm("Riley  Okafor"));
        assert_ne!(norm("Okafor, Jr."), norm("Jr. Okafor"));
        assert!(same_person("alexmorgan", "Alex Morgan"));
    }

    // Zoom

    fn tile_text(text: &str) -> Option<(String, bool, Option<bool>)> {
        zoom_tile(text).map(|tile| (tile.name, tile.talking, tile.muted))
    }

    fn zoom(tiles: &[&str], rows: &[&str], own: Option<&str>) -> Reading {
        let tiles = tiles.iter().map(|tile| node(Role::Other, tile, vec![]));
        let rows = rows.iter().map(|row| {
            let cell = group(vec![text(row), node(Role::Image, "Audio", vec![])]);
            node(Role::ListItem, "", vec![cell])
        });
        let list = node(Role::List, "Participants list", rows.collect());
        let button = node(Role::Button, "Mute my audio, Alt+A", vec![]);
        let children = vec![group(tiles.collect()), group(vec![list]), button];
        read(App::Zoom, &[window("Zoom Meeting", children)], own)
    }

    #[test]
    fn a_zoom_tile_says_who_talks_and_who_is_muted() {
        let ana = |talking, muted| Some(("Ana Ruiz".to_owned(), talking, muted));
        assert_eq!(
            tile_text("Ana Ruiz, Computer audio unmuted, Video off, Active speaker"),
            ana(true, Some(false))
        );
        assert_eq!(
            tile_text("Ana Ruiz, Computer audio muted, Video on, Reaction: Raise hand"),
            ana(false, Some(true))
        );
        assert_eq!(
            tile_text("Ana Ruiz, No audio connected, Video off"),
            ana(false, None)
        );
        assert_eq!(
            tile_text("Ana Ruiz, Audio de la computadora no silenciado, Orador activo"),
            ana(true, Some(false))
        );
        assert_eq!(
            tile_text("Ana Ruiz（自分）、ミュートされたコンピュータ オーディオ"),
            ana(false, Some(true))
        );
        assert_eq!(
            tile_text("Smith, Dana (Host), Computer audio unmuted").map(|tile| tile.0),
            Some("Smith, Dana".to_owned())
        );
        let own = zoom_tile("Alex Morgan, (Host, me), Computer audio muted").unwrap();
        assert_eq!((own.name.as_str(), own.me), ("Alex Morgan", true));
        assert_eq!(tile_text("Mute my audio"), None);
        assert_eq!(tile_text("Share screen, Alt+S"), None);
    }

    #[test]
    fn a_zoom_call_is_read_from_its_tiles_and_list() {
        let tiles = [
            "Alex Morgan, Computer audio unmuted, Video on",
            "Dana Smith, Computer audio unmuted, Video off, Active speaker",
            "Ann Lee, Computer audio muted, Video off",
        ];
        let rows = ["Alex Morgan (Host, me)", "Dana Smith (Co-host)", "Ann Lee"];
        let three = ["Alex Morgan", "Dana Smith", "Ann Lee"];
        let reading = zoom(&tiles, &rows, None);
        check(&reading, &["Dana Smith"], &three, &["Alex Morgan"]);
        // With the list closed only the name on this computer tells the user's tile.
        check(&zoom(&tiles, &[], None), &["Dana Smith"], &three, &[]);
        let own = zoom(&tiles, &[], Some("Alex Morgan"));
        check(&own, &["Dana Smith"], &three, &["Alex Morgan"]);
        let changed = window(
            "Zoom Meeting",
            vec![
                node(Role::Other, "Dana Smith", vec![]),
                text("Dana Smith"),
                text("Dana Smith, Computer audio muted"),
            ],
        );
        assert_eq!(read(App::Zoom, &[changed], None), Reading::default());
    }

    #[test]
    fn the_only_unmuted_person_in_zoom_is_the_one_talking() {
        let me = "Alex Morgan, Computer audio unmuted";
        let dana = "Dana Smith, Computer audio unmuted";
        let ann = "Ann Lee, Computer audio muted";
        let own = Some("Alex Morgan");
        let reading = zoom(&[me, dana, ann], &[], own);
        assert!(reading.by_mute);
        assert_eq!(reading.speaking, ["Dana Smith"]);
        let nobody: &[(&[&str], Option<&str>)] = &[
            (&[me, dana, ann], None),
            (&[me, dana], own),
            (&[me, dana, "Ann Lee, Computer audio unmuted"], own),
            (&[me, dana, "Ann Lee, No audio connected"], own),
        ];
        for (tiles, own) in nobody {
            assert!(zoom(tiles, &[], *own).speaking.is_empty(), "{tiles:?}");
        }
    }

    #[test]
    fn zooms_floating_window_names_the_speaker_and_captions_do_not() {
        let speaking = |nodes| read(App::Zoom, &[window("Zoom Meeting", nodes)], None).speaking;
        assert_eq!(speaking(vec![text("Talking: Dana Smith")]), ["Dana Smith"]);
        for words in [
            "Talking points",
            "Talking: Ready?",
            "Talking: The draft has a section we still need to revise",
        ] {
            assert!(speaking(vec![text(words)]).is_empty(), "{words}");
        }
        let captions = node(
            Role::Other,
            "Live Transcript",
            vec![text("Talking: First Draft")],
        );
        assert_eq!(speaking(vec![captions, text("正在发言：李明")]), ["李明"]);
    }

    // Google Meet

    fn meet_tile(name: &str, talking: bool) -> Node {
        let inner = (0..6).fold(text(name), |inner, _| group(vec![inner]));
        let options = node(Role::Other, &format!("More options for {name}"), vec![]);
        let class = if talking { "oZRSLe v5h6Xc" } else { "oZRSLe" };
        with_class(class, group(vec![options, inner]))
    }

    fn meet(tiles: Vec<Node>) -> Reading {
        let title = "Meet - Weekly chat";
        let page = node(Role::Page, title, vec![group(vec![group(tiles)])]);
        read(App::Meet, &[window(title, vec![page])], None)
    }

    #[test]
    fn a_meet_call_is_read_from_its_tiles() {
        let reading = meet(vec![
            meet_tile("You", false),
            meet_tile("Dana Smith", true),
            meet_tile("Ann Lee (Presenting)", false),
        ]);
        let people = ["You", "Dana Smith", "Ann Lee"];
        check(&reading, &["Dana Smith"], &people, &["You"]);
        assert!(!reading.more);
        let own = meet(vec![
            meet_tile("Theo Lane (You)", true),
            meet_tile("Dana Smith", true),
        ]);
        let both = ["Theo Lane", "Dana Smith"];
        check(&own, &both, &both, &["Theo Lane"]);
        // A renamed class marks nobody.
        let renamed = with_class("Abc12", meet_tile("Dana Smith", false));
        check(&meet(vec![renamed]), &[], &["Dana Smith"], &[]);
        let gmail = window("Inbox - Gmail", vec![meet_tile("Dana Smith", true)]);
        assert_eq!(read(App::Meet, &[gmail], None), Reading::default());
    }

    #[test]
    fn meets_own_words_are_never_people() {
        let words = [
            "Ready to join?",
            "In 2 mins",
            "Looking for others in the call...",
            "Mon, Nov 16",
            "Your camera is on.",
            "Background is now blurred",
            "Reducing noise",
            "Continuous chat is turned off",
            "Quarterly plan - Google Docs",
            "Alex Doe has left the meeting",
            "reCAPTCHA",
            "Upgrade",
            "IN THE MEETING",
            "Contributors",
            "Meeting host",
            "Turn off camera (⌘ + e)",
            "10:42",
            "AM",
            "abc-defg-hij",
            "Weekly chat",
        ];
        let mut tiles = vec![meet_tile("Dana Smith", false)];
        tiles.extend(words.iter().map(|words| meet_tile(words, false)));
        tiles.push(node(
            Role::List,
            "Chat messages",
            vec![meet_tile("lightsage", false)],
        ));
        tiles.push(Node {
            live: true,
            ..group(vec![meet_tile("Ann Lee", false)])
        });
        check(&meet(tiles), &[], &["Dana Smith"], &[]);
        let names = [
            "Ana María de la Cruz",
            "Mary-Jane O'Neil",
            "J. R. Smith",
            "Ludwig van Beethoven",
            "李雷",
            "jiwon",
        ];
        let tiles = names.iter().map(|name| meet_tile(name, false)).collect();
        assert_eq!(meet(tiles).people, names);
    }

    #[test]
    fn meet_says_when_someone_could_not_be_read() {
        let pair = || vec![meet_tile("You", false), meet_tile("Dana Smith", false)];
        assert!(!meet(pair()).more);
        for extra in [meet_tile("Room 12", true), meet_tile("3 others", false)] {
            let mut tiles = pair();
            tiles.push(extra);
            assert!(meet(tiles).more);
        }
    }

    // Microsoft Teams

    fn item(label: &str, children: Vec<Node>) -> Node {
        node(Role::MenuItem, label, children)
    }

    fn button(id: &str) -> Node {
        with_id(id, node(Role::Button, "x", vec![]))
    }

    fn teams(title: &str, mut stage: Vec<Node>, own: Option<&str>) -> Reading {
        stage.insert(0, group(vec![button(TEAMS_HANG_UP)]));
        read(App::Teams, &[window(title, stage)], own)
    }

    /// The last child of a tile carries the talking mark.
    fn frame(talking: bool) -> Node {
        let class = if talking {
            "fui-Flex vdi-frame-occlusion ___1vvhwjq"
        } else {
            "fui-Flex ___dv8x4j0"
        };
        with_class(class, group(vec![]))
    }

    fn video_tile(name: &str, talking: bool) -> Node {
        let label = format!("{name}, video is on, Has control, Context menu is available");
        item(&label, vec![group(vec![text(name)]), frame(talking)])
    }

    #[test]
    fn only_a_window_with_call_controls_is_a_teams_call() {
        let tree = |node| window("Teams", vec![group(vec![node])]).tree;
        let labelled = |label| tree(node(Role::Button, label, vec![]));
        assert!(is_teams_call(&labelled("Leave (Ctrl+Shift+H)")));
        assert!(is_teams_call(&labelled("Unmute mic")));
        assert!(is_teams_call(&tree(button(TEAMS_HANG_UP))));
        assert!(!is_teams_call(&labelled("Leave chat (Ctrl+Shift+L)")));
        assert!(!is_teams_call(&labelled("Go to today")));
    }

    #[test]
    fn the_class_on_a_teams_tile_marks_the_one_talking() {
        let people = ["Dana Smith", "Ann Lee", "Bo Park", "Cy Young"];
        let tiles = |talker: &str| {
            let tiles = people.iter().map(|name| video_tile(name, *name == talker));
            tiles.collect::<Vec<_>>()
        };
        for talker in ["Dana Smith", "Cy Young"] {
            let reading = teams("Weekly | Microsoft Teams", tiles(talker), None);
            check(&reading, &[talker], &people, &[]);
            assert!(!reading.by_mute);
        }
        let mut quiet = tiles("");
        quiet.push(frame(true));
        assert!(teams("Weekly", quiet, None).speaking.is_empty());
        // The user's own tile, with a badge before the name.
        let own = item(
            "Myself video, Bad network connection indicator, Alex Morgan, Unmuted, Has context menu",
            vec![text("Alex Morgan"), frame(true)],
        );
        let reading = teams("Weekly", vec![own, video_tile("Dana Smith", false)], None);
        let both = ["Alex Morgan", "Dana Smith"];
        check(&reading, &["Alex Morgan"], &both, &["Alex Morgan"]);
    }

    #[test]
    fn teams_tiles_are_read_in_german_and_menus_are_not() {
        let hint = "Kontextmenü ist verfügbar";
        let tile = |name: &str| item(&format!("{name}, Video ist aus, {hint}"), vec![text(name)]);
        let stage = vec![
            item(
                &format!("Sabine Krüger{hint}"),
                vec![text("Sabine Krüger"), node(Role::Other, hint, vec![])],
            ),
            tile("Anna Becker"),
            tile("Alex Morgan (Sie)"),
            node(
                Role::Image,
                &format!("Anna Becker, Bildschirmfreigabe, {hint}, Vollbild"),
                vec![],
            ),
            node(Role::Bar, "", vec![item("Bericht", vec![text("Bericht")])]),
            with_id(
                TEAMS_POPUPS,
                group(vec![
                    item("Einstellungen, Strg+Komma", vec![text("Einstellungen")]),
                    item("Bericht", vec![text("Bericht")]),
                ]),
            ),
        ];
        let people = ["Sabine Krüger", "Anna Becker", "Alex Morgan"];
        check(
            &teams("Planung", stage, None),
            &[],
            &people,
            &["Alex Morgan"],
        );
        // Outside a call a menu item that only names itself is a command.
        let plain = window("Teams", vec![item("Bericht", vec![text("Bericht")])]);
        assert_eq!(read(App::Teams, &[plain], None), Reading::default());
    }

    #[test]
    fn a_teams_call_of_two_names_the_other_person() {
        let call = |title: &str, tiles: &[&str]| {
            let mut stage = vec![node(Role::Bar, "", vec![button("hold-button")])];
            stage.extend(tiles.iter().map(|name| item(name, vec![text(name)])));
            teams(title, stage, None).speaking
        };
        let anna = "Anna Becker | Microsoft Teams";
        for tiles in [&[][..], &["Anna Becker"], &["Alex Morgan", "Anna Becker"]] {
            assert_eq!(call(anna, tiles), ["Anna Becker"], "{tiles:?}");
        }
        assert_eq!(call("", &["Anna Becker"]), ["Anna Becker"]);
        // A title and a tile that disagree, and titles that are no name.
        assert!(call(anna, &["Jonas Weber"]).is_empty());
        assert!(call("Chat | Anna Becker | Microsoft Teams", &[]).is_empty());
        assert!(call("Planung Q3 2027 | Microsoft Teams", &[]).is_empty());
        assert!(call("", &["Anna Becker", "Jonas Weber"]).is_empty());
    }

    #[test]
    fn the_only_unmuted_person_in_teams_is_the_one_talking() {
        let meeting = "Projekt Nordlicht";
        let hint = "Kontextmenü ist verfügbar";
        let tile = |name: &str, label: &str, muted: bool| {
            let muted = if muted { "stummgeschaltet, " } else { "" };
            item(
                &format!("{name}, {meeting}, {muted}{hint}"),
                vec![text(label)],
            )
        };
        let own = || {
            item(
                &format!("Christa, Kamera ist deaktiviert, {meeting}, {hint}"),
                vec![text("Christa, Ich")],
            )
        };
        let anna = || tile("Anna Becker", "Anna Becker", true);
        let jonas = || tile("Jonas Weber (Contoso GmbH)", "Jonas Weber", true);
        let lena = || tile("Lena Hoffmann (Extern)", "Lena Hoffmann", false);
        let reading = teams(meeting, vec![own(), anna(), jonas(), lena()], None);
        let people = ["Christa", "Anna Becker", "Jonas Weber", "Lena Hoffmann"];
        check(&reading, &["Lena Hoffmann"], &people, &["Christa"]);
        assert!(reading.by_mute);
        let unread = tile("Paul Klein Contoso", "Paul Klein", true);
        for stage in [
            vec![own(), anna(), lena(), tile("Tom", "Tom", false)],
            vec![own(), anna(), jonas()],
            vec![own(), lena()],
            vec![own(), anna(), lena(), unread],
        ] {
            assert!(teams(meeting, stage, None).speaking.is_empty());
        }
    }

    #[test]
    fn teams_tiles_without_a_name_inside_are_read_by_their_words() {
        let tile = |name: &str, mic: &str| {
            let label =
                format!("{name}, video is on, Quarterly planning, {mic}Context menu is available");
            item(&label, vec![])
        };
        let video = |name: &str, mic: &str| {
            let label = format!("Video, of, call, Quarterly planning, {mic}, Pinned off, {name}");
            node(Role::Image, &label, vec![])
        };
        let stage = vec![
            video("Dana Smith", "Unmuted"),
            tile("Dana Smith", ""),
            video("Ann Lee", "Muted"),
            tile("Ann Lee", ""),
            tile("Bo Park", "Muted, "),
        ];
        let people = ["Dana Smith", "Ann Lee", "Bo Park"];
        let reading = teams("Planning", stage, None);
        check(&reading, &["Dana Smith"], &people, &[]);
        let own = Node {
            children: vec![text("(You)")],
            ..tile("Alex Morgan", "")
        };
        let reading = teams("Planning", vec![own, tile("Dana Smith", "")], None);
        let both = ["Alex Morgan", "Dana Smith"];
        check(&reading, &[], &both, &["Alex Morgan"]);
    }

    #[test]
    fn teams_is_read_by_its_shape_in_other_languages() {
        let guest = |name: &str, talking: bool| {
            let badge = node(Role::Other, "Niet-geverifieerd", vec![]);
            item(
                &format!("{name} Niet-geverifieerd, Contextmenu beschikbaar"),
                vec![group(vec![text(name), badge]), frame(talking)],
            )
        };
        let own = |inside| {
            node(
                Role::Image,
                "Video over mezelf, Alex Morgan, Niet gedempt, Frame vullen, Heeft contextmenu",
                inside,
            )
        };
        let call = |own_name| {
            let inside = vec![guest("Test Gast", false), guest("Bo Park", true)];
            teams("Overleg", vec![own(inside)], own_name)
        };
        let others = ["Test Gast", "Bo Park"];
        check(&call(None), &["Bo Park"], &others, &[]);
        check(&call(Some("Sam Lee")), &["Bo Park"], &others, &[]);
        let all = ["Alex Morgan", "Test Gast", "Bo Park"];
        let reading = call(Some("Alex Morgan"));
        check(&reading, &["Bo Park"], &all, &["Alex Morgan"]);
        // Which word is the name can't be told in any of these.
        for odd in [
            item(
                "Bo Park, Gedempt, Contextmenu beschikbaar",
                vec![text("Gedempt")],
            ),
            item(
                "Slecht netwerk, Bo Park, Contextmenu beschikbaar",
                vec![text("Slecht netwerk"), text("Bo Park")],
            ),
            item("Gast, Bo Park, Gedempt, Contextmenu beschikbaar", vec![]),
        ] {
            let reading = teams("Overleg", vec![odd, guest("Test Gast", false)], None);
            check(&reading, &[], &["Test Gast"], &[]);
            assert!(reading.more);
        }
    }

    #[test]
    fn the_people_panel_of_teams_is_read_and_chats_are_not() {
        let row = |label: &str| node(Role::TreeItem, label, vec![text("Unmuted")]);
        let list = |name: &str| {
            let rows = [
                "In this meeting, 3 total",
                "Smith, Dana, Organizer, Unmuted",
                "Ann Lee, Muted",
                "Alex Morgan (You), Unmuted",
            ];
            node(
                Role::List,
                name,
                rows.iter().map(|label| row(label)).collect(),
            )
        };
        let people = ["Smith, Dana", "Ann Lee", "Alex Morgan"];
        let reading = teams("Weekly", vec![list("Attendees")], None);
        check(&reading, &[], &people, &["Alex Morgan"]);
        let chat = teams(
            "Weekly",
            vec![list("Chat"), text("Who is talking now?")],
            None,
        );
        assert_eq!(chat, Reading::default());
        // In any language, by the ids of the row and of the picture in it.
        let by_id = |row: &str, picture: &str| {
            let picture = with_id("roster-avatar-img-8:1", node(Role::Other, picture, vec![]));
            let row = node(Role::TreeItem, row, vec![picture]);
            teams(
                "Overleg",
                vec![with_id("calling-roster-item-8:1", row)],
                None,
            )
            .people
        };
        assert_eq!(by_id("Test Gast, Gedempt", "Test Gast"), ["Test Gast"]);
        assert!(by_id("Test Gast, Gedempt", "Gedempt").is_empty());
    }
}
