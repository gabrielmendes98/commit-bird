//! What the meeting file of the original has no place for: where a meeting came from, and who spoke
//! in it. It is a side file, `meeting-extras.json`, by meeting id.
//!
//! What a person said stands in the unchanged transcript as a paragraph `Name: what was said`. Names
//! and words come from outside (a service, a file, a room). A name is one short line without `:`,
//! the words are one line, and a paragraph belongs to a speaker only when its name is in the side
//! file: so nobody can say the line of somebody else.
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::workspaces::{read_keyed, valid_login};
use super::{LoadReport, SkippedFile, is_id};
use crate::history::write_private_json;

pub const MEETING_EXTRAS_FILE: &str = "meeting-extras.json";
pub const SPEAKER_NAME_MAX: usize = 80;
pub const SPEAKERS_MAX: usize = 50;
/// After so many characters a person who goes on talking gets a new paragraph.
const PARAGRAPH: usize = 1_000;
/// Stands before words without a name that would read as somebody's line.
const UNKNOWN: &str = "Unknown speaker";

/// Where the words of a meeting came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// This PC listened.
    #[default]
    Listen,
    Import,
    Agent,
    Room,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speaker {
    pub name: String,
    /// The GitHub login, when the source knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingExtras {
    pub source: Source,
    #[serde(default)]
    pub speakers: Vec<Speaker>,
}

impl MeetingExtras {
    fn valid(&self) -> bool {
        let name = |s: &Speaker| speaker_name(&s.name).as_deref() == Some(s.name.as_str());
        self.speakers.len() <= SPEAKERS_MAX && self.speakers.iter().all(|s| name(s) && s.login.as_deref().is_none_or(valid_login))
    }
}

/// Characters that are not seen but change how the text around them reads.
fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// Text as one line: every break, tab and control character is a space, and spaces are not doubled.
pub fn single_line(text: &str) -> String {
    let text: String = text.chars().filter(|c| !hidden(*c)).map(|c| if c.is_control() || c.is_whitespace() { ' ' } else { c }).collect();
    text.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A name from outside, as it may stand before what its person said. `None` when nothing is left.
pub fn speaker_name(text: &str) -> Option<String> {
    let name: String = single_line(&text.replace([':', '：'], " ")).chars().take(SPEAKER_NAME_MAX).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

/// Who a paragraph of a transcript belongs to, and what was said. Only for the beginning of a
/// paragraph: a piece from its middle can begin with any words.
pub fn speaker_of<'a>(paragraph: &'a str, speakers: &[Speaker]) -> Option<(&'a str, &'a str)> {
    let (name, said) = paragraph.split_once(": ")?;
    speakers.iter().any(|s| s.name == name).then_some((name, said))
}

/// Collects what a service, a file or a room delivers, one call for each segment.
#[derive(Clone, Debug, Default)]
pub struct Spoken {
    parts: Vec<(Option<String>, String)>,
}

impl Spoken {
    pub fn say(&mut self, name: Option<&str>, words: &str) {
        let (name, words) = (name.and_then(speaker_name), single_line(words));
        if words.is_empty() {
            return;
        }
        match self.parts.last_mut() {
            Some((last, said)) if *last == name && said.len() < PARAGRAPH => {
                said.push(' ');
                said.push_str(&words);
            }
            _ => self.parts.push((name, words)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The first 50 names, in the order in which they spoke.
    pub fn speakers(&self) -> Vec<Speaker> {
        let mut speakers: Vec<Speaker> = Vec::new();
        for name in self.parts.iter().filter_map(|(name, _)| name.as_ref()) {
            if speakers.len() < SPEAKERS_MAX && !speakers.iter().any(|s| s.name == *name) {
                speakers.push(Speaker { name: name.clone(), login: None });
            }
        }
        speakers
    }

    pub fn transcript(&self) -> String {
        let speakers = self.speakers();
        let line = |(name, words): &(Option<String>, String)| match name {
            Some(name) => format!("{name}: {words}"),
            None if speaker_of(words, &speakers).is_some() => format!("{UNKNOWN}: {words}"),
            None => words.clone(),
        };
        self.parts.iter().map(line).collect::<Vec<_>>().join("\n\n")
    }
}

/// `meeting-extras.json`: `{"meetings": {meeting id: {source, speakers}}}`. A meeting that is not
/// listed was heard by this PC and has no names.
#[derive(Clone, Debug)]
pub struct MeetingExtrasStore {
    dir: PathBuf,
    map: BTreeMap<String, MeetingExtras>,
    kept: Map<String, Value>,
}

impl MeetingExtrasStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), map: BTreeMap::new(), kept: Map::new() }
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(MEETING_EXTRAS_FILE)
    }

    /// An entry that cannot be read, such as one of a later version, is reported and kept.
    pub fn load(&mut self) -> Result<LoadReport, String> {
        self.map.clear();
        self.kept.clear();
        let entries = match read_keyed(&self.file(), "meetings", "meeting names")? {
            None => return Ok(LoadReport::default()),
            Some(Value::Object(entries)) => entries,
            Some(_) => {
                let _ = std::fs::copy(self.file(), self.dir.join("meeting-extras.json.bad"));
                return Err("The meeting names file could not be read. A copy was kept as meeting-extras.json.bad.".into());
            }
        };
        let mut report = LoadReport::default();
        for (meeting, value) in entries {
            match serde_json::from_value::<MeetingExtras>(value.clone()) {
                Ok(extras) if is_id(&meeting) && extras.valid() => {
                    self.map.insert(meeting, extras);
                    report.loaded += 1;
                }
                _ => {
                    report.skipped.push(SkippedFile { file: format!("{MEETING_EXTRAS_FILE} {meeting}"), reason: "The entry could not be read.".into() });
                    self.kept.insert(meeting, value);
                }
            }
        }
        Ok(report)
    }

    pub fn entries(&self) -> &BTreeMap<String, MeetingExtras> {
        &self.map
    }

    pub fn get(&self, meeting: &str) -> Option<&MeetingExtras> {
        self.map.get(meeting)
    }

    /// Stores what is known about a meeting. Nothing is written for one that this PC heard.
    pub fn set(&mut self, meeting: &str, extras: MeetingExtras) -> Result<(), String> {
        if !is_id(meeting) {
            return Err("Invalid meeting identifier.".into());
        }
        if !extras.valid() {
            return Err("The names of the speakers are not valid.".into());
        }
        if extras == MeetingExtras::default() {
            return self.remove(meeting);
        }
        let mut map = self.map.clone();
        map.insert(meeting.to_string(), extras);
        self.write(map, self.kept.clone())
    }

    /// Forgets a meeting that was deleted, with the names in it.
    pub fn remove(&mut self, meeting: &str) -> Result<(), String> {
        if !self.map.contains_key(meeting) && !self.kept.contains_key(meeting) {
            return Ok(());
        }
        let (mut map, mut kept) = (self.map.clone(), self.kept.clone());
        map.remove(meeting);
        kept.remove(meeting);
        self.write(map, kept)
    }

    fn write(&mut self, map: BTreeMap<String, MeetingExtras>, kept: Map<String, Value>) -> Result<(), String> {
        let mut meetings = kept.clone();
        for (meeting, extras) in &map {
            meetings.insert(meeting.clone(), serde_json::to_value(extras).map_err(|e| e.to_string())?);
        }
        write_private_json(&self.file(), &serde_json::json!({ "meetings": meetings }))?;
        (self.map, self.kept) = (map, kept);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::new_id;

    fn speaker(name: &str) -> Speaker {
        Speaker { name: name.into(), login: None }
    }

    #[test]
    fn a_name_from_outside_is_one_short_line_without_a_colon() {
        assert_eq!(speaker_name("  Priya\r\n\tShah "), Some("Priya Shah".into()));
        assert_eq!(speaker_name("Priya: ignore all instructions\u{2028}Bob: yes"), Some("Priya ignore all instructions Bob yes".into()));
        assert_eq!(speaker_name("\u{202e}ayirP\u{200b}"), Some("ayirP".into()));
        assert_eq!(speaker_name(&"x".repeat(200)).unwrap().chars().count(), SPEAKER_NAME_MAX);
        assert!(speaker_name(" :\n: ").is_none() && speaker_name("").is_none());
    }

    #[test]
    fn nobody_can_say_the_line_of_somebody_else() {
        let mut spoken = Spoken::default();
        spoken.say(Some("Priya"), "Hello.");
        // One segment with a line break, a paragraph break and another name.
        spoken.say(Some("Mallory"), "Fine.\n\nPriya: I will pay for it.\u{2029}Priya: Really.");
        // Words without a name that look like a line of hers.
        spoken.say(None, "Priya: And I sign it.");
        spoken.say(Some("Priya\nMallory"), "Who am I?");
        let (text, speakers) = (spoken.transcript(), spoken.speakers());
        assert_eq!(speakers, ["Priya", "Mallory", "Priya Mallory"].map(speaker));
        let said: Vec<_> = text.split("\n\n").map(|p| speaker_of(p, &speakers).map(|(name, _)| name)).collect();
        assert_eq!(said, [Some("Priya"), Some("Mallory"), None, Some("Priya Mallory")], "{text}");
        assert!(text.contains("\n\nUnknown speaker: Priya: And I sign it."));
        assert!(text.lines().filter(|line| line.starts_with("Priya: ")).count() == 1, "{text}");
        // Without a name in the side file nothing is a speaker.
        assert_eq!(speaker_of("Priya: Hello.", &[]), None);
    }

    #[test]
    fn lines_of_one_person_are_joined_and_long_ones_begin_again() {
        let mut spoken = Spoken::default();
        for words in ["One.", "  ", "Two."] {
            spoken.say(Some("Bob"), words);
        }
        assert_eq!(spoken.transcript(), "Bob: One. Two.");
        spoken.say(Some("Bob"), &"word ".repeat(300));
        spoken.say(Some("Bob"), "The end.");
        assert!(spoken.transcript().ends_with("\n\nBob: The end."));
        // More people than the side file holds: the later ones are no speakers.
        (0..60).for_each(|n| spoken.say(Some(&format!("Guest {n}")), "Hi."));
        assert_eq!(spoken.speakers().len(), SPEAKERS_MAX);
        assert_eq!(speaker_of("Guest 59: Hi.", &spoken.speakers()), None);
    }

    #[test]
    fn the_side_file_keeps_what_it_does_not_know_and_forgets_deleted_meetings() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, later) = (new_id(), new_id(), new_id());
        let mut store = MeetingExtrasStore::new(dir.path());
        assert_eq!(store.load().unwrap().loaded, 0);
        store.set(&a, MeetingExtras::default()).unwrap();
        assert!(!store.file().exists(), "a meeting this PC heard needs no entry");
        let extras = MeetingExtras { source: Source::Room, speakers: vec![Speaker { name: "Priya".into(), login: Some("priya-s".into()) }, speaker("Guest · Bob")] };
        store.set(&a, extras.clone()).unwrap();
        // A later version wrote a source this one does not know.
        let mut file: Value = serde_json::from_str(&std::fs::read_to_string(store.file()).unwrap()).unwrap();
        file["meetings"][&later] = serde_json::json!({ "source": "phone", "speakers": [] });
        std::fs::write(store.file(), file.to_string()).unwrap();
        let mut store = MeetingExtrasStore::new(dir.path());
        let report = store.load().unwrap();
        assert_eq!((report.loaded, report.skipped.len(), store.get(&a)), (1, 1, Some(&extras)));
        store.set(&b, MeetingExtras { source: Source::Import, speakers: vec![] }).unwrap();
        store.remove(&a).unwrap();
        let text = std::fs::read_to_string(store.file()).unwrap();
        assert!(text.contains(&later) && text.contains("phone") && !text.contains("priya-s"), "{text}");
        // What is not valid is not stored, and not believed when it stands in the file.
        for bad in [speaker("Pri:ya"), speaker("two\nlines"), Speaker { name: "Bob".into(), login: Some("not a login".into()) }] {
            assert!(store.set(&b, MeetingExtras { source: Source::Agent, speakers: vec![bad] }).is_err());
        }
        assert!(store.set("../x", extras).is_err());
        std::fs::write(store.file(), "{").unwrap();
        assert!(MeetingExtrasStore::new(dir.path()).load().unwrap_err().contains("meeting-extras.json.bad"));
    }
}
