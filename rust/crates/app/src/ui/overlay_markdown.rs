//! How the overlay draws a reply. Its own copy of the renderer, with its own colours: the main
//! window draws replies in `markdown.rs`, and a change there cannot reach the overlay. Only the
//! parser is shared, because what a text means is the same in both.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme as t;
use crate::ui::markdown::{Block, Span, parse};

const BASE: f32 = 14.0;

fn word_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            in_space = true;
            cur.push(c);
        } else {
            if in_space {
                out.push(std::mem::take(&mut cur));
                in_space = false;
            }
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// One line of inline content: a wrapping row of word fragments and code chips.
fn line_el(spans: &[Span], size: f32, color: Hsla, opacity: f32) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().items_baseline();
    for span in spans {
        match span {
            Span::Code(code) => {
                row = row.child(
                    div()
                        .font_family(t::MONO)
                        .text_size(px(size * 0.84))
                        .px(px(size * 0.84 * 0.38 - 1.))
                        .my(px(1.))
                        .rounded(px(5.))
                        .bg(t::with_alpha(rgba(0xffffff12), opacity))
                        .border_1()
                        .border_color(t::with_alpha(rgba(0xffffff0a), opacity))
                        .mr(px(2.))
                        .child(code.clone()),
                )
            }
            Span::Text { text, bold, em, link } => {
                for token in word_tokens(text) {
                    // `overflow-wrap: anywhere` for words longer than the line, such as links.
                    let long = token.chars().count() > 48;
                    let mut el = div().max_w_full().when(!long, |d| d.whitespace_nowrap()).child(token);
                    if *bold {
                        el = el.font_weight(FontWeight(680.)).text_color(white());
                    }
                    if *em {
                        el = el.italic().text_color(rgb(0xe7ebf8));
                    }
                    if *link {
                        el = el.text_color(t::o_accent()).underline();
                    }
                    row = row.child(el);
                }
            }
        }
    }
    row.text_color(color)
}

/// CSS block margins (top, bottom) in px, from `.markdown` rules in overlay.css.
fn margins(block: &Block, base: f32) -> (f32, f32) {
    match block {
        Block::Paragraph(_) => (0., base * 0.75),
        Block::Heading { level, .. } => {
            let scale = heading_scale(*level);
            (base * scale * 0.85, base * scale * 0.4)
        }
        Block::Code { .. } => (base * 0.35, base * 0.9),
        Block::Quote(_) => (base * 0.35, base * 0.9),
        // ul/ol margins collapse with the first/last li margin (.28em).
        Block::List { .. } => (base * 0.28, base * 0.85),
        Block::Table { .. } => (base * 0.35, base * 0.95),
        Block::Rule => (base * 0.9, base * 0.9),
    }
}

fn heading_scale(level: usize) -> f32 {
    match level {
        1 => 1.45,
        2 => 1.22,
        3 => 1.08,
        _ => 1.0,
    }
}

/// A reply in the overlay.
pub fn render(source: &str, opacity: f32) -> Div {
    render_blocks(source, BASE, t::o_ink().into(), opacity)
}

fn render_blocks(source: &str, base: f32, ink: Hsla, opacity: f32) -> Div {
    let blocks = parse(source);
    let mut col = div().flex().flex_col().text_size(px(base)).line_height(relative(1.65)).text_color(ink).font_weight(FontWeight(450.));
    let mut prev_bottom: Option<f32> = None;
    for (index, block) in blocks.into_iter().enumerate() {
        let (top, bottom) = margins(&block, base);
        // Adjacent vertical margins collapse; the first child's top margin is dropped.
        let gap = prev_bottom.map(|b| b.max(top)).unwrap_or(0.);
        prev_bottom = Some(bottom);
        let el: Div = match block {
            Block::Paragraph(lines) => {
                let mut p = div().flex().flex_col();
                for l in &lines {
                    p = p.child(line_el(l, base, ink, opacity));
                }
                p
            }
            Block::Heading { level, spans } => {
                let scale = heading_scale(level);
                div()
                    .text_size(px(base * scale))
                    .font_weight(FontWeight(650.))
                    .line_height(relative(1.25))
                    .child(line_el(&spans, base * scale, white().into(), opacity))
            }
            Block::Code { lang, code } => div()
                .rounded(px(8.))
                .bg(t::with_alpha(rgba(0x00000061), opacity))
                .border_1()
                .border_color(t::with_alpha(rgba(0xffffff14), opacity))
                .px(px(14.))
                .py(px(12.))
                .when(!lang.is_empty(), |d| {
                    d.child(div().mb(px(8.)).text_size(px(10.)).line_height(relative(1.33)).font_weight(FontWeight(650.)).text_color(t::o_muted()).child(lang.to_uppercase()))
                })
                .child(
                    // `pre { overflow-x: auto }`
                    div()
                        .id(("code", index))
                        .overflow_x_scroll()
                        .font_family(t::MONO)
                        .text_size(px(base * 0.84))
                        .line_height(px(17.64))
                        .flex()
                        .flex_col()
                        .children(code.lines().map(|l| div().whitespace_nowrap().child(if l.is_empty() { " ".to_string() } else { l.to_string() }))),
                ),
            Block::Rule => div().h(px(1.)).bg(linear_gradient(90., linear_color_stop(transparent_black(), 0.), linear_color_stop(rgba(0xffffff33), 0.5))),
            Block::Quote(parts) => div()
                .pl(px(12.))
                .py(px(2.))
                .border_l(px(3.))
                .border_color(t::o_accent())
                .flex()
                .flex_col()
                .children(parts.iter().enumerate().map(|(n, p)| line_el(p, base, rgb(0xd7deef).into(), opacity).when(n > 0, |d| d.mt(px(base * 0.3))))),
            Block::List { ordered, items } => {
                let mut list = div().flex().flex_col();
                for (n, item) in items.iter().enumerate() {
                    let marker: AnyElement = match (ordered, item.task) {
                        (_, Some(true)) => div().child("☑").into_any_element(),
                        (_, Some(false)) => div().child("☐").into_any_element(),
                        (true, None) => div().child(format!("{}.", n + 1)).into_any_element(),
                        (false, None) => div().h(px(base * 1.65)).flex().items_center().child(div().size(px(5.)).rounded_full().bg(t::o_accent())).into_any_element(),
                    };
                    let color: Hsla = if item.task == Some(true) { t::o_muted().into() } else { ink };
                    list = list.child(
                        div()
                            .flex()
                            .flex_row()
                            .when(n > 0, |d| d.mt(px(base * 0.28)))
                            .child(div().w(px(base * 1.25 + 2.)).pl(px(base * 0.1)).flex_none().text_color(t::o_accent()).child(marker))
                            .child(div().flex_1().min_w_0().child(line_el(&item.spans, base, color, opacity))),
                    );
                }
                list
            }
            Block::Table { head, rows } => {
                let cell = |spans: &Vec<Span>, header: bool| {
                    div()
                        .flex_1()
                        .px(px(9.))
                        .py(px(7.))
                        .border_1()
                        .border_color(rgba(0xffffff1a))
                        .when(header, |d| d.bg(rgba(0x8eabff24)).font_weight(FontWeight(650.)))
                        .child(line_el(spans, base * 0.92, if header { white().into() } else { ink }, opacity))
                };
                let mut table = div().flex().flex_col().text_size(px(base * 0.92));
                table = table.child(div().flex().children(head.iter().map(|c| cell(c, true))));
                for (r, row) in rows.iter().enumerate() {
                    table = table.child(div().flex().when(r % 2 == 1, |d| d.bg(rgba(0xffffff08))).children(row.iter().map(|c| cell(c, false))));
                }
                table
            }
        };
        col = col.child(el.mt(px(gap)));
    }
    col
}
