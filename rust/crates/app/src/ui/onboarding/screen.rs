use super::*;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::{kit::icons, probe::probe};
use gpui_kit::{assets::IconName, prelude::FluentBuilder as _};

pub(super) fn row() -> Div { div().flex().items_center().gap(px(8.)) }
pub(super) fn col() -> Div { div().flex().flex_col() }

pub(super) fn button(id: &'static str, text: impl Into<SharedString>, e: Event, cx: &Context<WorkspaceView>) -> kit::Button {
    kit::button(id, text).probe(id).on_click(act(cx, e))
}

pub(in crate::ui) fn resume(cx: &Context<WorkspaceView>) -> kit::Button {
    button("resumeSetup", "Meeting setup", Event::Overview, cx).icon(icons::SETTINGS)
}

pub(super) fn symbol(icon: impl Into<icons::Mark>, chosen: bool) -> Div {
    div().size(px(36.)).flex_none().rounded(t::RADIUS_8).flex().items_center().justify_center()
        .bg(if chosen { t::mention() } else { t::hover() }).text_color(if chosen { t::brand() } else { t::text() })
        .child(icon.into().element(20.))
}

pub(super) fn wordmark(width: f32) -> impl IntoElement {
    img(crate::assets::commit_bird_wordmark()).w(px(width)).h(px(width * 110. / 787.)).flex_none()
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
        .child(row().child(img(crate::assets::brand_bird()).size(px(30.))).child(wordmark(158.)))
        .child(rows).child(div().flex_1().min_h(px(28.)))
        .child(button("setupTrySample", "Try a sample meeting", Event::TrySample, cx).quiet().icon(icons::PLAY))
}

fn choice(id: &'static str, title: &'static str, text: &'static str, icon: impl Into<icons::Mark>, selected: bool, event: Event, cx: &Context<WorkspaceView>) -> Stateful<Div> {
    let title = kit::section_title(title);
    let title = if matches!(&event, Event::Source(AudioSource::Both)) {
        row().flex_wrap().child(title)
            .child(kit::tag("Recommended", kit::Tone::Good).relative().child(probe("setupAudioRecommended")))
    } else {
        title
    };
    div().id(id).relative().flex_none().flex().items_center().gap(px(14.)).p(px(14.))
        .rounded(t::RADIUS_12).border_1().border_color(if selected { t::brand() } else { t::border() })
        .bg(if selected { t::mention() } else { t::card() })
        .cursor_pointer().tab_index(0)
        .hover(|s| s.bg(t::hover_strong()))
        .focus_visible(|s| s.border_color(t::focus_ring()).bg(t::selected()))
        .active(|s| s.bg(t::selected()))
        .child(symbol(icon, selected))
        .child(col().flex_1().min_w_0().gap(px(3.)).child(title).child(kit::help(text)))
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
    use AssistantChoice::*;
    let selected = o.selected();
    let codex_desc = match o.codex {
        Some(true) => "Detected. Use your Codex sign-in.",
        Some(false) => "Install Codex and sign in to use it here.",
        None => "Checking for Codex…",
    };
    let claude_desc = match o.claude {
        Some(true) => "Detected. Use your Claude Code sign-in.",
        Some(false) => "Install Claude Code and sign in to use it here.",
        None => "Checking for Claude Code…",
    };
    let answers = state.account.access.as_ref().is_some_and(|a| a.answers_blocked().is_none());
    col().gap(px(10.)).child(heading("Choose your assistant", "Your assistant answers questions and writes meeting notes."))
        .child(choice("setupCodex", "Codex CLI", codex_desc, icons::Mark::Codex, selected == Codex, Event::ChooseAssistant(Codex), cx))
        .child(choice("setupClaude", "Claude Code", claude_desc, icons::AGENT, selected == Claude, Event::ChooseAssistant(Claude), cx))
        .child(choice("setupOpenAI", "OpenAI API", "Connect with your own OpenAI key.", icons::LOCK, selected == OpenAi, Event::ChooseAssistant(OpenAi), cx))
        .when(selected == OpenAi, |d| d.child(key(o, state, Assistant, "OpenAI API key", "setupAgentKey")))
        // Most accounts have none yet, so it is not offered to them.
        .when(selected == Included || answers, |d| {
            d.child(choice("setupIncluded", "Commit Bird", "AI answers included in your plan.", icons::AGENT, selected == Included, Event::ChooseAssistant(Included), cx))
        })
        // Only to sign in or see what is missing. It would push the next step out of view.
        .when(selected == Included && !answers, |d| d.child(crate::ui::account::panel(&state.account, false, |cmd| act(cx, Event::Manage(cmd)))))
        .when(o.codex == Some(false) || o.claude == Some(false), |d| d.child(button("checkCodex", "Check again", Event::Detect, cx).icon(icons::REFRESH)))
        .child(button("setupSkipAssistant", "Continue with transcription only", Event::SkipAssistant, cx).quiet())
        .child(note(match selected {
            Claude => "Claude Code uses your own account. Meeting requests have no coding tools.",
            Codex => "Codex uses your own account. You can set up an assistant later.",
            OpenAi => "Your key goes into the system credential store. The first request checks access.",
            Included => "Your question goes to Commit Bird and its AI provider with the meeting text it needs.",
        }))
}

fn transcription(o: &Onboarding, state: &AppState, cx: &Context<WorkspaceView>) -> Div {
    col().gap(px(11.)).child(heading("Set up transcription", "Choose a service to turn meeting audio into text."))
        .when(cfg!(target_os = "macos") && !state.speech.can_start(), |d| d.child(note(state.speech.hint())))
        .when(state.speech.can_start(), |d| d.child(choice("sttMac", "On-device", state.speech.hint(), icons::LISTEN, o.on_device, Event::OnDevice, cx)))
        .child(choice("sttIncluded", "Commit Bird", "Included transcription with your Commit Bird account.", icons::LISTEN, o.included, Event::Included, cx))
        .when(o.included, |d| d.child(crate::ui::account::panel(&state.account, false, |cmd|act(cx, Event::Manage(cmd)))))
        .child(choice("sttOpenAI", "OpenAI", "Use an OpenAI transcription key.", icons::AUDIO, !o.included && !o.on_device && !o.groq, Event::ChooseGroq(false), cx))
        .child(choice("sttGroq", "Groq", "Use a Groq transcription key.", icons::MIC, !o.included && !o.on_device && o.groq, Event::ChooseGroq(true), cx))
        .when(!o.included && !o.on_device, |d| d.child(key(o, state, Transcription, if o.groq { "Groq API key" } else { "OpenAI API key" }, "setupSpeechKey")))
        .when(!o.on_device || state.speech.can_start(), |d| d.child(note(if o.on_device {
            "Audio stays on this Mac. The first session may download language assets. Your assistant receives text when you ask for help or notes."
        } else {
            "When you start listening, the selected service receives meeting audio. The audio test stays on this computer."
        })))
}

fn audio_options(o: &Onboarding, audio: &crate::ui::audio::Readiness, cx: &Context<WorkspaceView>) -> Div {
    let testing = audio.testing();
    let mut options = col().gap(px(8.)).child(heading("Check your audio", "Choose what Commit Bird should listen to."));
    for (id, source, text, icon) in [
        ("testBoth", AudioSource::Both, "Include both sides of the conversation.", icons::AUDIO),
        ("testSystem", AudioSource::System, "Hear the other people on your call.", icons::LISTEN),
        ("testMic", AudioSource::Microphone, "Capture your voice or an in-person meeting.", icons::MIC),
    ] {
        if source != AudioSource::System && !crate::readiness::mic_supported() { continue; }
        options = options.child(choice(id, audio_label(source), text, icon, o.source == source, Event::Source(source), cx));
    }
    if !crate::readiness::mic_supported() { options = options.child(note(crate::readiness::MIC_LIMIT)); }
    let message = audio.setup_hint(o.source);
    options.child(col().items_center().gap(px(6.)).mt(px(4.))
        .child(crate::ui::audio::check_wave(audio).w(px(345.)))
        .child(kit::help(message).when(audio.heard(), |d| d.text_color(t::green_text()))
            .when(!audio.error.is_empty(), |d| d.text_color(t::red_text()))))
        .child(div().flex().justify_center().child({
            let test = button("setupTest", if testing { "Stop test" } else { "Test audio" }, Event::Test, cx)
                .icon(if testing { icons::STOP } else { icons::AUDIO });
            if audio.heard() { test.raised() } else { test.primary() }
        }))
}

fn audio_label(source: AudioSource) -> &'static str {
    match source {
        AudioSource::System => "System audio",
        AudioSource::Microphone => "Microphone",
        AudioSource::Both => "System audio + mic",
    }
}

pub(super) fn details(s: &AppState, step: Step) -> &'static str {
    match step {
        Assistant if !s.agent_ready && s.setting("STT_PROVIDER") == "included" => "Set up later",
        Assistant if s.setting("AGENT_PROVIDER") == "claude" => "Claude Code",
        Assistant if s.setting("AGENT_PROVIDER") == "codex" => "Codex CLI",
        Assistant if s.setting("AGENT_PROVIDER") == "cursor" => "Cursor",
        Assistant if s.setting("AGENT_PROVIDER") == "included" => "Commit Bird",
        Assistant => "OpenAI API",
        Transcription if s.setting("STT_PROVIDER") == "included" => "Commit Bird",
        Transcription if s.local_transcription() => "On-device",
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
    items.child(note("Start listening or choose Start Interview when everyone is ready."))
}

fn form(v: &WorkspaceView, step: Step, state: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let o = &v.onboarding;
    let edit = matches!(o.view, Edit(_));
    let body = match step {
        Assistant => assistant(o, state, cx),
        Transcription => transcription(o, state, cx),
        Audio => audio_options(o, &v.audio, cx),
        Finish => summary(state),
    };
    let next = if step == Finish { Event::Finish } else { Event::Next };
    let label = match step {
        Finish => "Open Meeting",
        Audio if v.audio.testing() && !v.audio.heard() => "Stop and save",
        Audio if !v.audio.heard() => "Save without test",
        _ if edit => "Save",
        _ => "Save and continue",
    };
    let unavailable = step == Assistant && !o.available();
    let save = button("setupNext", label, next, cx).large().disabled(state.busy || unavailable);
    let footer = row().pt(px(16.)).border_t_1().border_color(t::divider())
        .when(edit || step != Assistant, |d| d.child(button("setupBack", if edit { "Overview" } else { "Back" }, Event::Back, cx).quiet().icon(icons::BACK)))
        .when(!edit && step != Finish, |d| d.child(button("skipSetup", "Set up later", Event::Later, cx).quiet()))
        .child(div().flex_1())
        .child(if step == Audio && !v.audio.heard() { save.raised() } else { save.primary() });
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
            Assistant if o.codex == Some(true) && o.claude == Some(true) => "Codex and Claude Code detected",
            Assistant if o.claude == Some(true) => "Claude Code detected",
            Assistant if o.codex == Some(true) => "Codex CLI detected",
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
            let body = match o.view { Edit(step) => form(v, step, s, cx), _ => checklist(o, s, cx) };
            let body = col().min_h((window.viewport_size().height - px(134.) - shell::prompt_height(s)).max(px(0.))).justify_center()
                .items_center().child(body.w_full().max_w(px(550.)).flex_none());
            shell::window(v, s, shell::Frame::new(header, body), window, cx)
        }
        _ => {
            let h = (window.viewport_size().height - px(34.) - shell::prompt_height(s)).max(px(0.));
            let body = if let Guided(step) = o.view {
                div().flex().min_h(h).child(side(step, cx))
                    .child(col().flex_1().min_w_0().p(px(26.)).items_center().justify_center().child(form(v, step, s, cx)))
            } else {
                col().min_h(h).justify_center().child(sample::page(v, cx))
            };
            let pane = div().id("first-run").size_full().bg(t::page()).overflow_y_scroll().child(body);
            shell::full_window(v, s, pane, px(0.), window)
        }
    }
}

pub(in crate::ui) fn permissions(v: &WorkspaceView, s: &AppState, window: &Window) -> Div {
    use crate::access::Gate;
    use commit_bird_platform::permissions::{PermissionKind as Kind, PermissionStatus as Status};
    let mut panel = col().w_full().max_w(px(490.)).gap(px(18.))
        .child(row().child(img(crate::assets::app_tile(window.scale_factor())).size(px(38.))).child(wordmark(150.)));
    if let Gate::Missing(kind, status) = s.access {
        let (title, why) = match kind {
            Kind::Screen if !crate::readiness::mic_supported() => ("Allow screen and system audio", "Allow Commit Bird to capture screenshots and meeting audio. This Mac supports system audio only. Microphone capture requires macOS 15 or later. Restart if macOS asks."),
            Kind::Screen => ("Allow screen and system audio", "Commit Bird needs screen access for screenshots and meeting audio. Audio-only permission cannot capture screenshots. Restart the app if macOS asks."),
            Kind::Microphone if cfg!(windows) => ("Allow microphone access", "In Windows Settings, turn on microphone access for the device, apps and desktop apps. The last switch also applies to other desktop apps."),
            Kind::Microphone => ("Allow microphone access", "Allow Commit Bird to record your voice or mix it with meeting audio. No audio is recorded during setup."),
            Kind::Speech => ("Allow speech recognition", "Allow the bundled speech-transcribe helper to transcribe meetings on your Mac. This check does not download a model."),
        };
        panel = panel.child(kit::small(crate::access::progress(kind, s.speech))).child(heading(title, why));
        let hint = match status {
            Status::Restricted => "Access is restricted. Check device settings or contact your administrator.",
            Status::Unknown => "We couldn't verify this permission. Check your settings and try again.",
            Status::Denied => "Access is off. Enable it in privacy settings, then return here.",
            _ => "Grant access to continue. Your meeting setup will be preserved.",
        };
        panel = panel.child(kit::help(hint));
        let store = v.store.clone();
        let mut actions = row().flex_wrap();
        #[cfg(target_os = "macos")]
        if s.access.can_request(kind) {
            let owner = store.clone();
            actions = actions.child(kit::button("request-access", "Request access").primary().probe("requestAccess")
                .on_click(move |_,_,cx| owner.update(cx, |s,cx| s.request_device_access(kind, cx))));
        }
        actions = actions.child(kit::button("open-privacy", "Open privacy settings").raised().probe("openPrivacy")
            .on_click(v.act(Action::OpenPrivacy(kind))));
        panel = panel.child(actions.child(kit::button("retry-access", "Check again").primary().probe("retryAccess")
            .on_click(move |_,_,cx| store.update(cx, |s,cx| {
                if s.state.access == Gate::Missing(kind, status) { s.check_device_access(cx); }
            }))));
    } else {
        #[cfg(target_os = "macos")]
        let waiting = matches!(s.access, Gate::Requesting(_));
        #[cfg(not(target_os = "macos"))]
        let waiting = false;
        panel = panel.child(if waiting {
            heading("Waiting for permission…", "Respond to the macOS prompt. Commit Bird will check your settings again.")
        } else {
            heading("Checking device access…", "No meeting is being recorded during setup.")
        });
    }
    panel = panel.child(kit::button("quit-setup", "Quit Commit Bird").quiet().probe("quitSetup")
        .on_click(|_, window, cx| crate::windows::request_close(window, cx)));
    let pane = div().id("permission-setup").relative().child(probe("permissionSetup")).size_full().overflow_y_scroll().bg(t::page())
        .child(col().min_h((window.viewport_size().height - px(36.)).max(px(0.))).p(px(32.)).items_center().justify_center().child(panel));
    shell::full_window(v, s, pane, px(0.), window)
}
