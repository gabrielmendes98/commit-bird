//! The colours of code, read one line at a time: comments, strings, numbers and keywords.
//!
//! It knows nothing of the lines around, so it can start anywhere and costs the same in a file of
//! any length: ask for the lines that are drawn. What it is not sure about stays as it is, a string
//! that does not end on its line for example.
//!
//! ```ignore
//! let runs = kit::code_runs("src/pay/retry.ts", line); // or the word after ```: "ts"
//! StyledText::new(line).with_highlights(runs.into_iter().map(|(at, colour)| (at, colour.into())))
//! ```
//!
//! And what a list of changed files is made of: [`path_row`] and [`LineColumns`].
use std::ops::Range;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Row, Tone, row};
use crate::theme::{self as t, TypeStyles as _};

/// A row for a file or a folder: its name in 14/18, as large as the words around such a list, after
/// a sign of 16.
///
/// `kit::path_row("f1", kit::icon(icons::FILE, 16.), "retry.rs").trailing(columns.counts(84, 12))`
pub fn path_row(id: impl Into<ElementId>, sign: impl IntoElement, name: impl Into<SharedString>) -> Row {
    // The label of a row is larger, so the name stands before an empty one, and takes its gap back.
    let name = div().type_label().cut().child(name.into());
    row(id, "").leading(div().min_w_0().mr(px(-8.)).flex().items_center().gap(px(8.)).child(div().flex_none().child(sign)).child(name))
}

fn counted(sign: char, lines: u64, tone: Tone) -> Div {
    div().flex_none().text_color(tone.ink()).child(format!("{sign}{lines}"))
}

/// "+12 −3", in the colours of the lines.
pub fn line_counts(added: u64, removed: u64) -> Div {
    div()
        .flex_none()
        .flex()
        .gap(px(6.))
        .when(added > 0 || removed == 0, |d| d.child(counted('+', added, Tone::Good)))
        .when(removed > 0, |d| d.child(counted('\u{2212}', removed, Tone::Bad)))
}

/// Two columns for the line counts of a list of files, as wide as its widest numbers need. The
/// numbers of every row end on the same two edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineColumns {
    added: Pixels,
    removed: Pixels,
}

impl LineColumns {
    pub fn of(files: impl IntoIterator<Item = (u64, u64)>) -> Self {
        let most = files.into_iter().fold((0, 0), |most, file| (file.0.max(most.0), file.1.max(most.1)));
        // A sign of `type_small` is 8.2 wide and a digit 6.5.
        let wide = |lines: u64| if lines == 0 { px(0.) } else { px((8.5 + 6.5 * (lines.ilog10() + 1) as f32).ceil()) };
        Self { added: wide(most.0.max(1)), removed: wide(most.1) }
    }

    /// The counts of one file, in 12/16.
    pub fn counts(self, added: u64, removed: u64) -> Div {
        let column = |width: Pixels, part: Option<Div>| div().flex_none().w(width).flex().justify_end().children(part);
        div()
            .flex_none()
            .flex()
            .gap(px(4.))
            .type_small()
            .child(column(self.added, (added > 0 || removed == 0).then(|| counted('+', added, Tone::Good))))
            .when(self.removed > px(0.), |d| d.child(column(self.removed, (removed > 0).then(|| counted('\u{2212}', removed, Tone::Bad)))))
    }
}

/// Longer lines are data or were made by a tool: they stay in one colour.
const LONGEST: usize = 400;

/// What has a colour of its own in a line of code, from left to right. `language_or_path` is a file
/// name, a path, or the name of a language. Nothing for a language that is not known.
pub fn code_runs(language_or_path: &str, line: &str) -> Vec<(Range<usize>, Rgba)> {
    let Some(rules) = rules_of(language_or_path) else { return vec![] };
    if line.len() > LONGEST && line.chars().nth(LONGEST).is_some() {
        return vec![];
    }
    let colour = |part| match part {
        Part::Comment => t::code_comment(),
        Part::Text => t::code_string(),
        Part::Number => t::code_number(),
        Part::Keyword => t::code_keyword(),
    };
    read(rules, line).into_iter().map(|(at, part)| (at, colour(part))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Comment,
    Text,
    /// And the words that are values: true, null.
    Number,
    Keyword,
}

/// What a language looks like, as far as one line shows it.
struct Rules {
    /// What starts a comment that goes to the end of the line.
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    /// Single quotes hold one letter, not a text. Alone they start a lifetime.
    letter: bool,
    /// Words with spaces between them.
    keywords: &'static str,
    values: &'static str,
    any_case: bool,
}

const PLAIN: Rules = Rules { line: &[], block: None, quotes: &['"'], letter: false, keywords: "", values: "true false null", any_case: false };
const C_LIKE: Rules = Rules { line: &["//"], block: Some(("/*", "*/")), quotes: &['"', '\''], ..PLAIN };
const HASH: Rules = Rules { line: &["#"], quotes: &['"', '\''], ..PLAIN };

const RUST: Rules = Rules {
    letter: true,
    keywords: "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while",
    values: "true false None",
    ..C_LIKE
};
const SCRIPT: Rules = Rules {
    quotes: &['"', '\'', '`'],
    keywords: "abstract as async await break case catch class const continue debugger declare default delete do else enum export extends finally for from function if implements import in instanceof interface keyof let namespace new of private protected public readonly return satisfies static super switch this throw try type typeof var void while yield",
    values: "true false null undefined NaN",
    ..C_LIKE
};
const GO: Rules = Rules {
    letter: true,
    quotes: &['"', '\'', '`'],
    keywords: "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
    values: "true false nil iota",
    ..C_LIKE
};
/// C, C++, C#, Java, Kotlin, Scala, Swift, Dart and PHP: they share most of their words.
const FAMILY: Rules = Rules {
    keywords: "abstract as async await base bool break case catch char class const continue default delegate delete do double else enum explicit extends extension extern final finally float for foreach fun func function guard if implements import in include inline int interface internal is let lock long namespace new object open operator out override package private protected protocol public readonly record ref return sealed short signed sizeof static struct super switch synchronized template this throw throws try typedef typename typeof union unsigned using val var virtual void volatile when where while yield",
    values: "true false null nil nullptr",
    ..C_LIKE
};
const PYTHON: Rules = Rules {
    keywords: "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return self try while with yield",
    values: "True False None",
    ..HASH
};
const RUBY: Rules = Rules {
    keywords: "alias and begin break case class def do else elsif end ensure for if in module next not or redo rescue retry return self super then undef unless until when while yield",
    values: "true false nil",
    ..HASH
};
const SHELL: Rules = Rules { keywords: "case do done elif else esac exit export fi for function if in local return set then until while", values: "true false", ..HASH };
const POWERSHELL: Rules = Rules {
    block: Some(("<#", "#>")),
    keywords: "begin break catch continue do else elseif end exit finally for foreach function if in param process return switch throw try until while",
    values: "",
    any_case: true,
    ..HASH
};
const SQL: Rules = Rules {
    line: &["--"],
    quotes: &['\''],
    keywords: "add all alter and as asc between by case constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit merge not on or order outer over partition primary references replace right select set table then union unique update using values view when where with",
    values: "true false null",
    any_case: true,
    ..C_LIKE
};
const CSS: Rules = Rules { values: "", ..C_LIKE };
const MARKUP: Rules = Rules { block: Some(("<!--", "-->")), values: "", ..PLAIN };
const LUA: Rules = Rules { line: &["--"], keywords: "and break do else elseif end for function goto if in local not or repeat return then until while", values: "true false nil", quotes: &['"', '\''], ..PLAIN };

fn rules_of(language_or_path: &str) -> Option<&'static Rules> {
    let name = language_or_path.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let name = match name.rsplit_once('.') {
        Some((_, end)) => end,
        // After the name of a language more may follow: "rust,ignore", "ts title".
        None => name.split([',', ' ', '{', ':']).next().unwrap_or_default(),
    };
    Some(match name.to_ascii_lowercase().as_str() {
        "rs" | "rust" => &RUST,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" | "typescript" | "javascript" => &SCRIPT,
        "go" | "golang" => &GO,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "c++" | "cs" | "csharp" | "c#" | "java" | "kt" | "kts" | "kotlin" | "scala" | "swift" | "dart" | "php" | "proto" | "groovy" | "gradle" => &FAMILY,
        "py" | "pyi" | "python" => &PYTHON,
        "rb" | "ruby" | "rake" | "gemfile" => &RUBY,
        "sh" | "bash" | "zsh" | "shell" | "dockerfile" | "makefile" | "mk" | "env" => &SHELL,
        "ps1" | "psm1" | "powershell" | "pwsh" => &POWERSHELL,
        "sql" => &SQL,
        "css" | "scss" | "less" => &CSS,
        "html" | "htm" | "xml" | "svg" | "vue" | "xaml" | "csproj" => &MARKUP,
        "json" | "jsonc" | "json5" => &PLAIN,
        "yml" | "yaml" | "toml" | "ini" | "cfg" | "tf" | "hcl" | "gitignore" => &HASH,
        "lua" => &LUA,
        _ => return None,
    })
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

fn read(rules: &Rules, line: &str) -> Vec<(Range<usize>, Part)> {
    let mut found = vec![];
    let mut at = 0;
    // The middle of a comment over several lines, as most people write it.
    if let Some(("/*", end)) = rules.block {
        let start = line.len() - line.trim_start().len();
        let text = &line[start..];
        if text == "*" || text.starts_with("* ") || text.starts_with(end) {
            at = text.find(end).map_or(line.len(), |n| start + n + end.len());
            found.push((start..at, Part::Comment));
        }
    }
    while let Some(letter) = line[at..].chars().next() {
        let rest = &line[at..];
        let before = line[..at].chars().next_back();
        if let Some((start, end)) = rules.block.filter(|(start, _)| rest.starts_with(start)) {
            let to = rest[start.len()..].find(end).map_or(line.len(), |n| at + start.len() + n + end.len());
            found.push((at..to, Part::Comment));
            at = to;
        } else if rules.line.iter().any(|start| rest.starts_with(start)) && (letter != '#' || before.is_none_or(char::is_whitespace)) {
            found.push((at..line.len(), Part::Comment));
            break;
        } else if rules.quotes.contains(&letter) {
            let one = |n: usize| !(rules.letter && letter == '\'') || rest[1..].starts_with('\\') || rest[..n].chars().count() == 3;
            let to = text_end(rest, letter).filter(|n| one(*n)).map(|n| at + n);
            found.extend(to.map(|to| (at..to, Part::Text)));
            at = to.unwrap_or(at + 1);
        } else if letter.is_ascii_digit() {
            let to = at + number_end(rest);
            found.push((at..to, Part::Number));
            at = to;
        } else if is_word(letter) {
            let to = at + rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let word = &line[at..to];
            let one_of = |words: &str| words.split(' ').any(|w| if rules.any_case { w.eq_ignore_ascii_case(word) } else { w == word });
            // After a dot it is the name of a field.
            if before != Some('.') {
                let part = if one_of(rules.keywords) { Some(Part::Keyword) } else { one_of(rules.values).then_some(Part::Number) };
                found.extend(part.map(|part| (at..to, part)));
            }
            at = to;
        } else {
            at += letter.len_utf8();
        }
    }
    found
}

/// Where a text in quotes ends, after its last quote. `None` when that is not on this line: an
/// apostrophe, a lifetime, or a text over several lines.
fn text_end(rest: &str, quote: char) -> Option<usize> {
    let mut letters = rest.char_indices().skip(1);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' => drop(letters.next()),
            _ if letter == quote => return Some(at + quote.len_utf8()),
            _ => {}
        }
    }
    None
}

/// `5_000`, `0xff`, `1.5`, `20px`, but not the dots of `0..5` or of `1.max(2)`.
fn number_end(rest: &str) -> usize {
    let mut letters = rest.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let dot = letter == '.' && letters.peek().is_some_and(|(_, next)| next.is_ascii_digit());
        if !is_word(letter) && !dot {
            return at;
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// Each part with its sign: c for a comment, t for a text, n for a number, k for a keyword.
    fn said(name: &str, line: &str) -> Vec<String> {
        let sign = |part| match part {
            Part::Comment => 'c',
            Part::Text => 't',
            Part::Number => 'n',
            Part::Keyword => 'k',
        };
        read(rules_of(name).unwrap(), line).into_iter().map(|(at, part)| format!("{}:{}", sign(part), &line[at])).collect()
    }

    #[test]
    fn the_columns_of_a_list_are_as_wide_as_its_widest_numbers() {
        let of = |files: &[(u64, u64)]| LineColumns::of(files.iter().copied());
        let list = of(&[(84, 12), (3, 1), (61, 0)]);
        assert_eq!((list.added, list.removed), (px(22.), px(22.)));
        assert!(of(&[(1234, 5)]).added > list.added && of(&[(1234, 5)]).removed < list.removed);
        // Nothing was removed anywhere: one column. A file without a line still says "+0".
        assert_eq!(of(&[(0, 0)]), LineColumns { added: px(15.), removed: px(0.) });
    }

    #[test]
    fn comments_texts_numbers_and_keywords_are_found() {
        assert_eq!(said("a/b.ts", r#"const url = "http://a.b/\"c\""; // don't"#), ["k:const", r#"t:"http://a.b/\"c\"""#, "c:// don't"]);
        assert_eq!(said("ts", "  return `a ${b}` + 5_000 + x1 + 0xff; /* why */ null"), ["k:return", "t:`a ${b}`", "n:5_000", "n:0xff", "c:/* why */", "n:null"]);
        assert_eq!(said("retry.rs", "for n in 0..5 { pause(1.5, 1.max(2)) }"), ["k:for", "k:in", "n:0", "n:5", "n:1.5", "n:1", "n:2"]);
        assert_eq!(said("q.sql", "SELECT 'it''s' from t -- all"), ["k:SELECT", "t:'it'", "t:'s'", "k:from", "c:-- all"]);
        assert_eq!(said("x.yaml", "name: \"a\" # why"), ["t:\"a\"", "c:# why"]);
        assert_eq!(said("package.json", r#"  "private": true, "n": 3"#), [r#"t:"private""#, "n:true", r#"t:"n""#, "n:3"]);
    }

    #[test]
    fn what_is_not_sure_stays_as_it_is() {
        // A lifetime, an apostrophe, a text that goes on in the next line, the field `type`.
        assert_eq!(said("a.rs", "fn a<'a>(x: &'a str) { 'x'; '\\n' }"), ["k:fn", "t:'x'", "t:'\\n'"]);
        assert_eq!(said("a.tsx", "<p>Don't</p>"), Vec::<String>::new());
        assert_eq!(said("a.ts", "const q = `select"), ["k:const"]);
        assert_eq!(said("a.ts", "row.type = kind"), Vec::<String>::new());
        assert_eq!(said("a.sh", "echo ${#list} $#"), Vec::<String>::new());
        assert!(code_runs("README.md", "for 5").is_empty() && code_runs("", "for 5").is_empty() && code_runs("a.lock", "for 5").is_empty());
    }

    #[test]
    fn comments_over_several_lines_are_read_line_by_line() {
        assert_eq!(said("a.ts", "/** The key"), ["c:/** The key"]);
        assert_eq!(said("a.ts", " * of a payment: for every try"), ["c:* of a payment: for every try"]);
        assert_eq!(said("a.ts", " */ let x"), ["c:*/", "k:let"]);
        assert_eq!(said("a.c", "*p = 5;"), ["n:5"]);
    }

    #[test]
    fn every_place_is_between_two_letters_and_they_never_overlap() {
        let lines = ["let é = \"ü\\é\" // ñ 5", "'\\", "\"", "é'é'5é", "/*", "*/", "5.", "\u{1f600}5\u{1f600}", "\\\\\"\\\""];
        for name in ["rs", "ts", "go", "java", "py", "rb", "sh", "ps1", "sql", "css", "html", "json", "toml", "lua"] {
            for line in lines {
                let runs = code_runs(name, line);
                assert!(runs.iter().all(|(at, _)| at.start < at.end && line.get(at.clone()).is_some()), "{name}: {line}");
                assert!(runs.windows(2).all(|two| two[0].0.end <= two[1].0.start), "{name}: {line}");
            }
        }
    }

    #[test]
    fn a_screen_of_lines_costs_next_to_nothing() {
        let line = "    const result = await gateway.charge({ key: `a ${id}`, wait: 5_000 }); // the same key again";
        let start = std::time::Instant::now();
        let found: usize = (0..20_000).map(|_| code_runs("src/pay/retry.ts", std::hint::black_box(line)).len()).sum();
        let took = start.elapsed();
        println!("20 000 lines: {took:?}, 40 lines: {:?}", took / 500);
        // 40 lines are a screen, and a screen has 16 ms. The limit leaves room for a PC that is busy.
        assert!(found == 20_000 * 5 && took / 500 < std::time::Duration::from_millis(4), "{found} {took:?}");
    }

    #[test]
    fn a_language_is_known_by_its_name_or_by_a_path() {
        for name in ["ts", "TypeScript", "src/a.ts", "D:\\a b\\c.TS", "ts title=\"a\"", "Dockerfile", "infra/Makefile", "rust,ignore", "C#"] {
            assert!(rules_of(name).is_some(), "{name}");
        }
        // One letter more than is read.
        let long = |letters: usize| format!("{:<letters$}5", "for");
        assert_eq!((code_runs("ts", &long(LONGEST - 1)).len(), code_runs("ts", &long(LONGEST)).len()), (2, 0));
    }
}
