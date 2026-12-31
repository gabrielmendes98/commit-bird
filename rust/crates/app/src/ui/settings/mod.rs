//! Settings: a view over the whole window. At the left the sections in groups, with a search; at
//! the right one section at a time, the way out, and a bar while something is not saved. Esc goes
//! back to the page that was open; what was typed stays in the form.
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::ui::{fields, github, people, shell};

mod agent;
pub(crate) mod checks;
mod code;
mod desktop;
mod form;
pub(in crate::ui) mod key;
mod meeting;
mod meeting_agent;
mod rooms;
mod shortcuts;
mod stealth;
mod transcription;
mod updates;

pub use form::SettingsForm;

/// For `state.json`: what the form shows of each shortcut.
pub fn shortcuts_on_the_form(form: &SettingsForm) -> serde_json::Value {
    shortcuts::on_the_form(&form.shortcuts)
}

/// How wide the control at the right of a row is, when it is a select.
const CONTROL: f32 = 280.;
/// The rows of the navigation, and the room at their sides.
const NAVIGATION: Pixels = px(237.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Agent,
    Transcription,
    MeetingAgent,
    Rooms,
    Meeting,
    Shortcuts,
    OverlayShortcuts,
    Stealth,
    Appearance,
    Desktop,
    Diagnostics,
    Updates,
    Github,
    People,
    Code,
}

const GROUPS: &[(&str, &[Section])] = &[
    ("Commit Bird", &[
        Section::Agent,
        Section::Transcription,
        #[cfg(feature = "meeting-agent")]
        Section::MeetingAgent,
        Section::Rooms,
        Section::Meeting,
    ]),
    ("App", &[Section::Appearance, Section::Shortcuts, Section::OverlayShortcuts, Section::Stealth, Section::Desktop, Section::Diagnostics, Section::Updates]),
    ("Development", &[Section::Github, Section::People, Section::Code]),
];

impl Section {
    /// Short name for the checks, its name, icon and sentence, and the settings in it for the search.
    fn about(self) -> (&'static str, &'static str, IconName, &'static str, &'static str) {
        match self {
            Self::Agent => ("agent", "AI agent", icons::AGENT, "Writes your answers and meeting notes. Changes count once you save them.", "provider model api key openai cursor codex claude code cli sign in included commit bird plan answers usage"),
            Self::Transcription => (
                "transcription",
                "Transcription",
                icons::AUDIO,
                "Turns speech into text, on this PC or with a service that gets short pieces of audio.",
                "account sign in usage plan subscription billing payment included speech provider api key audio source microphone system audio auto-answer language windows macos on-device permissions groq",
            ),
            Self::MeetingAgent => (
                "meeting-agent",
                "Meeting agent",
                icons::AGENT,
                "Sends a participant that everybody sees to a Google Meet, Microsoft Teams or Zoom meeting. It listens and brings back who said what.",
                "bot skribby vexa service api key address name transcript recording remote call google meet teams zoom",
            ),
            Self::Rooms => (
                "rooms",
                "Rooms",
                icons::ROOM,
                "Every project has a voice room for your team, on a server of your own. One of you can take the notes for everybody.",
                "livekit server address api key secret passphrase encryption voice call talk microphone headphones guest pass name",
            ),
            Self::Meeting => ("meeting", "Meeting and overlay", icons::WIDGET, "Check your audio, adjust the overlay and manage Meeting focus.", "opacity audio microphone speakers quick check device check meeting setup focus shortcut repository folders board detect calls prompts automatic detection snooze exclude apps browsers suggestions"),
            Self::Shortcuts => ("shortcuts", "Shortcuts", icons::KEYBOARD, "Click a shortcut, then press the new keys.", "keyboard keys hotkey session screen improve new chat screenshot stealth"),
            Self::OverlayShortcuts => (
                "overlay-shortcuts",
                "Overlay shortcuts",
                icons::MOVE,
                "They work while another app is in front, and while Commit Bird is busy.",
                "keyboard keys hotkey show hide center move scroll opacity",
            ),
            Self::Stealth => (
                "stealth",
                "Stealth mode",
                icons::STEALTH,
                if cfg!(target_os = "macos") {
                    "Hides the app from the Dock, Cmd+Tab and the menu bar. Clicks go through the overlay."
                } else {
                    "Hides the app from the taskbar, Alt+Tab and the tray. Clicks go through the overlay."
                },
                "screen-share protection hide dock menu bar",
            ),
            Self::Appearance => ("appearance", "Appearance", icons::APPEARANCE, "Choose how Commit Bird looks across all windows.", "theme mode color colour light dark auto system white original commit bird icon"),
            Self::Desktop => ("desktop", "Desktop", icons::DESKTOP, "Choose the overlay display and how the app starts.", "overlay display screen monitor open at login start"),
            Self::Diagnostics => ("diagnostics", "Diagnostics", icons::AUDIO, "Check devices and controls on this computer. No meeting is created.", "test mouse headset detection recovery microphone support report"),
            Self::Updates => ("updates", "Updates", icons::INFO, "Check for a new version and read release notes. Downloads start only when you choose.", "about install upgrade version download release diagnostics support export"),
            Self::Github => ("github", "GitHub accounts", icons::GITHUB, "Uses your GitHub sign-in on this PC and stores no password. It changes nothing there by itself.", "connect owner repository gh cli sign in"),
            Self::People => ("members", "Members", icons::MEMBERS, "Review collaborators and invite people to a connected project.", "people invite invitation team role collaborators"),
            Self::Code => ("code", "Code and reviews", icons::CODE, "Where the work on a ticket happens, and who writes and reviews the code.", "sessions folder shell terminal cli claude codex review"),
        }
    }

    #[cfg(test)]
    fn name(self) -> &'static str {
        self.about().1
    }

    /// Whether the search finds it: every word is in its name or in a setting of it.
    fn found(self, query: &str) -> bool {
        let (_, name, _, _, settings) = self.about();
        let text = format!("{name} {settings}").to_lowercase();
        query.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }

    /// By its short name, for the stills.
    pub fn named(id: &str) -> Option<Self> {
        sections().find(|s| s.about().0 == id)
    }
}

fn sections() -> impl Iterator<Item = Section> {
    GROUPS.iter().flat_map(|(_, sections)| sections.iter().copied())
}

/// Where the person is in Settings.
#[derive(Clone)]
pub struct Navigation {
    pub section: Section,
    /// The page to go back to.
    back: Page,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    /// A section with CLIs is on the screen, outside Meeting focus.
    shows_programs: bool,
}

impl Navigation {
    fn new(window: &mut Window, cx: &mut App) -> Self {
        Self { section: Section::default(), back: Page::Meeting, search: fields::new_input("", "Search", false, window, cx), scroll: ScrollHandle::new(), shows_programs: false }
    }

    fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            fields::on_enter(&self.search, window, cx, |this, _, cx| {
                let query = fields::input_value(&this.settings.place.search, cx);
                if let Some(first) = sections().find(|s| s.found(&query)) {
                    this.show_section(first, cx);
                }
            }),
        ]
    }

    /// Notes the page that is open, for the way back. True when the shells and CLIs come on the
    /// screen: by opening Settings or the section, by choosing a CLI as the agent, or
    /// because Meeting focus ended.
    pub fn follow(&mut self, page: Page, focus: bool, cli: bool) -> bool {
        if page != Page::Settings {
            self.back = page;
        }
        let section = self.section == Section::Code || (cli && self.section == Section::Agent);
        let shows = page == Page::Settings && section && !focus;
        let before = std::mem::replace(&mut self.shows_programs, shows);
        shows && !before
    }
}

/// Fields one under the other.
fn fields() -> Div {
    div().w_full().flex().flex_col().gap(px(24.))
}

/// A field with a line under it, one step smaller than what it holds.
fn field(control: impl IntoElement, help: impl Into<SharedString>) -> Div {
    div().w_full().flex().flex_col().gap(px(8.)).child(control).child(kit::small(help))
}

/// Under the field of a key that is kept outside the settings file.
fn key_help(saved: bool) -> &'static str {
    if saved { "Type a new key to replace the saved one." } else if cfg!(target_os = "macos") { "Your Mac stores this key in Keychain." } else { "Windows Credential Manager keeps it on this PC." }
}

/// Rows with their control at the right, under fields or on their own.
fn rows() -> Div {
    div().w_full().mt(px(8.))
}

/// A part of a section with a title of its own.
fn part(title: &'static str) -> Div {
    div().w_full().mt(px(40.)).child(kit::section_title(title).mb(px(8.)))
}

impl WorkspaceView {
    /// What a switch of the form does.
    fn edit(&self, set: fn(&mut SettingsForm, bool)) -> impl Fn(bool, &mut Window, &mut App) + 'static + use<> {
        let view = self.view.clone();
        move |on, _, cx| {
            let _ = view.update(cx, |v, cx| {
                set(&mut v.settings, on);
                cx.notify();
            });
        }
    }

    /// Esc and the close button: the page that was open, or a Home page while Meeting focus hides it.
    fn leave_settings(&mut self, cx: &mut Context<Self>) {
        let back = self.settings.place.back;
        let hidden = back.is_work() && self.store.read(cx).state.focus_active();
        let page = if hidden { self.shell.home_page() } else { back };
        Store::dispatch(&self.store, Action::OpenPage(page), cx);
    }

    /// The whole window while Settings is open.
    pub(in crate::ui) fn settings_window(&mut self, state: &AppState, window: &mut Window, cx: &mut Context<Self>) -> Div {
        people::dialogs(self, state, window, cx);
        let bar = self.settings_changed(state, cx).then(|| self.unsaved(state));
        let room = if bar.is_some() { t::UNSAVED + px(24.) } else { px(0.) };
        let view = cx.entity().downgrade();
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t::panel())
            .child(
                // What can be seen of the section, for the checks: above the bar.
                div().absolute().top_0().left_0().right_0().bottom(room).child(probe("page")),
            )
            .child(
                div().id("settings-section").size_full().overflow_y_scroll().track_scroll(&self.main_scroll).child(
                    // At the right there is always room for the way out.
                    div().pl(px(40.)).pr(px(80.)).pt(px(48.)).pb(px(48.) + room).child(div().w_full().max_w(t::SETTINGS).child(self.section(state, cx))),
                ),
            )
            .child(kit::scrollbar("settings-section".into(), &self.main_scroll))
            .child(
                div().absolute().top(px(48.)).left_0().right(px(24.)).flex().child(div().flex_1().max_w(px(40.) + t::SETTINGS + px(40.))).child(
                    kit::way_out("settings-close", "Esc").probe("settingsClose").on_click(cx.listener(|this, _, _, cx| this.leave_settings(cx))),
                ),
            )
            .children(bar.map(|bar| {
                // As wide as the form.
                let bar = div().absolute().left_0().right_0().bottom(px(20.)).pl(px(40.)).pr(px(80.)).child(div().w_full().max_w(t::SETTINGS).child(bar.occlude()));
                if crate::shots::active() {
                    return bar.into_any_element();
                }
                let slide = Animation::new(std::time::Duration::from_millis(180)).with_easing(ease_out_quint());
                bar.with_animation("unsaved-in", slide, |bar, done| bar.bottom(px(20. - 24. * (1. - done))).opacity(done)).into_any_element()
            }));
        let body = div().size_full().flex().child(self.navigation(state, window, cx)).child(content)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(checks::mouse))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(checks::mouse))
            .on_mouse_down(MouseButton::Right, cx.listener(checks::mouse));
        shell::full_window(self, state, body, room, window).on_key_up(cx.listener(|this, _, _, cx| this.store.update(cx, |store, cx| store.keys_released(cx)))).on_key_down(move |event: &KeyDownEvent, _, cx| {
            // A menu or a dialog took its Esc before (`windows::intercept_keys`).
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
                let _ = view.update(cx, |v, cx| if !checks::escape(v,cx) { v.leave_settings(cx) });
            }
        })
    }

    fn navigation(&self, state: &AppState, window: &Window, cx: &App) -> Div {
        // The rows and the section stand in the middle of a wide window, next to each other.
        let beside = NAVIGATION + px(24.);
        let width = beside + ((window.viewport_size().width - beside - px(40.) - t::SETTINGS - px(80.)) / 2.).max(px(0.));
        let place = &self.settings.place;
        let query = fields::input_value(&place.search, cx);
        let groups: Vec<_> = GROUPS.iter().map(|(name, sections)| (*name, sections.iter().copied().filter(|s| (*s != Section::Rooms || state.workbench.room.helper) && s.found(&query)).collect::<Vec<_>>())).filter(|(_, found)| !found.is_empty()).collect();
        let nothing = groups.is_empty();
        let row = |section: Section| {
            let (id, name, icon, ..) = section.about();
            let view = self.view.clone();
            kit::row(SharedString::from(format!("settings-{id}")), name).icon(icon).clear().selected(section == place.section).probe(format!("settings:{id}")).on_press(move |_, cx| {
                let _ = view.update(cx, |v, cx| v.show_section(section, cx));
            })
        };
        let list = div()
            .id("settings-navigation")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&place.scroll)
            .pt(px(48.))
            .pb(px(24.))
            .pl(px(8.))
            .pr(px(16.))
            .child(div().mb(px(16.)).child(kit::search_field(&place.search).probe("settingsSearch")))
            .children(groups.into_iter().enumerate().map(|(n, (name, sections))| {
                div()
                    .when(n > 0, |d| d.child(div().px(px(8.)).py(px(8.)).child(kit::divider())))
                    .child(kit::category(name).font_weight(t::WEIGHT_NAME))
                    .child(div().flex().flex_col().gap(t::ROW_GAP).children(sections.into_iter().map(row)))
            }))
            .when(nothing, |d| d.child(kit::help("No setting has these words.").px(px(8.))));
        div().flex_none().w(width).h_full().flex().justify_end().bg(t::chrome()).child(
            div()
                .w(beside)
                .h_full()
                .flex()
                .flex_col()
                .child(div().relative().flex_1().min_h_0().child(list).child(kit::scrollbar("settings-navigation".into(), &place.scroll)))
                // A running session can be paused and ended from every page.
                .children(shell::session_box(self, state).map(|session| div().flex_none().pl(px(8.)).pr(px(16.)).pb(px(16.)).child(session))),
        )
    }

    fn section(&self, state: &AppState, cx: &mut Context<Self>) -> Div {
        let section = self.settings.place.section;
        let (_, title, icon, sentence, _) = section.about();
        let entity = cx.entity();
        div()
            .child(
                kit::section_intro(icon, title, sentence)
                    .pb(px(20.))
                    .mb(px(24.))
                    .border_b_1()
                    .border_color(t::divider()),
            )
            .child(match section {
                Section::Agent => agent::section(self, state, cx),
                Section::Transcription => transcription::section(self, state, cx),
                Section::MeetingAgent => meeting_agent::section(self, state, cx),
                Section::Rooms => rooms::section(self, state),
                Section::Meeting => meeting::section(self, cx),
                Section::Shortcuts => shortcuts::section(self, shortcuts::SHORTCUTS, cx),
                Section::OverlayShortcuts => shortcuts::section(self, shortcuts::OVERLAY_SHORTCUTS, cx),
                Section::Stealth => stealth::section(self, state),
                Section::Appearance => desktop::appearance(self, cx),
                Section::Desktop => desktop::section(self),
                Section::Diagnostics => checks::section(self, state, cx),
                Section::Updates => updates::section(self, state),
                Section::Github => github::settings_section(self, state),
                Section::People => people::settings_section(self, state, &entity, cx),
                Section::Code => code::section(self, state),
            })
    }

    /// The bar while something is not saved: what saving does now, or why it waits.
    fn unsaved(&self, state: &AppState) -> Div {
        let blocked = state.busy || state.listening || state.session_started_at.is_some();
        let text = if state.listening {
            "Stop listening before saving settings."
        } else if state.session_started_at.is_some() {
            "End the session before saving settings."
        } else if state.busy {
            "Wait for the current action to finish."
        } else {
            "You have unsaved changes."
        };
        let (reset, save) = (self.view.clone(), self.view.clone());
        kit::unsaved_bar(text)
            .child(kit::button("reset-settings", "Reset").link().probe("resetSettings").on_click(move |_, window, cx| {
                let _ = reset.update(cx, |v, cx| v.reset_settings(window, cx));
            }))
            .child(kit::button("save-settings", "Save settings").save().disabled(blocked).probe("saveSettings").on_click(move |_, _, cx| {
                let _ = save.update(cx, |v, cx| v.save_settings(cx));
            }))
    }
}

/// A still: one section. `unsaved`: another model is chosen and not saved. `recording`: a shortcut
/// waits for its keys, and another one has keys that are taken.
pub fn open_for_still(view: &mut WorkspaceView, section: Section, unsaved: bool, recording: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    view.show_section(section, cx);
    if unsaved {
        fields::set_select(&view.settings.model, None, "gpt-6-luna", window, cx);
    }
    if recording {
        view.shortcut_pressed("CLEAR_CHAT_HOTKEY", &crate::recorder::Press::Taken("Alt+Shift+I".into()), cx);
        view.shortcut_pressed("SETTINGS_HOTKEY", &crate::recorder::Press::Off, cx);
        view.store.update(cx, |store, cx| store.record_shortcut("HOTKEY", cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_section_is_in_the_navigation_once_and_the_search_finds_its_settings() {
        let ids: std::collections::BTreeSet<_> = sections().map(|s| s.about().0).collect();
        let count = if crate::agents::CAN_SEND_AGENT { 15 } else { 14 };
        assert_eq!((sections().count(), ids.len()), (count, count));
        let found = |query: &str| sections().filter(|s| s.found(query)).map(Section::name).collect::<Vec<_>>();
        assert_eq!(found("").len(), count);
        assert_eq!(found("Opacity"), ["Meeting and overlay", "Overlay shortcuts"]);
        if crate::agents::CAN_SEND_AGENT {
            assert_eq!(found("api key"), ["AI agent", "Transcription", "Meeting agent", "Rooms"]);
        } else {
            assert_eq!(found("api key"), ["AI agent", "Transcription", "Rooms"]);
            assert_eq!(Section::named("meeting-agent"), None);
            assert!(found("Skribby").is_empty());
        }
        assert_eq!(found("livekit"), ["Rooms"]);
        assert_eq!(found("codex"), ["AI agent", "Code and reviews"]);
        assert_eq!(found("theme"), ["Appearance"]);
        assert_eq!(found("dark mode"), ["Appearance"]);
        assert_eq!(found("claude"), ["AI agent", "Code and reviews"]);
        assert!(found("nothing like it").is_empty());
        assert_eq!(Section::named("members"), Some(Section::People));
    }
}
