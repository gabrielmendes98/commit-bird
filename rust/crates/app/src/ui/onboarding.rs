//! First run lives in the workspace, outside the actual conversation.
//! Only an explicit audio test can open devices. The sample has no Store actions.
mod screen;
mod sample;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use commit_bird_core::AudioSource;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use crate::controller::{Action, Store, StoreEvent};
use crate::model::{AppState, Page};
use crate::ui::{fields, kit, shell, workspace::WorkspaceView};
pub(super) use screen::{render, resume, permissions};

pub(crate) fn open_for_still(v: &mut WorkspaceView, id: &str) {
    let o = &mut v.onboarding;
    o.codex = Some(true);
    o.assistant = Some(true);
    o.view = match id {
        "ONBOARD-SAMPLE" => Sample,
        "ONBOARD-RECAP" => { o.recap = true; Sample },
        "ONBOARD-ASSISTANT" => Guided(Assistant),
        "ONBOARD-SPEECH" => Guided(Transcription),
        "ONBOARD-AUDIO" => Guided(Audio),
        "ONBOARD-CHECKLIST" => List,
        _ => return,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step { Assistant, Transcription, Audio, Finish }
use Step::*;
const STEPS: [Step; 3] = [Assistant, Transcription, Audio];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View { Sample, Guided(Step), List, Edit(Step), Later, Off }
use self::View::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Position { #[default] Checklist, Deferred, Finished }

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Progress {
    position: Position,
    // The source that was explicitly selected. Device levels never go to disk.
    audio: Option<String>,
}

fn assistant_ready(state: &AppState, codex: Option<bool>) -> bool {
    match state.setting("AGENT_PROVIDER").as_str() {
        "codex" => codex == Some(true),
        "openai" | "cursor" => state.agent_ready,
        _ => false,
    }
}

fn initial(dir: &Path, state: &AppState) -> (View, Progress) {
    if let Ok(bytes) = std::fs::read(dir.join("onboarding.json"))
        && let Ok(p) = serde_json::from_slice::<Progress>(&bytes) {
        let view = match p.position {
            Position::Checklist => List,
            Position::Deferred => Later,
            Position::Finished => Off,
        };
        return (view, p);
    }
    // Leave existing installs and deployments configured through the environment alone.
    let new = !dir.join("settings.json").exists() && !dir.join("settings.rust.json").exists() && !state.agent_ready && !state.has_stt_key
        && !state.has_agent_key && !commit_bird_core::history::MeetingHistory::new(dir.join("meetings")).has_records();
    (if new { Sample } else { Off }, Progress::default())
}

pub(super) struct Onboarding {
    view: View,
    from_sample: Option<View>,
    path: Option<PathBuf>,
    progress: Progress,
    answer: bool,
    recap: bool,
    codex: Option<bool>,
    detect_after_access: bool,
    assistant: Option<bool>, // true for Codex
    included: bool,
    groq: bool,
    on_device: bool,
    source: AudioSource,
    key: KeyEntry,
    error: String,
}

impl Onboarding {
    pub(super) fn new(store: &Entity<Store>, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Self {
        let path = store.read(cx).services.as_ref().map(|s| s.data_dir.clone());
        let (view, progress) = path.as_ref().map_or((Off, Progress::default()), |dir| initial(dir, state));
        let mut o = Self {
            detect_after_access: matches!(view, Sample | List),
            view, progress, path, from_sample: None, answer: false, recap: false, codex: None,
            assistant: None, included:false, groq: false, on_device: false, source: AudioSource::System, key: key_field(window, cx),
            error: String::new(),
        };
        o.sync(state);
        if !state.access.locked() { o.access_ready(cx); }
        o
    }

    pub(super) fn access_ready(&mut self, cx: &mut Context<WorkspaceView>) {
        if std::mem::take(&mut self.detect_after_access) { detect(cx); }
    }

    fn sync(&mut self, state: &AppState) {
        self.assistant = state.agent_ready.then(|| state.setting("AGENT_PROVIDER") == "codex");
        self.included = state.setting("STT_PROVIDER") == "included";
        self.on_device = state.local_transcription();
        self.groq = state.setting("STT_PROVIDER") == "groq";
        self.source = if crate::readiness::mic_supported() { state.audio_source() } else { AudioSource::System };
    }

    pub(super) fn showing(&self, state: &AppState) -> bool {
        !matches!(self.view, Off | Later) && state.page == Page::Meeting && !state.session_open()
            && !state.stealth && !state.chat_active && state.conversation.is_empty()
            && state.workbench.room.active().is_none() && state.workbench.agent.run.is_none()
    }

    pub(super) fn paused(&self) -> bool { self.view == Later }

    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<WorkspaceView>) {
        if matches!(self.view, Guided(_) | Sample | Edit(_)) {
            self.view = List;
            self.key = key_field(window, cx);
            self.from_sample = None;
            self.error.clear();
        }
    }

    fn remember(&mut self, position: Position) -> Result<(), String> {
        self.progress.position = position;
        if let Some(path) = &self.path {
            commit_bird_core::history::write_private_json(&path.join("onboarding.json"), &self.progress)?;
        }
        Ok(())
    }

    fn codex_selected(&self) -> bool { self.assistant.unwrap_or(self.codex != Some(false)) }

    fn ready(&self, state: &AppState, step: Step) -> bool {
        match step {
            Assistant => assistant_ready(state, self.codex),
            Transcription => state.transcription_ready(),
            Audio => self.progress.audio.as_deref() == Some(state.setting("AUDIO_SOURCE").as_str()),
            Finish => STEPS.iter().all(|s| (*s == Assistant && state.setting("STT_PROVIDER") == "included" && state.account.signed_in) || self.ready(state, *s)),
        }
    }

    fn kept_key(&self, s: &AppState, step: Step) -> bool {
        match step {
            Assistant => s.has_agent_key && s.setting("AGENT_PROVIDER") == "openai",
            Transcription => !self.included && s.setting("STT_PROVIDER") != "included" && !self.on_device && !s.local_transcription() && self.ready(s, step) && (s.setting("STT_PROVIDER") == "groq") == self.groq,
            _ => false,
        }
    }

    fn settings(&self, s: &AppState, step: Step, key: String) -> Result<commit_bird_core::Env, String> {
        let mut values = s.settings.clone();
        let mut need_key = |name: &str| -> Result<(), String> {
            if !key.trim().is_empty() {
                values.insert(name.into(), key.trim().into());
            } else if !self.kept_key(s, step) {
                return Err("Enter an API key for the selected provider.".into());
            }
            Ok(())
        };
        match step {
            Assistant => {
                let codex = self.codex_selected();
                if codex && self.codex != Some(true) {
                    return Err("Install Codex and sign in, then choose Check again or use OpenAI API.".into());
                }
                if !codex { need_key("AGENT_API_KEY")?; }
                let provider = if codex { "codex" } else { "openai" };
                if s.setting("AGENT_PROVIDER") != provider {
                    let model = if codex { commit_bird_core::config::CODEX_DEFAULT_MODEL }
                        else { commit_bird_core::settings::setting_default("AGENT_MODEL").unwrap() };
                    values.insert("AGENT_MODEL".into(), model.into());
                }
                values.insert("AGENT_PROVIDER".into(), provider.into());
            }
            Transcription if self.included => {
                if !s.account.signed_in {return Err("Sign in to Commit Bird first.".into())}
                values.insert("STT_PROVIDER".into(),"included".into());
            }
            Transcription if self.on_device && !s.speech.can_start() => return Err(s.speech.hint().into()),
            Transcription if self.on_device => {
                values.insert("STT_PROVIDER".into(), "macos".into());
            }
            Transcription => {
                need_key("STT_PROVIDER_API_KEY")?;
                values.insert("STT_PROVIDER".into(), if self.groq { "groq" } else { "openai" }.into());
            }
            Audio => { values.insert("AUDIO_SOURCE".into(), self.source.as_str().into()); }
            Finish => return Err("Setup is already complete.".into()),
        }
        commit_bird_core::settings::validate_settings(&serde_json::json!(values))
    }
}

struct KeyEntry {
    input: Entity<InputState>,
    _subscription: Subscription,
}

fn key_field(window: &mut Window, cx: &mut Context<WorkspaceView>) -> KeyEntry {
    use gpui_kit::component::input::InputEvent;
    let input = fields::new_input("", "Enter your API key", true, window, cx);
    let subscription = cx.subscribe_in(&input, window, |v, _, event: &InputEvent, window, cx| {
        match event {
            InputEvent::Change => v.onboarding.error.clear(),
            InputEvent::PressEnter { .. } if matches!(v.onboarding.view, Guided(Assistant | Transcription) | Edit(Assistant | Transcription)) => {
                if let Err(error) = change(v, Event::Next, window, cx) { v.onboarding.error = error; }
            }
            _ => {}
        }
        cx.notify();
    });
    KeyEntry { input, _subscription: subscription }
}

fn detect(cx: &mut Context<WorkspaceView>) {
    let scan = cx.background_executor().spawn(async { commit_bird_term::find_cli(commit_bird_term::Cli::Codex).is_some() });
    cx.spawn(async move |this, cx| {
        let found = scan.await;
        let _ = this.update(cx, |view, cx| {
            view.onboarding.codex = Some(found);
            cx.notify();
        });
    }).detach();
}

#[derive(Clone, Copy)]
enum Event {
    Included, Manage(crate::account::Command), SkipAssistant,
    Start, TrySample, Recap, Ask(bool), Later, Overview, Edit(Step), Next, Back,
    ChooseCodex(bool), ChooseGroq(bool), OnDevice, Source(AudioSource), Test, Detect, Finish,
}

fn act(cx: &Context<WorkspaceView>, event: Event) -> kit::Click {
    let view = cx.entity();
    Box::new(move |_, window, cx| view.update(cx, |v, cx| {
        if v.store.read(cx).state.access.locked() { return; }
        v.onboarding.error.clear();
        if let Err(error) = change(v, event, window, cx) { v.onboarding.error = error; }
        cx.notify();
    }))
}

fn change(v: &mut WorkspaceView, event: Event, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Result<(), String> {
    if matches!(event, Event::Next | Event::Overview) && v.settings_changed(&v.store.read(cx).state, cx) {
        return Err("Save or reset your changes in Settings first.".into());
    }
    match event {
        Event::Source(source) if source == v.onboarding.source => return Ok(()),
        Event::Manage(cmd) => {Store::dispatch(&v.store,Action::Account(cmd),cx);return Ok(())}
        Event::ChooseGroq(groq) if !v.onboarding.included && !v.onboarding.on_device && groq == v.onboarding.groq => return Ok(()),
        Event::ChooseCodex(codex) if codex == v.onboarding.codex_selected() => {
            v.onboarding.assistant = Some(codex);
            return Ok(());
        }
        _ => {}
    }
    if matches!(event, Event::Test) {
        if !v.onboarding.showing(&v.store.read(cx).state) { return Ok(()); }
        if v.audio.testing() { v.audio.finish(); }
        else { crate::ui::audio::test(v, v.onboarding.source, true, cx); }
        return Ok(());
    }
    v.audio.stop();
    let o = &mut v.onboarding;
    match event {
        Event::Ask(owners) => { o.answer = owners; return Ok(()); }
        Event::Recap => { o.recap = !o.recap; return Ok(()); }
        Event::TrySample => {
            o.from_sample = Some(o.view);
            o.recap = false;
            o.view = Sample;
            return Ok(());
        }
        Event::Start => {
            if let Some(view) = o.from_sample.take() { o.view = view; return Ok(()); }
            o.remember(Position::Checklist)?;
            o.view = Guided(Assistant);
        }
        Event::Overview => {
            o.remember(Position::Checklist)?;
            o.sync(&v.store.read(cx).state);
            o.view = List;
            detect(cx);
            if v.store.read(cx).state.page != Page::Meeting {
                Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
            }
        }
        Event::Later => {
            let skip = o.view != List;
            o.remember(if skip { Position::Checklist } else { Position::Deferred })?;
            o.view = if skip { List } else { Later };
        }
        Event::Edit(step) => {
            o.sync(&v.store.read(cx).state);
            o.view = Edit(step);
        }
        Event::Back => {
            o.sync(&v.store.read(cx).state);
            o.view = match o.view {
                Guided(Transcription) => Guided(Assistant),
                Guided(Audio) => Guided(Transcription),
                Guided(Finish) => Guided(Audio),
                _ => List,
            };
        }
        Event::ChooseCodex(codex) => { o.assistant = Some(codex); }
        Event::Manage(_) => unreachable!(),
        Event::SkipAssistant => { o.view=Guided(Transcription); }
        Event::Included => { o.included=true; o.on_device=false; }
        Event::ChooseGroq(groq) => { o.included=false; o.on_device = false; o.groq = groq; }
        Event::OnDevice => { o.included=false; o.on_device = true; }
        Event::Source(source) => { o.source = source; }
        Event::Test => return Ok(()),
        Event::Detect => { o.codex = None; detect(cx); return Ok(()); }
        Event::Finish => {
            if !o.ready(&v.store.read(cx).state, Finish) { return Err("Review your setup before continuing.".into()); }
            o.remember(Position::Finished)?;
            o.view = Off;
        }
        Event::Next => {
            let (Guided(step) | Edit(step)) = o.view else { return Ok(()) };
            let s = &v.store.read(cx).state;
            if s.busy || !o.showing(s) { return Err("Wait for the current action to finish.".into()); }
            let values = o.settings(s, step, fields::input_value(&o.key.input, cx))?;
            v.store.update(cx, |store, cx| {
                let svc = store.services.as_mut().ok_or("Settings are unavailable in this preview.")?;
                if !svc.startup_error.is_empty() { return Err(svc.startup_error.clone()); }
                // The existing settings store sends secrets to the OS keyring.
                // The rest of the app settings, including hotkeys, stay unchanged.
                svc.settings.save(&values, &mut svc.env)?;
                if step == Assistant { svc.reset_provider(); }
                if step == Audio { store.state.meeting_audio = None; }
                store.state.listen_problem.clear();
                store.refresh_from_services();
                cx.emit(StoreEvent::SettingsSaved { retry_appearance: None });
                cx.notify();
                Ok::<_, String>(())
            })?;
            if step == Audio { o.progress.audio = Some(o.source.as_str().to_owned()); }
            o.remember(Position::Checklist)?;
            o.view = match o.view {
                Guided(Assistant) => Guided(Transcription),
                Guided(Transcription) => Guided(Audio),
                Guided(Audio) if !o.ready(&v.store.read(cx).state, Finish) => List,
                Guided(Audio) => Guided(Finish),
                _ => List,
            };
        }
    }
    o.key = key_field(window, cx);
    window.focus(&v.focus, cx);
    Ok(())
}
