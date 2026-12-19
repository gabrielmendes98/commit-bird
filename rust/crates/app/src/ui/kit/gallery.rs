//! The shot `KIT`: every control of the kit in every state, on one page. It is the reference for
//! who builds a page (`meeting-copilot.exe --shot KIT --out kit.png`), and never shown in the app.
use gpui_kit::component::input::{InputState, TextareaState};

use super::*;
use crate::ui::fields;

const LOOKS: [(&str, Look); 4] = [("Rest", Look::Rest), ("Hover", Look::Hover), ("Pressed", Look::Pressed), ("Focus", Look::Focus)];

pub struct Gallery {
    pub scroll: ScrollHandle,
    list: ScrollHandle,
    empty: Entity<InputState>,
    filled: Entity<InputState>,
    key: Entity<InputState>,
    search: Entity<InputState>,
    area: Entity<TextareaState>,
    code: Entity<TextareaState>,
    select: fields::SelectBox,
    none: fields::SelectBox,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let options = || vec![Opt::new("a", "All projects"), Opt::new("b", "Checkout")];
        Self {
            scroll: ScrollHandle::new(),
            list: ScrollHandle::new(),
            empty: fields::new_input("", "Project name", false, window, cx),
            filled: fields::new_input("Checkout", "", false, window, cx),
            key: fields::new_input("not a real key", "", true, window, cx),
            search: fields::new_input("", "Search saved meetings", false, window, cx),
            area: fields::new_textarea("Project Falcon ships the new checkout on Friday.\nPriya owns payments; Marco owns support.", "", window, cx),
            code: fields::new_textarea("gh auth refresh -s admin:org", "", window, cx),
            select: fields::new_select(options(), "a", window, cx),
            none: fields::new_select(options(), "", window, cx),
        }
    }
}

/// A group of samples under its name.
fn part(name: &'static str) -> Div {
    div().flex().flex_col().gap(px(12.)).child(section_title(name))
}

fn line() -> Div {
    div().flex().items_center().gap(px(12.))
}

/// A word for the sample after it.
fn of(word: &'static str, width: f32) -> Div {
    div().w(px(width)).flex_none().type_small().text_color(t::muted()).child(word)
}

fn buttons() -> Div {
    type Kind = fn(Button) -> Button;
    let kinds: [(&'static str, Kind); 7] = [
        ("Primary", |b| b.primary()),
        ("Save", |b| b.save()),
        ("Danger", |b| b.danger()),
        ("Secondary", |b| b),
        ("Raised", |b| b.raised()),
        ("Quiet", |b| b.quiet()),
        ("Link", |b| b.link()),
    ];
    part("Buttons")
        .child(line().gap(px(4.)).child(of("", 68.)).children([("Rest", 80.), ("Hover", 80.), ("Pressed", 80.), ("Focus", 80.), ("Working", 100.), ("Disabled", 80.)].map(|(w, width)| of(w, width))))
        .children(kinds.into_iter().map(|(name, kind)| {
            let sample = |word: &str| kind(button(SharedString::from(format!("{name}-{word}")), "Listen"));
            let cell = |b: Button, width: f32| div().w(px(width)).flex_none().flex().child(b);
            line()
                .gap(px(4.))
                .child(of(name, 68.))
                .children(LOOKS.map(|(word, look)| cell(sample(word).look(look), 80.)))
                .child(cell(sample("works").working(true), 100.))
                .child(cell(sample("off").disabled(true), 80.))
        }))
        .child(
            line()
                .child(button("k-large", "Create project").primary().large())
                .child(button("k-large2", "Cancel").raised().large())
                .child(button("k-icon", "Listen").primary().icon(icons::LISTEN).shortcut("Ctrl+Shift+\\"))
                .child(button("k-menu", "More").raised().menu(|_, _| vec![])),
        )
        .child(line().child(button("k-on", "Change").quiet().on(true).icon(icons::CHOSEN)).child(button("k-on2", "Reference").quiet().icon(icons::NOT_CHOSEN)))
}

fn small_controls() -> Div {
    part("Icon buttons, switch, checkbox, radio")
        .child(
            line()
                .children(LOOKS.map(|(word, look)| icon_button(SharedString::from(format!("i-{word}")), icons::REFRESH, "Refresh").look(look)))
                .child(icon_button("i-on", icons::FOCUS, "Focus").on(true))
                .child(icon_button("i-danger", icons::DELETE, "Delete").danger().look(Look::Hover))
                .child(icon_button("i-filled", icons::PAUSE, "Pause").filled())
                .child(icon_button("i-filled2", icons::END, "End").filled().danger().size(40., 20.))
                .child(icon_button("i-busy", icons::REFRESH, "Refresh").working(true))
                .child(icon_button("i-off", icons::REFRESH, "Refresh").disabled(true)),
        )
        .child(
            line()
                .child(switch("s-off", false))
                .child(switch("s-on", true))
                .child(switch("s-hover", false).look(Look::Hover))
                .child(switch("s-focus", true).look(Look::Focus))
                .child(switch("s-disabled", false).disabled(true))
                .child(switch("s-disabled-on", true).disabled(true))
                .child(switch("s-label", false).label("Use screen context")),
        )
        .child(
            line()
                .gap(px(20.))
                .child(checkbox("c-off", false, "Off"))
                .child(checkbox("c-on", true, "On"))
                .child(checkbox("c-hover", false, "Hover").look(Look::Hover))
                .child(checkbox("c-focus", true, "Focus").look(Look::Focus))
                .child(checkbox("c-disabled", true, "Disabled").disabled(true)),
        )
        .child(checkbox("c-help", true, "acme-tools/checkout-api").help("Private, you can push to it"))
        .child(radio_row("r-on", true, "Codex CLI").help("Runs on this PC with your login"))
        .child(radio_row("r-hover", false, "Claude Code").look(Look::Hover))
        .child(radio_row("r-focus", false, "Keyboard focus").look(Look::Focus))
        .child(radio_row("r-off", false, "Not on this PC").disabled(true))
}

fn words() -> Div {
    let sample = |name: &'static str, words: Div| line().items_baseline().child(of(name, 68.)).child(words.child("The release stays paused"));
    part("Type, tags, counts, pictures")
        .child(sample("display", div().type_display().text_color(t::strong())))
        .child(sample("title", div().type_title().text_color(t::strong())))
        .child(sample("heading", div().type_heading().text_color(t::strong())))
        .child(sample("body", div().type_body().text_color(t::text())))
        .child(sample("label", div().type_label().text_color(t::help())))
        .child(sample("small", div().type_small().text_color(t::muted())))
        .child(sample("code", div().type_code().text_color(t::text())))
        .child(
            line()
                .flex_wrap()
                .child(tag("Plain", Tone::Plain))
                .child(tag("Info", Tone::Info))
                .child(icon_tag(icons::CHECK, "Ready", Tone::Good))
                .child(icon_tag(icons::WARNING, "Needs approval", Tone::Warn))
                .child(icon_tag(icons::ERROR, "Failed", Tone::Bad))
                .child(chip("checkout-api"))
                .child(badge(2))
                .child(badge(120))
                .child(count(6))
                .child(keys("Ctrl+Shift+K")),
        )
        .child(line().children([("Ready", Status::Ready), ("Live", Status::Live), ("Working", Status::Working), ("Quiet", Status::Quiet), ("Offline", Status::Offline)].map(|(name, status)| {
            div().flex().items_center().gap(px(6.)).child(status_dot(status, 10., t::page())).child(small(name))
        })))
        .child(
            line()
                .child(avatar("Priya Nair", 80.).status(Status::Ready, t::page()))
                .child(avatar("bob", 40.).status(Status::Live, t::page()))
                .child(avatar("acme-tools", 40.))
                .child(avatar("carol", 32.).status(Status::Offline, t::page()))
                .child(avatar("This PC", 32.).icon(icons::DESKTOP).status(Status::Ready, t::page()))
                .child(avatar("dan", 24.))
                .child(spinner(20.)),
        )
}

fn colours() -> Div {
    let all: [(&'static str, Rgba); 20] = [
        ("chrome", t::chrome()),
        ("page", t::page()),
        ("panel", t::panel()),
        ("card", t::card()),
        ("menu", t::menu()),
        ("input", t::input()),
        ("rail_button", t::rail_button()),
        ("secondary", t::secondary()),
        ("hover", t::hover()),
        ("selected", t::selected()),
        ("border", t::border()),
        ("strong", t::strong()),
        ("text", t::text()),
        ("help", t::help()),
        ("muted", t::muted()),
        ("brand", t::brand()),
        ("save", t::save()),
        ("green", t::green()),
        ("yellow", t::yellow()),
        ("red", t::red()),
    ];
    part("Colours").child(div().flex().flex_wrap().gap(px(8.)).children(all.map(|(name, colour)| {
        div().w(px(84.)).flex().flex_col().gap(px(4.)).child(div().h(px(32.)).rounded(t::RADIUS_4).border_1().border_color(t::border()).bg(colour)).child(small(name))
    })))
}

impl Gallery {
    fn inputs(&self) -> Div {
        let pair = |a: AnyElement, b: AnyElement| div().flex().gap(px(16.)).child(div().flex_1().min_w_0().child(a)).child(div().flex_1().min_w_0().child(b));
        part("Fields")
            .child(pair(
                text_field(&self.empty).label("Empty").help("You can change it later.").into_any_element(),
                text_field(&self.filled).label("Focus").look(Look::Focus).into_any_element(),
            ))
            .child(pair(
                text_field(&self.filled).label("Error").error(Some("A project with this name exists.")).into_any_element(),
                text_field(&self.filled).label("Disabled").disabled(true).into_any_element(),
            ))
            .child(pair(
                text_field(&self.key).label("Masked").trailing(icon_button("f-reset", icons::RESET, "Reset").size(24., 16.)).into_any_element(),
                text_field(&self.filled).label("With an icon").icon(icons::GITHUB).into_any_element(),
            ))
            .child(pair(search_field(&self.search).into_any_element(), text_field(&self.filled).compact().into_any_element()))
            .child(pair(
                select(&self.select).label("Select").help("Opens a menu as wide as itself.").into_any_element(),
                select(&self.none).label("Nothing chosen").placeholder("Choose a project").into_any_element(),
            ))
            .child(pair(select(&self.select).look(Look::Focus).into_any_element(), select(&self.select).compact().into_any_element()))
            .child(pair(text_area(&self.area, 84.).label("Text area").into_any_element(), text_area(&self.code, 84.).label("Code").mono().look(Look::Focus).into_any_element()))
    }

    fn lists(&self) -> Div {
        let nav = div()
            .w(t::SIDEBAR)
            .flex_none()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(t::ROW_GAP)
            .rounded(t::RADIUS_8)
            .bg(t::chrome())
            .child(category("Work"))
            .child(row("n-rest", "Board").icon(icons::BOARD).badge(2))
            .child(row("n-hover", "Pull requests").icon(icons::PULL_REQUEST).look(Look::Hover).count(4))
            .child(row("n-on", "Projects").icon(icons::PROJECTS).selected(true))
            .child(row("n-focus", "Transcript").icon(icons::TRANSCRIPT).look(Look::Focus))
            .child(row("n-unread", "Modes").icon(icons::MODES).unread(true))
            .child(row("n-off", "Not yet").icon(icons::CODE).disabled(true))
            .child(row("n-danger", "Leave").icon(icons::END).danger())
            .child(row("n-line", "Weekly product sync").icon(icons::MEETING).line("Nov 27, 10:00 AM"))
            .child(row("n-person", "Priya Nair").leading(avatar("Priya Nair", 32.).status(Status::Ready, t::chrome())).line("Owner").tools(icon_button("n-tool", icons::MORE, "More").size(24., 16.)));
        let person = |id: &'static str, role: &'static str, tone: Tone, word: &'static str| {
            table_row(id)
                .child(cell(None).child(line().child(avatar(id, 32.)).child(id)))
                .child(cell(Some(80.)).child(role))
                .child(cell(Some(80.)).child(div().flex().child(tag(word, tone))))
        };
        let table = div()
            .child(table_head(&[("Name", None), ("Role", Some(80.)), ("State", Some(80.))]))
            .child(person("alice", "Owner", Tone::Good, "Ready"))
            .child(person("bob", "Member", Tone::Warn, "Invited"));
        let settings = div()
            .child(settings_row("Open at login", "Starts in the tray, without a window.").control(switch("set-a", true)))
            .child(settings_row("Overlay display", "Where the answer floats.").width(140.).control(select(&self.select)))
            .child(settings_row("GitHub", "Uses your gh login and stores no token.").note(div().flex().child(icon_tag(icons::CHECK, "Connected as alice", Tone::Good))).control(button("set-c", "Refresh").raised()).last());
        part("Rows, table, settings").child(div().flex().gap(px(16.)).child(nav).child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(table).child(settings)))
    }

    fn scroller(&self) -> Div {
        let rows = div().p(px(8.)).flex().flex_col().gap(t::ROW_GAP).children((1..=12usize).map(|n| row(("sc", n), format!("Saved meeting {n}")).icon(icons::MEETING)));
        part("Scroll area").child(div().h(px(150.)).flex().flex_col().rounded(t::RADIUS_8).border_1().border_color(t::border_panel()).bg(t::panel()).child(scroll_area("k-scroll", &self.list, rows)))
    }
}

fn says() -> Div {
    part("Banners, empty state")
        .child(banner(Tone::Plain, "2 tickets from this meeting are on the board.").action(button("b-a", "View on Board").raised()))
        .child(banner(Tone::Info, "Ready documents and saved text are sent with your questions.").title("Your references, working together"))
        .child(banner(Tone::Good, "The invitation was sent."))
        .child(banner(Tone::Warn, "This repository is public. Everyone can see these tickets."))
        .child(banner(Tone::Bad, "GitHub could not be reached. Try again."))
        .child(empty_state(icons::BOARD, "No tickets yet", "Tickets are drafted from a saved meeting.").child(button("e-a", "Open Saved meetings").primary()))
}

fn messages() -> Div {
    let tools = || vec![icon_button("m-copy", icons::COPY, "Copy"), icon_button("m-open", icons::OPEN, "Open on GitHub"), icon_button("m-del", icons::DELETE, "Delete").danger()];
    let answer = "Lead with the rollback: the 2.4 release stays paused until the payment retries pass in staging.";
    part("Messages and bars")
        .child(
            div()
                .mx(px(-16.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(message("m-1", "You").time("10:02 AM").body("What should I say about the release?"))
                .child(message("m-2", "Copilot").tag("AI").time("10:02 AM").look(Look::Hover).tools(tools()).body(answer).body(embed().child("Priya owns the retry fix by Thursday.")))
                .child(message("m-3", "Copilot").tag("AI").time("10:03 AM").error(true).body("The provider did not answer. Try again.")),
        )
        .child(code_line("m-code", "gh auth refresh -s admin:org"))
        .child(composer().child(div().flex_1().type_label().text_color(t::placeholder()).child("Ask anything")).child(button("cm-a", "Ask AI").primary().shortcut("Ctrl+Enter")))
        .child(unsaved_bar("Careful, you have unsaved changes.").child(button("u-r", "Reset").link()).child(button("u-s", "Save changes").save()))
        .child(div().flex().flex_col().items_start().gap(px(12.)).child(toast("Meeting saved.", Tone::Good)).child(toast("Wait for the current action to finish.", Tone::Bad)))
}

fn floats() -> Div {
    let entries: Vec<MenuEntry> = vec![
        MenuEntry::Heading("acme-tools".into()),
        menu_row("Invite people").icon(icons::INVITE).into(),
        menu_row("Refresh").icon(icons::REFRESH).hint("2 min ago").into(),
        menu_row("All projects").checked(true).into(),
        menu_row("Not allowed").icon(icons::LOCK).disabled(true).into(),
        menu_separator(),
        menu_row("Remove workspace").icon(icons::DELETE).danger().into(),
    ];
    let harm: Vec<MenuEntry> = vec![menu_row("Copy link").icon(icons::COPY).into(), menu_separator(), menu_row("Delete ticket").icon(icons::DELETE).danger().into()];
    part("Menus, tooltips, dialog")
        .child(
            div().flex().items_start().gap(px(16.)).child(menu_still(entries, Some(1))).child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(12.))
                    .child(menu_still(harm, Some(2)))
                    .child(tip_still("Refresh"))
                    .child(tip_still(Tip::new("End session").shortcut("Ctrl+Shift+\\")))
                    .child(tip_still(Tip::new("Remove").line("The original file stays."))),
            ),
        )
        .child(dialog_still(
            dialog("Remove acme-tools?")
                .sentence("The workspace leaves this PC. Nothing changes on GitHub.")
                .body(checkbox("d-c", true, "I understand that 4 tickets leave this PC"))
                .cancel("Keep it")
                .action(button("d-a", "Remove").danger()),
        ))
}

fn pictures() -> Div {
    part("Icons").child(div().flex().flex_wrap().gap(px(4.)).children(icons::ALL.iter().map(|(role, name)| {
        div().w(px(94.)).py(px(8.)).flex().flex_col().items_center().gap(px(4.)).child(icon(name.clone(), 20.).text_color(t::help())).child(small(role.to_lowercase()))
    })))
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        begin_frame(cx);
        t::lend_fields(cx);
        let column = || div().w(px(592.)).flex_none().flex().flex_col().gap(px(32.));
        div()
            .id("gallery")
            .size_full()
            .bg(t::page())
            .font_family(t::FONT)
            .text_color(t::text())
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .p(px(32.))
                    .flex()
                    .gap(px(32.))
                    .child(column().child(buttons()).child(small_controls()).child(words()).child(colours()).child(pictures()))
                    .child(column().child(self.inputs()).child(self.lists()).child(floats()).child(messages()).child(says()).child(self.scroller())),
            )
    }
}
