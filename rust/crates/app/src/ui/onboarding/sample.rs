//! Canned examples never reach history, capture, the assistant, or the network.
use super::*;
use super::screen::{button, col, row, wordmark};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::{home, kit::icons, probe::probe};
use gpui_kit::prelude::FluentBuilder as _;

fn line(name: &'static str, time: &'static str, words: &'static str) -> Div {
    row().items_start().gap(px(12.))
        .child(kit::avatar(name, 34.))
        .child(col().flex_1().min_w_0().gap(px(3.))
            .child(row().child(div().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(name)).child(kit::small(time)))
            .child(div().type_body().child(words)))
}

fn conversation() -> Div {
    col().gap(px(15.)).p(px(21.))
        .child(line("Maya Chen", "10:12 AM", "Can we still ship on Friday?"))
        .child(line("Priya Shah", "10:13 AM", "I’ll test the payment fix on Thursday. If it passes, Friday works."))
        .child(line("Maya Chen", "10:14 AM", "Agreed. I’ll let Support know once you confirm."))
}

fn recap() -> Div {
    col().gap(px(11.)).p(px(21.))
        .child(div().type_heading().text_color(t::brand()).child("Decision"))
        .child(div().type_body().child("Release on Friday if Thursday’s payment test passes."))
        .child(div().type_heading().mt(px(6.)).child("Next steps"))
        .child(line("Priya Shah", "Thursday", "Test the payment fix."))
        .child(line("Maya Chen", "After the test", "Update Support with the result."))
}

pub(super) fn page(v: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    let o = &v.onboarding;
    let label = match o.from_sample {
        Some(Guided(_)) => "Continue setup",
        Some(_) => "Back to setup",
        None => "Set up my first meeting",
    };
    let welcome = col().flex_1().min_w_0().items_center().justify_center().px(px(20.))
        .child(home::commit_bird_wave(None).w(px(320.)))
        .child(div().mt(px(20.)).type_title().text_color(t::strong()).child("Welcome to"))
        .child(div().mt(px(8.)).child(wordmark(272.)))
        .child(div().type_body().text_center().mt(px(15.)).text_color(t::help()).max_w(px(300.))
            .child("Ask about the sample conversation, then review the decisions and next steps."))
        .child(div().mt(px(26.)).child(button("setupStart", label, Event::Start, cx).large().primary().icon(icons::FORWARD)))
        .child(row().mt(px(12.)).text_color(t::muted()).child(kit::icon(icons::MIC_OFF, 15.)).child(kit::small("No sign-in or microphone needed.")))
        .when(o.from_sample.is_none(), |d| d.child(div().mt(px(10.)).child(button("skipWelcome", "Set up later", Event::Later, cx).quiet())))
        .when(!o.error.is_empty(), |d| d.child(kit::help(o.error.clone()).text_color(t::red_text())));
    let head = row().px(px(20.)).py(px(15.)).bg(t::panel())
        .child(screen::symbol(if o.recap { icons::FILE_NOTES } else { icons::MEETING }, true))
        .child(col().flex_1().child(div().type_heading().child("Product sync"))
            .child(kit::small(if o.recap { "Sample recap" } else { "Sample meeting" })))
        .child(button("sampleRecap", if o.recap { "Conversation" } else { "View recap" }, Event::Recap, cx)
            .icon(if o.recap { icons::BACK } else { icons::FILE_NOTES }).raised());
    let (name, text, target) = if o.recap {
        ("Draft follow-up", "We’re aiming for Friday. Priya will confirm the fix on Thursday, then Maya will update Support.", "sampleDraft")
    } else if o.answer {
        ("Commit Bird", "Priya will test the fix on Thursday. Maya will update Support once Priya confirms the result.", "sampleOwners")
    } else {
        ("Commit Bird", "Friday is the release target. The payment fix needs to pass Thursday’s test first.", "sampleDecision")
    };
    let answer = col().gap(px(15.)).p(px(19.)).bg(t::chrome())
        .when(!o.recap, |d| d.child(row().flex_wrap()
            .child(button("askDecision", "What did we decide?", Event::Ask(false), cx).on(!o.answer))
            .child(button("askOwners", "Who’s following up?", Event::Ask(true), cx).on(o.answer))))
        .child(row().items_start().gap(px(12.)).relative().child(probe(target))
            .child(img(crate::assets::brand_bird()).size(px(30.)).flex_none())
            .child(col().min_w_0().flex_1().gap(px(4.))
                .child(div().font_weight(t::WEIGHT_NAME).text_color(t::brand()).child(name))
                .child(div().type_body().child(text))));
    let demo = col().flex_1().min_w_0().max_w(px(555.)).bg(t::card()).border_1().border_color(t::border())
        .rounded(t::RADIUS_12).overflow_hidden().child(head)
        .child(if o.recap { recap() } else { conversation() }).child(answer);
    row().w_full().max_w(px(1140.)).mx_auto().pr(px(32.)).py(px(26.)).gap(px(22.))
        .child(welcome.max_w(px(470.))).child(demo)
}
