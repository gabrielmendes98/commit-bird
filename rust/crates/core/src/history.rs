//! Meeting history (`MeetingHistory` in `src/meeting-history.ts`): one
//! `<uuid>.json` file per meeting, in the original JSON format.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::paths::write_file_atomic;
use crate::review::Review;

/// Only local history serializes this envelope. API clients, exports, search
/// and diagnostics continue to receive the original public Meeting projection.
#[derive(Serialize,Deserialize)]
struct Stored {
    #[serde(flatten)]
    meeting: Meeting,
    #[serde(default,skip_serializing_if="Option::is_none")]
    review: Option<serde_json::Value>,
}
impl Stored {
    fn review(&self)->Result<Option<Review>,String>{
        let Some(raw)=&self.review else{return Ok(None)};
        serde_json::from_value::<Review>(raw.clone()).ok().filter(|r|r.valid(&self.meeting.id,&self.meeting.transcript)).map(Some)
            .ok_or_else(||"Review data unavailable. The original transcript and local record are preserved.".into())
    }
}

use crate::text::{bounded_text, js_split_whitespace, js_trim};

/// `writePrivateJson`: compact JSON (`JSON.stringify`), written atomically.
pub fn write_private_json<T: Serialize + ?Sized>(file: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    write_file_atomic(file, text.as_bytes())
}

/// One recorded meeting, as stored in `<id>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// Milliseconds since the Unix epoch.
    pub started_at: i64,
    pub ended_at: i64,
    pub transcript: String,
    pub notes: String,
}

impl Meeting {
    /// Only the original timestamp is eligible for automatic naming. An
    /// imported filename or a previous title survives retries and rewrites.
    pub fn has_timestamp_title(&self) -> bool {
        self.title == meeting_title(self.started_at)
    }
}

/// A meeting without its transcript and notes, for the history list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingListItem {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub has_notes: bool,
    /// What it was about in one line: the first of the notes, else how the transcript begins. Only
    /// for the window: it is not part of the list as the original app gives it.
    #[serde(skip)]
    pub line: String,
}

/// The longest [`MeetingListItem::line`], in characters.
const LINE_MAX: usize = 160;

/// One line for a list: the first line of the notes that says something, without the marks of
/// Markdown, and the transcript when there are no notes.
fn one_line(notes: &str, transcript: &str) -> String {
    let words = |text: &str| text.split_whitespace().take(LINE_MAX).collect::<Vec<_>>().join(" ");
    let said = |line: &str| {
        let line = line.trim().trim_start_matches(['#', '>', '-', '*', '+', ' ', '\t']);
        let number = line.bytes().take_while(u8::is_ascii_digit).count();
        let line = if number > 0 { line[number..].strip_prefix(". ").unwrap_or(line) } else { line };
        let line = ["[ ] ", "[x] ", "[X] "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line);
        words(&line.replace("**", "").replace("__", "").replace('`', ""))
    };
    let body = notes.lines().filter(|line| !line.trim_start().starts_with('#')).map(said).find(|line| line.chars().any(char::is_alphanumeric));
    let heading = || notes.lines().map(said).find(|line| line.chars().any(char::is_alphanumeric));
    let line = body.or_else(heading).unwrap_or_else(|| words(transcript));
    match line.char_indices().nth(LINE_MAX) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

/// Put the best match near the start of the card, even when the transcript is long.
/// Lowercasing can expand a character, so map the match back to a character boundary.
fn excerpt(notes: &str, transcript: &str, terms: &[&str]) -> String {
    if terms.is_empty() {
        return one_line(notes, transcript);
    }
    let phrase = terms.join(" ");
    let sources = [(transcript, transcript.to_lowercase()), (notes, notes.to_lowercase())];
    for term in std::iter::once(phrase.as_str()).chain(terms.iter().copied()) {
        for (source, lower) in &sources {
            let Some(start) = lower.find(term) else { continue };
            let mut lowered = 0;
            let mut skip = 0usize;
            for c in source.chars() {
                if lowered >= start {
                    break;
                }
                lowered += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                skip += 1;
            }
            let skip = skip.saturating_sub(32);
            let mut chars = source.chars().skip(skip);
            let body = chars.by_ref().take(LINE_MAX).collect::<String>();
            let line = body.split_whitespace().collect::<Vec<_>>().join(" ");
            return format!(
                "{}{}{}",
                if skip > 0 { "…" } else { "" },
                line,
                if chars.next().is_some() { "…" } else { "" }
            );
        }
    }
    one_line(notes, transcript)
}

/// Milliseconds since the Unix epoch (`Date.now()`).
pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// The largest time value a JS `Date` accepts.
const MAX_JS_TIME: i64 = 8_640_000_000_000_000;

fn date(ms: i64) -> Option<DateTime<Utc>> {
    if ms.unsigned_abs() > MAX_JS_TIME as u64 {
        return None;
    }
    DateTime::from_timestamp_millis(ms)
}

/// `new Date(ms).toISOString()`, e.g. `2026-11-28T12:08:00.000Z`.
pub fn iso_string(ms: i64) -> Result<String, String> {
    let date = date(ms).ok_or("Invalid time value")?;
    let year = date.year();
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!(
            "{}{:06}",
            if year < 0 { '-' } else { '+' },
            year.unsigned_abs()
        )
    };
    Ok(format!("{year}-{}", date.format("%m-%dT%H:%M:%S%.3fZ")))
}

/// `new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle:
/// "short" })` in en-US form and local time, e.g. `Nov 28, 2026, 9:08 AM`.
pub fn medium_date_time(ms: i64) -> String {
    let Some(date) = date(ms) else {
        return "Invalid Date".into();
    };
    let local = date.with_timezone(&Local);
    let (pm, hour) = local.hour12();
    format!(
        "{} {}, {}, {}:{:02} {}",
        local.format("%b"),
        local.day(),
        local.year(),
        hour,
        local.minute(),
        if pm { "PM" } else { "AM" }
    )
}

/// The title a new meeting gets: `Meeting · Nov 28, 2026, 9:08 AM`.
pub fn meeting_title(started_at_ms: i64) -> String {
    format!("Meeting · {}", medium_date_time(started_at_ms))
}

/// `/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/` (lower-case UUIDs only).
pub(crate) fn is_meeting_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, len)| {
            group.len() == len
                && group
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// History of recorded meetings in one folder.
#[derive(Clone, Debug)]
pub struct MeetingHistory {
    dir: PathBuf,
}

impl MeetingHistory {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, id: &str) -> Result<PathBuf, String> {
        if !is_meeting_id(id) {
            return Err("Invalid meeting identifier.".into());
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    pub fn follow_up_file(&self, id: &str) -> Result<PathBuf, String> {
        Ok(self.file(id)?.with_extension("followup"))
    }
    pub fn time_file(&self, id: &str) -> Result<PathBuf, String> {
        Ok(self.file(id)?.with_extension("times"))
    }

    /// Record a finished meeting that started at `started_at_ms` and ends now.
    pub fn add(&self, started_at_ms: i64, transcript: &str) -> Result<Meeting, String> {
        self.finish_capture(&uuid::Uuid::new_v4().to_string(), started_at_ms, now_ms(), transcript)
    }

    /// The live checkpoint and final history entry share one identifier.
    /// Writes are serialized by the profile's single desktop instance.
    pub fn finish_capture(&self, id: &str, started_at_ms: i64, end: i64, transcript: &str) -> Result<Meeting, String> {
        self.save_linked(id, None, started_at_ms, end, transcript, |_| Ok(()))
    }

    /// A meeting with a title and timestamps from its original source.
    pub fn add_past(&self, title: &str, started_at: i64, ended_at: i64, transcript: &str) -> Result<Meeting, String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.save_linked(&id, Some(title), started_at, ended_at, transcript, |_| Ok(()))
    }

    /// Flush the private transcript first, then establish its account before
    /// the final rename makes the record visible in search. A failed link
    /// drops the temporary file. Existing recordings keep their original ID.
    pub fn save_linked(
        &self,
        id: &str,
        title: Option<&str>,
        started_at: i64,
        ended_at: i64,
        transcript: &str,
        link: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Meeting, String> {
        self.save_reviewed(id,title,started_at,ended_at,transcript,None,link)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_reviewed(&self,id:&str,title:Option<&str>,started_at:i64,ended_at:i64,transcript:&str,
        review:Option<&Review>,link:impl FnOnce(&str)->Result<(),String>)->Result<Meeting,String>{
        let file = self.file(id)?;
        if file.try_exists().map_err(|e| e.to_string())? {
            return Err("This meeting was already saved.".into());
        }
        // End and crash recovery both promote the draft to the public title once.
        let title = title.or_else(|| review.map(|r| r.draft_title.as_str()).filter(|v| !v.is_empty()));
        let title = match title {
            Some(title) => bounded_text(Some(title), 160, "Title", false)?,
            None => meeting_title(started_at),
        };
        let meeting = Meeting {
            id: id.to_owned(),
            title,
            started_at,
            ended_at,
            transcript: js_trim(transcript).to_string(),
            notes: String::new(),
        };
        if review.is_some_and(|r|!r.valid(id,&meeting.transcript)){return Err("The transcript changed. Retry the save.".into())}
        let mut local = review.map(serde_json::to_value).transpose().map_err(|e| e.to_string())?;
        if let Some(serde_json::Value::Object(fields)) = &mut local {
            fields.remove("draft_title");
        }
        let stored = Stored { meeting: meeting.clone(), review: local };
        let bytes = serde_json::to_vec(&stored).map_err(|error| error.to_string())?;
        let pending = crate::paths::prepare_write(&file, &bytes)?;
        link(id)?;
        pending.commit()?;
        Ok(meeting)
    }

    /// Check links on startup without reading recordings into memory.
    pub fn contains_file(&self, id: &str) -> bool {
        self.file(id).is_ok_and(|file| file.symlink_metadata().is_ok_and(|meta| meta.is_file()))
    }

    fn stored(&self,id:&str)->Result<Stored,String>{
        let file=self.file(id)?;
        if !self.contains_file(id){return Err("Meeting unavailable.".into())}
        let record:Stored=serde_json::from_slice(&fs::read(file).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        if record.meeting.id!=id{return Err("Meeting ID mismatch.".into())}
        Ok(record)
    }
    pub fn recorded_marks(&self,id:&str)->Result<Option<(i64,Vec<(usize,i64)>)>,String>{
        let record=self.stored(id)?;
        Ok(record.review()?.map(|r|(record.meeting.started_at,r.marks(record.meeting.started_at))))
    }
    pub fn review(&self,id:&str)->Result<Review,String>{
        let record=self.stored(id)?;
        Ok(record.review()?.unwrap_or_else(||Review::legacy(id,&record.meeting.transcript)))
    }
    /// Compare before writing on the desktop store thread. Never recreate a deleted meeting.
    pub fn commit_review(&self,previous:&Review,next:&Review)->Result<Meeting,String>{
        let mut record=self.stored(&previous.meeting)?;
        let text=next.plain();
        if next.generation!=previous.generation+1 || !next.valid(&previous.meeting,&text) ||
           record.meeting.transcript!=previous.plain() || record.review()?.as_ref().map_or(previous.generation!=0,|r|r!=previous) {
            return Err("This meeting changed. Reopen to review the latest version.".into())
        }
        record.meeting.transcript=text;
        record.review=Some(serde_json::to_value(next).map_err(|e|e.to_string())?);
        write_private_json(&self.file(&previous.meeting)?,&record)?;
        Ok(record.meeting)
    }
    fn write_public(&self,meeting:&Meeting)->Result<(),String>{
        let mut record=self.stored(&meeting.id)?;
        record.meeting=meeting.clone();
        write_private_json(&self.file(&meeting.id)?,&record)
    }
    fn read_record(&self, id: &str) -> Result<Meeting, String> {
        let file = self.file(id)?;
        if file.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
            return Err("The meeting file is a link. Check the profile backup.".into());
        }
        match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err("Meeting is no longer in history.".into())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn get(&self, id: &str) -> Result<Meeting, String> {
        let meeting = self.read_record(id)?;
        if meeting.id != id {
            return Err("The meeting ID does not match its file. Check the profile backup.".into());
        }
        Ok(meeting)
    }

    /// Replace the title (1 to 160 characters) and notes (at most 120,000).
    pub fn edit(&self, id: &str, title: &str, notes: &str) -> Result<Meeting, String> {
        let mut meeting = self.get(id)?;
        meeting.title = bounded_text(Some(title), 160, "Title", false)?;
        meeting.notes = bounded_text(Some(notes), 120_000, "Notes", true)?;
        self.write_public(&meeting)?;
        Ok(meeting)
    }

    /// Called on the store thread when a provider finishes. Keep the latest
    /// title and only replace the notes the request was made against. A stale
    /// result is a no-op, including when the source transcript has changed.
    pub fn apply_generated_notes(
        &self,
        requested: &Meeting,
        notes: &str,
    ) -> Result<Option<Meeting>, String> {
        self.apply_generated_recap(requested, notes, None)
    }

    /// Commit both fields in one write, so recovery can never find a partial
    /// recap. Check the title again here in case it changed during generation.
    pub fn apply_generated_recap(
        &self,
        requested: &Meeting,
        notes: &str,
        title: Option<&str>,
    ) -> Result<Option<Meeting>, String> {
        let mut current = self.get(&requested.id)?;
        if current.notes != requested.notes || current.transcript != requested.transcript {
            return Ok(None);
        }
        current.notes = bounded_text(Some(notes), 120_000, "Notes", false)?;
        if let Some(title) = title
            && current.title == requested.title
            && current.has_timestamp_title()
            && let Ok(title) = bounded_text(Some(title), 160, "Title", false)
            && title.split_whitespace().count() <= 8
            && title.chars().any(char::is_alphanumeric)
            && !title.chars().any(char::is_control)
        {
            current.title = title;
        }
        self.write_public(&current)?;
        Ok(Some(current))
    }

    /// Delete a meeting; deleting one that is already gone succeeds.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        for path in [self.follow_up_file(id)?, self.time_file(id)?] {
            if let Err(e) = fs::remove_file(path) {
                if e.kind() != ErrorKind::NotFound {
                    return Err(e.to_string());
                }
            }
        }
        match fs::remove_file(self.file(id)?) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        }
    }

    /// Recognize an existing profile before opening the workspace. Even a
    /// damaged recording may be recoverable. Do not load any transcripts here.
    pub fn has_records(&self) -> bool {
        match fs::read_dir(&self.dir) {
            Ok(mut entries) => entries.any(|entry| {
                let Ok(entry) = entry else { return true };
                entry.file_name().to_str().and_then(|name| name.strip_suffix(".json")).is_some_and(is_meeting_id)
                    && entry.file_type().map_or(true, |kind| kind.is_file())
            }),
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        }
    }

    /// Meetings newest first. `query` is split on whitespace and every term must
    /// occur, case-insensitively, in the title, notes or transcript. Unreadable
    /// files are skipped so the rest of the history stays accessible.
    /// The legacy inventory preserves the IDs embedded in old recordings.
    /// Use `list_with` for selectable results and actions.
    pub fn list(&self, query: &str) -> Result<Vec<MeetingListItem>, String> {
        self.scan(query, None)
    }

    /// Only visit records whose embedded ID resolves to the same file. A copied
    /// recording cannot redirect an archive action to another meeting.
    pub fn list_with(&self, query: &str, mut visit: impl FnMut(&Meeting)) -> Result<Vec<MeetingListItem>, String> {
        self.scan(query, Some(&mut visit))
    }

    fn scan(&self, query: &str, mut visit: Option<&mut dyn FnMut(&Meeting)>) -> Result<Vec<MeetingListItem>, String> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        let query = query.trim().to_lowercase();
        let reference = query.strip_prefix("commitbird:meeting/");
        let folder = query.strip_prefix("folder:").map(str::trim);
        let terms: Vec<&str> = js_split_whitespace(&query).collect();
        let mut items = Vec::new();
        for entry in fs::read_dir(&self.dir).map_err(|error| error.to_string())? {
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else {
                continue;
            };
            let Ok(meeting) = self.read_record(id) else { continue };
            if visit.is_some() && meeting.id != id {
                continue;
            }
            if let Some(reference) = reference {
                if reference != meeting.id.to_lowercase() { continue; }
            } else if let Some(folder) = folder {
                // Explicit folder lookups only. Never index the private envelope.
                if folder.is_empty() || !self.stored(id).ok().and_then(|s| s.review)
                    .and_then(|r| r.get("folder")?.as_str().map(str::to_lowercase))
                    .is_some_and(|name| name == folder) { continue; }
            } else if !terms.is_empty() {
                let searchable = format!("{}\n{}\n{}", meeting.title, meeting.notes, meeting.transcript).to_lowercase();
                if !terms.iter().all(|term| searchable.contains(term)) {
                    continue;
                }
            }
            if let Some(visit) = &mut visit {
                visit(&meeting);
            }
            items.push(MeetingListItem {
                has_notes: !meeting.notes.is_empty(),
                line: excerpt(&meeting.notes, &meeting.transcript, &terms),
                id: meeting.id,
                title: meeting.title,
                started_at: meeting.started_at,
                ended_at: meeting.ended_at,
            });
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.started_at));
        Ok(items)
    }

    /// Markdown export: title, ISO start time, notes and transcript.
    pub fn markdown(&self, id: &str) -> Result<String, String> {
        let meeting = self.get(id)?;
        Ok([
            format!("# {}", meeting.title),
            iso_string(meeting.started_at)?,
            "## Notes".into(),
            meeting.notes,
            "## Transcript".into(),
            meeting.transcript,
            String::new(),
        ]
        .join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_late_matching_words_even_if_notes_exist() {
        let words = format!("{} Fix the Checkout error before Friday.", "São Paulo 🚀 ".repeat(42));
        let line = excerpt("## Summary\nRelease", &words, &["checkout", "error"]);
        assert!(line.starts_with('…') && line.contains("Checkout error"));
        assert_eq!(excerpt("## Summary\nRelease", &words, &[]), "Release");
    }

    #[test]
    fn a_misfiled_record_cannot_redirect_a_search_or_edit() {
        let dir = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(dir.path());
        let first = history.add(1000, "First").unwrap();
        let second = history.add(2000, "Private phrase").unwrap();
        let file = history.file(&first.id).unwrap();
        write_private_json(&file, &second).unwrap();
        let original = fs::read(&file).unwrap();
        assert!(history.contains_file(&first.id));
        assert!(!history.contains_file("../outside"));
        assert!(history.get(&first.id).unwrap_err().contains("ID"));
        assert!(history.edit(&first.id, "Updated", "notes").is_err());
        assert!(history.apply_generated_notes(&first, "notes").is_err());
        let mut seen = vec![];
        let items = history.list_with("Private phrase", |m| seen.push(m.id.clone())).unwrap();
        assert_eq!(seen.as_slice(), std::slice::from_ref(&second.id));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, second.id);
        assert_eq!(history.get(&second.id).unwrap(), second);
        assert_eq!(fs::read(file).unwrap(), original);
    }

    #[test]
    fn recorder_promotes_the_title_but_keeps_filing_and_thoughts_local() {
        let dir = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(dir.path().to_owned());
        let first = history.add(1000, "Earlier").unwrap();
        let id = crate::workbench::new_id();
        let mut review = Review::legacy(&id, "Shipping on Friday");
        review.file_note("Launch review", "Sprint four").unwrap();
        assert!(review.file_note("bad","one\ntwo").is_err());
        assert!(review.file_note(&"😀".repeat(81), "x").is_err());
        review.private("private-marker").unwrap();
        let meeting = history.save_reviewed(&id, None, 2000, 2100, &review.plain(), Some(&review), |_| Ok(())).unwrap();
        assert_eq!(meeting.title, "Launch review");
        let local = history.review(&id).unwrap();
        assert!(local.draft_title.is_empty());
        assert_eq!(local.private_notes, "private-marker");
        assert_eq!(history.list("folder:SPRINT four").unwrap()[0].id, id);
        assert_eq!(history.list(&format!("commitbird:meeting/{}", first.id)).unwrap().len(), 1);
        assert!(history.list("commitbird:meeting/../").unwrap().is_empty());
        assert!(history.list("private-marker").unwrap().is_empty());
        let md = history.markdown(&id).unwrap();
        assert!(!md.contains("Sprint four") && !md.contains("private-marker"));
        history.edit(&id, "Changed", "Done").unwrap();
        assert_eq!(history.get(&id).unwrap().title, "Changed");
        assert_eq!(history.review(&id).unwrap().folder, "Sprint four");
    }

    #[test]
    fn deleting_a_meeting_removes_its_private_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(dir.path().to_owned());
        let meeting = history.add(1000, "Demo").unwrap();
        let follow = history.follow_up_file(&meeting.id).unwrap();
        let times = history.time_file(&meeting.id).unwrap();
        for path in [&follow, &times] {
            write_private_json(path, &"private").unwrap();
        }
        assert!(!history.list("private").unwrap().iter().any(|m| m.id == meeting.id));
        assert_eq!(history.list("").unwrap().len(), 1);
        assert!(history.follow_up_file("../other").is_err());
        history.delete(&meeting.id).unwrap();
        assert!(!follow.exists() && !times.exists());
    }

    #[test]
    fn dates_match_js_formatting() {
        assert_eq!(iso_string(0).unwrap(), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso_string(1_764_331_680_123).unwrap(),
            "2025-11-28T12:08:00.123Z"
        );
        assert_eq!(
            iso_string(-62_198_755_200_000).unwrap(),
            "-000001-01-01T00:00:00.000Z"
        );
        assert_eq!(
            iso_string(253_402_300_800_000).unwrap(),
            "+010000-01-01T00:00:00.000Z"
        );
        assert!(iso_string(MAX_JS_TIME + 1).is_err());
        assert_eq!(medium_date_time(MAX_JS_TIME + 1), "Invalid Date");
        let title = meeting_title(1_764_331_680_000);
        let pattern =
            regex::Regex::new(r"^Meeting · [A-Z][a-z]{2} \d{1,2}, \d{4}, \d{1,2}:\d{2} [AP]M$")
                .unwrap();
        assert!(pattern.is_match(&title), "{title}");
    }

    #[test]
    fn a_list_shows_one_line_of_the_notes_or_of_the_transcript() {
        assert_eq!(one_line("## Summary\n\n- **Priya** owns the `retry` fix.\n- Next", "words"), "Priya owns the retry fix.");
        assert_eq!(one_line("1. [ ] Call the bank", ""), "Call the bank");
        assert_eq!(one_line("2026 is the year", ""), "2026 is the year");
        assert_eq!(one_line("# Only a heading\n\n---", "words"), "Only a heading");
        assert_eq!(one_line(" \n ", "Okay,\n\nlet's  start."), "Okay, let's start.");
        assert_eq!(one_line("", ""), "");
        let long = one_line("", &"ä".repeat(500));
        assert_eq!(long.chars().count(), LINE_MAX + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn existing_history_is_detected_before_loading_any_meeting_contents() {
        let root = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(root.path().join("meetings"));
        assert!(!history.has_records());
        fs::create_dir(history.dir()).unwrap();
        let id = "123e4567-e89b-42d3-a456-426614174000";
        fs::write(history.dir().join("settings.json"), "{}").unwrap();
        fs::write(history.dir().join(format!("{id}.times.json")), "[]").unwrap();
        let path = history.dir().join(format!("{id}.json"));
        fs::create_dir(&path).unwrap();
        assert!(!history.has_records());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "incomplete").unwrap();
        assert!(history.has_records());
        assert!(history.list("").unwrap().is_empty());
        assert_eq!(fs::read(path).unwrap(), b"incomplete");
    }

    #[test]
    fn a_failed_owner_link_never_publishes_an_import_as_personal() {
        let root = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(root.path());
        let id = uuid::Uuid::new_v4().to_string();
        let failed = history.save_linked(&id, Some("Imported"), 20, 30, "private", |pending| {
            assert_eq!(pending, id);
            assert!(history.get(pending).is_err() && history.list("").unwrap().is_empty());
            Err("link unavailable".to_owned())
        });
        assert_eq!(failed.unwrap_err(), "link unavailable");
        assert_eq!(fs::read_dir(history.dir()).unwrap().count(), 0);
        let saved = history.save_linked(&id, Some("Imported"), 20, 30, "private", |_| Ok(())).unwrap();
        assert_eq!(saved.title, "Imported");
        assert!(history.save_linked(&id, None, 40, 50, "other", |_| panic!("existing ID")).is_err());
        assert_eq!(history.get(&id).unwrap(), saved);
        assert_eq!(history.list("").unwrap().len(), 1);
    }

    #[test]
    fn archive_rename_survives_restart_without_changing_the_other_meetings() {
        let dir = tempfile::tempdir().unwrap();
        let history = MeetingHistory::new(dir.path());
        let mut saved = Vec::new();
        for i in 1..=12 {
            let start = 1_700_000_000_000 + i * 86_400_000;
            let title = format!("Sprint {i:02}");
            let recording = history.add_past(&title, start, start + 1_800_000, &format!("Recording {i}")).unwrap();
            let with_notes = history.edit(&recording.id, &title, &format!("Notes {i}")).unwrap();
            saved.push(with_notes);
        }
        assert!(history.has_records());
        let oldest = &mut saved[0];
        let matches = history.list("sprint 01").unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, oldest.id);
        oldest.title = "Renewal planning".into();
        history.edit(&oldest.id, &oldest.title, &oldest.notes).unwrap();
        assert!(history.list("sprint 01").unwrap().is_empty());
        let reopened = MeetingHistory::new(dir.path());
        assert_eq!(reopened.list("renewal").unwrap()[0].id, oldest.id);
        let records = reopened.list("").unwrap();
        assert_eq!(records.len(), saved.len());
        for (found, prior) in records.into_iter().zip(saved.iter().rev()) {
            assert_eq!(&reopened.get(&found.id).unwrap(), prior);
        }
    }

    #[test]
    fn meeting_ids_are_lower_case_uuids() {
        assert!(is_meeting_id("123e4567-e89b-42d3-a456-426614174000"));
        assert!(!is_meeting_id("123E4567-E89B-42D3-A456-426614174000"));
        assert!(!is_meeting_id("../settings"));
        assert!(!is_meeting_id("123e4567-e89b-42d3-a456-42661417400"));
        assert!(!is_meeting_id(""));
    }
}
