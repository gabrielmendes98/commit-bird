//! Per-meeting observations. No marker text or audio enters the transcript,
//! archive, clipboard or provider prompts.
use crate::model::AppState;
use commit_bird_core::CaptureDevice::{self, Microphone, System};
use commit_bird_platform::audio::{self, Reading};
use std::time::Duration;

// An early visual warning at 1/6 of the hosted provider's 60-second timeout.
// This is not a deadline. Never cancel, retry or duplicate a slow request.
const DELAY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Input {
    #[default]
    Off,
    Quiet,
    Active,
    Stalled,
    Lost,
}

impl Input {
    fn from(enabled: bool, reading: Option<Reading>) -> Self {
        if !enabled {
            return Self::Off;
        }
        match reading {
            None | Some(Reading { disconnected: true, .. }) => Self::Lost,
            Some(r) if r.stalled => Self::Stalled,
            Some(r) if r.receiving => Self::Active,
            _ => Self::Quiet,
        }
    }

    fn problem(self) -> bool {
        matches!(self, Self::Lost | Self::Stalled)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Quiet => "quiet",
            Self::Active => "active",
            Self::Stalled => "no signal",
            Self::Lost => "lost",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Input(CaptureDevice),
    Delay,
    Pause,
    Failure,
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Recovered,
    Stopped,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    cause: Cause,
    start: u64,
    end: Option<(u64, End)>,
    // Local, sanitized guidance for this attempt. Keep it outside the archive.
    pub(crate) diagnostic: Option<String>,
}

fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Marker {
    pub fn record(&self)->commit_bird_core::review::Interruption {
        commit_bird_core::review::Interruption{start:self.start,end:self.end.map(|e|e.0),label:self.label(),outcome:self.detail()}
    }
    pub fn label(&self) -> String {
        let cause = match self.cause {
            Cause::Input(Microphone) => "Microphone interrupted",
            Cause::Input(System) => "System audio interrupted",
            Cause::Delay => "Transcript delayed",
            Cause::Pause => "Paused",
            Cause::Failure => "Transcription stopped",
            Cause::Permission => "Access interrupted",
        };
        format!("{}  {cause}", clock(self.start))
    }

    pub fn detail(&self) -> String {
        match self.end {
            None => "Ongoing".into(),
            Some((at, end)) => {
                let outcome = match (end, self.cause) {
                    (End::Disabled, _) => "Disabled",
                    (End::Stopped, _) => "Ended",
                    (_, Cause::Pause | Cause::Permission | Cause::Failure) => "Resumed",
                    _ => "Recovered",
                };
                format!("{outcome} · {}s", at.saturating_sub(self.start))
            }
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Save {
    #[default]
    None,
    Pausing,
    Saving,
    Failed,
    Saved(String),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Listening {
    inputs: [Input; 2],
    pub events: Vec<Marker>,
    pub save: Save,
    pub incomplete: bool,
}

impl Listening {
    fn active(&self, cause: Cause) -> bool {
        self.events.iter().rev().any(|m| m.cause == cause && m.end.is_none())
    }

    fn mark(&mut self, cause: Cause, at: u64, open: bool, outcome: End) {
        if let Some(m) = self.events.iter_mut().rev().find(|m| m.cause == cause && m.end.is_none()) {
            if !open {
                m.end = Some((at, outcome));
            }
        } else if open {
            self.events.push(Marker { cause, start: at, end: None, diagnostic: None });
        }
    }

    pub fn observe(
        &mut self,
        at: u64,
        source: commit_bird_core::AudioSource,
        inputs: [Option<Reading>; 2],
        request: Option<Duration>,
    ) -> bool {
        let mut changed = false;
        for (index, kind) in [Microphone, System].into_iter().enumerate() {
            let status = Input::from(audio::enabled(source, kind), inputs[index]);
            if self.inputs[index] != status {
                self.inputs[index] = status;
                self.mark(
                    Cause::Input(kind),
                    at,
                    status.problem(),
                    if status == Input::Off { End::Disabled } else { End::Recovered },
                );
                changed = true;
            }
        }
        let delayed = request.is_some_and(|elapsed| elapsed >= DELAY);
        if self.active(Cause::Delay) != delayed {
            self.mark(Cause::Delay, at, delayed, End::Recovered);
            changed = true;
        }
        changed
    }

    // A new request can fail before the next meter tick. Close the previous
    // delay at confirmation so that failure cannot reclassify a slow success.
    pub fn confirmed(&mut self, at: u64) {
        self.mark(Cause::Delay, at, false, End::Recovered);
    }

    pub fn resume(&mut self, at: u64) {
        self.save = Save::None;
        for event in &mut self.events {
            if event.end.is_none() {
                event.end = Some((at, End::Recovered));
            }
        }
        self.inputs = Default::default();
    }

    pub fn stop(&mut self, at: u64, pause: bool) {
        self.close(at);
        self.save = if pause { Save::Pausing } else { Save::Saving };
        if pause {
            self.mark(Cause::Pause, at, true, End::Stopped);
        }
    }

    pub fn failed(&mut self, at: u64, permission: bool) {
        self.close(at);
        self.save = Save::None;
        self.incomplete = true;
        self.mark(if permission { Cause::Permission } else { Cause::Failure }, at, true, End::Stopped);
    }

    pub fn transcription_failed(&mut self, at: u64, message: &str) {
        self.failed(at, false);
        if let Some(event) = self.events.last_mut() {
            event.diagnostic = commit_bird_ai::stt::cloud_diagnostic(message);
        }
    }

    /// Retain the last reason through End, but never attribute a past failure
    /// to a resumed listener or to another meeting.
    pub fn transcription_issue(&self) -> Option<&str> {
        let event = self.events.last()?;
        if matches!(event.end, Some((_, End::Recovered))) { return None; }
        event.diagnostic.as_deref()
    }

    pub fn openai_quota(&self, state: &AppState) -> bool {
        self.transcription_issue() == Some(commit_bird_ai::stt::QUOTA)
            && matches!(state.setting("STT_PROVIDER").as_str(), "openai" | "auto")
    }

    pub fn close(&mut self, at: u64) {
        self.inputs = Default::default();
        for event in &mut self.events {
            if event.end.is_none() {
                event.end = Some((at, End::Stopped));
            }
        }
    }

    pub fn event_version(&self)->(usize,usize) {
        (self.events.len(),self.events.iter().filter(|m|m.end.is_some()).count())
    }
    pub fn warning(&self) -> bool {
        self.inputs.iter().any(|i| i.problem())
            || self.active(Cause::Delay)
            || self.active(Cause::Failure)
            || self.active(Cause::Permission)
            || self.save == Save::Failed
    }

    pub fn detail(&self) -> String {
        if self.active(Cause::Failure) {
            if let Some(reason) = self.transcription_issue() { return reason.into(); }
            return "Capture stopped. Some speech may be missing. Resume to retry.".into();
        }
        if self.active(Cause::Permission) {
            return "Capture stopped. Check device access before resuming.".into();
        }
        if self.inputs.iter().any(|i| i.problem()) {
            return format!("Mic {} · System audio {}", self.inputs[0].label(), self.inputs[1].label());
        }
        if self.active(Cause::Delay) {
            return "Audio active. Transcript delayed.".into();
        }
        String::new()
    }
}

impl AppState {
    pub fn meeting_seconds(&self) -> u64 {
        self.session_started_at.map_or(0, |started| started.elapsed().as_secs())
    }

    pub fn capture_health(&self) -> Health {
        let status = &self.listening_status;
        match status.save {
            Save::Pausing => return Health::Pausing,
            Save::Saving => return Health::Saving,
            Save::Failed => return Health::SaveFailed,
            Save::Saved(_) if !self.session_open() => return Health::Saved,
            _ => {}
        }
        if status.active(Cause::Failure) || status.active(Cause::Permission)
            || (!self.listening && !self.listen_problem.is_empty()) {
            return Health::Stopped;
        }
        if !self.listening { return Health::Paused; }
        if status.inputs.iter().any(|i| i.problem()) { return Health::Interrupted; }
        if status.active(Cause::Delay) { return Health::Delayed; }
        if self.live { Health::Listening } else { Health::Recording }
    }

    pub fn capture_label(&self) -> &'static str { self.capture_health().label() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Listening, Recording, Delayed, Interrupted, Pausing, Paused, Stopped, Saving, Saved, SaveFailed,
}

impl Health {
    pub fn label(self) -> &'static str {
        match self {
            Self::Listening => "Listening",
            Self::Recording => "Recording",
            Self::Delayed => "Transcript delayed",
            Self::Interrupted => "Check audio",
            Self::Pausing => "Pausing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
            Self::Saving => "Saving",
            Self::Saved => "Saved",
            Self::SaveFailed => "Save failed",
        }
    }

    pub fn end_label(self) -> &'static str {
        match self {
            Self::SaveFailed => "Retry save",
            Self::Listening | Self::Interrupted | Self::Delayed => "Stop listening",
            Self::Recording => "Stop recording",
            _ => "End session",
        }
    }

    pub fn empty_transcript(self) -> (&'static str, &'static str) {
        match self {
            Self::Listening => ("Waiting for speech", "Confirmed words appear here as they arrive."),
            Self::Recording => ("Recording audio", "Pause or end the session to transcribe this clip."),
            Self::Stopped => ("Transcription stopped", "Resolve the issue before resuming."),
            Self::Paused => ("Paused", "Resume to capture more audio."),
            Self::Interrupted => ("Check audio", "Review your microphone and system audio in the meeting."),
            Self::Delayed => ("Transcript delayed", "Capture continues while the provider responds."),
            Self::Pausing | Self::Saving => (self.label(), "Finishing the last words…"),
            Self::SaveFailed => ("Save failed", "Retry saving before closing the meeting."),
            Self::Saved => ("No speech saved", "This meeting has no transcript."),
        }
    }

    /// Short enough for the expanded microphone. Keep provider output and
    /// meeting content out of status messages on secondary windows.
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Self::Interrupted => Some("Check the affected audio input."),
            Self::Delayed => Some("Waiting for transcription."),
            Self::Stopped => Some("Capture stopped. Open the meeting."),
            Self::Pausing => Some("Finishing the last words…"),
            Self::Saving => Some("Saving the transcript…"),
            Self::SaveFailed => Some("Keep the meeting open and retry saving."),
            Self::Paused => Some("Audio capture paused."),
            _ => None,
        }
    }

    pub fn color(self) -> gpui_kit::Rgba {
        use crate::theme as t;
        match self {
            Self::Listening | Self::Recording | Self::Saved => t::green_text(),
            Self::Delayed => t::yellow_text(),
            Self::Interrupted => t::orange_text(),
            Self::Stopped | Self::SaveFailed => t::red_text(),
            Self::Pausing | Self::Paused | Self::Saving => t::muted(),
        }
    }
}

pub(crate) fn billing_button() -> crate::ui::kit::Button {
    crate::ui::kit::button("speech-billing", "OpenAI billing").quiet().probe("speechBilling")
        .on_click(|_, _, cx| cx.open_url("https://platform.openai.com/settings/organization/billing/overview"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::AudioSource::{Both, Microphone as MicOnly};

    #[test]
    fn health_follows_highest_priority_issue_through_recovery_and_save() {
        let mut s = crate::shots::base_state();
        s.listening = true;
        s.live = true;
        assert_eq!(s.capture_health(), Health::Listening);
        s.listening_status.mark(Cause::Delay, 11, true, End::Recovered);
        assert_eq!(s.capture_health(), Health::Delayed);
        s.listening_status.inputs[0] = Input::Lost;
        assert_eq!(s.capture_health(), Health::Interrupted);
        assert!(s.listening_status.detail().contains("lost"));
        s.listening_status.inputs[0] = Input::Active;
        assert_eq!(s.capture_health(), Health::Delayed);
        s.listening_status.failed(15,false);
        s.listening = false;
        assert_eq!(s.capture_label(), "Stopped");
        assert_eq!(s.capture_health().notice(), Some("Capture stopped. Open the meeting."));
        assert_ne!(s.capture_health().notice(), Health::Paused.notice());
        assert_eq!(s.capture_health().empty_transcript().0, "Transcription stopped");
        assert_eq!(s.capture_health().end_label(), "End session");
        assert_eq!(Health::Listening.end_label(), "Stop listening");
        assert_eq!(Health::SaveFailed.end_label(), "Retry save");
        s.listening_status.resume(20);
        assert_eq!(s.capture_label(), "Paused");
        s.listening_status.save = Save::Saving;
        assert_eq!(s.capture_label(), "Saving");
        s.listening_status.save = Save::Failed;
        assert_eq!(s.capture_label(), "Save failed");
        s.listening_status.save = Save::Saved("ok".into());
        assert_eq!(s.capture_label(), "Saved");
    }

    #[test]
    fn loss_is_independent_deduplicated_and_recovers_after_eight_seconds() {
        let mut health = Listening::default();
        let active = Some(Reading { receiving: true, ..Default::default() });
        let quiet = Some(Reading::default());
        let lost = Some(Reading { disconnected: true, ..Default::default() });
        health.observe(0, Both, [active, quiet], None);
        assert!(!health.warning());
        for at in 1..9 {
            health.observe(at, Both, [active, lost], None);
        }
        assert_eq!(health.events.len(), 1);
        assert_eq!(health.detail(), "Mic active · System audio lost");
        assert_eq!(health.events[0].detail(), "Ongoing");
        health.observe(9, Both, [quiet, active], None);
        assert_eq!(health.events[0].detail(), "Recovered · 8s");
        health.observe(10, Both, [lost, active], None);
        assert_eq!(health.detail(), "Mic lost · System audio active");
        health.observe(11, MicOnly, [active, lost], None);
        assert_eq!(health.inputs, [Input::Active, Input::Off]);
        assert_eq!(health.events.len(), 2);
    }

    #[test]
    fn silence_is_not_delay_and_slow_success_is_not_a_gap() {
        let mut health = Listening::default();
        let quiet = [Some(Reading::default()); 2];
        health.observe(120, Both, quiet, None);
        health.observe(129, Both, quiet, Some(DELAY - Duration::from_secs(1)));
        assert!(health.events.is_empty());
        for t in 130..135 {
            health.observe(t, Both, quiet, Some(DELAY));
        }
        assert_eq!(health.events.len(), 1);
        assert_eq!(health.detail(), "Audio active. Transcript delayed.");
        health.observe(135, Both, quiet, None);
        assert_eq!(health.events[0].detail(), "Recovered · 5s");
        assert!(!health.incomplete && !health.warning());
    }

    #[test]
    fn pause_failure_revocation_and_end_have_distinct_boundaries() {
        let mut health = Listening::default();
        health.stop(12, true);
        assert_eq!(health.save, Save::Pausing);
        health.resume(18);
        assert_eq!(health.events[0].detail(), "Resumed · 6s");
        health.failed(20, false);
        assert!(health.incomplete && health.warning());
        health.resume(23);
        health.failed(25, true);
        health.close(29);
        assert_eq!(health.events[1].cause, Cause::Failure);
        assert_eq!(health.events[2].cause, Cause::Permission);
        assert_eq!(health.events[2].detail(), "Ended · 4s");
        assert!(health.events.iter().all(|m| m.end.is_some()));
    }
}
