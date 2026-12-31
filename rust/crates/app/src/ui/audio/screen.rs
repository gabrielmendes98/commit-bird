use super::*;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::{home, kit::icons, probe::probe, shell};
use gpui_kit::prelude::FluentBuilder as _;

fn col() -> Div {
    div().flex().flex_col().min_w_0()
}
fn row() -> Div {
    div().flex().items_center().gap(px(8.)).min_w_0()
}

fn button(id: &'static str, label: &'static str, event: Event, cx: &Context<WorkspaceView>) -> kit::Button {
    kit::button(id, label).probe(id).on_click(act(cx, event))
}

pub(in crate::ui) fn check_wave(audio: &Readiness) -> Div {
    home::commit_bird_wave(audio.preview.clone())
}

fn label(k: CaptureDevice) -> &'static str {
    if k == Microphone { "Microphone" } else { "System audio" }
}

fn title(kind: CaptureDevice, state: Status) -> &'static str {
    match (kind, state) {
        (Microphone, Status::Offline) => "Microphone disconnected",
        (System, Status::Offline) => "System audio disconnected",
        (Microphone, Status::Stalled) => "Microphone stopped sending audio",
        (System, Status::Stalled) => "No audio frames from this output",
        (Microphone, _) => "No microphone signal yet",
        (System, _) => "No system audio yet",
    }
}

fn hint(k: CaptureDevice, status: Status) -> &'static str {
    match (k, status) {
        (_, Status::Offline | Status::Stalled) => "Reconnect the device or choose another one.",
        (Microphone, _) => "Speak and check your headset’s mute button.",
        (System, _) => "Play sound and check the call’s output device.",
    }
}

fn device_picker(v: &WorkspaceView, k: CaptureDevice, large: bool, cx: &Context<WorkspaceView>) -> kit::Button {
    let a = &v.audio;
    let picked = v.store.read(cx).audio_devices.get(k).clone();
    let choices = a.inventory.available.get(k).clone();
    let current = a
        .inputs
        .names
        .get(k)
        .clone()
        .or_else(|| picked.as_ref().or(a.inventory.defaults.get(k).as_ref()).map(|d| d.name.clone()))
        .unwrap_or_else(|| if a.scanning { "Checking devices…" } else { DEFAULT_DEVICE }.into());
    let limit = if large { 31 } else { 24 };
    let caption = if current.chars().count() > limit {
        format!("{}…", current.chars().take(limit - 1).collect::<String>())
    } else {
        current.clone()
    };
    let key = if k == Microphone { "audioMicDevice" } else { "audioSystemDevice" };
    let weak = cx.entity().downgrade();
    let picker = kit::button(key, caption).probe(key).tip(kit::Tip::new(current)).menu(move |_, _| {
        let mut rows = vec![];
        for (i, choice) in std::iter::once(None).chain(choices.iter().cloned().map(Some)).enumerate() {
            let selected = picked.as_ref().map(|d| &d.id) == choice.as_ref().map(|d| &d.id);
            let name = choice.as_ref().map_or(DEFAULT_DEVICE, |d| d.name.as_str()).to_string();
            let view = weak.clone();
            rows.push(
                kit::menu_row(name)
                    .checked(selected)
                    .probe(format!("{key}:{i}"))
                    .on_pick(move |_, cx| {
                        let _ = view.update(cx, |v, cx| {
                            change(v, Event::Device(k, choice.clone()), cx);
                            cx.notify();
                        });
                    })
                    .into(),
            );
        }
        let view = weak.clone();
        rows.push(kit::menu_separator());
        rows.push(
            kit::menu_row("Refresh devices")
                .icon(icons::REFRESH)
                .probe("refreshDevices")
                .on_pick(move |_, cx| {
                    let _ = view.update(cx, |v, cx| {
                        scan(v, cx);
                        cx.notify();
                    });
                })
                .into(),
        );
        rows
    });
    if large { picker.full() } else { picker.quiet() }
}

fn status(a: &Readiness, kind: CaptureDevice) -> Div {
    let state = *a.statuses.get(kind);
    let (text, tone, icon) = match state {
        Status::Idle if a.testing() => ("Starting", t::muted(), icons::CLOCK),
        Status::Idle => ("Untested", t::muted(), icons::INFO),
        Status::Checking => ("Checking", t::muted(), icons::CLOCK),
        Status::Detected => ("Detected", t::green_text(), icons::DONE),
        Status::Quiet => ("Quiet", t::muted(), icons::AUDIO),
        Status::Silent => ("Silent", t::yellow_text(), icons::WARNING),
        Status::Offline => ("Offline", t::red_text(), icons::ERROR),
        Status::Stalled => ("No frames", t::yellow_text(), icons::WARNING),
    };
    row().gap(px(5.)).flex_none().type_small().text_color(tone).child(kit::icon(icon, 15.)).child(text)
}

fn meter(a: &Readiness, k: CaptureDevice, large: bool) -> Div {
    let key = if k == Microphone { "micWave" } else { "systemWave" };
    let d = row().relative().h(px(28.)).gap(px(3.)).child(probe(key));
    let d = if large { d.w_full() } else { d.w(px(107.)).flex_none() };
    if let Some(wave) = a.traces.get(k) {
        d.child(wave.clone())
    } else {
        d.children(
            (0..if large { 30 } else { 18 }).map(|_| div().flex_1().h(px(if large { 8. } else { 3. })).rounded(px(2.)).bg(t::border())),
        )
    }
}

fn device(v: &WorkspaceView, s: &AppState, kind: CaptureDevice, large: bool, cx: &Context<WorkspaceView>) -> Div {
    let a = &v.audio;
    if kind == Microphone && !crate::readiness::mic_supported() {
        return row().px(px(14.)).child(kit::help(crate::readiness::MIC_LIMIT));
    }
    let icon = if kind == Microphone { icons::MIC } else { icons::LISTEN };
    let name = div().font_weight(t::WEIGHT_NAME).child(label(kind));
    let line = row().py(px(6.)).px(px(14.)).gap(px(12.));
    if !audio::enabled(s.audio_source(), kind) {
        let id = if kind == Microphone { "enableMic" } else { "enableSystem" };
        return line
            .text_color(t::muted())
            .child(kit::icon(icon, 18.))
            .child(name)
            .child("off")
            .child(div().flex_1())
            .child(button(id, "Enable", Event::Source(AudioSource::Both), cx).raised().disabled(s.busy));
    }
    let pick = device_picker(v, kind, large, cx);
    if large {
        col()
            .gap(px(4.))
            .child(row().child(kit::icon(icon, 18.)).child(name).child(div().flex_1()).child(status(a, kind)))
            .child(pick)
            .child(meter(a, kind, true))
    } else {
        let shade = if a.statuses.get(kind).issue() { t::mention() } else { t::hover() };
        line.child(row().flex_none().justify_center().size(px(34.)).bg(shade).rounded(t::RADIUS_8).child(kit::icon(icon, 18.)))
            .child(col().flex_1().items_start().child(name.ml(px(8.))).child(pick))
            .child(meter(a, kind, false))
            .child(row().justify_end().w(px(89.)).flex_none().child(status(a, kind)))
    }
}

fn message(a: &Readiness) -> String {
    if !a.error.is_empty() {
        return a.error.clone();
    }
    if !a.scan_error.is_empty() {
        return a.scan_error.clone();
    }
    if let Some((k, status)) = a.issue() {
        if a.returned(k).is_some() {
            return format!("{} is back. Reconnect to continue on the same device.", label(k));
        }
        return hint(k, status).into();
    }
    if a.live && a.inventory_changed {
        return "Devices changed. Your meeting is still using the selected inputs.".into();
    }
    if a.live {
        return "You can switch devices without ending this meeting.".into();
    }
    if a.testing() {
        return match a.source {
            Some(AudioSource::Both) => "Speak and play audio on your PC.",
            Some(AudioSource::Microphone) => "Speak into your microphone.",
            _ => "Play sound on this PC.",
        }
        .into();
    }
    if a.heard() { "Sound detected on all selected inputs.".into() } else { "12-second local test. Nothing saved or sent.".into() }
}

fn test_button(a: &Readiness, cx: &Context<WorkspaceView>) -> kit::Button {
    let label = if a.testing() || a.preview.is_some() {
        "Stop test"
    } else if a.source.is_some() {
        "Test again"
    } else {
        "Test audio"
    };
    button("audioTest", label, Event::Test, cx).raised().icon(if a.testing() { icons::STOP } else { icons::AUDIO })
}

fn tray(v: &WorkspaceView, s: &AppState, cx: &Context<WorkspaceView>) -> Div {
    let a = &v.audio;
    let live = s.listening;
    let issue = a.issue();
    let warning = issue.is_some() || !a.error.is_empty() || !a.scan_error.is_empty();
    let mut banner = row()
        .px(px(14.))
        .py(px(9.))
        .bg(if warning { t::mention() } else { t::input() })
        .child(kit::icon(
            if warning {
                icons::WARNING
            } else if a.testing() {
                icons::AUDIO
            } else {
                icons::INFO
            },
            16.,
        ))
        .child(kit::help(message(a)).flex_1().when(warning, |d| d.text_color(t::yellow_text())));
    if live {
        if let Some((k, _)) = issue {
            banner = banner.child(button("audioRetry", "Reconnect", Event::Retry(k, a.generation), cx).raised().disabled(s.busy));
        } else {
            banner = banner.child(button("audioRefresh", "Refresh devices", Event::Scan, cx).quiet());
        }
    } else {
        banner = banner.child(test_button(a, cx));
    }
    let mut panel =
        col().w_full().flex_none().rounded(t::RADIUS_12).overflow_hidden().bg(t::card()).border_1().border_color(t::border_panel());
    if live {
        let mut head = row()
            .px(px(14.))
            .py(px(7.))
            .bg(t::panel())
            .child(div().font_weight(t::WEIGHT_NAME).child("Audio inputs"))
            .child(div().flex_1());
        if s.audio_source() == AudioSource::Both {
            if issue.is_none() {
                head =
                    head.child(button("audioMicOnly", "Use mic only", Event::Source(AudioSource::Microphone), cx).quiet().disabled(s.busy));
            }
            let (target, label) = if matches!(issue, Some((System, _))) {
                (AudioSource::Microphone, "Use mic only")
            } else {
                (AudioSource::System, "Use system only")
            };
            head = head.child(button("audioSingle", label, Event::Source(target), cx).quiet().disabled(s.busy));
        }
        panel = panel.child(head.child(button("audioDone", "Done", Event::Close, cx).raised()));
    }
    panel.child(device(v, s, Microphone, false, cx)).child(kit::divider()).child(device(v, s, System, false, cx)).child(banner)
}

pub(in crate::ui) fn launchers(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    let s = &view.store.read(cx).state;
    let blocked = if s.session_open() || s.workbench.room.active().is_some() || s.busy || s.chat_active {
        Some("Finish the current session or request first.")
    } else if view.settings_changed(s, cx) {
        Some("Save or reset your settings first.")
    } else {
        None
    };
    row().flex_wrap()
        .child(button("quickCheck", "Quick check", Event::Open(Panel::Quick), cx).raised().blocked(blocked))
        .child(button("meetingPrep", "Device check", Event::Open(Panel::Prep), cx).raised().blocked(blocked))
}

pub(in crate::ui) fn repair(cx: &Context<WorkspaceView>) -> kit::Button {
    button("meetingPrep", "Check devices", Event::Open(Panel::Prep), cx).raised().icon(icons::SETTINGS)
}

pub(in crate::ui) fn header(v: &WorkspaceView, s: &AppState, cx: &Context<WorkspaceView>) -> kit::Button {
    let open = v.audio.panel == Panel::Monitor;
    let issue = v.audio.issue();
    let (text, icon) = if open {
        ("Close audio", icons::UP)
    } else if let Some((k, _)) = issue {
        (if k == Microphone { "Check mic" } else { "Check output" }, icons::WARNING)
    } else {
        ("Audio", icons::AUDIO)
    };
    let edit = if s.listening { Panel::Monitor } else { Panel::Prep };
    button("audioMonitor", text, if open { Event::Close } else { Event::Open(edit) }, cx).quiet().icon(icon).on(open || issue.is_some())
}

pub(in crate::ui) fn live_panel(v: &WorkspaceView, s: &AppState, cx: &Context<WorkspaceView>) -> Option<Div> {
    let a = &v.audio;
    if !s.listening {
        return None;
    }
    let holder = col().flex_none().mx(px(17.)).mt(px(12.)).mb(px(6.)).items_center();
    if a.panel == Panel::Monitor {
        return Some(holder.child(tray(v, s, cx).max_w(px(748.))));
    }
    let (kind, status) = a.issue().filter(|issue| Some(*issue) != a.dismissed)?;
    let other = if kind == Microphone { System } else { Microphone };
    let returned = a.returned(kind).is_some();
    let text = if returned {
        "Your device is back. Reconnect to resume this input."
    } else if *a.statuses.get(other) == Status::Detected {
        if other == System { "System audio is still coming through." } else { "Your microphone is still picking up sound." }
    } else {
        hint(kind, status)
    };
    let line = row()
        .w_full()
        .max_w(px(800.))
        .rounded(t::RADIUS_12)
        .p(px(12.))
        .gap(px(12.))
        .bg(t::mention())
        .border_1()
        .border_color(t::wash_border(t::yellow()))
        .child(kit::icon(if kind == Microphone { icons::MIC_OFF } else { icons::LISTEN_OFF }, 20.).text_color(t::yellow_text()))
        .child(
            col()
                .flex_1()
                .child(div().font_weight(t::WEIGHT_NAME).text_color(t::yellow_text()).child(title(kind, status)))
                .child(kit::help(text)),
        )
        .child(
            if returned {
                button("audioReconnect", "Reconnect", Event::Retry(kind, a.generation), cx).primary().disabled(s.busy)
            } else {
                button("audioRepair", if kind == Microphone { "Check mic" } else { "Check output" }, Event::Open(Panel::Monitor), cx).primary()
            },
        )
        .child(
            kit::icon_button("dismiss-audio", icons::CLOSE, "Dismiss audio warning").probe("dismissAudio").on_click(act(cx, Event::Hide)),
        );
    Some(holder.child(line))
}

fn start(v: &WorkspaceView, s: &AppState, cx: &Context<WorkspaceView>) -> kit::Button {
    if !s.transcription_ready() {
        return kit::button("audio-settings", "Open settings")
            .primary()
            .icon(icons::SETTINGS)
            .on_click(v.act(Action::OpenPage(Page::Settings)));
    }
    let label = if s.session_open() { "Resume audio" } else { "Start listening" };
    button("capture", label, Event::Start, cx).icon(icons::AUDIO).large().primary().disabled(s.busy).shortcut(s.setting("HOTKEY"))
}

fn privacy() -> Div {
    row().type_small().text_color(t::help()).child(kit::icon(icons::LOCK, 14.)).child("Local test · Nothing saved or sent")
}

pub(in crate::ui) fn quick(v: &WorkspaceView, s: &AppState, window: &Window, cx: &Context<WorkspaceView>) -> Div {
    let a = &v.audio;
    let two = s.audio_source() == AudioSource::Both;
    let detail = if !s.transcription_ready() {
        "You can test audio here. Add a transcription key to start listening."
    } else if two {
        "Microphone on the left · System audio on the right"
    } else {
        "Check what Commit Bird can hear before you start."
    };
    let room = shell::body_height(window, s) - if window.viewport_size().width < t::PEOPLE_FROM { px(112.) } else { px(72.) };
    let compact = room < px(440.);
    col()
        .w_full()
        .min_h(room.max(px(0.)))
        .items_center()
        .justify_center()
        .gap(px(if compact { 6. } else { 12. }))
        .child(check_wave(a).w(px(345.)))
        .child(
            col()
                .gap(px(5.))
                .items_center()
                .when(!compact, |d| {
                    d.child(div().type_display().text_color(t::strong()).child(if a.issue().is_some() {
                        "Check your audio"
                    } else {
                        "Ready when you are"
                    }))
                })
                .child(kit::help(detail)),
        )
        .child(row().child(start(v, s, cx)).child(button("closeCheck", "Quick check", Event::Close, cx).raised().icon(icons::UP)))
        .child(tray(v, s, cx).max_w(px(532.)))
        .child(
            row().child(privacy()).child(button("meetingPrep", "Device check", Event::Open(Panel::Prep), cx).quiet().icon(icons::SETTINGS)),
        )
}

pub(in crate::ui) fn prep(v: &WorkspaceView, s: &AppState, window: &Window, cx: &Context<WorkspaceView>) -> Div {
    let a = &v.audio;
    let mut source = row().p(px(4.)).bg(t::chrome()).rounded(t::RADIUS_8).gap(px(3.));
    for (id, text, choice) in [
        ("chooseBoth", "Both", AudioSource::Both),
        ("chooseMic", "Microphone", AudioSource::Microphone),
        ("chooseSystem", "System audio", AudioSource::System),
    ] {
        if choice != AudioSource::System && !crate::readiness::mic_supported() { continue; }
        source = source.child(
            div()
                .flex_1()
                .child(button(id, text, Event::Source(choice), cx).quiet().on(s.audio_source() == choice).full().disabled(s.busy)),
        );
    }
    let inputs = col().flex_1().gap(px(15.)).child(source).child(device(v, s, Microphone, true, cx)).child(device(v, s, System, true, cx));
    let (summary, tone) = if !a.error.is_empty() {
        ("Check your device", t::yellow_text())
    } else if let Some((k, status)) = a.issue() {
        (title(k, status), t::yellow_text())
    } else if a.heard() {
        ("Audio detected", t::green_text())
    } else if a.testing() {
        ("Checking audio…", t::strong())
    } else {
        ("Check your audio", t::strong())
    };
    let width = (shell::body_width(window) * 0.395).min(px(286.));
    let check = col()
        .w(width)
        .flex_none()
        .items_center()
        .justify_center()
        .text_center()
        .gap(px(12.))
        .p(px(14.))
        .bg(t::chrome())
        .rounded(t::RADIUS_12)
        .child(check_wave(a).w(width - px(29.)))
        .child(div().type_heading().text_color(tone).child(summary))
        .child(kit::help(message(a)))
        .child(test_button(a, cx));
    let stt = if !s.transcription_ready() {
        "Set up in Settings"
    } else if s.local_transcription() {
        "On-device"
    } else if s.setting("STT_PROVIDER") == "included" {
        "Commit Bird"
    } else if s.setting("STT_PROVIDER") == "groq" {
        "Groq"
    } else {
        "OpenAI"
    };
    let agent = match s.setting("AGENT_PROVIDER").as_str() { "codex" => "Codex CLI", "claude" => "Claude Code", "cursor" => "Cursor", "included" => "Commit Bird", _ => "OpenAI API" };
    let providers = row()
        .child(kit::icon(icons::TRANSCRIPT, 16.))
        .child(kit::help("Transcription"))
        .child(stt)
        .child(kit::icon(icons::CODE, 16.).ml(px(14.)))
        .child(kit::help("Assistant"))
        .child(agent);
    let agent = cx.entity();
    let auto = cx.entity();
    let panel = col()
        .w_full()
        .max_w(px(732.))
        .gap(px(15.))
        .child(
            col()
                .gap(px(5.))
                .child(row().child(img(crate::assets::brand_bird()).size(px(30.)))
                    .child(div().type_display().text_color(t::strong()).child("Device check")))
                .child(kit::help("System audio captures all sound on the selected output. Let everyone know before listening.")),
        )
        .when(crate::agents::CAN_SEND_AGENT && !s.session_open() && s.workbench.agent.active().is_none(), |d| d.child(
            row().bg(t::chrome()).p(px(4.)).rounded(t::RADIUS_8)
                .child(div().flex_1().child(kit::button("local-listener", "Background listener").full().icon(icons::LISTEN).quiet().on(true)))
                .child(div().flex_1().child(kit::button("prep-agent", "Meeting agent").full().icon(icons::AGENT).quiet().probe("prepAgent")
                    .on_click(move |_, window, cx| home::open_agent(&agent, window, cx))))))
        .child(div().flex().gap(px(22.)).child(inputs).child(check))
        .when(crate::tray::available(cx), |d| d.child(
            kit::checkbox("auto-tray", v.audio.to_tray, "Move to the system tray when listening starts")
                .probe("autoTray").on_change(move |on, _, cx| auto.update(cx, |v, cx| { v.audio.to_tray = on; cx.notify(); }))))
        .child(kit::divider())
        .child(providers)
        .child(kit::divider())
        .child(
            row()
                .child(privacy())
                .child(div().flex_1())
                .child(button("closePrep", "Back", Event::Close, cx).quiet())
                .child(start(v, s, cx)),
        );
    col().w_full().min_h(shell::body_height(window, s)).items_center().justify_center().child(panel)
}
