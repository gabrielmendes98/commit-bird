//! The Meeting page starts with Commit Bird and the audio source. Once a question or
//! answer arrives the conversation takes its place, keeping the composer below.
use commit_bird_core::AudioSource;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::open_selected_mode;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::audio::{self, Panel};
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// The field of the composer: one line that grows up to eight.
pub fn new_question(window: &mut Window, cx: &mut App) -> Entity<TextareaState> {
    cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).placeholder("Ask anything about your screen or conversation…"))
}

/// Sends the question. It leaves the field when the app took it, and is a message from then on.
pub fn ask(v: &mut WorkspaceView, question: String, screen: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let busy = v.store.read(cx).state.busy;
    Store::dispatch(&v.store, Action::Chat { question: question.clone(), screen, smart: false }, cx);
    if busy || !v.store.read(cx).state.chat_active {
        return;
    }
    v.page_state.split_transcript = false;
    v.page_state.conversation.update(cx, |chat, cx| {
        chat.asked = Some(question);
        chat.to_the_end(cx);
    });
    v.question.update(cx, |field, cx| field.set_value("", window, cx));
    cx.notify();
}

/// The answer is there, or there will be none: then the question is in the field again, above
/// what was written meanwhile.
pub fn answered(v: &mut WorkspaceView, ok: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let asked = v.page_state.conversation.update(cx, |chat, _| chat.asked.take());
    let Some(asked) = asked.filter(|asked| !ok && !asked.is_empty()) else { return };
    let written = fields::textarea_value(&v.question, cx);
    let text = if written.trim().is_empty() { asked } else { format!("{asked}\n\n{written}") };
    v.question.update(cx, |field, cx| field.set_value(text, window, cx));
    cx.notify();
}

/// The field has words, or has none any more: another button is the main one.
pub fn question_changed(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let written = !fields::textarea_value(&v.question, cx).trim().is_empty();
    if std::mem::replace(&mut v.page_state.written, written) != written {
        cx.notify();
    }
}

/// "New chat", for the headers of Meeting and Saved meetings.
pub(super) fn new_chat_button(state: &AppState, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let entity = cx.entity();
    kit::icon_button("new-chat", icons::NEW_CHAT, "New chat").shortcut(state.setting("CLEAR_CHAT_HOTKEY")).disabled(state.busy).probe("newChat").on_click(move |_, window, cx| new_chat(&entity, window, cx))
}

pub(super) fn new_chat(view: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) {
    view.update(cx, |v, cx| {
        Store::dispatch(&v.store, Action::NewChat, cx);
        Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
        v.question.update(cx, |q, cx| q.focus(window, cx));
    })
}

/// What the page says on top: one bar, and none while a session runs without a problem. The session
/// itself is controlled in the panel at the foot of the sidebar, as a call is, on every page.
#[derive(Debug, PartialEq)]
enum Top {
    Ready,
    /// Listening stopped, or did not start: the answer is to try again.
    Stopped { title: &'static str, text: String, listen: Option<&'static str> },
    /// Something is missing in Settings.
    Setup(String),
}

/// No answer can come: there is no key for the agent. Then the composer says what is missing.
fn waits(state: &AppState) -> bool {
    !state.agent_ready && !state.configuration_error.is_empty()
}

fn top(state: &AppState) -> Option<Top> {
    let open = state.session_open();
    if !state.listen_problem.is_empty() {
        let title = if open { "Listening stopped" } else { "Listening did not start" };
        let listen = (!state.listening && state.transcription_ready()).then_some(if open { "Resume audio" } else { "Listen" });
        Some(Top::Stopped { title, text: state.listen_problem.clone(), listen })
    } else if waits(state) {
        None
    } else if !state.configuration_error.is_empty() {
        Some(Top::Setup(state.configuration_error.clone()))
    } else {
        (!open).then_some(Top::Ready)
    }
}

/// "Listen" is among the tools of the header while no bar at the top has it: something is missing
/// in Settings, but not the key for speech.
fn listen_in_header(state: &AppState) -> bool {
    state.transcription_ready() && !state.session_open() && (waits(state) || !state.configuration_error.is_empty()) && state.listen_problem.is_empty()
}

/// What may be sent now, and if "Ask AI" is the one main button of the page. Before a session
/// that is "Listen", until something is written.
fn asking(state: &AppState, written: bool, messages: bool) -> bool {
    written || state.session_started_at.is_some() || (state.use_screen_context && messages)
}

pub(super) fn ask_first(view: &WorkspaceView, state: &AppState, cx: &App) -> bool {
    asking(state, !fields::textarea_value(&view.question, cx).trim().is_empty(), !view.page_state.conversation.read(cx).is_empty())
}

pub fn meeting(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let wide = window.viewport_size().width >= t::PEOPLE_FROM;
    let for_edit = cx.entity();
    let own_mode = state.active_mode().is_some_and(|mode| !mode.built_in);
    let edit_mode = kit::icon_button("edit-mode", icons::EDIT, if own_mode { "Edit mode" } else { "Customize mode" }).probe("editMode").on_click(move |_, window, cx| {
        for_edit.update(cx, |v, cx| {
            open_selected_mode(v, false, window, cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
        })
    });
    let chat = &view.page_state.conversation;
    let messages = !chat.read(cx).is_empty();
    let mut header = page_header(Page::Meeting);
    if !state.listening && view.audio.panel == Panel::Prep {
        header.line = format!("Device check · {}", state.workbench.listening_destination().name).into();
        return Frame::new(header, audio::prep(view, state, window, cx));
    }
    if !state.session_open() && view.audio.panel == Panel::Quick {
        header.line = format!("Save to {}", state.workbench.listening_destination().name).into();
        let input = composer(view, state, ask_first(view, state, cx), wide, cx);
        return Frame::new(header, audio::quick(view, state, window, cx)).foot(Some(super::foot(view, input, cx)));
    }
    if !messages {
        header.line = if !state.session_open() { "New session" }
            else if state.capture_health() == crate::listening::Health::Listening && state.transcript.is_empty() { "Listening for speech" }
            else { state.capture_label() }.into();
        if view.onboarding.paused() && !state.session_open() {
            header = header.tool(crate::ui::onboarding::resume(cx));
        }
        header = header.tool(suggestions(cx));
    } else if state.session_open() {
        header.line = audio_label(state.audio_source()).into();
    }
    if state.session_open() {
        header=header.tool(crate::ui::recorder::button()).tool(super::review::button(cx.entity(),None));
    }
    if messages && listen_in_header(state) {
        header = header.tool(kit::icon_button("capture", icons::LISTEN, "Listen").shortcut(state.setting("HOTKEY")).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture)));
    }
    if messages && !state.session_open() && state.transcription_ready() {
        header = header.tool(kit::icon_button("start-interview", icons::MODE_INTERVIEW, "Start Interview")
            .line(interview_hint(state)).disabled(state.busy).probe("startInterview").on_click(view.act(Action::StartInterview)));
    }
    if state.listening && (messages || super::layout::split(state)) {
        let wave = view.audio.preview.as_ref().unwrap_or(&view.page_state.waveform);
        header = header.tool(div().w(px(48.)).h(px(24.)).child(wave.clone()));
    }
    if messages || state.session_open() {
        if state.session_open() && crate::tray::available(cx) {
            header = header.tool(kit::icon_button("move-to-tray", icons::DOWN, "Move to system tray")
                .probe("moveToTray").on_click(|_, _, cx| crate::tray::background(cx)));
        }
        header = header.tool(audio::header(view, state, cx)).tool(super::layout::picker(view, state));
        if let Some(after) = super::after::tool(view, state).filter(|_| messages || super::layout::split(state)) {
            header = header.tool(after);
        }
        if let Some(agent) = super::agent::tool(state, cx).filter(|_| messages || super::layout::split(state)) {
            header = header.tool(agent);
        }
    }
    if !wide && state.session_open() { header.line = "".into(); }
    if wide && (messages || state.session_open()) {
        header.line = format!("{} · {}", header.line, state.workbench.listening_destination().name).into();
    }
    let header = header.tool(edit_mode).tool(new_chat_button(state, cx));

    let ask_first = ask_first(view, state, cx);
    let top = top(state).filter(|bar| messages || (*bar != Top::Ready && (!matches!(bar, Top::Setup(_)) || state.transcription_ready() || state.session_open())))
        .map(|top| top_bar(view, state, top, !ask_first && (messages || !state.transcription_ready()), wide));
    let content = if (messages || state.session_open()) && super::layout::split(state) {
        super::layout::panes(view, state, window, cx)
    } else if messages {
        chat.clone().into_any_element()
    } else {
        div().id("meeting-stage").size_full().overflow_y_scroll().child(
            div().min_h_full().flex().items_center().justify_center().child(
                start(view, state, !ask_first, cx).children(super::agent::start(state, cx))
            )
        ).into_any_element()
    };
    let body = super::fill(view, state, window).children(top).children(super::transcript::status(view, state, cx)).children(audio::live_panel(view, state, cx)).children(super::agent::line(view, state)).child(div().flex_1().min_h_0().relative().child(content).child(probe("conversation")));
    let input = composer(view, state, ask_first, wide, cx);
    let foot = if messages && view.audio.panel != Panel::Monitor && state.session_open() && !waits(state) && !state.busy && !view.page_state.written {
        let mut prompts = div().flex().flex_wrap().gap(px(6.)).mb(px(8.));
        for (n, text) in ["What's still open?", "Summarize decisions", "Draft a follow-up"].into_iter().enumerate() {
            let entity = cx.entity().downgrade();
            prompts = prompts.child(kit::button(("suggest", n), text).raised().probe(format!("followUp{n}")).on_click(move |_, window, cx| {
                let _ = entity.update(cx, |v, cx| fill_question(v, text, window, cx));
            }));
        }
        div().w_full().flex().flex_col().child(prompts).child(input)
    } else {
        input
    };
    Frame::new(header, body).foot(Some(super::foot(view, foot, cx)))
}

fn top_bar(view: &WorkspaceView, state: &AppState, top: Top, main: bool, wide: bool) -> Div {
    let key = state.setting("HOTKEY");
    let capture = |label| {
        let button = kit::button("capture", label).icon(if state.session_open() { icons::PLAY } else { icons::LISTEN }).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture));
        let button = if main { button.primary() } else { button.raised() };
        if wide { button.shortcut(key.clone()) } else { button.tip(kit::Tip::new("Start or end session").shortcut(key.clone())) }
    };
    match top {
        Top::Ready => ready_line().child(audio_control(view, state)).child(capture("Listen")),
        Top::Stopped { title, text, listen } => kit::header_line(icons::WARNING, Some(Tone::Warn), title, text)
            // Trying again can fail for what is missing in Settings; the composer says the rest.
            .when(!state.configuration_error.is_empty() && !waits(state), |d| d.child(open_settings(view, false)))
            .when_some(listen, |d, label| d.child(capture(label))),
        Top::Setup(text) => kit::header_line(icons::WARNING, Some(Tone::Warn), "", text).child(open_settings(view, main)),
    }
}

/// The answer to what is missing in Settings.
pub(super) fn open_settings(view: &WorkspaceView, main: bool) -> kit::Button {
    let button = kit::button("banner-settings", "Open settings").probe("bannerSettings").on_click(view.act(Action::OpenPage(Page::Settings)));
    if main { button.primary() } else { button.raised() }
}

/// `kit::header_line` with its second line in the grey of what only explains.
fn ready_line() -> Div {
    div()
        .flex_none()
        .w_full()
        .min_h(px(48.))
        .pl(t::PAGE_PAD)
        .pr(t::FLOAT)
        .py(px(7.))
        .flex()
        .items_center()
        .gap(px(8.))
        .border_b_1()
        .border_color(t::divider())
        .bg(t::panel())
        .child(kit::icon(icons::AUDIO, 20.).flex_none().text_color(t::help()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child("Ready for your next meeting"))
                .child(kit::help("Choose audio, then start listening.")),
        )
}

const EXAMPLES: [&str; 3] = ["What should I say next?", "Summarize what was said", "Explain what is on my screen"];

fn fill_question(v: &mut WorkspaceView, text: &'static str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    v.question.update(cx, |field, cx| {
        field.set_value(text, window, cx);
        field.focus(window, cx);
    });
    cx.notify();
}

fn suggestions(cx: &mut Context<WorkspaceView>) -> kit::IconButton {
    let view = cx.entity().downgrade();
    kit::icon_button("suggestions", icons::MODE_GENERAL, "Suggested questions").probe("suggestions").menu(move |_, _| {
        EXAMPLES.into_iter().enumerate().map(|(n, question)| {
            let view = view.clone();
            kit::menu_row(question).probe(format!("example{n}")).on_pick(move |window, cx| {
                let _ = view.update(cx, |v, cx| fill_question(v, question, window, cx));
            }).into()
        }).collect()
    })
}

pub(in crate::ui) fn audio_label(source: AudioSource) -> &'static str {
    match source {
        AudioSource::System => "System audio",
        AudioSource::Microphone => "Microphone",
        AudioSource::Both => "System audio + mic",
    }
}

fn audio_control(view: &WorkspaceView, state: &AppState) -> AnyElement {
    let source = state.audio_source();
    let label = audio_label(source);
    if state.session_open() {
        return div().h(t::BUTTON).flex().items_center().gap(px(6.)).type_label().text_color(t::muted())
            .child(kit::icon(icons::LISTEN, 16.)).child(label).into_any_element();
    }
    let store = view.store.clone();
    kit::button("meeting-audio", label).quiet().icon(icons::LISTEN).disabled(state.busy)
        .tip(kit::Tip::new("Audio source for this meeting").line("Change the default in Settings → Transcription."))
        .probe("meetingAudio").menu(move |_, _| {
            [AudioSource::System, AudioSource::Microphone, AudioSource::Both].into_iter().filter(|s| *s == AudioSource::System || crate::readiness::mic_supported()).map(|choice| {
                let store = store.clone();
                kit::menu_row(audio_label(choice)).checked(source == choice)
                    .probe(format!("audio:{}", choice.as_str()))
                    .on_pick(move |_, cx| Store::dispatch(&store, Action::SetMeetingAudio(choice), cx)).into()
            }).collect()
        }).into_any_element()
}

// The static silhouette stays visible at rest. Only this small view requests frames.
const BARS: [f32; 18] = [3., 6., 11., 5., 16., 28., 12., 7., 21., 38., 64., 32., 17., 26., 12., 6., 15., 8.];

type Levels = [f32; BARS.len()];
const REST: Levels = [0.; BARS.len()];

enum Feed {
    Session,
    Input(commit_bird_core::CaptureDevice),
    Preview(crate::ui::audio::Inputs),
    Trace(commit_bird_platform::audio::InputMeter),
    Still { trace: bool },
}

pub(in crate::ui) struct Waveform {
    store: Entity<Store>,
    feed: Feed,
    last: std::time::Instant,
    levels: Levels,
    right: Levels,
    split: bool,
}

impl Waveform {
    pub(in crate::ui) fn new(store: Entity<Store>) -> Self {
        Self { store, feed: Feed::Session, last: std::time::Instant::now(), levels: REST, right: REST, split: false }
    }

    pub(in crate::ui) fn input(store: Entity<Store>, kind: commit_bird_core::CaptureDevice) -> Self {
        Self { feed: Feed::Input(kind), ..Self::new(store) }
    }

    /// Static reference images only, from the --shot runner.
    pub(in crate::ui) fn still(store: Entity<Store>, trace: bool) -> Self {
        let sample = [0.02, 0.2, 0.32, 0.11, 0.7, 0.9, 0.3, 0.4, 0.2, 0.8, 0.91, 0.3, 0.22, 0.1, 0.5, 0.15, 0.3, 0.41];
        Self { feed: Feed::Still { trace }, levels: if trace { sample } else { REST }, right: sample, ..Self::new(store) }
    }

    pub(in crate::ui) fn preview(store: Entity<Store>, inputs: crate::ui::audio::Inputs) -> Self {
        Self { feed: Feed::Preview(inputs), ..Self::new(store) }
    }

    pub(in crate::ui) fn trace(store: Entity<Store>, meter: commit_bird_platform::audio::InputMeter) -> Self {
        Self { feed: Feed::Trace(meter), ..Self::new(store) }
    }
}

impl Render for Waveform {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use commit_bird_core::CaptureDevice::{Microphone, System};
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        let (left, right) = match &self.feed {
            Feed::Still { trace } => return waves(self.levels, (!*trace).then_some(self.right), true, *trace),
            Feed::Preview(inputs) => inputs.levels(),
            Feed::Trace(meter) => (meter.read().level, None),
            Feed::Input(kind) => {
                let capture = self.store.read(cx).services.as_ref().and_then(|s| s.capture.as_ref());
                (capture.and_then(|c| c.input(*kind)).map_or(0., |m| m.read().level), None)
            }
            Feed::Session => {
                let capture = self.store.read(cx).services.as_ref().and_then(|s| s.capture.as_ref());
                let read = |kind| capture.and_then(|c| c.input(kind)).map(|m| m.read().level);
                let (mic, system) = (read(Microphone), read(System));
                (mic.or(system).unwrap_or_default(), mic.and(system))
            }
        };
        if self.split != right.is_some() {
            self.split = right.is_some();
            self.levels = REST;
            self.right = REST;
        }
        let motion = !cx.reduce_motion();
        if motion {
            advance(&mut self.levels, left, dt);
            if let Some(level) = right { advance(&mut self.right, level, dt); }
            window.request_animation_frame();
        } else {
            self.levels = REST;
            self.right = REST;
        }
        waves(self.levels, self.split.then_some(self.right), motion, matches!(self.feed, Feed::Trace(_) | Feed::Input(_)))
    }
}

// The bars nearest Commit Bird respond first. Smooth the attack and let speech trail
// off more slowly, with the same time constants at different refresh rates.
fn advance(levels: &mut Levels, target: f32, dt: f32) {
    if dt > 0.25 {
        *levels = REST;
    }
    let dt = dt.min(0.05);
    let mut input = target;
    for (n, level) in levels.iter_mut().rev().enumerate() {
        let tau = if n > 0 { 0.014 } else if input > *level { 0.055 } else { 0.18 };
        *level += (input - *level) * (1. - (-dt / tau).exp());
        if *level < 0.001 { *level = 0.; }
        input = *level;
    }
}

const COMPACT_BARS: [f32; 10] = [5., 11., 7., 14., 18., 8., 12., 6., 9., 4.];

fn bar_height(base: f32, level: f32) -> f32 {
    3. + (base * 1.18 - 3.) * level.clamp(0., 1.).sqrt()
}

fn compact_sample(levels: &Levels, right: Option<&Levels>, i: usize) -> (f32, f32) {
    if let Some(system) = right {
        let index = i % 5;
        let bank = if i < 5 { levels } else { system };
        ([5., 11., 18., 10., 5.][index], bank[13 + index])
    } else { (COMPACT_BARS[i], levels[i + 8]) }
}

fn wing_samples(levels: &Levels, right: Option<&Levels>, i: usize) -> [f32; 2] {
    [levels[i], right.unwrap_or(levels)[i]]
}

/// Both wings share a single, fixed-size paint area. No layout changes per bar.
fn waves(levels: Levels, right: Option<Levels>, active: bool, trace: bool) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, _, window, _| {
        if trace {
            let width = f32::from(bounds.size.width);
            let count = if width > 170. { 30 } else { BARS.len() };
            let dx = width / count as f32;
            for i in 0..count {
                let idx = i * BARS.len() / count;
                let (height, ink) = if count == 30 {
                    let lit = active && (i as f32) < levels[17].sqrt() * count as f32;
                    (8., if lit { t::green() } else { t::border() })
                } else {
                    let h = if active { bar_height(BARS[idx] * 0.34 + 3., levels[idx]) } else { 3. };
                    (h, if h > 3. { t::brand() } else { t::muted() })
                };
                let origin = bounds.origin + point(px(i as f32 * dx), (bounds.size.height - px(height)) / 2.);
                window.paint_quad(fill(Bounds::new(origin, size(px((dx - 2.).max(1.)), px(height))), ink).corner_radii(px(1.5)));
            }
            return;
        }
        if bounds.size.width <= px(48.) {
            for i in 0..COMPACT_BARS.len() {
                let (base, level) = compact_sample(&levels, right.as_ref(), i);
                let height = px(if active { bar_height(base, level) } else { base });
                let origin = bounds.origin + point(px(i as f32 * 5.), (bounds.size.height - height) / 2.);
                window.paint_quad(fill(Bounds::new(origin, size(px(3.), height)), t::brand()).corner_radii(px(1.5)));
            }
            return;
        }
        // The narrow prep column has room for fewer bars either side of Commit Bird.
        let room = ((f32::from(bounds.size.width) - 108.) / 2.).max(0.);
        let count = (1 + (room / 4.5) as usize).clamp(2, BARS.len());
        let spacing = (room / (count - 1) as f32).min(8.);
        for n in 0..count {
            let i = n * (BARS.len() - 1) / (count - 1);
            let offset = n as f32 * spacing;
            let opacity = 0.15 + 0.70 * (i as f32 * std::f32::consts::PI / BARS.len() as f32).sin();
            let ink = t::with_alpha(t::brand(), opacity);
            let [left_level, right_level] = wing_samples(&levels, right.as_ref(), i);
            for (x, level) in [(offset, left_level), (f32::from(bounds.size.width) - 3. - offset, right_level)] {
                let h = if active { bar_height(BARS[i], level) } else { BARS[i] };
                let origin = bounds.origin + point(px(x), (bounds.size.height - px(h)) / 2.);
                window.paint_quad(fill(Bounds::new(origin, size(px(3.), px(h))), ink).corner_radii(px(1.5)));
            }
        }
    }).size_full()
}

/// Only the visible page mounts the volume meter.
pub(in crate::ui) fn listening_art(view: &WorkspaceView, listening: bool) -> Div {
    commit_bird_wave(listening.then(|| view.page_state.waveform.clone()))
}

pub(in crate::ui) fn commit_bird_wave(meter: Option<Entity<Waveform>>) -> Div {
    div().relative().w(px(398.)).h(px(80.)).flex().items_center().justify_center()
        .child(div().absolute().inset_0().child(if let Some(meter) = meter {
            meter.into_any_element()
        } else {
            waves(REST, None, false, false).into_any_element()
        }))
        .child(img(crate::assets::brand_bird()).w(px(78.)).h(px(77.)))
}

fn interview_hint(state: &AppState) -> String {
    if !state.stealth_available {
        "Set a Stealth shortcut in Settings first.".into()
    } else if !state.agent_ready {
        "Set up your AI provider in Settings first.".into()
    } else {
        format!("Records system audio only and enables auto-answer and Stealth. Press {} to restore the app. Screen-share protection can vary.", kit::shortcut_chip(&state.setting("STEALTH_HOTKEY")))
    }
}

fn start(view: &WorkspaceView, state: &AppState, primary: bool, cx: &Context<WorkspaceView>) -> Div {
    let open = state.session_open();
    let ready = !open && state.listen_problem.is_empty() && state.transcription_ready();
    let (title, detail) = if open && matches!(state.listening_status.save, crate::listening::Save::Saving | crate::listening::Save::Pausing) {
        (state.capture_label(), "Capture stopped. Waiting for the last words.")
    } else if !state.listening && let Some(reason) = state.listening_status.transcription_issue() {
        ("Transcription stopped", reason)
    } else if open && (state.listening_status.warning() || state.capture_health() == crate::listening::Health::Stopped) {
        (state.capture_label(), "Check the meeting status above for details.")
    } else if state.listening && state.live {
        ("Listening", if state.audio_source() == AudioSource::Both { "Microphone on the left · System audio on the right" }
            else { "Open Transcript to follow along, or ask about the conversation below." })
    } else if state.listening {
        ("Recording", "Pause or end the session to transcribe this clip.")
    } else if open {
        ("Listening paused", "Resume or end this meeting from the sidebar.")
    } else if !state.transcription_ready() {
        ("Set up listening", if state.setting("STT_PROVIDER") == "included" { "Sign in or check your remaining time in Settings → Transcription." } else if state.local_transcription() || state.setting("STT_PROVIDER") == "macos" { state.speech.hint() } else { "Choose a speech provider and add a transcription key. Then return here to start listening." })
    } else if !state.listen_problem.is_empty() {
        ("Check your audio", "Choose an audio source and try listening again.")
    } else if !state.live {
        ("Record a clip", "Pause to transcribe. Let everyone know before you start.")
    } else {
        ("Ready to listen", "No bot joins. Let everyone know before you start.")
    };
    // Keep the Commit Bird anchored when the start button disappears.
    div().w_full().min_h(px(298.)).flex().flex_col().items_center()
        .child(listening_art(view, state.listening))
        .child(div().mt(px(20.)).type_welcome().text_color(t::strong()).child(title))
        .child(div().mt(px(10.)).max_w(px(410.)).text_center().type_body().text_color(t::help()).child(detail.to_owned()))
        .when(!open, |d| {
            let actions = div().mt(px(22.)).w_full().flex().flex_wrap().justify_center().items_center().gap(px(8.)).when(ready, |d| {
                let button = kit::button("capture", "Start listening").large().icon(icons::AUDIO)
                    .shortcut(state.setting("HOTKEY")).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture));
                d.child(if primary { button.primary() } else { button.raised() })
            }).when(state.transcription_ready(), |d| d.child(
                kit::button("start-interview", "Start Interview").large().raised().icon(icons::MODE_INTERVIEW)
                    .tip(kit::Tip::new("Start Interview").line(interview_hint(state))).disabled(state.busy)
                    .probe("startInterview").on_click(view.act(Action::StartInterview))
            ));
            let settings = view.view.clone();
            let setup = !state.transcription_ready();
            let local_download = state.local_transcription() && state.speech == crate::readiness::Speech::Download;
            let actions = actions.when(setup || local_download || !state.listen_problem.is_empty(), |d| {
                let button = kit::button("setup-transcription", if setup { "Set up transcription" } else { "Transcription settings" })
                    .icon(icons::SETTINGS).probe("listeningSetup").on_click(move |_, _, cx| {
                        let _ = settings.update(cx, |v, cx| v.open_settings_at(crate::ui::settings::Section::Transcription, cx));
                    });
                d.child(if setup { button.large().primary() } else { button.quiet() })
            });
            d.child(actions)
                .when(local_download, |d| d.child(kit::small(state.speech.hint()).text_center().mt(px(6.))))
                .when(!state.listen_problem.is_empty(), |d| d.child(audio::repair(cx)))
                .when(state.transcription_ready(), |d| d.child(
                    div().mt(px(12.)).flex().items_center().justify_center().flex_wrap().gap(px(6.))
                        .child(audio_control(view, state)).children(super::after::line(view, state))
                ))
        })
        .when(open, |d| d.child(div().mt(px(8.)).flex().items_center().justify_center().flex_wrap().gap(px(6.))
            .child(audio_control(view, state)).children(super::after::line(view, state))))
}

/// What the question goes with at the left, the field, the mode and "Ask AI" at the right. Where
/// the window is narrow the field has the first line for itself. While it waits for a key it says so
/// in the place of the field, and "Open settings" stands for "Ask AI".
fn composer(view: &WorkspaceView, state: &AppState, ask_first: bool, wide: bool, cx: &mut Context<WorkspaceView>) -> Div {
    let (busy, screen, waits) = (state.busy, state.use_screen_context, waits(state));
    // They send a picture to the agent at once.
    let blocked = waits.then_some("It needs an API key.");
    let entity = cx.entity();
    let tools = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(kit::icon_button("ask-screenshot", icons::SCREENSHOT, "Ask from a screenshot").shortcut(state.setting("SCREENSHOT_HOTKEY")).disabled(busy).blocked(blocked).probe("askScreenshot").on_click(view.act(Action::Screenshot)))
        .child(
            kit::icon_button("ask-full-screenshot", icons::SCREEN, "Full screenshot")
                .shortcut(state.setting("FULL_SCREENSHOT_HOTKEY"))
                .disabled(busy)
                .blocked(blocked)
                .probe("askFullScreenshot")
                .on_click(view.act(Action::FullScreenshot)),
        );
    let context = kit::switch("chat-screen", screen).tip(kit::Tip::new("Use screen context").line(if screen { "Your screen goes with every question." } else { "Only your words and the conversation are sent." })).probe("chatScreen");
    let context = if wide { context.label("Screen") } else { context.label("Use screen context") }.on_change(view.change(Action::SetScreenContext(!screen)));
    // Words can be written meanwhile, and the field keeps the keyboard. While it is empty the reason
    // lies over it.
    let reason = (waits && fields::textarea_value(&view.question, cx).is_empty()).then(|| state.configuration_error.clone());
    let field = div()
        .flex_1()
        .min_w_0()
        .relative()
        .child(div().in_middle().when(reason.is_some(), |d| d.opacity(0.)).child(kit::bare_area(&view.question)))
        .when_some(reason, |d, reason| {
            let sign = kit::icon(icons::WARNING, 20.).flex_none().text_color(Tone::Warn.ink());
            d.child(div().absolute().top_0().left_0().size_full().flex().items_center().gap(px(8.)).child(sign).child(kit::help(reason)))
        })
        .child(probe("question"));
    let mode = div().flex_none().w(px(148.)).child(kit::select(&view.mode_select).compact().probe("modeSelect"));
    let send = if state.chat_active {
        kit::button("stop-chat", "Stop response").raised().icon(icons::STOP).probe("stopChat").on_click(view.act(Action::CancelChat))
    } else if waits {
        open_settings(view, true)
    } else {
        let send = kit::button("submit-chat", "Ask AI");
        // It can be pressed when there is nothing to send, too: that leads to the field.
        let send = if ask_first { send.primary() } else { send.raised() };
        send.shortcut(state.setting("SCREEN_ASSIST_HOTKEY")).disabled(busy).probe("submitChat").on_click(move |_, window, cx| entity.update(cx, |v, cx| v.submit_question(window, cx)))
    };
    if wide {
        kit::composer().child(tools).child(field).when(!waits, |d| d.child(context).child(mode)).child(send)
    } else {
        kit::composer().flex_col().items_stretch().gap(px(8.)).child(field.px(px(4.))).child(div().flex().items_center().gap(px(12.)).child(tools).when(!waits, |d| d.child(context)).child(div().flex_1()).when(!waits, |d| d.child(mode)).child(send))
    }
}

#[cfg(test)]
mod tests {
    use super::{Top, asking, listen_in_header, top, waits};
    use crate::model::AppState;
    use crate::shots::base_state;
    use core::prelude::v1::test;

    #[test]
    fn commit_bird_and_compact_overlay_isolate_the_two_streams() {
        let (mut left, mut right) = (super::REST, super::REST);
        for (mic, system) in [(0., 0.85), (0.45, 0.), (0.12, 0.85), (0., 0.)] {
            for _ in 0..180 {
                super::advance(&mut left, mic, 1. / 60.);
                super::advance(&mut right, system, 1. / 60.);
            }
            for i in 0..super::BARS.len() {
                let [a, b] = super::wing_samples(&left, Some(&right), i);
                assert!((a - mic).abs() < 0.001 && (b - system).abs() < 0.001);
            }
            for i in 0..10 {
                let (_, level) = super::compact_sample(&left, Some(&right), i);
                let expected = if i < 5 { mic } else { system };
                assert!((level - expected).abs() < 0.001);
            }
        }
    }

    #[test]
    fn small_and_large_waves_follow_voice_amplitude_instead_of_time() {
        let meter = commit_bird_ai::live::AudioMeter::default();
        let mut levels = super::REST;
        for pcm in [0, 270, 2300, 9000, 0] {
            meter.feed(&[pcm, -pcm, pcm, -pcm]);
            let target = meter.level();
            for _ in 0..120 { super::advance(&mut levels, target, 1. / 60.); }
            for bars in [&super::BARS[..], &super::COMPACT_BARS[..]] {
                let peak = bars.iter().copied().reduce(f32::max).unwrap();
                let h = super::bar_height(peak, levels[10]);
                let fraction = (h - 3.) / (peak * 1.18 - 3.);
                match pcm {
                    0 => assert_eq!(h, 3.),
                    270 => assert!((0.45..0.6).contains(&fraction)),
                    2300 => assert!((0.8..0.93).contains(&fraction)),
                    _ => assert!(fraction > 0.99),
                }
            }
        }
    }

    #[test]
    fn waveform_follows_volume_then_settles_in_silence() {
        for fps in [30, 60, 144] {
            let mut levels = super::REST;
            let dt = 1. / fps as f32;
            super::advance(&mut levels, 1., dt);
            assert!(levels[17] > levels[10] && levels[17] < 1.);
            for _ in 0..fps { super::advance(&mut levels, 1., dt); }
            for (i, base) in super::BARS.into_iter().enumerate() {
                let h = super::bar_height(base, levels[i]);
                assert!(h > base && h <= base * 1.18 && h <= 80.);
            }
            for _ in 0..fps * 2 { super::advance(&mut levels, 0., dt); }
            assert_eq!(levels, super::REST);
        }
    }

    /// The places that have "Listen" or "Resume audio": there is never more than one.
    fn listens(state: &AppState) -> Vec<&'static str> {
        let bar = match top(state) {
            Some(Top::Stopped { listen, .. }) => listen,
            Some(Top::Ready) => Some("Listen"),
            Some(Top::Setup(_)) | None => None,
        };
        bar.into_iter().chain(listen_in_header(state).then_some("in the header")).collect()
    }

    #[test]
    fn the_bar_is_there_before_a_session_and_for_problems() {
        let mut s = base_state();
        assert_eq!(top(&s), Some(Top::Ready));
        (s.listening, s.session_started_at) = (true, Some(std::time::Instant::now()));
        assert_eq!(top(&s), None);
        s.listening = false;
        assert_eq!(top(&s), None, "paused");
        s.listen_problem = "The device is gone.".into();
        assert!(matches!(top(&s), Some(Top::Stopped { title: "Listening stopped", listen: Some("Resume audio"), .. })));
        s.session_started_at = None;
        assert!(matches!(top(&s), Some(Top::Stopped { title: "Listening did not start", listen: Some("Listen"), .. })));
        assert_eq!(listens(&s), ["Listen"]);
    }

    #[test]
    fn without_a_key_the_app_says_so_in_one_place_and_does_what_it_can() {
        // Without the key of the agent the composer waits, and it can still listen.
        let mut s = AppState { configuration_error: "Add your API keys.".into(), agent_ready: false, ..base_state() };
        assert!(waits(&s) && top(&s).is_none());
        assert_eq!(listens(&s), ["in the header"]);
        (s.listening, s.session_started_at) = (true, Some(std::time::Instant::now()));
        assert!(waits(&s) && top(&s).is_none() && listens(&s).is_empty(), "in a session");
        (s.listening, s.listen_problem) = (false, "The device is gone.".into());
        assert_eq!(listens(&s), ["Resume audio"]);
        // Without the key for speech questions can be asked, and nothing can listen.
        let mut s = AppState { configuration_error: "Add your API keys.".into(), has_stt_key: false, ..base_state() };
        assert!(!waits(&s) && matches!(top(&s), Some(Top::Setup(_))) && listens(&s).is_empty());
        // Both keys are there, and the settings could not be read.
        s.has_stt_key = true;
        assert!(!waits(&s) && matches!(top(&s), Some(Top::Setup(_))));
        assert_eq!(listens(&s), ["in the header"]);
        // Without both there is one place that says it.
        (s.has_stt_key, s.agent_ready) = (false, false);
        assert!(waits(&s) && top(&s).is_none() && listens(&s).is_empty());
    }

    #[test]
    fn only_one_button_is_the_main_one() {
        let mut s = base_state();
        assert!(!asking(&s, false, false) && asking(&s, true, false));
        s.use_screen_context = true;
        assert!(!asking(&s, false, false) && asking(&s, false, true));
        s.session_started_at = Some(std::time::Instant::now());
        assert!(asking(&s, false, false));
    }
}
