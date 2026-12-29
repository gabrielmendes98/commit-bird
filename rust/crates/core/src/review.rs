//! Local, optional meeting data. Never pass this record to a provider, export or index.
pub mod evidence;
use crate::workbench::{is_id, new_id};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Microphone,
    System,
    Mixed,
    Unknown,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Microphone => "Microphone",
            Self::System => "System audio",
            Self::Mixed => "Mixed audio",
            Self::Unknown => "Unknown source",
        }
    }
}
impl From<crate::AudioSource> for Source {
    fn from(value: crate::AudioSource) -> Self {
        match value {
            crate::AudioSource::Both => Self::Mixed,
            crate::AudioSource::Microphone => Self::Microphone,
            crate::AudioSource::System => Self::System,
        }
    }
}

/// Identified at the audio boundary, before recognition. A retried response carries
/// the same ID. Voice numbers are local to this review, never provider IDs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub id: String,
    pub time: Option<(u64, u64)>,
    pub source: Source,
    pub text: String,
    pub revision: u64,
    pub voice: Option<u32>,
    pub person: Option<String>,
    single: bool,
    join: String,
}
impl Turn {
    pub fn new(id: String, text: String, time: Option<(u64, u64)>, source: Source) -> Self {
        Self {
            id,
            text,
            time,
            source,
            revision: 1,
            voice: None,
            person: None,
            single: false,
            join: " ".into(),
        }
    }
    pub fn timestamp(&self) -> String {
        self.time.map_or_else(
            || "Untimed".into(),
            |(ms, _)| format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60),
        )
    }
    fn valid(&self) -> bool {
        is_id(&self.id)
            && (1..u64::MAX).contains(&self.revision)
            && !self.text.trim().is_empty()
            && self.join.chars().all(char::is_whitespace)
            && self.time.is_none_or(|(a, b)| a <= b)
            && self.voice != Some(0)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Attendance {
    Unknown,
    Invited,
    Confirmed,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub attendance: Attendance,
    pub listener: bool,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interruption {
    pub start: u64,
    pub end: Option<u64>,
    pub label: String,
    pub outcome: String,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    version: u32,
    pub meeting: String,
    pub generation: u64,
    pub turns: Vec<Turn>,
    pub people: Vec<Person>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub private_notes: String,
    /// Local filing metadata. Only a live checkpoint needs a title override.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(default)]
    pub recap_needs_review: bool,
    #[serde(default)]
    pub proposals: Vec<evidence::Proposal>,
    pub events: Vec<Interruption>,
    undo: Vec<Vec<Turn>>,
}
impl Review {
    pub fn empty(meeting: &str) -> Self {
        Self {
            version: 1,
            meeting: meeting.into(),
            generation: 0,
            turns: vec![],
            people: vec![],
            private_notes: String::new(),
            draft_title: String::new(),
            folder: String::new(),
            recap_needs_review: false,
            proposals: vec![],
            events: vec![],
            undo: vec![],
        }
    }
    /// Legacy meetings remain byte-for-byte unchanged until a reviewer saves.
    pub fn legacy(meeting: &str, text: &str) -> Self {
        let mut r = Self::empty(meeting);
        r.append_plain(text);
        r
    }
    pub fn append_plain(&mut self, text: &str) {
        let mut before = String::new();
        for part in text.split_inclusive('\n') {
            let body = part.trim_end_matches(['\r', '\n']);
            if body.trim().is_empty() {
                before.push_str(part);
                continue;
            }
            let mut t = Turn::new(new_id(), body.into(), None, Source::Unknown);
            t.join = std::mem::take(&mut before);
            self.turns.push(t);
            before.push_str(&part[body.len()..]);
        }
    }
    pub fn confirm(&mut self, mut t: Turn, paragraph: bool) -> Result<bool, String> {
        if !t.valid() {
            return Err("Invalid captured passage.".into());
        }
        if self.turns.iter().any(|old| old.id == t.id) {
            return Ok(false);
        }
        if paragraph {
            t.join = "\n\n".into()
        }
        // Equal capture offsets use the ID allocated before delivery as a stable tie breaker.
        let i = match t.time {
            None => self.turns.len(),
            Some((at, _)) => self.turns.partition_point(|old| {
                old.time
                    .is_none_or(|(start, _)| (start, &old.id) < (at, &t.id))
            }),
        };
        self.turns.insert(i, t);
        Ok(true)
    }
    pub fn marks(&self, start: i64) -> Vec<(usize, i64)> {
        let mut offset = 0;
        let mut marks = Vec::new();
        for (i, t) in self.turns.iter().enumerate() {
            // The shared transcript reader splits confirmed speech at the
            // separator, before trimming leading whitespace for display.
            if let Some((ms, _)) = t.time {
                marks.push((offset, start.saturating_add(ms.min(i64::MAX as u64) as i64)))
            }
            if i > 0 {
                offset += t.join.len();
            }
            offset += t.text.len();
        }
        marks
    }
    pub fn plain(&self) -> String {
        let mut text = String::new();
        for (i, t) in self.turns.iter().enumerate() {
            if i > 0 {
                text.push_str(&t.join)
            }
            text.push_str(&t.text);
        }
        text
    }
    pub fn valid(&self, meeting: &str, plain: &str) -> bool {
        let mut ids = HashSet::new();
        self.generation < u64::MAX
            && self.sources_valid()
            && self.version == 1
            && self.meeting == meeting
            && is_id(meeting)
            && self.plain() == plain
            && self
                .people
                .iter()
                .all(|p| is_id(&p.id) && !p.name.trim().is_empty() && ids.insert(&p.id))
            && self.turns.iter().all(|t| {
                t.valid()
                    && ids.insert(&t.id)
                    && t.person
                        .as_ref()
                        .is_none_or(|id| self.people.iter().any(|p| &p.id == id))
            })
            && self
                .events
                .iter()
                .all(|e| e.end.is_none_or(|at| at >= e.start))
            && self.undo.iter().flatten().all(|t| {
                t.valid()
                    && self
                        .turns
                        .iter()
                        .any(|now| now.id == t.id && now.revision > t.revision)
            })
    }
    pub fn speaker(&self, t: &Turn) -> String {
        if let Some(id) = &t.person {
            return self.person_label(id);
        }
        t.voice
            .map_or_else(|| "Unknown speaker".into(), |n| format!("Speaker {n}"))
    }
    pub fn person_label(&self, id: &str) -> String {
        let Some((i, p)) = self.people.iter().enumerate().find(|(_, p)| p.id == id) else {
            return "Unknown speaker".into();
        };
        if self
            .people
            .iter()
            .filter(|other| other.name == p.name)
            .count()
            > 1
        {
            format!("{} · #{}", p.name, i + 1)
        } else {
            p.name.clone()
        }
    }
    pub fn person(
        &mut self,
        id: Option<&str>,
        name: &str,
        attendance: Attendance,
        listener: bool,
    ) -> Result<String, String> {
        let name =
            crate::workbench::meetings::speaker_name(name).ok_or("Enter a participant name.")?;
        if let Some(id) = id {
            let p = self
                .people
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or("Participant removed.")?;
            if p.name != name {
                for t in &mut self.turns {
                    if t.person.as_deref() == Some(id) {
                        t.revision += 1;
                    }
                }
            }
            p.name = name;
            p.attendance = attendance;
            p.listener = listener;
            Ok(id.into())
        } else {
            let id = new_id();
            self.people.push(Person {
                id: id.clone(),
                name,
                attendance,
                listener,
            });
            Ok(id)
        }
    }
    pub fn remove(&mut self, id: &str, expected: usize) -> Result<(), String> {
        if self
            .turns
            .iter()
            .filter(|t| t.person.as_deref() == Some(id))
            .count()
            != expected
        {
            return Err("The affected passages changed. Review removal again.".into());
        }
        self.people.retain(|p| p.id != id);
        for t in &mut self.turns {
            if t.person.as_deref() == Some(id) {
                t.person = None;
                t.single = false;
                t.revision += 1;
            }
        }
        for t in self.undo.iter_mut().flatten() {
            if t.person.as_deref() == Some(id) {
                t.person = None;
                t.single = false;
            }
        }
        Ok(())
    }
    fn change(
        &mut self,
        id: &str,
        revision: u64,
        mut edit: impl FnMut(&mut Turn, &Turn),
    ) -> Result<usize, String> {
        let prior = self
            .turns
            .iter()
            .find(|t| t.id == id && t.revision == revision)
            .ok_or("This passage changed. Review the latest version before saving.")?
            .clone();
        let mut block = Vec::new();
        for t in &mut self.turns {
            let before = t.clone();
            edit(t, &prior);
            if before != *t {
                t.revision += 1;
                block.push(before);
            }
        }
        let n = block.len();
        if n > 0 {
            self.undo.push(block)
        }
        Ok(n)
    }
    pub fn affected(&self, turn: &Turn) -> usize {
        self.turns
            .iter()
            .filter(|t| {
                t.id == turn.id || (turn.voice.is_some() && t.voice == turn.voice && !t.single)
            })
            .count()
    }
    pub fn assign(
        &mut self,
        id: &str,
        revision: u64,
        person: Option<&str>,
        group: bool,
    ) -> Result<usize, String> {
        if person.is_some_and(|id| !self.people.iter().any(|p| p.id == id)) {
            return Err("Unknown participant.".into());
        }
        if group && !self.turns.iter().any(|t| t.id == id && t.voice.is_some()) {
            return Err("Confirm a voice group first.".into());
        }
        self.change(id, revision, |t, prior| {
            if t.id == id || (group && !t.single && t.voice == prior.voice) {
                t.person = person.map(String::from);
                t.single = !group;
            }
        })
    }
    pub fn group(&mut self, id: &str, revision: u64, voice: Option<u32>) -> Result<usize, String> {
        if voice == Some(0) {
            return Err("Invalid voice.".into());
        }
        self.change(id, revision, |t, _| {
            if t.id == id {
                t.voice = voice;
                if !t.single {
                    t.person = None
                }
            }
        })
    }
    pub fn original<'a>(&'a self, t: &'a Turn) -> &'a str {
        self.undo
            .iter()
            .flatten()
            .find(|old| old.id == t.id)
            .unwrap_or(t)
            .text
            .as_str()
    }
    pub fn correct(&mut self, id: &str, revision: u64, text: &str) -> Result<(), String> {
        let text = crate::text::bounded_text(Some(text), 120_000, "Passage", false)?;
        self.change(id, revision, |t, _| {
            if t.id == id {
                t.text.clone_from(&text)
            }
        })?;
        Ok(())
    }
    pub fn file_note(&mut self, title: &str, folder: &str) -> Result<(), String> {
        use crate::text::bounded_text;
        let title = bounded_text(Some(title), 160, "Title", true)?;
        let folder = bounded_text(Some(folder), 60, "Folder", true)?;
        if title.contains(char::is_control) || folder.contains(char::is_control) {
            return Err("Use a single line for the title and folder.".into());
        }
        self.draft_title = title;
        self.folder = folder;
        Ok(())
    }

    pub fn private(&mut self, text: &str) -> Result<(), String> {
        if text.chars().count() > 120_000 {
            return Err("Keep private notes under 120,000 characters.".into());
        }
        self.private_notes = text.to_owned();
        Ok(())
    }
    /// Explicit one-shot destination. Never store this projection or a consent flag.
    pub fn copy_with_selection(&self, markdown: &str, fragment: &str) -> Result<String, String> {
        if fragment.trim().is_empty() || !self.private_notes.contains(fragment) {
            return Err("Select part of the saved private note.".into());
        }
        Ok(format!("{markdown}\n\n## Shared note\n\n{fragment}"))
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn undo(&mut self) -> Result<(), String> {
        for mut old in self.undo.pop().ok_or("No correction to undo.")? {
            let t = self
                .turns
                .iter_mut()
                .find(|t| t.id == old.id)
                .ok_or("Missing passage.")?;
            old.revision = t.revision + 1;
            *t = old;
        }
        Ok(())
    }
}
