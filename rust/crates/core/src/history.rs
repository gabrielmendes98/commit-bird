//! Meeting history (`MeetingHistory` in `src/meeting-history.ts`): one
//! `<uuid>.json` file per meeting, in the original JSON format.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::paths::write_file_atomic;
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

/// A meeting without its transcript and notes, for the history list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingListItem {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub has_notes: bool,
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

    /// Record a finished meeting that started at `started_at_ms` and ends now.
    pub fn add(&self, started_at_ms: i64, transcript: &str) -> Result<Meeting, String> {
        let meeting = Meeting {
            id: uuid::Uuid::new_v4().to_string(),
            title: meeting_title(started_at_ms),
            started_at: started_at_ms,
            ended_at: now_ms(),
            transcript: js_trim(transcript).to_string(),
            notes: String::new(),
        };
        write_private_json(&self.file(&meeting.id)?, &meeting)?;
        Ok(meeting)
    }

    pub fn get(&self, id: &str) -> Result<Meeting, String> {
        let file = self.file(id)?;
        match fs::read(&file) {
            Ok(bytes) => serde_json::from_str(&String::from_utf8_lossy(&bytes))
                .map_err(|error| error.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err("Meeting is no longer in history.".into())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// Replace the title (1 to 160 characters) and notes (at most 120,000).
    pub fn edit(&self, id: &str, title: &str, notes: &str) -> Result<Meeting, String> {
        let mut meeting = self.get(id)?;
        meeting.title = bounded_text(Some(title), 160, "Title", false)?;
        meeting.notes = bounded_text(Some(notes), 120_000, "Notes", true)?;
        write_private_json(&self.file(id)?, &meeting)?;
        Ok(meeting)
    }

    /// Delete a meeting; deleting one that is already gone succeeds.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.file(id)?) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        }
    }

    /// Meetings newest first. `query` is split on whitespace and every term must
    /// occur, case-insensitively, in the title, notes or transcript. Unreadable
    /// files are skipped so the rest of the history stays accessible.
    pub fn list(&self, query: &str) -> Result<Vec<MeetingListItem>, String> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        let query = query.to_lowercase();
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
            let Ok(meeting) = self.get(id) else { continue };
            if !terms.is_empty() {
                let searchable = format!(
                    "{}\n{}\n{}",
                    meeting.title, meeting.notes, meeting.transcript
                )
                .to_lowercase();
                if !terms.iter().all(|term| searchable.contains(term)) {
                    continue;
                }
            }
            items.push(MeetingListItem {
                has_notes: !meeting.notes.is_empty(),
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
    fn meeting_ids_are_lower_case_uuids() {
        assert!(is_meeting_id("123e4567-e89b-42d3-a456-426614174000"));
        assert!(!is_meeting_id("123E4567-E89B-42D3-A456-426614174000"));
        assert!(!is_meeting_id("../settings"));
        assert!(!is_meeting_id("123e4567-e89b-42d3-a456-42661417400"));
        assert!(!is_meeting_id(""));
    }
}
