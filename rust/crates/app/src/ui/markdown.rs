//! Port of `src/overlay/markdown.js`: the same block and inline grammar, rendered as
//! GPUI elements with the styles of the main window (the overlay has its own copy in
//! `overlay_markdown.rs`). `to_html` reproduces the original HTML output for its tests.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text { text: String, bold: bool, em: bool, link: bool },
    Code(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub task: Option<bool>,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Code { lang: String, code: String },
    Rule,
    Heading { level: usize, spans: Vec<Span> },
    Quote(Vec<Vec<Span>>),
    List { ordered: bool, items: Vec<Item> },
    Table { head: Vec<Vec<Span>>, rows: Vec<Vec<Vec<Span>>> },
    Paragraph(Vec<Vec<Span>>),
}

fn starts_with(text: &[char], index: usize, pat: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    index + p.len() <= text.len() && text[index..index + p.len()] == p[..]
}

fn find(text: &[char], from: usize, pat: &str) -> Option<usize> {
    let p: Vec<char> = pat.chars().collect();
    if p.is_empty() || from > text.len() {
        return None;
    }
    (from..=text.len().saturating_sub(p.len())).find(|&i| text[i..i + p.len()] == p[..])
}

/// `renderInline`: returns flattened spans with inherited bold/em/link flags.
pub fn inline(raw: &str) -> Vec<Span> {
    let mut out = Vec::new();
    inline_into(&raw.chars().collect::<Vec<_>>(), false, false, false, &mut out);
    merge(out)
}

fn push_text(out: &mut Vec<Span>, s: String, bold: bool, em: bool, link: bool) {
    out.push(Span::Text { text: s, bold, em, link });
}

fn inline_into(text: &[char], bold: bool, em: bool, link: bool, out: &mut Vec<Span>) {
    let mut index = 0;
    while index < text.len() {
        if starts_with(text, index, "***") {
            if let Some(end) = find(text, index + 3, "***") {
                inline_into(&text[index + 3..end], true, true, link, out);
                index = end + 3;
                continue;
            }
        }
        let marker = if starts_with(text, index, "**") { "**" } else if starts_with(text, index, "__") { "__" } else { "" };
        if !marker.is_empty() {
            if let Some(end) = find(text, index + 2, marker) {
                inline_into(&text[index + 2..end], true, em, link, out);
                index = end + 2;
                continue;
            }
        }
        if text[index] == '`' {
            if let Some(end) = find(text, index + 1, "`") {
                out.push(Span::Code(text[index + 1..end].iter().collect()));
                index = end + 1;
                continue;
            }
        }
        if text[index] == '*' {
            let end = find(text, index + 1, "*");
            let inner: Vec<char> = end.map(|e| text[index + 1..e].to_vec()).unwrap_or_default();
            let next = text.get(index + 1).copied();
            if !inner.is_empty() && !inner.contains(&'\n') && next != Some(' ') && next != Some('*') {
                inline_into(&inner, bold, true, link, out);
                index = end.unwrap() + 1;
                continue;
            }
        }
        let rest: String = text[index..].iter().collect();
        if let Some((alt, len)) = image_at(&rest) {
            push_text(out, alt, bold, em, link);
            index += len;
            continue;
        }
        if let Some((label, len)) = link_at(&rest) {
            inline_into(&label.chars().collect::<Vec<_>>(), bold, em, true, out);
            index += len;
            continue;
        }
        push_text(out, text[index].to_string(), bold, em, link);
        index += 1;
    }
}

/// `/^!\[([^\]]*)\]\([^)]+\)/`
fn image_at(rest: &str) -> Option<(String, usize)> {
    let s: Vec<char> = rest.chars().collect();
    if !(s.first() == Some(&'!') && s.get(1) == Some(&'[')) {
        return None;
    }
    let close = (2..s.len()).find(|&i| s[i] == ']')?;
    if s.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..s.len()).find(|&i| s[i] == ')')?;
    if end == close + 2 {
        return None;
    }
    Some((s[2..close].iter().collect(), end + 1))
}

/// `/^\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/`
fn link_at(rest: &str) -> Option<(String, usize)> {
    let s: Vec<char> = rest.chars().collect();
    if s.first() != Some(&'[') {
        return None;
    }
    let close = (1..s.len()).find(|&i| s[i] == ']')?;
    if close == 1 || s.get(close + 1) != Some(&'(') {
        return None;
    }
    let url_start = close + 2;
    let url: String = s[url_start..].iter().collect();
    let scheme = if url.starts_with("https://") { 8 } else if url.starts_with("http://") { 7 } else { return None };
    let mut i = url_start + scheme;
    let body_start = i;
    while i < s.len() && !s[i].is_whitespace() && s[i] != ')' {
        i += 1;
    }
    if i == body_start || s.get(i) != Some(&')') {
        return None;
    }
    Some((s[1..close].iter().collect(), i + 1))
}

fn merge(spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for span in spans {
        match (out.last_mut(), &span) {
            (Some(Span::Text { text, bold, em, link }), Span::Text { text: t2, bold: b2, em: e2, link: l2 })
                if bold == b2 && em == e2 && link == l2 =>
            {
                text.push_str(t2)
            }
            _ => out.push(span),
        }
    }
    out
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}
fn is_heading(line: &str) -> bool {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&hashes) && {
        let rest: String = line.chars().skip(hashes).collect();
        rest.starts_with(char::is_whitespace) && rest.trim_start().chars().next().is_some()
    }
}
fn is_quote(line: &str) -> bool {
    line.trim_start().starts_with('>')
}
fn bullet_prefix(line: &str) -> Option<usize> {
    let lead = line.len() - line.trim_start().len();
    let rest = &line[lead..];
    let mut chars = rest.chars();
    let c = chars.next()?;
    if !matches!(c, '-' | '*' | '+') {
        return None;
    }
    let after = &rest[1..];
    let ws = after.len() - after.trim_start().len();
    if ws == 0 || after.trim_start().is_empty() {
        return None;
    }
    Some(lead + 1 + ws)
}
fn ordered_prefix(line: &str) -> Option<usize> {
    let lead = line.len() - line.trim_start().len();
    let rest = &line[lead..];
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let after_digits = &rest[digits..];
    if !(after_digits.starts_with('.') || after_digits.starts_with(')')) {
        return None;
    }
    let after = &after_digits[1..];
    let ws = after.len() - after.trim_start().len();
    if ws == 0 || after.trim_start().is_empty() {
        return None;
    }
    Some(lead + digits + 1 + ws)
}
fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'))
}
fn is_table_row(line: &str) -> bool {
    let t = line.trim_start();
    let t = t.trim_end();
    t.starts_with('|') && t.ends_with('|') && t.len() > 2
}
fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let cells: Vec<&str> = t.split('|').collect();
    cells.len() >= 2
        && cells.iter().all(|c| {
            let c = c.trim();
            let c = c.strip_prefix(':').unwrap_or(c);
            let c = c.strip_suffix(':').unwrap_or(c);
            c.len() >= 3 && c.chars().all(|ch| ch == '-')
        })
}
fn is_block_start(line: &str) -> bool {
    is_fence(line) || is_heading(line) || is_quote(line) || bullet_prefix(line).is_some() || ordered_prefix(line).is_some() || is_rule(line)
}
fn split_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn collect(lines: &[&str], mut index: usize, take: impl Fn(&str) -> bool) -> (Vec<String>, usize) {
    let mut items = Vec::new();
    while index < lines.len() {
        if take(lines[index]) {
            items.push(lines[index].to_string());
            index += 1;
            continue;
        }
        if lines[index].trim().is_empty() && lines.get(index + 1).is_some_and(|l| !l.is_empty() && take(l)) {
            index += 1;
            continue;
        }
        break;
    }
    (items, index)
}

/// `renderMarkdown`, as blocks.
pub fn parse(source: &str) -> Vec<Block> {
    let normalized = source.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if line.trim().is_empty() {
            index += 1;
            continue;
        }
        if is_fence(line) {
            let lang: String = line.trim()[3..]
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
                .take(24)
                .collect();
            let mut code = Vec::new();
            index += 1;
            while index < lines.len() && !is_fence(lines[index]) {
                code.push(lines[index]);
                index += 1;
            }
            if index < lines.len() {
                index += 1;
            }
            blocks.push(Block::Code { lang, code: code.join("\n") });
            continue;
        }
        if is_rule(line) {
            blocks.push(Block::Rule);
            index += 1;
            continue;
        }
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(char::is_whitespace) && !line[hashes..].trim().is_empty() {
            blocks.push(Block::Heading { level: hashes, spans: inline(line[hashes..].trim()) });
            index += 1;
            continue;
        }
        if is_quote(line) {
            let (items, next) = collect(&lines, index, is_quote);
            let parts = items
                .iter()
                .filter(|i| !i.trim().is_empty())
                .map(|i| {
                    let s = i.trim_start().strip_prefix('>').unwrap_or(i);
                    inline(s.strip_prefix(' ').unwrap_or(s))
                })
                .collect();
            blocks.push(Block::Quote(parts));
            index = next;
            continue;
        }
        if bullet_prefix(line).is_some() || ordered_prefix(line).is_some() {
            let ordered = ordered_prefix(line).is_some();
            let prefix = move |l: &str| if ordered { ordered_prefix(l) } else { bullet_prefix(l) };
            let (items, next) = collect(&lines, index, |l| prefix(l).is_some());
            let items = items
                .iter()
                .map(|raw| {
                    let body = &raw[prefix(raw).unwrap_or(0)..];
                    let task = if !ordered && body.len() > 4 && body.starts_with('[') && body.as_bytes()[2] == b']' && body[3..].starts_with(char::is_whitespace) {
                        match &body[1..2] {
                            " " => Some(false),
                            "x" | "X" => Some(true),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    match task {
                        Some(done) => Item { task: Some(done), spans: inline(body[3..].trim_start()) },
                        None => Item { task: None, spans: inline(body) },
                    }
                })
                .collect();
            blocks.push(Block::List { ordered, items });
            index = next;
            continue;
        }
        if is_table_row(line) && is_table_separator(lines.get(index + 1).copied().unwrap_or("")) {
            let head = split_cells(line).iter().map(|c| inline(c)).collect();
            index += 2;
            let mut rows = Vec::new();
            while index < lines.len() && is_table_row(lines[index]) {
                rows.push(split_cells(lines[index]).iter().map(|c| inline(c)).collect());
                index += 1;
            }
            blocks.push(Block::Table { head, rows });
            continue;
        }
        let mut paragraph = Vec::new();
        while index < lines.len() && !lines[index].trim().is_empty() && !is_block_start(lines[index]) {
            paragraph.push(inline(lines[index]));
            index += 1;
        }
        if paragraph.is_empty() {
            index += 1;
        } else {
            blocks.push(Block::Paragraph(paragraph));
        }
    }
    blocks
}

// ---------- HTML (for replaying the original's tests) ----------

#[cfg(test)]
fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

#[cfg(test)]
fn spans_html(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| match s {
            Span::Code(c) => format!("<code>{}</code>", escape(c)),
            Span::Text { text, bold, em, link } => {
                let mut h = escape(text);
                if *em {
                    h = format!("<em>{h}</em>");
                }
                if *bold {
                    h = format!("<strong>{h}</strong>");
                }
                if *link {
                    h = format!("<span class=\"md-link\">{h}</span>");
                }
                h
            }
        })
        .collect()
}

#[cfg(test)]
pub fn to_html(source: &str) -> String {
    parse(source)
        .iter()
        .map(|b| match b {
            Block::Code { lang, code } => {
                let attr = if lang.is_empty() { String::new() } else { format!(" data-lang=\"{lang}\"") };
                format!("<pre{attr}><code>{}</code></pre>", escape(code))
            }
            Block::Rule => "<hr>".into(),
            Block::Heading { level, spans } => format!("<h{level}>{}</h{level}>", spans_html(spans)),
            Block::Quote(parts) => format!("<blockquote>{}</blockquote>", parts.iter().map(|p| format!("<p>{}</p>", spans_html(p))).collect::<String>()),
            Block::List { ordered, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let body: String = items
                    .iter()
                    .map(|i| match i.task {
                        Some(done) => format!("<li class=\"task{}\">{}</li>", if done { " done" } else { "" }, spans_html(&i.spans)),
                        None => format!("<li>{}</li>", spans_html(&i.spans)),
                    })
                    .collect();
                format!("<{tag}>{body}</{tag}>")
            }
            Block::Table { head, rows } => {
                let h: String = head.iter().map(|c| format!("<th>{}</th>", spans_html(c))).collect();
                let r: String = rows.iter().map(|row| format!("<tr>{}</tr>", row.iter().map(|c| format!("<td>{}</td>", spans_html(c))).collect::<String>())).collect();
                format!("<div class=\"table-wrap\"><table><thead><tr>{h}</tr></thead><tbody>{r}</tbody></table></div>")
            }
            Block::Paragraph(lines) => format!("<p>{}</p>", lines.iter().map(|l| spans_html(l)).collect::<Vec<_>>().join("<br>")),
        })
        .collect()
}

// ---------- GPUI rendering ----------

// For the main window. The overlay has its own copy in `overlay_markdown.rs`.

/// The line height of a message: 22 px at 16 px.
const LINE: f32 = 1.375;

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
fn line_el(spans: &[Span], size: f32, color: Hsla) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().items_baseline();
    for span in spans {
        match span {
            Span::Code(code) => {
                row = row.child(
                    div()
                        .font_family(t::MONO)
                        .text_size(px(size * 0.875))
                        .line_height(px(size * 1.125))
                        .px(px(4.))
                        .rounded(t::RADIUS_4)
                        .bg(t::card())
                        .border_1()
                        .border_color(t::border())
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
                        el = el.font_weight(t::WEIGHT_NAME).text_color(t::strong());
                    }
                    if *em {
                        el = el.italic();
                    }
                    if *link {
                        el = el.text_color(t::link()).underline();
                    }
                    row = row.child(el);
                }
            }
        }
    }
    row.text_color(color)
}

/// The space above and below a block, in pixels.
fn margins(block: &Block, base: f32) -> (f32, f32) {
    match block {
        Block::Paragraph(_) => (0., base * 0.5),
        Block::Heading { level, .. } => {
            let scale = heading_scale(*level);
            (base * scale * 0.75, base * 0.5)
        }
        Block::Code { .. } => (base * 0.5, base * 0.5),
        Block::Quote(_) => (base * 0.5, base * 0.5),
        Block::List { .. } => (base * 0.25, base * 0.5),
        Block::Table { .. } => (base * 0.5, base * 0.5),
        Block::Rule => (base * 0.75, base * 0.75),
    }
}

fn heading_scale(level: usize) -> f32 {
    match level {
        1 => 1.5,
        2 => 1.25,
        3 => 1.,
        _ => 1.0,
    }
}

/// A line of code in the colours of its language, `lang` is the word after the fence.
fn code_line(lang: &str, line: &str) -> Div {
    let colours = kit::code_runs(lang, line).into_iter().map(|(at, colour)| (at, HighlightStyle::color(colour.into())));
    div().whitespace_nowrap().child(StyledText::new(if line.is_empty() { " ".to_string() } else { line.to_string() }).with_highlights(colours))
}

/// A text with Markdown, at a size and in a colour. `key` is a name of its own in the window, and
/// `copy` is what the button of a code block does with its code:
/// `markdown::render_at(&answer, 16., t::text().into(), "answer-3", &|code| view.act(Action::CopyText(code)))`.
pub fn render_at(source: &str, base: f32, ink: Hsla, key: &str, copy: &dyn Fn(String) -> kit::Click) -> Div {
    render_blocks(parse(source), base, ink, key, copy, false)
}

/// Short spoken replies are centered. Keep structured content left aligned.
pub fn speaker_answer(source: &str, copy: &dyn Fn(String) -> kit::Click) -> Div {
    let blocks = parse(source);
    let centered = matches!(blocks.as_slice(), [Block::Paragraph(_)]) && source.chars().count() <= 350;
    render_blocks(blocks, 24., t::strong().into(), "speaker-answer", copy, centered)
}

fn render_blocks(blocks: Vec<Block>, base: f32, ink: Hsla, key: &str, copy: &dyn Fn(String) -> kit::Click, centered: bool) -> Div {
    let mut col = div().flex().flex_col().text_size(px(base)).line_height(relative(LINE)).text_color(ink).font_weight(t::WEIGHT_TEXT);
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
                    p = p.child(line_el(l, base, ink).when(centered, |d| d.justify_center()));
                }
                p
            }
            Block::Heading { level, spans } => {
                let scale = heading_scale(level);
                div()
                    .text_size(px(base * scale))
                    .font_weight(t::WEIGHT_NAME)
                    .line_height(relative(1.25))
                    .child(line_el(&spans, base * scale, t::strong().into()))
            }
            Block::Code { lang, code } => div()
                .relative()
                .rounded(t::RADIUS_8)
                .bg(t::panel())
                .border_1()
                .border_color(t::border())
                .child(
                    // `pre { overflow-x: auto }`
                    div()
                        .id(("code", index))
                        .p(px(12.))
                        .overflow_x_scroll()
                        .font_family(t::MONO)
                        .text_size(px(base * 0.875))
                        .line_height(px(base * 1.125))
                        .flex()
                        .flex_col()
                        // What lies under the language and the button can be scrolled out from there.
                        .children(code.lines().enumerate().map(|(n, line)| code_line(&lang, line).when(n == 0, |d| d.pr(px(112.))))),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .rounded(t::RADIUS_4)
                        .bg(t::panel())
                        .pl(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().type_small().text_color(t::muted()).child(lang.clone()))
                        .child(kit::icon_button(SharedString::from(format!("{key}code-{index}")), icons::COPY, "Copy code").size(28., 16.).on_click(copy(code.clone()))),
                ),
            Block::Rule => div().h(px(1.)).bg(t::divider()),
            Block::Quote(parts) => div()
                .pl(px(12.))
                .py(px(2.))
                .border_l(px(4.))
                .border_color(t::border())
                .flex()
                .flex_col()
                .children(parts.iter().enumerate().map(|(n, p)| line_el(p, base, t::help().into()).when(n > 0, |d| d.mt(px(base * 0.3))))),
            Block::List { ordered, items } => {
                let mut list = div().flex().flex_col();
                for (n, item) in items.iter().enumerate() {
                    let marker: AnyElement = match (ordered, item.task) {
                        (_, Some(true)) => div().child("☑").into_any_element(),
                        (_, Some(false)) => div().child("☐").into_any_element(),
                        (true, None) => div().child(format!("{}.", n + 1)).into_any_element(),
                        // In the middle of the small letters, which is lower than the middle of the line.
                        (false, None) => div().pt(px((base * 0.7).round())).child(div().size(px(5.)).rounded_full().bg(t::help())).into_any_element(),
                    };
                    let color: Hsla = if item.task == Some(true) { t::muted().into() } else { ink };
                    list = list.child(
                        div()
                            .flex()
                            .flex_row()
                            .when(n > 0, |d| d.mt(px(base * 0.28)))
                            .child(div().w(px(base * 1.25 + 2.)).pl(px(base * 0.1)).flex_none().text_color(t::help()).child(marker))
                            .child(div().flex_1().min_w_0().child(line_el(&item.spans, base, color))),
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
                        .border_color(t::divider())
                        .when(header, |d| d.bg(t::hover()).font_weight(t::WEIGHT_NAME))
                        .child(line_el(spans, base * 0.92, if header { t::strong().into() } else { ink }))
                };
                let mut table = div().flex().flex_col().text_size(px(base * 0.92));
                table = table.child(div().flex().children(head.iter().map(|c| cell(c, true))));
                for row in rows.iter() {
                    table = table.child(div().flex().children(row.iter().map(|c| cell(c, false))));
                }
                table
            }
        };
        col = col.child(el.mt(px(gap)));
    }
    col
}

#[cfg(test)]
mod tests {
    use super::to_html;

    /// Replays `tests/overlay-markdown.test.cjs` "renders structured markdown and escapes raw html".
    #[test]
    fn renders_structured_markdown_and_escapes_raw_html() {
        let html = to_html(
            &[
                "# Meeting notes",
                "",
                "Answer **directly** and *briefly*.",
                "",
                "- Confirm the date",
                "- [x] Send the recap",
                "- [ ] Draft follow-ups",
                "",
                "1. First owner",
                "2. Second owner",
                "",
                "> Ship it Friday",
                "",
                "| Topic | Owner |",
                "| --- | --- |",
                "| Launch | Ada |",
                "",
                "```js",
                "const ready = true;",
                "```",
                "",
                "See [the doc](https://example.com/notes) and ignore [bad](javascript:alert(1)).",
                "",
                "<script>alert(1)</script>",
                "![diagram](https://example.com/x.png)",
            ]
            .join("\n"),
        );
        assert!(html.contains("<h1>Meeting notes</h1>"));
        assert!(html.contains("<strong>directly</strong>"));
        assert!(to_html("***both***").contains("<strong><em>both</em></strong>"));
        assert!(html.contains("<em>briefly</em>"));
        assert!(html.contains("<ul><li>Confirm the date</li><li class=\"task done\">Send the recap</li><li class=\"task\">Draft follow-ups</li></ul>"));
        assert!(html.contains("<ol><li>First owner</li><li>Second owner</li></ol>"));
        assert!(html.contains("<blockquote><p>Ship it Friday</p></blockquote>"));
        let th = html.find("<th>Topic</th>").expect("th");
        assert!(html[th..].contains("<td>Ada</td>"));
        assert!(html.contains("<pre data-lang=\"js\"><code>const ready = true;</code></pre>"));
        assert!(html.contains("<span class=\"md-link\">the doc</span>"));
        assert!(html.contains("[bad](javascript:alert(1))"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("diagram"));
        let lower = html.to_lowercase();
        for banned in ["<script", "href=", "src=", "onerror="] {
            assert!(!lower.contains(banned), "{banned}");
        }
    }

    /// "keeps an unfinished fence readable while a reply is streaming".
    #[test]
    fn keeps_an_unfinished_fence_readable() {
        assert!(to_html("```\nconst value = 1;").contains("<pre><code>const value = 1;</code></pre>"));
    }
}
