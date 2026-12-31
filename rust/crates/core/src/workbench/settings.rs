//! Settings of the workbench, kept apart from the main settings
//! (`workbench-settings.json`): the system-wide shortcut for Meeting focus and the
//! folders searched for repositories.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::read_text_file;
use super::agent_runs::AgentService;
use super::meetings::single_line;
use crate::history::write_private_json;
use crate::settings::{SHORTCUT_KEYS, normalize_shortcut, setting_default};
use crate::text::{js_len, js_trim};
use crate::types::{Env, Platform};

/// File name inside the data folder.
pub const WORKBENCH_SETTINGS_FILE: &str = "workbench-settings.json";
pub const FOCUS_HOTKEY_DEFAULT: &str = "Alt+Shift+M";
/// At most this many folders are searched.
pub const REPO_FOLDERS_MAX: usize = 20;
pub const FOLDER_PATH_MAX: usize = 1_000;

/// Last presentation chosen in the Meeting header. Independent of Meeting focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeetingLayout {
    LiveSplit,
    SpeakerFocus,
    #[default]
    #[serde(other)]
    Conversation,
}

/// The floating panel has its own presentation, independent of the main meeting page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverlayLayout {
    CueStrip,
    Sidecar,
    #[default]
    #[serde(other)]
    Glance,
}

/// Application-wide appearance, stored with the desktop's other Rust-only preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[serde(alias = "light")]
    White,
    Auto,
    #[default]
    #[serde(other)]
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkbenchSettings {
    /// Missing in older files and in partial edits from the shortcut recorder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    /// Only prompts. Missing in older profiles and partial shortcut updates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting_detection: Option<bool>,
    /// Bit mask keyed by the stable platform meeting client IDs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting_exclusions: Option<u32>,
    pub meeting_layout: MeetingLayout,
    pub overlay_layout: OverlayLayout,
    /// System-wide shortcut for Meeting focus; empty switches it off.
    pub focus_hotkey: String,
    /// Folders searched for repositories.
    pub repo_folders: Vec<PathBuf>,
    /// The workspace the Board and Projects show: `personal` or the id of a workspace.
    /// Missing in older files, which means Personal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_workspace: Option<String>,
    /// The folder for the code sessions. Missing means `Commit Bird/sessions` in the home
    /// folder (see `sessions::sessions_root`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions_folder: Option<PathBuf>,
    /// The shell of new terminals, by the id the terminal part gives it. Missing means the
    /// first one found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// The CLI that new code sessions start: `claude` or `codex`. Missing means the first found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_cli: Option<String>,
    /// Pair programming: on the Code page one CLI reviews what the other one wrote, and the
    /// findings can go back to it. Missing means off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pair_programming: Option<bool>,
    /// The CLI preferred for reviews. The author of the code never reviews it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_cli: Option<String>,
    /// The project that gets draft tickets by itself when a meeting ends, by workspace
    /// (`personal` or an id). No entry means no automatic tickets.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub auto_tickets: BTreeMap<String, String>,
    /// A stable project ID or explicit "none". Legacy per-owner choices remain
    /// available to integrations and older clients.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting_project: Option<String>,
    /// Who sends agents to remote meetings. `None` in a form keeps the stored ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSettings>,
    /// The team's room server. `None` in a form keeps the stored one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rooms: Option<RoomSettings>,
}

/// "Rooms". The secret and the passphrase are not here (`keys.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoomSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The public half of the key of the room server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
    /// What others read in a room of the Personal workspace, which has no GitHub login.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Letters in the name of a person in a room.
pub const ROOM_NAME_MAX: usize = 40;

impl RoomSettings {
    fn checked(&self) -> Result<Self, String> {
        let text = |value: &Option<String>| value.as_deref().map(single_line).filter(|v| !v.is_empty());
        let address = text(&self.address).map(|a| a.trim_end_matches('/').to_string());
        // A room server has both kinds of address, and the same rules count for both.
        let web = |a: &str| a.strip_prefix("wss://").map(|rest| format!("https://{rest}")).or_else(|| a.strip_prefix("ws://").map(|rest| format!("http://{rest}")));
        if address.as_deref().is_some_and(|a| !service_address(&web(a).unwrap_or_else(|| a.into()))) {
            return Err("The address of the room server has to begin with wss://, or be on this PC.".into());
        }
        let key_id = text(&self.key_id);
        if key_id.as_deref().is_some_and(|id| id.len() > 100 || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))) {
            return Err("The API key of the room server is one short word, like APIa1b2c3.".into());
        }
        let name = text(&self.name).and_then(|n| super::meetings::speaker_name(&n)).map(|n| n.chars().take(ROOM_NAME_MAX).collect());
        Ok(Self { address, key_id, name })
    }
}

/// "Meeting agent". The key is not here (`keys.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSettings {
    pub service: AgentService,
    /// Another address than that of the service, for a copy that a team runs itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The name in the meeting, when it is not the usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What turns speech into text at Skribby.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Recording and transcript stay at the service after the meeting was saved here.
    pub keep_at_service: bool,
}

/// The model that Skribby's documents show. Its words come when the meeting is over.
pub const AGENT_MODEL: &str = "groq/whisper-large-v3-turbo";

impl AgentSettings {
    pub fn address(&self) -> &str {
        self.address.as_deref().unwrap_or(self.service.address())
    }

    pub fn model(&self) -> &str {
        self.model.as_deref().unwrap_or(AGENT_MODEL)
    }

    fn checked(&self) -> Result<Self, String> {
        let text = |value: &Option<String>| value.as_deref().map(single_line).filter(|v| !v.is_empty());
        let address = text(&self.address).map(|a| a.trim_end_matches('/').to_string()).filter(|a| a != self.service.address());
        if address.as_deref().is_some_and(|a| !service_address(a)) {
            return Err("The address of the agent service has to begin with https://, or be on this PC.".into());
        }
        let model = text(&self.model).filter(|m| m != AGENT_MODEL);
        if model.as_deref().is_some_and(|m| m.len() > 100 || !m.contains('/') || !m.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))) {
            return Err("The speech model of the agent looks like provider/model.".into());
        }
        let name = text(&self.name).map(|n| n.chars().take(AGENT_NAME_MAX).collect());
        Ok(Self { service: self.service, address, name, model, keep_at_service: self.keep_at_service })
    }
}

/// Teams shows 50 characters of a name, the others more.
pub const AGENT_NAME_MAX: usize = 50;

/// An address that a key may be sent to: encrypted, or this PC. Nothing else is in it.
pub fn service_address(address: &str) -> bool {
    let plain = !address.contains(['@', '?', '#', '\\', ' ']) && address.len() <= 300;
    let here = ["http://127.0.0.1", "http://localhost", "http://[::1]"].iter().filter_map(|h| address.strip_prefix(h)).any(|rest| rest.is_empty() || rest.starts_with([':', '/']));
    plain && (here || address.strip_prefix("https://").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')))
}

impl Default for WorkbenchSettings {
    fn default() -> Self {
        Self {
            appearance: None,
            meeting_detection: None,
            meeting_exclusions: None,
            meeting_layout: MeetingLayout::default(),
            overlay_layout: OverlayLayout::default(),
            focus_hotkey: FOCUS_HOTKEY_DEFAULT.into(),
            repo_folders: Vec::new(),
            active_workspace: None,
            sessions_folder: None,
            shell: None,
            code_cli: None,
            pair_programming: None,
            review_cli: None,
            auto_tickets: BTreeMap::new(),
            meeting_project: None,
            agent: None,
            rooms: None,
        }
    }
}

const MODIFIERS: &[&str] = &[
    "commandorcontrol",
    "cmdorctrl",
    "command",
    "cmd",
    "control",
    "ctrl",
    "alt",
    "option",
    "altgr",
    "shift",
    "super",
    "meta",
];
const NAMED_KEYS: &[&str] = &[
    "space",
    "tab",
    "backspace",
    "delete",
    "insert",
    "return",
    "enter",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "escape",
    "esc",
    "plus",
];

/// Whether `value` is an accelerator the system-wide registration accepts: modifiers
/// and one key joined by `+`, no spaces, at least one modifier besides Shift (a plain
/// letter, or Shift and a letter, would take over typing).
fn is_accelerator(value: &str) -> bool {
    let tokens: Vec<String> = value.split('+').map(str::to_lowercase).collect();
    let Some((key, modifiers)) = tokens.split_last() else {
        return false;
    };
    if tokens
        .iter()
        .any(|token| token.is_empty() || token.chars().any(char::is_whitespace))
    {
        return false;
    }
    fn canonical(modifier: &str) -> &str {
        match modifier {
            "commandorcontrol" | "cmdorctrl" => "mod",
            "command" | "cmd" => "cmd",
            "control" | "ctrl" => "ctrl",
            "option" => "alt",
            other => other,
        }
    }
    let mut seen = HashSet::new();
    if modifiers.is_empty()
        || !modifiers.iter().all(|modifier| {
            MODIFIERS.contains(&modifier.as_str()) && seen.insert(canonical(modifier))
        })
        || modifiers.iter().all(|modifier| modifier == "shift")
    {
        return false;
    }
    let function_key = key
        .strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
        && key[1..].bytes().all(|b| b.is_ascii_digit());
    let mut chars = key.chars();
    let single = matches!((chars.next(), chars.next()), (Some(c), None)
        if c.is_ascii_alphanumeric() || "`-=[]\\;',./".contains(c));
    function_key || single || NAMED_KEYS.contains(&key.as_str())
}

/// The folder for the code sessions as it is stored: a full path without `..`; blank is none.
fn checked_sessions_folder(folder: &Path) -> Result<Option<PathBuf>, String> {
    let text = folder.to_string_lossy();
    let text = js_trim(&text);
    if text.is_empty() {
        return Ok(None);
    }
    if js_len(text) > FOLDER_PATH_MAX {
        return Err(format!(
            "A folder path must contain at most {FOLDER_PATH_MAX} characters."
        ));
    }
    let path = PathBuf::from(text);
    let up = path
        .components()
        .any(|part| matches!(part, std::path::Component::ParentDir));
    if !path.is_absolute() || up {
        return Err("The sessions folder must be a full path.".into());
    }
    Ok(Some(path))
}

/// A CLI as it is stored; blank is none.
fn checked_cli(name: &Option<String>) -> Result<Option<String>, String> {
    match name.as_deref().map(js_trim) {
        None | Some("") => Ok(None),
        Some(name) => super::reviews::cli_id(name)
            .map(|id| Some(id.to_string()))
            .ok_or_else(|| "Choose Claude Code or Codex.".into()),
    }
}

/// The id of a shell as it is stored: a short word; blank is none. Whether it is installed is
/// looked up when a terminal starts.
fn checked_shell(id: &Option<String>) -> Result<Option<String>, String> {
    match id.as_deref().map(js_trim) {
        None | Some("") => Ok(None),
        Some(id) if id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
            Ok(Some(id.to_string()))
        }
        Some(_) => Err("The shell is not valid.".into()),
    }
}

/// The entries that can mean something. A broken one is left out: it must not stop other
/// settings from being saved.
fn known_auto_tickets(entries: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let known = |workspace: &str| workspace == super::PERSONAL_WORKSPACE || super::is_id(workspace);
    entries.iter().filter(|(workspace, project)| known(workspace) && super::is_id(project)).map(|(w, p)| (w.clone(), p.clone())).collect()
}

impl WorkbenchSettings {
    /// Layout pickers save immediately. A settings form opened earlier can
    /// contain stale choices and must preserve both current values.
    pub fn keep_live_layouts(&mut self, stored: &Self) {
        self.meeting_layout = stored.meeting_layout;
        self.overlay_layout = stored.overlay_layout;
    }

    /// Whether pair programming is on.
    pub fn pairs(&self) -> bool {
        self.pair_programming == Some(true)
    }

    /// Checks the settings against the main settings `env` and returns them as they
    /// are stored: the shortcut must parse and must not be the shortcut of another
    /// action (an empty one switches Meeting focus off); folders are full paths, at
    /// most 20, once each.
    pub fn validate(&self, env: &Env) -> Result<WorkbenchSettings, String> {
        self.validate_for(env, Platform::current())
    }

    /// [`validate`](Self::validate) with `CommandOrControl` read as on `platform`.
    pub fn validate_for(&self, env: &Env, platform: Platform) -> Result<WorkbenchSettings, String> {
        let focus_hotkey = js_trim(&self.focus_hotkey).to_string();
        if !focus_hotkey.is_empty() {
            if !is_accelerator(&focus_hotkey) {
                return Err(
                    "Enter a shortcut with a modifier and a key, for example Alt+Shift+M.".into(),
                );
            }
            let wanted = normalize_shortcut(&focus_hotkey, platform);
            let taken = SHORTCUT_KEYS.iter().any(|key| {
                let value = env
                    .get(*key)
                    .map(String::as_str)
                    .or_else(|| setting_default(key));
                value.map(js_trim).is_some_and(|value| {
                    !value.is_empty() && normalize_shortcut(value, platform) == wanted
                })
            });
            if taken {
                return Err("Each action needs a different shortcut.".into());
            }
        }
        let mut repo_folders: Vec<PathBuf> = Vec::new();
        for folder in &self.repo_folders {
            let text = folder.to_string_lossy();
            let text = js_trim(&text);
            if text.is_empty() {
                continue;
            }
            if js_len(text) > FOLDER_PATH_MAX {
                return Err(format!(
                    "A folder path must contain at most {FOLDER_PATH_MAX} characters."
                ));
            }
            let path = PathBuf::from(text);
            if !path.is_absolute() {
                return Err("Repository folders must be full paths.".into());
            }
            if !repo_folders.contains(&path) {
                repo_folders.push(path);
            }
        }
        if repo_folders.len() > REPO_FOLDERS_MAX {
            return Err(format!(
                "Choose at most {REPO_FOLDERS_MAX} repository folders."
            ));
        }
        let active_workspace = match self.active_workspace.as_deref().map(str::trim) {
            None | Some("") | Some(super::PERSONAL_WORKSPACE) => None,
            Some(id) if super::is_id(id) => Some(id.to_string()),
            Some(_) => return Err("The workspace is not valid.".into()),
        };
        let sessions_folder = match &self.sessions_folder {
            Some(folder) => checked_sessions_folder(folder)?,
            None => None,
        };
        Ok(WorkbenchSettings {
            appearance: self.appearance,
            meeting_detection: self.meeting_detection,
            meeting_exclusions: self.meeting_exclusions,
            meeting_layout: self.meeting_layout,
            overlay_layout: self.overlay_layout,
            focus_hotkey,
            repo_folders,
            active_workspace,
            sessions_folder,
            shell: checked_shell(&self.shell)?,
            code_cli: checked_cli(&self.code_cli)?,
            pair_programming: self.pair_programming,
            review_cli: checked_cli(&self.review_cli)?,
            auto_tickets: known_auto_tickets(&self.auto_tickets),
            meeting_project: self.meeting_project.clone(),
            agent: self.agent.as_ref().map(AgentSettings::checked).transpose()?.filter(|a| *a != AgentSettings::default()),
            rooms: self.rooms.as_ref().map(RoomSettings::checked).transpose()?.filter(|r| *r != RoomSettings::default()),
        })
    }

    /// The settings in `dir`. A missing file gives the defaults, and fields missing
    /// from the file get their defaults. A file that cannot be read is an error.
    pub fn load(dir: &Path) -> Result<WorkbenchSettings, String> {
        let file = dir.join(WORKBENCH_SETTINGS_FILE);
        if !file.exists() {
            return Ok(Self::default());
        }
        read_text_file(&file)
            .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
            .map_err(|_| "The workbench settings could not be read.".to_string())
    }

    /// Validates and writes the settings atomically; returns what was stored. A
    /// refused or failed save leaves the old file.
    pub fn save(&self, dir: &Path, env: &Env) -> Result<WorkbenchSettings, String> {
        let settings = self.validate(env)?;
        write_private_json(&dir.join(WORKBENCH_SETTINGS_FILE), &settings)?;
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_agent_sends_its_key_only_to_a_safe_address() {
        for good in ["https://api.example.com/v1", "http://127.0.0.1:8787", "http://localhost/x"] {
            assert!(service_address(good), "{good}");
        }
        for bad in ["http://api.example.com", "http://127.0.0.1.evil.com", "http://localhost@evil.com", "https://user:x@a.com", "https://", "ftp://a", "https://a.com/?k=1", "file:///c"] {
            assert!(!service_address(bad), "{bad}");
        }
        let dir = tempfile::tempdir().unwrap();
        let agent = AgentSettings { address: Some(" https://platform.skribby.io/api/v1/ ".into()), name: Some("Notes\nfor ".to_string() + &"x".repeat(80)), model: Some("soniox/stt-rt-v6".into()), ..Default::default() };
        let settings = WorkbenchSettings { agent: Some(agent.clone()), ..Default::default() };
        let saved = settings.save(dir.path(), &Env::new()).unwrap().agent.unwrap();
        assert_eq!((saved.address.as_deref(), saved.model()), (None, "soniox/stt-rt-v6"));
        assert!(saved.name.as_deref().is_some_and(|n| n.starts_with("Notes for xx") && n.chars().count() == AGENT_NAME_MAX));
        for wrong in [AgentSettings { address: Some("http://a.com".into()), ..agent.clone() }, AgentSettings { model: Some("no model".into()), ..agent }] {
            assert!(WorkbenchSettings { agent: Some(wrong), ..Default::default() }.save(dir.path(), &Env::new()).is_err());
        }
    }

    #[test]
    fn the_room_server_is_encrypted_or_on_this_pc() {
        let dir = tempfile::tempdir().unwrap();
        let save = |rooms: RoomSettings| WorkbenchSettings { rooms: Some(rooms), ..Default::default() }.save(dir.path(), &Env::new()).map(|s| s.rooms);
        let rooms = RoomSettings { address: Some(" wss://team.livekit.cloud/ ".into()), key_id: Some(" APIa1b2c3 ".into()), name: Some("Nina:\nthe ".to_string() + &"x".repeat(80)) };
        let saved = save(rooms.clone()).unwrap().unwrap();
        assert_eq!((saved.address.as_deref(), saved.key_id.as_deref()), (Some("wss://team.livekit.cloud"), Some("APIa1b2c3")));
        assert!(saved.name.as_deref().is_some_and(|n| n.starts_with("Nina the xx") && n.chars().count() == ROOM_NAME_MAX));
        assert_eq!(WorkbenchSettings::load(dir.path()).unwrap().rooms, Some(saved));
        for good in ["ws://127.0.0.1:7880", "https://rooms.example:8443", "ws://localhost"] {
            assert!(save(RoomSettings { address: Some(good.into()), ..Default::default() }).is_ok(), "{good}");
        }
        for bad in ["ws://rooms.example", "http://rooms.example", "team.livekit.cloud", "wss://", "ws://127.0.0.1.example", "wss://a@b.example", "file:///c"] {
            assert!(save(RoomSettings { address: Some(bad.into()), ..Default::default() }).is_err(), "{bad}");
        }
        assert!(save(RoomSettings { key_id: Some("two words".into()), ..rooms }).is_err());
        assert_eq!(save(RoomSettings { address: Some(" ".into()), ..Default::default() }).unwrap(), None, "nothing typed is nothing stored");
    }

    #[test]
    fn automatic_tickets_are_off_in_old_files_and_broken_entries_are_dropped() {
        let old: WorkbenchSettings = serde_json::from_str("{}").unwrap();
        assert!(old.auto_tickets.is_empty() && !serde_json::to_string(&old).unwrap().contains("autoTickets"));
        let dir = tempfile::tempdir().unwrap();
        let (workspace, project) = (crate::workbench::new_id(), crate::workbench::new_id());
        let entry = |w: &str, p: &str| (w.to_string(), p.to_string());
        let settings = WorkbenchSettings { auto_tickets: [entry("personal", &project), entry(&workspace, &project), entry("../x", &project), entry("other", "no id")].into(), ..Default::default() };
        settings.save(dir.path(), &Env::new()).unwrap();
        let kept = WorkbenchSettings::load(dir.path()).unwrap().auto_tickets;
        assert_eq!(kept, [entry("personal", &project), entry(&workspace, &project)].into());
    }

    #[test]
    fn meeting_layout_survives_validation_and_unknown_values_use_conversation() {
        for json in ["{}", r#"{"meetingLayout":"future"}"#] {
            let settings: WorkbenchSettings = serde_json::from_str(json).unwrap();
            assert_eq!(settings.meeting_layout, MeetingLayout::Conversation);
        }
        let dir = tempfile::tempdir().unwrap();
        for layout in [MeetingLayout::LiveSplit, MeetingLayout::SpeakerFocus, MeetingLayout::Conversation] {
            let settings = WorkbenchSettings { meeting_layout: layout, ..Default::default() };
            settings.save(dir.path(), &Env::new()).unwrap();
            assert_eq!(WorkbenchSettings::load(dir.path()).unwrap().meeting_layout, layout);
        }
    }

    #[test]
    fn overlay_layout_is_independent_and_defaults_to_glance() {
        for json in ["{}", r#"{"overlayLayout":"future"}"#] {
            let settings: WorkbenchSettings = serde_json::from_str(json).unwrap();
            assert_eq!(settings.overlay_layout, OverlayLayout::Glance);
        }
        let dir = tempfile::tempdir().unwrap();
        for overlay_layout in [OverlayLayout::CueStrip, OverlayLayout::Sidecar, OverlayLayout::Glance] {
            let settings = WorkbenchSettings { pair_programming: Some(true), overlay_layout, meeting_layout: MeetingLayout::SpeakerFocus, ..Default::default() };
            settings.save(dir.path(), &Env::new()).unwrap();
            let saved = WorkbenchSettings::load(dir.path()).unwrap();
            assert_eq!(saved.overlay_layout, overlay_layout);
            assert_eq!(saved.meeting_layout, MeetingLayout::SpeakerFocus);
            assert!(saved.pairs());
            let mut form = WorkbenchSettings { pair_programming: Some(true), ..Default::default() };
            form.keep_live_layouts(&saved);
            assert!(form.pairs());
            assert_eq!(form.overlay_layout, overlay_layout);
            assert_eq!(form.meeting_layout, MeetingLayout::SpeakerFocus);
        }
    }

    #[test]
    fn themes_round_trip_and_older_settings_still_load() {
        let old: WorkbenchSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.appearance.unwrap_or_default(), Appearance::Dark);
        let unknown: WorkbenchSettings = serde_json::from_str(r#"{"appearance":"future","shell":"cmd"}"#).unwrap();
        assert_eq!(unknown.appearance, Some(Appearance::Dark));
        assert_eq!(unknown.shell.as_deref(), Some("cmd"));
        let dir = tempfile::tempdir().unwrap();
        for (value, expected) in [("white", Appearance::White), ("light", Appearance::White),
            ("auto", Appearance::Auto), ("original", Appearance::Dark), ("dark", Appearance::Dark)] {
            assert_eq!(serde_json::from_value::<Appearance>(serde_json::json!(value)).unwrap(), expected);
        }
        for choice in [Appearance::White, Appearance::Auto, Appearance::Dark] {
            let s = WorkbenchSettings { appearance: Some(choice), ..Default::default() };
            s.save(dir.path(), &Env::new()).unwrap();
            assert_eq!(WorkbenchSettings::load(dir.path()).unwrap().appearance, Some(choice));
        }
    }

    #[test]
    fn legacy_appearance_survives_an_unrelated_save_and_restart() {
        use Appearance::{Auto, Dark, White};
        let dir = tempfile::tempdir().unwrap();
        for (input, expected) in [
            (Some("white"), White), (Some("light"), White), (Some("original"), Dark),
            (Some("dark"), Dark), (Some("auto"), Auto), (Some("future"), Dark), (None, Dark)
        ] {
            let mut raw = serde_json::json!({"shell": "cmd", "focusHotkey": ""});
            if let Some(input) = input { raw["appearance"] = input.into(); }
            fs::write(dir.path().join(WORKBENCH_SETTINGS_FILE), raw.to_string()).unwrap();
            let mut prefs = WorkbenchSettings::load(dir.path()).unwrap();
            assert_eq!(prefs.appearance.unwrap_or_default(), expected);
            prefs.overlay_layout = OverlayLayout::CueStrip;
            prefs.save(dir.path(), &Env::new()).unwrap();
            let reopened = WorkbenchSettings::load(dir.path()).unwrap();
            assert_eq!(reopened.appearance.unwrap_or_default(), expected);
            assert_eq!(reopened.shell.as_deref(), Some("cmd"));
            assert_eq!(reopened.overlay_layout, OverlayLayout::CueStrip);
        }
    }

    fn settings(hotkey: &str) -> WorkbenchSettings {
        WorkbenchSettings {
            focus_hotkey: hotkey.into(),
            ..WorkbenchSettings::default()
        }
    }

    #[test]
    fn the_shell_and_the_clis_are_checked_words() {
        let with = |shell: &str, code: &str, review: &str| {
            let words = [shell, code, review].map(|w| Some(w.to_string()));
            let [shell, code_cli, review_cli] = words;
            WorkbenchSettings { shell, code_cli, review_cli, ..WorkbenchSettings::default() }.validate(&Env::new())
        };
        let saved = with(" git-bash ", "Claude", "codex").unwrap();
        assert_eq!((saved.shell.as_deref(), saved.code_cli.as_deref(), saved.review_cli.as_deref()), (Some("git-bash"), Some("claude"), Some("codex")));
        let none = with("", " ", "").unwrap();
        assert_eq!((none.shell, none.code_cli, none.review_cli), (None, None, None));
        for (shell, code, review) in [("C:\\x.exe", "", ""), ("a b", "", ""), ("", "gemini", ""), ("", "", "claude --yolo")] {
            assert!(with(shell, code, review).is_err(), "{shell} {code} {review}");
        }
        // A file of an older version has none of them, and none of them is written then.
        let old: WorkbenchSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old, WorkbenchSettings::default());
        assert!(!serde_json::to_string(&old).unwrap().contains("Cli"));
    }

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn the_default_is_valid_against_the_default_settings() {
        let defaults = WorkbenchSettings::default();
        assert_eq!(defaults.focus_hotkey, "Alt+Shift+M");
        assert!(defaults.repo_folders.is_empty());
        assert_eq!(defaults.validate(&Env::new()).unwrap(), defaults);
        // Also against a full settings map.
        let full: Env = crate::settings::SETTING_DEFAULTS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert!(defaults.validate(&full).is_ok());
    }

    #[test]
    fn accelerators_must_parse() {
        for good in [
            "Alt+Shift+M",
            "CommandOrControl+Alt+F",
            "Ctrl+Shift+F12",
            "Super+Space",
            "Alt+1",
            "Ctrl+Alt+Up",
            "cmd+shift+[",
            "Option+Return",
            "Alt+Plus",
            "Control+Alt+PageDown",
            "Alt+F24",
        ] {
            assert!(is_accelerator(good), "{good}");
        }
        for bad in [
            "",
            "M",
            "Shift+M",
            "Alt+",
            "+M",
            "Alt++M",
            "Alt+Shift",
            "Alt+Nonsense",
            "Alt + M",
            "Alt+MM",
            "Alt+Alt+M",
            "Ctrl+Control+M",
            "Alt+F0",
            "Alt+F25",
            "Alt+f1x",
            "Ctrl+É",
            "Banana+M",
            "Alt+Shift+M+K",
            "Alt+M ",
            "Alt+Ctrl+Space bar",
        ] {
            assert!(!is_accelerator(bad), "{bad:?}");
        }
        assert_eq!(
            settings("Alt+Nonsense").validate(&Env::new()).unwrap_err(),
            "Enter a shortcut with a modifier and a key, for example Alt+Shift+M."
        );
    }

    #[test]
    fn an_empty_shortcut_switches_the_focus_off() {
        for value in ["", "   "] {
            assert_eq!(
                settings(value).validate(&Env::new()).unwrap().focus_hotkey,
                ""
            );
        }
    }

    #[test]
    fn a_shortcut_of_the_main_settings_is_refused() {
        let message = "Each action needs a different shortcut.";
        // A default of the main settings, in different spelling and order.
        assert_eq!(
            settings("alt+shift+i").validate(&Env::new()).unwrap_err(),
            message
        );
        assert_eq!(
            settings("Shift+Alt+I").validate(&Env::new()).unwrap_err(),
            message
        );
        // One the person chose.
        let chosen = env(&[("HOTKEY", "Alt+Shift+M")]);
        assert_eq!(
            settings("Alt+Shift+M").validate(&chosen).unwrap_err(),
            message
        );
        assert_eq!(
            settings("shift+alt+m").validate(&chosen).unwrap_err(),
            message
        );
        // An alias: CommandOrControl is Ctrl on Windows and Linux, Cmd on macOS.
        let alias = env(&[("SETTINGS_HOTKEY", "Ctrl+Alt+K")]);
        assert_eq!(
            settings("CommandOrControl+Alt+K")
                .validate_for(&alias, Platform::Win32)
                .unwrap_err(),
            message
        );
        assert!(
            settings("CommandOrControl+Alt+K")
                .validate_for(&alias, Platform::Darwin)
                .is_ok()
        );
        // A shortcut the main settings switched off (blank) is free, and does not
        // fall back to its default.
        let off = env(&[("IMPROVE_SOLUTION_HOTKEY", "")]);
        assert!(settings("Alt+Shift+I").validate(&off).is_ok());
        // Every shortcut of the main settings, at its default, is taken.
        for key in SHORTCUT_KEYS {
            if let Some(default) = setting_default(key).filter(|value| !value.is_empty()) {
                assert_eq!(
                    settings(default).validate(&Env::new()).unwrap_err(),
                    message,
                    "{key}"
                );
            }
        }
        // Not touching the other settings: a different key is fine.
        assert!(settings("Alt+Shift+J").validate(&chosen).is_ok());
    }

    #[test]
    fn folders_are_full_paths_once_each_and_at_most_20() {
        let mut s = settings("");
        s.repo_folders = vec![
            absolute("a"),
            absolute("a"),
            PathBuf::from("  "),
            absolute("b"),
        ];
        assert_eq!(
            s.validate(&Env::new()).unwrap().repo_folders,
            [absolute("a"), absolute("b")]
        );
        s.repo_folders = vec![PathBuf::from("relative/dir")];
        assert_eq!(
            s.validate(&Env::new()).unwrap_err(),
            "Repository folders must be full paths."
        );
        s.repo_folders = (0..21).map(|i| absolute(&format!("f{i}"))).collect();
        assert_eq!(
            s.validate(&Env::new()).unwrap_err(),
            "Choose at most 20 repository folders."
        );
        s.repo_folders.pop();
        assert!(s.validate(&Env::new()).is_ok());
        s.repo_folders = vec![absolute(&"x".repeat(FOLDER_PATH_MAX))];
        assert!(s.validate(&Env::new()).is_err());
    }

    #[test]
    fn settings_round_trip_and_default_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            WorkbenchSettings::load(dir.path()).unwrap(),
            WorkbenchSettings::default()
        );
        let wanted = WorkbenchSettings {
            focus_hotkey: " Alt+Shift+J ".into(),
            repo_folders: vec![absolute("code")],
            active_workspace: None,
            sessions_folder: None,
            ..WorkbenchSettings::default()
        };
        let stored = wanted.save(dir.path(), &Env::new()).unwrap();
        assert_eq!(stored.focus_hotkey, "Alt+Shift+J");
        assert_eq!(WorkbenchSettings::load(dir.path()).unwrap(), stored);
        let text = fs::read_to_string(dir.path().join("workbench-settings.json")).unwrap();
        assert!(text.contains("focusHotkey") && text.contains("repoFolders"));
        // Switched off stays off after a reload.
        settings("").save(dir.path(), &Env::new()).unwrap();
        assert_eq!(
            WorkbenchSettings::load(dir.path()).unwrap().focus_hotkey,
            ""
        );
    }

    #[test]
    fn the_active_workspace_is_optional_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        // An older file has no such field.
        fs::write(
            dir.path().join("workbench-settings.json"),
            r#"{"focusHotkey":"Alt+Shift+J","repoFolders":[]}"#,
        )
        .unwrap();
        assert_eq!(WorkbenchSettings::load(dir.path()).unwrap().active_workspace, None);
        let id = super::super::new_id();
        let mut chosen = settings("Alt+Shift+J");
        chosen.active_workspace = Some(id.clone());
        let stored = chosen.save(dir.path(), &Env::new()).unwrap();
        assert_eq!(WorkbenchSettings::load(dir.path()).unwrap().active_workspace, Some(id));
        // Personal is stored as nothing, and the field leaves the file.
        let mut personal = stored.clone();
        personal.active_workspace = Some("personal".into());
        assert_eq!(personal.save(dir.path(), &Env::new()).unwrap().active_workspace, None);
        let text = fs::read_to_string(dir.path().join("workbench-settings.json")).unwrap();
        assert!(!text.contains("activeWorkspace"));
        let mut bad = stored;
        bad.active_workspace = Some("../x".into());
        assert!(bad.save(dir.path(), &Env::new()).is_err());
    }

    #[test]
    fn the_sessions_folder_is_optional_and_a_full_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(WORKBENCH_SETTINGS_FILE);
        // An older file has no such field, and it is not written while it is unset.
        fs::write(&file, r#"{"focusHotkey":"Alt+Shift+J","repoFolders":[]}"#).unwrap();
        let mut chosen = WorkbenchSettings::load(dir.path()).unwrap();
        assert_eq!(chosen.sessions_folder, None);
        chosen.save(dir.path(), &Env::new()).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("sessionsFolder"));
        chosen.sessions_folder = Some(absolute("my sessions \u{e9}"));
        chosen.save(dir.path(), &Env::new()).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("sessionsFolder"));
        assert_eq!(WorkbenchSettings::load(dir.path()).unwrap(), chosen);
        // Blank is the default place again.
        let mut blank = chosen.clone();
        blank.sessions_folder = Some(PathBuf::from("  "));
        assert_eq!(blank.validate(&Env::new()).unwrap().sessions_folder, None);
        for bad in [
            PathBuf::from("code/sessions"),
            absolute("a").join("..").join("b"),
            absolute(&"x".repeat(FOLDER_PATH_MAX)),
        ] {
            chosen.sessions_folder = Some(bad.clone());
            assert!(chosen.save(dir.path(), &Env::new()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_refused_save_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        settings("Alt+Shift+J")
            .save(dir.path(), &Env::new())
            .unwrap();
        let before = fs::read_to_string(dir.path().join(WORKBENCH_SETTINGS_FILE)).unwrap();
        assert!(
            settings("Alt+Shift+I")
                .save(dir.path(), &Env::new())
                .is_err()
        );
        assert!(settings("Nope").save(dir.path(), &Env::new()).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join(WORKBENCH_SETTINGS_FILE)).unwrap(),
            before
        );
    }

    #[test]
    fn partial_and_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(WORKBENCH_SETTINGS_FILE);
        fs::write(&file, r#"{"repoFolders":["/x"]}"#).unwrap();
        let loaded = WorkbenchSettings::load(dir.path()).unwrap();
        assert_eq!(loaded.focus_hotkey, "Alt+Shift+M");
        assert_eq!(loaded.repo_folders, [PathBuf::from("/x")]);
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(
            WorkbenchSettings::load(dir.path()).unwrap_err(),
            "The workbench settings could not be read."
        );
    }

    #[test]
    fn the_main_settings_tables_are_untouched() {
        // The workbench shortcut is not one of the main shortcuts.
        assert!(!SHORTCUT_KEYS.iter().any(|key| key.contains("FOCUS")));
        assert_eq!(SHORTCUT_KEYS.len(), 18);
    }
}
