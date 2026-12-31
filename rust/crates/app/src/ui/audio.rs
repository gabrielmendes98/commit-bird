//! Audio setup and monitoring share one source of truth per device. The view
//! schedules redraws for status changes. Only the tiny meters animate per frame.
mod check;
mod screen;

use commit_bird_core::{
    AudioSource, CaptureDevice,
    CaptureDevice::{Microphone, System},
};
use commit_bird_platform::audio::{self, Devices, Endpoint, InputMeter, Inventory, Reading, Selection};
use gpui_kit::*;
use std::time::Duration;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::ui::{home::Waveform, kit, workspace::WorkspaceView};
pub(super) use screen::{check_wave, header, launchers, live_panel, prep, quick, repair};

const KINDS: [CaptureDevice; 2] = [Microphone, System];
pub(super) const DEFAULT_DEVICE: &str = if cfg!(target_os = "macos") { "System default" } else { "Windows default" };

#[derive(Clone, Default)]
pub(super) struct Inputs {
    levels: Devices<Option<InputMeter>>,
    names: Devices<Option<String>>,
    routes: Selection,
    failed: Devices<bool>,
}

impl Inputs {
    pub(super) fn from_capture(c: &audio::CaptureHandle) -> Self {
        let mut inputs = Self::default();
        inputs.add(c);
        inputs
    }

    fn add(&mut self, c: &audio::CaptureHandle) {
        for info in c.devices() {
            self.routes.set(info.device, info.endpoint_id.as_ref().map(|id| Endpoint {
                id: id.clone(), name: info.name.clone()
            }));
            self.names.set(info.device, Some(info.name.clone()));
            self.levels.set(info.device, c.input(info.device));
        }
    }

    fn read(&self, kind: CaptureDevice) -> Option<Reading> {
        if *self.failed.get(kind) {
            return Some(Reading { disconnected: true, ..Default::default() });
        }
        self.levels.get(kind).as_ref().map(InputMeter::read)
    }

    pub(super) fn levels(&self) -> (f32, Option<f32>) {
        let mic = self.read(Microphone).map(|r| r.level);
        let system = self.read(System).map(|r| r.level);
        (mic.or(system).unwrap_or_default(), mic.and(system))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    Closed,
    Quick,
    Prep,
    Monitor,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Idle,
    Checking,
    Detected,
    Quiet,
    Silent,
    Offline,
    Stalled,
}

impl Status {
    fn from(r: Reading, live: bool, finished: bool) -> Self {
        if r.disconnected {
            Self::Offline
        } else if r.stalled {
            Self::Stalled
        } else if finished {
            if r.heard { Self::Detected } else { Self::Silent }
        } else if r.receiving {
            Self::Detected
        } else if r.heard {
            Self::Quiet
        } else if r.age >= Duration::from_secs(if live { 12 } else { 2 }) {
            Self::Silent
        } else {
            Self::Checking
        }
    }

    fn issue(self) -> bool {
        matches!(self, Self::Silent | Self::Offline | Self::Stalled)
    }
}

#[derive(Default)]
pub(super) struct Readiness {
    pub(super) to_tray: bool,
    pub panel: Panel,
    inventory: Inventory,
    scanning: bool,
    generation: u64,
    removed: Devices<bool>,
    inventory_changed: bool,
    scan_error: String,
    pub error: String,
    inputs: Inputs,
    statuses: Devices<Status>,
    dismissed: Option<(CaptureDevice, Status)>,
    source: Option<AudioSource>,
    live: bool,
    onboard: bool,
    test: Option<check::Test>,
    task: Option<Task<()>>,
    pub(super) preview: Option<Entity<Waveform>>,
    traces: Devices<Option<Entity<Waveform>>>,
}

impl Readiness {
    pub fn testing(&self) -> bool {
        self.test.is_some()
    }

    fn issue(&self) -> Option<(CaptureDevice, Status)> {
        // A device going offline takes priority over silence on another one.
        KINDS
            .into_iter()
            .filter_map(|k| {
                let status = *self.statuses.get(k);
                status.issue().then_some((k, status))
            })
            .max_by_key(|(_, s)| match s {
                Status::Offline => 3,
                Status::Stalled => 2,
                _ => 1,
            })
    }

    fn observe_devices(&mut self, list: Inventory) -> bool {
        let changed = self.inventory != list;
        for kind in KINDS {
            if let Some(original) = self.inputs.routes.get(kind) {
                let available = list.available.get(kind).iter().any(|d| d.id == original.id);
                if !available {
                    self.removed.set(kind, true);
                } else if *self.removed.get(kind) && self.dismissed.is_some_and(|(k,_)| k == kind)
                    && self.returned(kind).is_none() {
                    self.dismissed = None;
                }
            }
        }
        self.inventory_changed |= changed && self.live && self.inventory != Inventory::default();
        self.inventory = list;
        changed
    }

    fn returned(&self, kind: CaptureDevice) -> Option<&Endpoint> {
        if !*self.removed.get(kind) || !self.scan_error.is_empty() { return None; }
        let original = self.inputs.routes.get(kind).as_ref()?;
        self.inventory.available.get(kind).iter().find(|d| d.id == original.id)
    }

    pub fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scanning = false;
        self.removed = Devices::default();
        self.inventory_changed = false;
        self.scan_error.clear();
        self.test = None;
        self.task = None;
        self.preview = None;
        self.traces = Devices::default();
        self.inputs = Inputs::default();
        self.statuses = Devices::default();
        self.source = None;
        self.error.clear();
        self.dismissed = None;
        self.onboard = false;
    }

    fn attach(&mut self, inputs: Inputs, store: &Entity<Store>, cx: &mut Context<WorkspaceView>) {
        self.preview = Some(cx.new(|_| Waveform::preview(store.clone(), inputs.clone())));
        for kind in KINDS {
            let trace = inputs.levels.get(kind).clone().map(|meter| cx.new(|_| Waveform::trace(store.clone(), meter)));
            self.traces.set(kind, trace);
        }
        self.inputs = inputs;
    }

    fn refresh(&mut self, finished: bool) -> bool {
        let mut next = Devices::default();
        for kind in KINDS {
            if let Some(r) = self.inputs.read(kind) {
                next.set(kind, Status::from(r, self.live, finished));
            }
        }
        if next == self.statuses {
            return false;
        }
        self.statuses = next;
        if self.dismissed != self.issue() {
            self.dismissed = None;
        }
        true
    }

    pub fn heard(&self) -> bool {
        self.source.is_some_and(|source| {
            KINDS
                .into_iter()
                .filter(|&k| audio::enabled(source, k))
                .all(|k| self.inputs.read(k).is_some_and(|r| r.heard && !self.statuses.get(k).issue() && !r.disconnected))
        })
    }

    pub fn setup_hint(&self, source: AudioSource) -> String {
        if !self.error.is_empty() {
            return self.error.clone();
        }
        if self.source.is_none() {
            return "12-second local test. Nothing is saved or sent.".into();
        }
        let label = |kind| match *self.statuses.get(kind) {
            Status::Detected | Status::Quiet => "detected",
            Status::Silent => "no sound",
            Status::Offline => "disconnected",
            Status::Stalled => "no frames",
            _ => "checking…",
        };
        match source {
            AudioSource::Both => format!("Mic {}   ·   System audio {}", label(Microphone), label(System)),
            AudioSource::Microphone => format!("Microphone {}", label(Microphone)),
            AudioSource::System => format!("System audio {}", label(System)),
        }
    }

    pub fn finish(&mut self) {
        self.test = None;
        self.task = None;
        self.refresh(true);
        self.preview = None;
        self.traces = Devices::default();
    }
}

/// Device names and static levels for the offline --shot workspace only.
pub(crate) fn open_for_still(v: &mut WorkspaceView, id: &str, cx: &mut Context<WorkspaceView>) {
    let a = &mut v.audio;
    a.live = v.store.read(cx).state.listening;
    a.panel = match id {
        "AUDIO-QUICK" => Panel::Quick,
        "AUDIO-PREP" => Panel::Prep,
        "AUDIO-REPAIR" => Panel::Monitor,
        _ => Panel::Closed,
    };
    a.source = Some(AudioSource::Both);
    a.inputs.names.microphone = Some("HyperX Cloud II Wireless".into());
    a.inputs.names.system = Some("Odyssey G30B".into());
    a.statuses.microphone = if id == "AUDIO-REPAIR" { Status::Offline } else { Status::Silent };
    a.statuses.system = Status::Detected;
    a.preview = Some(cx.new(|_| Waveform::still(v.store.clone(), false)));
    a.traces.system = Some(cx.new(|_| Waveform::still(v.store.clone(), true)));
}

/// Enumeration is independent of capture and never opens a device.
fn scan(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    if v.audio.scanning {
        return;
    }
    v.audio.scanning = true;
    let generation = v.audio.generation;
    let scan = cx.background_executor().spawn(async { audio::inventory() });
    cx.spawn(async move |this, cx| {
        let result = scan.await;
        let _ = this.update(cx, |v, cx| {
            if v.audio.generation != generation { return; }
            v.audio.scanning = false;
            match result {
                Ok(list) => {
                    if !v.audio.observe_devices(list) && v.audio.scan_error.is_empty() && v.audio.panel == Panel::Closed { return; }
                    v.audio.scan_error.clear();
                }
                Err(_) => v.audio.scan_error = "Could not refresh audio devices. Try again.".into(),
            }
            cx.notify();
        });
    })
    .detach();
}

fn monitor(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let store = v.store.read(cx);
    let Some(c) = store.services.as_ref().and_then(|s| s.capture.as_ref()) else { return };
    let inputs = Inputs::from_capture(c);
    v.audio.stop();
    v.audio.live = true;
    v.audio.source = Some(store.state.audio_source());
    v.audio.attach(inputs, &v.store, cx);
    v.audio.refresh(false);
    let native = !audio::synthetic_inputs();
    if native { scan(v, cx); }
    v.audio.task = Some(cx.spawn(async move |this, cx| {
        let mut ticks = 0;
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if this
                .update(cx, |v, cx| {
                    ticks += 1;
                    let changed = v.audio.refresh(false);
                    let issue = v.audio.issue().is_some();
                    if native && (ticks >= if issue { 8 } else { 20 } || changed && issue) {
                        scan(v, cx);
                        ticks = 0;
                    }
                    if changed { cx.notify(); }
                })
                .is_err()
            {
                break;
            }
        }
    }));
}

/// Escape, navigation, a hotkey starting a real meeting and pause all release a
/// local check. An open session keeps its device choices through a pause.
pub(super) fn follow(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let s = &v.store.read(cx).state;
    let live = s.listening;
    let away = s.page != Page::Meeting || s.stealth || s.workbench.room.active().is_some() || s.workbench.agent.run.is_some();
    let leaving_check = v.audio.panel == Panel::Quick && s.chat_active;
    let changed = v.audio.source.is_some_and(|source| s.audio_source() != source);
    if v.audio.live != live {
        let move_to_tray = live && v.audio.to_tray;
        v.audio.to_tray = false;
        v.audio.panel = Panel::Closed;
        v.audio.stop();
        v.audio.live = live;
        if live {
            monitor(v, cx);
            if move_to_tray {
                cx.defer(|cx| {
                    if cx.try_global::<crate::windows::AppWindows>().is_some_and(|w| w.store.read(cx).state.listening) {
                        crate::tray::background(cx);
                    }
                });
            }
        }
    } else if away || leaving_check || (v.audio.onboard && !v.onboarding.showing(s)) || (!live && !v.audio.onboard && changed) {
        if !live {
            v.audio.stop();
        }
        if away || leaving_check {
            v.audio.panel = Panel::Closed;
        }
    }
}

pub(super) fn test(v: &mut WorkspaceView, source: AudioSource, onboard: bool, cx: &mut Context<WorkspaceView>) {
    let store = v.store.read(cx);
    if store.state.listening
        || store.state.page != Page::Meeting
        || store.state.stealth
        || store.state.workbench.room.active().is_some()
        || store.state.workbench.agent.run.is_some()
    {
        return;
    }
    let selection = if onboard { Selection::default() } else { store.audio_devices.clone() };
    v.audio.stop();
    v.audio.onboard = onboard;
    let (check, updates) = match check::launch(source, selection) {
        Ok(pair) => pair,
        Err(e) => {
            v.audio.error = e;
            return;
        }
    };
    v.audio.source = Some(check.source);
    v.audio.test = Some(check);
    v.audio.task = Some(cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(90)).await;
            let running = this.update(cx, |v, cx| {
                match updates.try_recv() {
                    Ok(check::Update::Opened(inputs, error)) => {
                        v.audio.error = error.unwrap_or_default();
                        v.audio.attach(inputs, &v.store, cx);
                        cx.notify();
                    }
                    Ok(check::Update::Finished(result)) => {
                        v.audio.test = None;
                        v.audio.refresh(true);
                        v.audio.preview = None;
                        v.audio.traces = Devices::default();
                        if let Err(e) = result {
                            v.audio.error = e;
                        }
                        cx.notify();
                        return false;
                    }
                    Err(async_channel::TryRecvError::Closed) => {
                        v.audio.test = None;
                        v.audio.traces = Devices::default();
                        v.audio.preview = None;
                        v.audio.error = "The audio check stopped unexpectedly.".into();
                        cx.notify();
                        return false;
                    }
                    _ => {}
                }
                if v.audio.refresh(false) {
                    cx.notify();
                }
                true
            });
            if !matches!(running, Ok(true)) {
                return;
            }
        }
    }));
}

#[derive(Clone)]
enum Event {
    Open(Panel),
    Close,
    Hide,
    Test,
    Scan,
    Source(AudioSource),
    Device(CaptureDevice, Option<Endpoint>),
    Retry(CaptureDevice, u64),
    Start,
}

pub(super) fn open_devices(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let live = v.store.read(cx).state.listening;
    change(v, Event::Open(if live { Panel::Monitor } else { Panel::Prep }), cx);
    cx.notify();
}

fn change(v: &mut WorkspaceView, event: Event, cx: &mut Context<WorkspaceView>) {
    let store = v.store.read(cx);
    let mut source = store.state.audio_source();
    let mut devices = store.audio_devices.clone();
    let live = store.state.listening;
    let mut retry = None;
    match event {
        Event::Open(panel) => {
            v.audio.panel = panel;
            scan(v, cx);
            return;
        }
        Event::Close => {
            if !live {
                v.audio.stop();
            }
            v.audio.panel = Panel::Closed;
            return;
        }
        Event::Hide => {
            v.audio.dismissed = v.audio.issue();
            return;
        }
        Event::Scan => {
            scan(v, cx);
            return;
        }
        Event::Test => {
            if live {
                return;
            }
            if v.audio.testing() {
                v.audio.finish();
            } else {
                test(v, source, false, cx);
            }
            return;
        }
        Event::Source(s) => source = s,
        Event::Device(kind, choice) => {
            devices.set(kind, choice);
            retry = Some(kind);
        }
        Event::Retry(kind, generation) => {
            if generation != v.audio.generation { return; }
            if !live || !v.audio.live || !audio::enabled(source, kind)
                || !v.audio.statuses.get(kind).issue() || store.device_action().is_none() { return; }
            // A default may have changed during the interruption. Reopen the
            // original endpoint. Choosing a different device is a separate action.
            if let Some(endpoint) = v.audio.returned(kind).or(v.audio.inputs.routes.get(kind).as_ref()) {
                devices.set(kind, Some(endpoint.clone()));
            }
            retry = Some(kind);
        }
        Event::Start => {
            if !live {
                v.audio.stop();
                v.audio.panel = Panel::Closed;
                Store::dispatch(&v.store, Action::Capture, cx);
            }
            return;
        }
    }
    if !live {
        v.audio.stop();
    }
    let result = v.store.update(cx, |store, cx| store.route_audio(source, devices, retry, cx));
    match result {
        Err(e) => v.audio.error = e,
        Ok(()) if live => monitor(v, cx),
        Ok(()) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn only_the_original_endpoint_is_a_reconnect_even_after_default_changes() {
        let headset = Endpoint { id: "usb-A".into(), name: "Headset".into() };
        let other = Endpoint { id: "usb-B".into(), name: "Headset".into() };
        let mut a = Readiness { live: true, ..Default::default() };
        a.inputs.routes.microphone = Some(headset.clone());
        let mut list = Inventory::default();
        list.defaults.microphone = Some(headset.clone());
        list.available.microphone.push(headset.clone());
        a.observe_devices(list.clone());
        list.defaults.microphone = Some(other.clone());
        list.available.microphone.push(other.clone());
        a.observe_devices(list.clone());
        assert!(a.inventory_changed && a.returned(Microphone).is_none());
        list.available.microphone.remove(0);
        a.observe_devices(list.clone());
        a.dismissed = Some((Microphone,Status::Offline));
        assert!(!a.observe_devices(list.clone()));
        assert!(a.returned(Microphone).is_none());
        list.available.microphone.push(headset.clone());
        a.observe_devices(list);
        assert_eq!(a.returned(Microphone),Some(&headset));
        assert_eq!(a.inventory.defaults.microphone,Some(other));
        assert!(a.dismissed.is_none());
        let before = a.generation;
        a.stop();
        assert_ne!(before,a.generation);
        assert!(a.returned(Microphone).is_none());
    }

    #[test]
    fn quiet_pauses_do_not_warn_but_failed_endpoints_do() {
        let mut r = Reading { age: Duration::from_secs(2), ..Default::default() };
        assert_eq!(Status::from(r, false, false), Status::Silent);
        assert_eq!(Status::from(r, true, false), Status::Checking);
        r.age = Duration::from_secs(12);
        assert_eq!(Status::from(r, true, false), Status::Silent);
        r.receiving = true;
        r.heard = true;
        assert_eq!(Status::from(r, true, false), Status::Detected);
        r.receiving = false;
        r.age = Duration::from_secs(120);
        assert_eq!(Status::from(r, true, false), Status::Quiet);
        assert_eq!(Status::from(r, false, true), Status::Detected);
        r.stalled = true;
        assert_eq!(Status::from(r, true, false), Status::Stalled);
        r.disconnected = true;
        assert_eq!(Status::from(r, true, false), Status::Offline);
    }

    #[test]
    fn losing_a_stream_takes_priority_over_silence() {
        let mut a = Readiness::default();
        assert_eq!(a.issue(), None);
        a.statuses.system = Status::Silent;
        a.statuses.microphone = Status::Quiet;
        assert_eq!(a.issue(), Some((System, Status::Silent)));
        a.statuses.microphone = Status::Offline;
        assert_eq!(a.issue(), Some((Microphone, Status::Offline)));
        a.stop();
        assert_eq!(a.issue(), None);
    }
}

pub(super) fn escape(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) -> bool {
    if v.audio.panel == Panel::Closed {
        return false;
    }
    change(v, Event::Close, cx);
    cx.notify();
    true
}

fn act(cx: &Context<WorkspaceView>, event: Event) -> kit::Click {
    let view = cx.entity().downgrade();
    Box::new(move |_, _, cx| {
        let _ = view.update(cx, |v, cx| {
            if matches!(event, Event::Open(Panel::Quick | Panel::Prep)) && v.store.read(cx).state.page == Page::Settings {
                if v.has_unsaved_edits(Some(Page::Meeting), cx) { return; }
                Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
                if v.store.read(cx).state.page != Page::Meeting { return; }
            }
            change(v, event.clone(), cx);
            cx.notify();
        });
    })
}
