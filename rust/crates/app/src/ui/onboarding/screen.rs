use super::*;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::{home, kit::icons, probe::probe};
use gpui_kit::{assets::IconName, prelude::FluentBuilder as _};

pub(super) fn row() -> Div { div().flex().items_center().gap(px(8.)) }
pub(super) fn col() -> Div { div().flex().flex_col() }

pub(super) fn button(id: &'static str, text: impl Into<SharedString>, e: Event, cx: &Context<WorkspaceView>) -> kit::Button {
    kit::button(id, text).probe(id).on_click(act(cx, e))
}

pub(in crate::ui) fn resume(cx: &Context<WorkspaceView>) -> kit::Button {
    button("resumeSetup", "Meeting setup", Event::Overview, cx).icon(icons::SETTINGS)
}

pub(super) fn symbol(icon: IconName, chosen: bool) -> Div {
    div().size(px(36.)).flex_none().rounded(t::RADIUS_8).flex().items_center().justify_center()
        .bg(if chosen { t::mention() } else { t::hover() }).text_color(if chosen { t::brand() } else { t::text() })
        .child(kit::icon(icon, 20.))
}

pub(super) fn wordmark(width: f32) -> impl IntoElement {
    img(crate::assets::kite_wordmark()).w(px(width)).h(px(width * 132. / 992.)).flex_none()
}

fn side(step: Step, cx: &Context<WorkspaceView>) -> Div {
    let steps = [Assistant, Transcription, Audio, Finish];
    let index = steps.iter().position(|s| *s == step).unwrap();
    let mut rows = col().mt(px(52.));
    for (n, title) in ["Assistant", "Transcription", "Audio", "Finish"].into_iter().enumerate() {
        let dot = div().size(px(29.)).flex_none().rounded_full().flex().items_center().justify_center()
            .border_1().border_color(t::border()).font_weight(t::WEIGHT_NAME)
            .when(n == index, |d| d.bg(t::brand()).text_color(t::on_brand()))
            .when(n < index, |d| d.text_color(t::green_text()).bg(t::hover()).child(kit::icon(icons::CHECK, 16.)))
            .when(n >= index, |d| d.child((n + 1).to_string()));
        rows = rows.child(row().gap(px(12.)).child(dot).child(div().font_weight(t::WEIGHT_NAME)
            .text_color(if n == index { t::strong() } else { t::help() }).child(title)));
        if n < 3 { rows = rows.child(div().w(px(1.)).h(px(44.)).ml(px(14.)).bg(t::border())); }
    }
    col().w(px(264.)).flex_none().p(px(28.)).bg(t::chrome()).border_r_1().border_color(t::divider())
        .child(row().child(img(crate::assets::kite_bird()).size(px(30.))).child(wordmark(158.)))
        .child(rows).child(div().flex_1().min_h(px(28.)))
        .child(button("setupTrySample", "Try a sample meeting", Event::TrySample, cx).quiet().icon(icons::PLAY))
}

fn choice(id: &'static str, title: &'static str, text: &'static str, icon: IconName, selected: bool, event: Event, cx: &Context<WorkspaceView>) -> Stateful<Div> {
    div().id(id).relative().flex_none().flex().items_center().gap(px(14.)).p(px(14.))
        .rounded(t::RADIUS_12).border_1().border_color(if selected { t::brand() } else { t::border() })
        .bg(if selected { t::mention() } else { t::card() })
        .cursor_pointer().tab_index(0)
        .hover(|s| s.bg(t::hover_strong()))
        .focus_visible(|s| s.border_color(t::focus_ring()).bg(t::selected()))
        .active(|s| s.bg(t::selected()))
        .child(symbol(icon, selected))
        .child(col().flex_1().min_w_0().gap(px(3.)).child(div().type_heading().text_color(t::strong()).child(title))
            .child(kit::help(text)))
        .child(kit::icon(if selected { icons::CHOSEN } else { icons::NOT_CHOSEN }, 18.)
            .text_color(if selected { t::brand() } else { t::muted() }))
        .child(probe(id)).on_click(act(cx, event))
}

fn heading(title: &'static str, sub: &'static str) -> Div {
    col().gap(px(7.)).mb(px(10.)).child(div().type_display().text_color(t::strong()).child(title)).child(kit::help(sub))
}

fn note(text: &'static str) -> Div {
    row().items_start().mt(px(6.)).text_color(t::help()).child(kit::icon(icons::INFO, 16.).flex_none()).child(kit::help(text))
}

fn key(o: &Onboarding, state: &AppState, step: Step, label: &'static str, id: &'static str) -> impl IntoElement {
    crate::ui::settings::key::key_field(&o.key.input, label, o.kept_key(state, step), id)
}

fn assistant(o: &Onboarding, state: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let codex = o.codex_selected();
    let desc = match o.codex {
        Some(true) => "Detected on this PC. Use your existing Codex sign-in.",
        Some(false) => "Install Codex and sign in to use it here.",
        None => "Checking this PC for Codex…",
    };
    col().gap(px(11.)).child(heading("Choose your assistant", "Your assistant answers questions and writes meeting notes."))
        .child(choice("setupCodex", "Codex CLI", desc, icons::CODE, codex, Event::ChooseCodex(true), cx))
        .child(choice("setupOpenAI", "OpenAI API", "Connect with your own OpenAI key.", icons::LOCK, !codex, Event::ChooseCodex(false), cx))
        .when(!codex, |d| d.child(key(o, state, Assistant, "OpenAI API key", "setupAgentKey")))
        .when(codex && o.codex == Some(false), |d| d.child(button("checkCodex", "Check again", Event::Detect, cx).icon(icons::REFRESH)))
        .child(note(if codex { "Codex uses your existing plan. Listening needs a separate transcription key." }
            else { "Your key goes into the system credential store. The first request checks access." }))
}

fn transcription(o: &Onboarding, state: &AppState, cx: &Context<WorkspaceView>) -> Div {
    col().gap(px(11.)).child(heading("Set up transcription", "Choose a service to turn meeting audio into text."))
        .child(choice("sttOpenAI", "OpenAI", "Use an OpenAI transcription key.", icons::AUDIO, !o.groq, Event::ChooseGroq(false), cx))
        .child(choice("sttGroq", "Groq", "Use a Groq transcription key.", icons::MIC, o.groq, Event::ChooseGroq(true), cx))
        .child(key(o, state, Transcription, if o.groq { "Groq API key" } else { "OpenAI API key" }, "setupSpeechKey"))
        .child(note("When you start listening, the selected service receives meeting audio. The audio test stays on this PC."))
}

fn audio_options(o: &Onboarding, cx: &Context<WorkspaceView>) -> Div {
    let testing = o.check.is_some();
    let mut options = col().gap(px(8.)).child(heading("Check your audio", "Choose what Copilot should listen to."));
    for (id, source, text, icon) in [
        ("testSystem", AudioSource::System, "Hear the other people on your call.", icons::LISTEN),
        ("testMic", AudioSource::Microphone, "Capture your voice or an in-person meeting.", icons::MIC),
        ("testBoth", AudioSource::Both, "Include both sides of the conversation.", icons::AUDIO),
    ] {
        options = options.child(choice(id, audio_label(source), text, icon, o.source == source, Event::Source(source), cx));
    }
    let message = match (testing, o.signal, o.source) {
        (true, true, _) => "Sound detected · Testing on this PC",
        (false, true, _) => "Sound detected · Test stopped",
        (true, false, AudioSource::System) => "Play some sound on this PC…",
        (true, false, _) => "Speak into your microphone…",
        _ => "12-second local test. Nothing is saved or sent.",
    };
    options.child(col().items_center().gap(px(6.)).mt(px(4.))
        .child(home::kite_wave(o.check.as_ref().map(|c| c.wave.clone())).w(px(345.)))
        .child(kit::help(message).when(o.signal, |d| d.text_color(t::green_text()))))
        .child(div().flex().justify_center().child({
            let test = button("setupTest", if testing { "Stop test" } else { "Test audio" }, Event::Test, cx)
                .icon(if testing { icons::STOP } else { icons::AUDIO });
            if o.signal { test.raised() } else { test.primary() }
        }))
}

fn audio_label(source: AudioSource) -> &'static str {
    match source {
        AudioSource::System => "System audio",
        AudioSource::Microphone => "Microphone",
        AudioSource::Both => "System audio + mic",
    }
}

fn details(s: &AppState, step: Step) -> &'static str {
    match step {
        Assistant if s.setting("AGENT_PROVIDER") == "codex" => "Codex CLI",
        Assistant => "OpenAI API",
        Transcription if s.setting("STT_PROVIDER") == "groq" => "Groq",
        Transcription => "OpenAI",
        _ => audio_label(s.audio_source()),
    }
}

const ROWS: [(&str, IconName, &str, &str); 3] = [
    ("AI assistant", icons::AGENT, "setupAssistant", "Review"),
    ("Transcription", icons::TRANSCRIPT, "setupTranscription", "Set up"),
    ("Audio source", icons::LISTEN, "setupAudio", "Test audio"),
];

fn summary(s: &AppState) -> Div {
    let mut items = col().gap(px(12.)).relative().child(probe("setupSummary")).child(heading("Ready for your first meeting", "You can change these choices in Settings."));
    for ((title, _, _, _), step) in ROWS.into_iter().zip(STEPS) {
        items = items.child(row().py(px(11.)).border_b_1().border_color(t::divider())
            .child(kit::help(title)).child(div().flex_1()).child(div().font_weight(t::WEIGHT_NAME).child(details(s, step)))
            .child(kit::icon(icons::CHECK, 17.).text_color(t::green_text())));
    }
    items.child(note("Listening starts only when you choose Start listening."))
}

fn form(o: &Onboarding, step: Step, state: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let edit = matches!(o.view, Edit(_));
    let body = match step {
        Assistant => assistant(o, state, cx),
        Transcription => transcription(o, state, cx),
        Audio => audio_options(o, cx),
        Finish => summary(state),
    };
    let next = if step == Finish { Event::Finish } else { Event::Next };
    let label = match step {
        Finish => "Open Meeting",
        Audio if o.check.is_some() && !o.signal => "Stop and save",
        Audio if !o.signal => "Save without test",
        _ if edit => "Save",
        _ => "Save and continue",
    };
    let unavailable = step == Assistant && o.codex_selected() && o.codex != Some(true);
    let save = button("setupNext", label, next, cx).large().disabled(state.busy || unavailable);
    let footer = row().pt(px(16.)).border_t_1().border_color(t::divider())
        .when(edit || step != Assistant, |d| d.child(button("setupBack", if edit { "Overview" } else { "Back" }, Event::Back, cx).quiet().icon(icons::BACK)))
        .when(!edit && step != Finish, |d| d.child(button("skipSetup", "Set up later", Event::Later, cx).quiet()))
        .child(div().flex_1())
        .child(if step == Audio && !o.signal { save.raised() } else { save.primary() });
    col().w_full().max_w(px(560.)).gap(px(16.)).child(body)
        .when(!o.error.is_empty(), |d| d.child(kit::help(o.error.clone()).text_color(t::red_text()).relative().child(probe("setupError"))))
        .child(footer)
}

fn checklist(o: &Onboarding, s: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let count = STEPS.iter().filter(|step| o.ready(s, **step)).count();
    let mut progress = row().gap(px(5.));
    for index in 0..3 {
        progress = progress.child(div().flex_1().h(px(4.)).rounded_full().bg(if index < count { t::brand() } else { t::border() }));
    }
    let mut rows = col().rounded(t::RADIUS_12).bg(t::card()).border_1().border_color(t::border_panel());
    let mut first = true;
    for ((title, icon, id, action), step) in ROWS.into_iter().zip(STEPS) {
        let ready = o.ready(s, step);
        let desc = match step {
            _ if ready => details(s, step),
            Assistant if o.codex == Some(true) => "Codex CLI detected on this PC",
            Assistant => "Choose your AI provider",
            Transcription => "Choose a transcription service",
            _ => "Choose and test your audio",
        };
        let button = button(id, if ready { "Change" } else { action }, Event::Edit(step), cx);
        let button = if first && !ready { first = false; button.primary() } else { button.raised() };
        rows = rows.child(row().gap(px(13.)).p(px(16.))
            .when(step != Assistant, |d| d.border_t_1().border_color(t::divider()))
            .child(if ready { symbol(icons::CHECK, false).text_color(t::green_text()) } else { symbol(icon, false) })
            .child(col().flex_1().gap(px(4.)).child(div().type_heading().child(title)).child(kit::help(desc)))
            .child(button));
    }
    let end = if count == 3 { button("setupDone", "Open Meeting", Event::Finish, cx).primary() }
        else { button("deferSetup", "Set up later", Event::Later, cx).quiet() };
    col().max_w(px(550.)).mx_auto().gap(px(18.)).child(heading(if count == 3 { "You’re ready to listen" } else { "Get ready for your first meeting" }, "Set up each tool here, in any order."))
        .child(row().gap(px(13.)).child(progress.flex_1()).child(kit::small(format!("{count} of 3 ready"))))
        .child(rows)
        .when(!o.error.is_empty(), |d| d.child(kit::help(o.error.clone()).text_color(t::red_text())))
        .child(row().child(button("setupTrySample", "Try a sample meeting", Event::TrySample, cx).quiet().icon(icons::PLAY)).child(div().flex_1()).child(end))
}

pub(in crate::ui) fn render(v: &WorkspaceView, s: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Div {
    let o = &v.onboarding;
    match o.view {
        List | Edit(_) => {
            let mut header = shell::page_header(Page::Meeting);
            header.line = "Setup".into();
            let body = match o.view { Edit(step) => form(o, step, s, cx), _ => checklist(o, s, cx) };
            let body = col().min_h((window.viewport_size().height - px(134.)).max(px(0.))).justify_center()
                .items_center().child(body.w_full().max_w(px(550.)).flex_none());
            shell::window(v, s, shell::Frame::new(header, body), window, cx)
        }
        _ => {
            let h = (window.viewport_size().height - px(34.)).max(px(0.));
            let body = if let Guided(step) = o.view {
                div().flex().min_h(h).child(side(step, cx))
                    .child(col().flex_1().min_w_0().p(px(26.)).items_center().justify_center().child(form(o, step, s, cx)))
            } else {
                col().min_h(h).justify_center().child(sample::page(v, cx))
            };
            let pane = div().id("first-run").size_full().bg(t::page()).overflow_y_scroll().child(body);
            shell::full_window(v, s, pane, px(0.), window)
        }
    }
}
