//! A local hint, never an instruction to capture. Two consecutive observations
//! confirm a call. Keep a dismissal across short device changes and mute gaps.
use std::time::{Duration, Instant};

use commit_bird_platform::meeting::{self, Client, Scan};
use gpui_kit::Context;

use crate::{controller::Store, model::AppState};

const CONFIRM: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_secs(4);
const REARM: Duration = Duration::from_secs(12);
const STALE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Prompt {
    pub client: Client,
    since: Instant,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct Calls {
    current: Option<Prompt>,
    candidate: Option<Prompt>,
    last_seen: Option<Instant>,
    present: bool,
    scan: Option<Scan>,
    handled: bool,
}

impl Calls {
    fn observe(&mut self, scan: Scan, now: Instant, in_session: bool) {
        if self.last_seen.is_some_and(|at| now.duration_since(at) >= REARM) {
            *self = Self::default();
        }
        self.scan = Some(scan);
        self.present = false;
        if let Scan::BrowserAudio(client) = scan {
            // The preview uses the same audio devices as a joined call. A
            // background tab can also lose its controls. Keep an existing
            // dismissal while audio continues, but never arm a preview.
            self.candidate = None;
            if self.current.is_some_and(|p| p.client == client) {
                self.last_seen = Some(now);
                self.handled |= in_session;
                if !self.handled {
                    self.current = None;
                }
            }
            return;
        }
        let Scan::Call(client) = scan else {
            self.candidate = None;
            return;
        };
        if self.current.is_some_and(|p| p.client == client) {
            self.candidate = None;
        } else {
            let candidate = *self.candidate.get_or_insert(Prompt { client, since: now });
            if candidate.client != client || now.duration_since(candidate.since) >= STALE {
                self.candidate = Some(Prompt { client, since: now });
                return;
            }
            if now.duration_since(candidate.since) < CONFIRM {
                return;
            }
            self.current = self.candidate.take();
            self.handled = false;
        }
        self.present = true;
        self.last_seen = Some(now);
        self.handled |= in_session;
    }

    fn prompt(&self, now: Instant) -> Option<Prompt> {
        if !self.present || self.handled || now.duration_since(self.last_seen?) >= STALE {
            return None;
        }
        self.current
    }

    pub(crate) fn consumed(&mut self) {
        self.handled = true;
    }
}

impl AppState {
    pub(crate) fn snoozed(&self) -> bool {
        self.snoozed_until.is_some_and(|end| end > Instant::now())
    }

    pub(crate) fn detection_status(&self) -> &'static str {
        if !self.workbench.settings.meeting_detection.unwrap_or(true) { return "Detection off"; }
        if self.snoozed() { return "Suggestions snoozed for up to one hour"; }
        if self.work_locked() || self.stealth { return "Detection paused for privacy"; }
        if self.in_meeting() { return "Meeting already active"; }
        if self.busy { return "Waiting for the current operation"; }
        match self.calls.scan {
            Some(Scan::BrowserAudio(_)) if cfg!(target_os="macos") =>
                "Browser preview or hidden controls. Check Privacy & Security → Accessibility.",
            Some(Scan::BrowserAudio(_)) => "Browser audio detected. Waiting for a joined call with visible controls.",
            Some(Scan::Unavailable) => "Local call detection unavailable",
            Some(Scan::Quiet) => "No eligible call detected",
            Some(Scan::Call(_)) if self.calls.candidate.is_some() => "Confirming call",
            Some(Scan::Call(_)) if self.calls.handled => "Suggestion dismissed or already used",
            Some(Scan::Call(_)) if self.call_prompt().is_some() => "Call confirmed",
            _ => "Waiting for local call detection",
        }
    }

    fn detection_enabled(&self) -> bool {
        self.workbench.settings.meeting_detection.unwrap_or(true) && !self.work_locked() && !self.stealth && !self.snoozed()
    }

    fn in_meeting(&self) -> bool {
        self.session_open()
            || self.workbench.room.active().is_some()
            || self.workbench.agent.active().is_some()
            || self.workbench.agent.sending
    }

    pub(crate) fn call_prompt(&self) -> Option<Prompt> {
        if !self.detection_enabled() || self.in_meeting() || self.busy {
            return None;
        }
        self.calls.prompt(Instant::now())
    }
}

enum Source {
    Off,
    Native,
    Fixture(std::path::PathBuf),
}

impl Source {
    fn new() -> Self {
        // A sandboxed profile never observes activity on the actual computer.
        if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_some() {
            if std::env::var_os("COMMIT_BIRD_TEST_CALLS").is_some()
                && let Some(dir) = std::env::var_os("COMMIT_BIRD_AUTOMATION")
            {
                return Self::Fixture(std::path::PathBuf::from(dir).join("call.txt"));
            }
            return Self::Off;
        }
        if meeting::supported() { Self::Native } else { Self::Off }
    }

    fn scan(&self, excluded: u32) -> Scan {
        let scan = match self {
            Self::Native => meeting::scan_excluding(excluded),
            Self::Off => Scan::Unavailable,
            Self::Fixture(path) => match std::fs::read_to_string(path).unwrap_or_default().trim() {
                "teams" => Scan::Call(Client::Teams),
                "zoom" => Scan::Call(Client::Zoom),
                "browser-preview" => Scan::BrowserAudio(Client::Chrome),
                "browser" => Scan::Call(Client::Chrome),
                "error" => Scan::Unavailable,
                _ => Scan::Quiet,
            },
        };
        match scan {
            Scan::Call(c) | Scan::BrowserAudio(c) if excluded & c.bit() != 0 => Scan::Quiet,
            _ => scan,
        }
    }
}

#[derive(Default)]
pub(crate) struct Poller {
    next: Option<Instant>,
    pending: bool,
    generation: u64,
    enabled: bool,
    excluded: u32,
}

impl Store {
    pub(crate) fn snooze_detection(&mut self, snooze: bool, cx: &mut Context<Self>) {
        self.state.snoozed_until = snooze.then(|| Instant::now() + Duration::from_secs(3600));
        self.state.calls = Calls::default();
        self.poll_calls(true, cx);
        cx.notify();
    }

    /// Called by the existing main loop. Only one background query can be in
    /// flight, including over sleep, profile changes and preference changes.
    pub(crate) fn poll_calls(&mut self, wake: bool, cx: &mut Context<Self>) {
        static SOURCE: std::sync::OnceLock<Source> = std::sync::OnceLock::new();
        let source = SOURCE.get_or_init(Source::new);
        if matches!(source, Source::Off) {
            return;
        }
        let poll = &mut self.call_poller;
        let enabled = self.state.detection_enabled();
        let excluded = self.state.workbench.settings.meeting_exclusions.unwrap_or_default();
        if poll.enabled != enabled || poll.excluded != excluded || wake {
            poll.excluded = excluded;
            poll.generation = poll.generation.wrapping_add(1);
            poll.next = None;
            poll.enabled = enabled;
            self.state.calls = Calls::default();
            cx.notify();
        }
        if !enabled || poll.pending || poll.next.is_some_and(|at| at > Instant::now()) {
            return;
        }
        let generation = poll.generation;
        poll.pending = true;
        let job = cx.background_executor().spawn(async move { source.scan(excluded) });
        cx.spawn(async move |this, cx| {
            let scan = job.await;
            let _ = this.update(cx, |store, cx| {
                store.call_poller.pending = false;
                if store.call_poller.generation != generation || !store.state.detection_enabled()
                    || store.state.workbench.settings.meeting_exclusions.unwrap_or_default() != excluded {
                    return;
                }
                let now = Instant::now();
                let occupied = store.state.in_meeting();
                let calls = &mut store.state.calls;
                let old = (calls.scan, calls.candidate, calls.handled);
                let before = calls.prompt(now);
                let was_present = calls.present;
                calls.observe(scan, now, occupied);
                store.call_poller.next = Some(now + if calls.candidate.is_some() { CONFIRM } else { POLL });
                if old != (calls.scan, calls.candidate, calls.handled) || before != calls.prompt(now) || was_present != calls.present {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_preview_cannot_arm_a_card_or_contribute_to_confirmation() {
        let mut calls = Calls::default();
        let start = Instant::now();
        let at = |sec| start + Duration::from_secs(sec);
        let preview = Scan::BrowserAudio(Client::Chrome);
        let joined = Scan::Call(Client::Chrome);
        for t in (0..=120).step_by(4) {
            calls.observe(preview, at(t), false);
            assert!(calls.candidate.is_none() && calls.prompt(at(t)).is_none());
        }
        calls.observe(joined, at(124), false);
        calls.observe(preview, at(126), false);
        calls.observe(joined, at(130), false);
        assert!(calls.prompt(at(130)).is_none());
        calls.observe(joined, at(132), false);
        let prompt = calls.prompt(at(132)).unwrap();
        calls.observe(preview, at(136), false);
        assert!(calls.prompt(at(136)).is_none());
        calls.observe(joined, at(140), false);
        assert!(calls.prompt(at(140)).is_none());
        calls.observe(joined, at(142), false);
        assert_ne!(calls.prompt(at(142)).unwrap(), prompt);
    }

    #[test]
    fn hiding_the_browser_tab_keeps_a_dismissal_until_audio_ends() {
        let mut calls = Calls::default();
        let start = Instant::now();
        let at = |sec| start + Duration::from_secs(sec);
        let joined = Scan::Call(Client::Chrome);
        calls.observe(joined, at(0), false);
        calls.observe(joined, at(2), false);
        assert!(calls.prompt(at(2)).is_some());
        calls.consumed();
        for t in (6..=26).step_by(4) {
            calls.observe(Scan::BrowserAudio(Client::Chrome), at(t), false);
        }
        calls.observe(joined, at(30), false);
        calls.observe(joined, at(34), false);
        assert!(calls.prompt(at(34)).is_none());
        calls.observe(Scan::Quiet, at(38), false);
        calls.observe(joined, at(50), false);
        calls.observe(joined, at(52), false);
        assert!(calls.prompt(at(52)).is_some());
    }

    #[test]
    fn startup_confirms_an_existing_call_but_not_a_single_probe() {
        let mut calls = Calls::default();
        let now = Instant::now();
        let sample = Scan::Call(Client::Teams);
        calls.observe(sample, now, false);
        assert_eq!(calls.prompt(now), None);
        calls.observe(Scan::Quiet, now + CONFIRM, false);
        calls.observe(sample, now + POLL, false);
        assert_eq!(calls.prompt(now + POLL), None);
        let confirmed = now + POLL + CONFIRM;
        calls.observe(sample, confirmed, false);
        assert_eq!(calls.prompt(confirmed).unwrap().client, Client::Teams);
        assert!(calls.prompt(confirmed + STALE).is_none());
        calls.observe(Scan::Unavailable, confirmed + POLL, false);
        assert_eq!(calls.prompt(confirmed + POLL), None);
    }

    #[test]
    fn dismissal_survives_an_input_change_but_the_next_call_gets_a_new_prompt() {
        let mut calls = Calls::default();
        let now = Instant::now();
        let sample = Scan::Call(Client::Zoom);
        let at = |sec| now + Duration::from_secs(sec);
        calls.observe(sample, now, false);
        calls.observe(sample, at(2), false);
        let first = calls.prompt(at(2)).unwrap();
        calls.consumed();
        calls.observe(Scan::Quiet, at(6), false);
        calls.observe(sample, at(10), false);
        assert!(calls.prompt(at(10)).is_none());
        calls.observe(Scan::Quiet, at(22), false);
        calls.observe(sample, at(26), false);
        assert!(calls.prompt(at(26)).is_none());
        calls.observe(sample, at(28), false);
        assert_ne!(calls.prompt(at(28)).unwrap(), first);
    }

    #[test]
    fn changing_client_reconfirms_and_stale_actions_cannot_target_the_next_call() {
        let mut calls = Calls::default();
        let now = Instant::now();
        let sample = Scan::Call(Client::Chrome);
        calls.observe(sample, now, false);
        calls.observe(sample, now + CONFIRM, false);
        let original = calls.prompt(now + CONFIRM).unwrap();
        calls.consumed();
        calls.observe(Scan::Call(Client::Teams), now + POLL, false);
        assert_eq!(calls.prompt(now + POLL), None);
        calls.observe(Scan::Call(Client::Teams), now + POLL + CONFIRM, false);
        let next = calls.prompt(now + POLL + CONFIRM).unwrap();
        assert_ne!(next, original);
        assert_eq!(next.client, Client::Teams);
    }

    #[test]
    fn existing_session_consumes_the_hint_even_when_started_manually() {
        let mut calls = Calls::default();
        let now = Instant::now();
        let sample = Scan::Call(Client::Slack);
        calls.observe(sample, now, true);
        calls.observe(sample, now + CONFIRM, true);
        calls.observe(sample, now + POLL + CONFIRM, false);
        assert_eq!(calls.prompt(now + POLL + CONFIRM), None);
    }

    #[test]
    fn snooze_suppresses_suggestions_until_expiry_and_explains_status() {
        let mut s = crate::shots::base_state();
        let now = Instant::now();
        s.snoozed_until = Some(now + Duration::from_secs(3600));
        assert!(!s.detection_enabled());
        assert!(s.detection_status().contains("snoozed"));
        s.snoozed_until = Some(now);
        assert!(s.detection_enabled());
        s.calls.observe(Scan::BrowserAudio(Client::Chrome), now, false);
        assert!(s.detection_status().contains("Browser"));
        s.calls.observe(Scan::Unavailable, now, false);
        assert!(s.detection_status().contains("unavailable"));
        s.calls.observe(Scan::Call(Client::Teams), now, false);
        assert_eq!(s.detection_status(),"Confirming call");
        s.calls.observe(Scan::Call(Client::Teams), now + CONFIRM, false);
        s.calls.consumed();
        assert!(s.detection_status().contains("dismissed"));
    }

    #[test]
    fn hidden_locked_paused_and_disabled_states_do_not_offer_to_record() {
        let now = Instant::now();
        let mut s = crate::shots::base_state();
        s.calls.observe(Scan::Call(Client::Teams), now - CONFIRM, false);
        s.calls.observe(Scan::Call(Client::Teams), now, false);
        assert!(s.call_prompt().is_some());
        s.stealth = true;
        assert!(s.call_prompt().is_none());
        s.stealth = false;
        s.session_started_at = Some(now);
        assert!(s.call_prompt().is_none());
        s.session_started_at = None;
        s.access = crate::access::Gate::Checking;
        assert!(s.call_prompt().is_none());
        s.access = crate::access::Gate::Ready;
        s.workbench.settings.meeting_detection = Some(false);
        assert!(s.call_prompt().is_none());
        s.workbench.settings.meeting_detection = Some(true);
        assert!(s.call_prompt().is_some());
    }
}
