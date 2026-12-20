//! Agents in remote meetings: which service sends them, and the runs whose words are not saved yet.
//!
//! `agent-runs.json` is only there so that a run is found again after the app was closed. It holds
//! the id of the run at the service, never a passcode or a key. Vexa has no id of its own for a run:
//! there it is the platform and the number or code of the meeting.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::is_id;
use super::keys::{MEETING_AGENT_KEY, MEETING_AGENT_VEXA_KEY};
use super::workspaces::read_keyed;
use crate::history::write_private_json;

pub const AGENT_RUNS_FILE: &str = "agent-runs.json";
const RUNS_MAX: usize = 20;
const RUN_ID_MAX: usize = 300;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentService {
    #[default]
    Skribby,
    Vexa,
}

impl AgentService {
    pub const ALL: [Self; 2] = [Self::Skribby, Self::Vexa];

    pub fn id(self) -> &'static str {
        match self {
            Self::Skribby => "skribby",
            Self::Vexa => "vexa",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Skribby => "Skribby",
            Self::Vexa => "Vexa",
        }
    }

    /// The name its key is stored under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Skribby => MEETING_AGENT_KEY,
            Self::Vexa => MEETING_AGENT_VEXA_KEY,
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Self::Skribby => "https://platform.skribby.io/api/v1",
            Self::Vexa => "https://api.cloud.vexa.ai",
        }
    }

    pub fn prices(self) -> &'static str {
        match self {
            Self::Skribby => "https://skribby.io/pricing",
            Self::Vexa => "https://vexa.ai/pricing",
        }
    }

    /// Whether it can write the notice into the chat of the meeting. Vexa has no such call.
    pub fn writes_in_chat(self) -> bool {
        self == Self::Skribby
    }
}

/// A run whose end this app has not seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub id: String,
    pub service: AgentService,
    /// Milliseconds since the Unix epoch.
    pub started_at: i64,
    /// The workspace selected at dispatch, including when the app restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The saved meeting, when only the copy at the service is left to delete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_id: Option<String>,
}

/// What a service may call a run. It becomes a part of an address, so it is checked again.
pub fn valid_run_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= RUN_ID_MAX && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@/%+=".contains(c))
}

impl AgentRun {
    fn valid(&self) -> bool {
        valid_run_id(&self.id) && self.meeting_id.as_deref().is_none_or(is_id)
    }
}

#[derive(Clone, Debug)]
pub struct AgentRuns {
    dir: PathBuf,
    runs: Vec<AgentRun>,
}

impl AgentRuns {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), runs: Vec::new() }
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(AGENT_RUNS_FILE)
    }

    /// Entries that are not a run are dropped: there is nothing that could be fetched with them.
    pub fn load(&mut self) -> Result<(), String> {
        self.runs.clear();
        if let Some(Value::Array(runs)) = read_keyed(&self.file(), "runs", "agent runs")? {
            self.runs = runs.into_iter().filter_map(|run| serde_json::from_value(run).ok()).filter(AgentRun::valid).take(RUNS_MAX).collect();
        }
        Ok(())
    }

    pub fn list(&self) -> &[AgentRun] {
        &self.runs
    }

    /// Keeps a run, or what changed in it. The oldest go when there are too many.
    pub fn keep(&mut self, run: AgentRun) -> Result<(), String> {
        if !run.valid() {
            return Err("The service gave the agent an unusable id.".into());
        }
        let mut runs: Vec<AgentRun> = self.runs.iter().filter(|r| r.id != run.id).cloned().collect();
        runs.push(run);
        let extra = runs.len().saturating_sub(RUNS_MAX);
        self.write(runs.split_off(extra))
    }

    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        if self.runs.iter().all(|r| r.id != id) {
            return Ok(());
        }
        self.write(self.runs.iter().filter(|r| r.id != id).cloned().collect())
    }

    fn write(&mut self, runs: Vec<AgentRun>) -> Result<(), String> {
        write_private_json(&self.file(), &serde_json::json!({ "runs": runs }))?;
        self.runs = runs;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str) -> AgentRun {
        AgentRun { id: id.into(), service: AgentService::Vexa, started_at: 5, workspace: None, meeting_id: None }
    }

    #[test]
    fn runs_are_kept_until_they_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut runs = AgentRuns::new(dir.path());
        runs.load().unwrap();
        runs.keep(run("google_meet/abc-defg-hij")).unwrap();
        runs.keep(run("teams/19:meeting_x@thread.v2")).unwrap();
        let saved = AgentRun { meeting_id: Some(super::super::new_id()), ..run("google_meet/abc-defg-hij") };
        runs.keep(saved.clone()).unwrap();
        let mut again = AgentRuns::new(dir.path());
        again.load().unwrap();
        assert_eq!(again.list(), [run("teams/19:meeting_x@thread.v2"), saved]);
        again.forget("teams/19:meeting_x@thread.v2").unwrap();
        again.forget("not there").unwrap();
        assert_eq!(again.list().len(), 1);
        (0..30).for_each(|n| again.keep(run(&format!("r{n}"))).unwrap());
        assert_eq!((again.list().len(), again.list()[0].id.as_str()), (RUNS_MAX, "r10"));
    }

    #[test]
    fn what_could_lead_to_another_address_is_no_run() {
        for bad in ["", "a b", "../x", "a/../b", "x?y", "x#y", "x\\y", "é"] {
            assert!(!valid_run_id(bad), "{bad}");
        }
        assert!(!valid_run_id(&"x".repeat(301)));
        let dir = tempfile::tempdir().unwrap();
        let mut runs = AgentRuns::new(dir.path());
        assert!(runs.keep(run("../x")).is_err());
        std::fs::write(runs.file(), r#"{"runs":[{"id":"../x","service":"vexa","startedAt":1},{"id":"ok","service":"other","startedAt":1},{"id":"ok","service":"skribby","startedAt":1}]}"#).unwrap();
        runs.load().unwrap();
        assert_eq!(runs.list().len(), 1);
    }
}
