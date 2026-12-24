//! Read the same Markdown the notes editor and exports use. Only an explicit
//! task edit changes a line. Everything outside that line stays byte-for-byte.
use commit_bird_core::workbench::DraftTicket;
use std::ops::Range;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Section {
    #[default]
    Summary,
    Decisions,
    Tasks,
    Questions,
    Other,
}

fn heading(line: &str) -> Option<Section> {
    let name = line.trim_start_matches('#').trim().trim_matches(['*', '_', ':', ' ', '#']).to_lowercase();
    Some(match name.as_str() {
        "summary" | "meeting summary" | "resumo" | "resumen" | "résumé" | "zusammenfassung" => Section::Summary,
        "decisions" | "key decisions" | "decisões" | "decisiones" | "décisions" | "entscheidungen" => Section::Decisions,
        "action items" | "actions" | "next steps" | "tasks" | "ações" | "itens de ação" | "próximos passos" | "tareas" | "próximos pasos" | "acciones"
        | "prochaines étapes" | "aufgaben" => Section::Tasks,
        "open questions" | "questions" | "questões em aberto" | "perguntas em aberto" | "preguntas abiertas" | "questions ouvertes" | "offene fragen" => {
            Section::Questions
        }
        _ if line.starts_with('#') => Section::Other,
        _ => return None,
    })
}

fn list_item(line: &str) -> Option<&str> {
    if let Some(item) = ["- ", "* ", "+ ", "• "].iter().find_map(|prefix| line.strip_prefix(prefix)) {
        return Some(item.trim_start());
    }
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest == line {
        return None;
    }
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")).map(str::trim_start)
}

fn plain(text: &str) -> String {
    text.replace("**", "").replace("__", "").replace('`', "")
}

fn checkbox(text: &str) -> Option<&str> {
    ["[ ] ", "[x] ", "[X] "].into_iter().find(|prefix| text.starts_with(prefix))
}

#[derive(Clone, Debug)]
pub(super) struct Task {
    pub text: String,
    pub owner: String,
    pub due: String,
    pub done: bool,
    range: Range<usize>,
    original: String,
}

fn deadline(text: &str) -> (&str, &str) {
    let trimmed = text.trim_end_matches('.');
    if let Some((base, tail)) = trimmed.strip_suffix(')').and_then(|x| x.rsplit_once(" (")) {
        for prefix in ["Due: ", "due: ", "by ", "Due ", "due "] {
            if let Some(due) = tail.strip_prefix(prefix) {
                return (base, due);
            }
        }
    }
    for prefix in [" — Due: ", " · Due: ", " | Due: ", " by "] {
        if let Some((base, due)) = trimmed.rsplit_once(prefix)
            && !due.is_empty()
            && due.chars().count() < 48
            && (prefix != " by "
                || due.chars().any(|c| c.is_ascii_digit())
                || [
                    "monday",
                    "tuesday",
                    "wednesday",
                    "thursday",
                    "friday",
                    "saturday",
                    "sunday",
                    "today",
                    "tomorrow",
                    "next week",
                    "end of day",
                    "eod",
                    "noon",
                ]
                .iter()
                .any(|word| due.to_lowercase().ends_with(word)))
        {
            return (base, due);
        }
    }
    (text, "")
}

impl Task {
    fn parse(raw: &str, offset: usize) -> Option<Self> {
        let mark = checkbox(raw).unwrap_or("");
        let text = raw[mark.len()..].trim();
        if matches!(
            text.trim_matches(['*', '.', ' ']).to_lowercase().as_str(),
            "none" | "none stated" | "none identified" | "no action items" | "no action items identified" | "n/a" | "nenhum" | "ninguna"
        ) {
            return None;
        }
        // Common provider spellings include both **Maya:** and **Maya**:.
        let (owner, text) = text
            .split_once(":** ")
            .filter(|(name, _)| name.starts_with("**"))
            .or_else(|| text.split_once(": "))
            .filter(|(owner, task)| {
                let name = owner.trim_matches('*');
                !task.is_empty()
                    && !name.is_empty()
                    && name.chars().count() <= 48
                    && (owner.starts_with("**") || name.split_whitespace().count() <= 3)
                    && !matches!(name.to_lowercase().as_str(), "todo" | "task" | "note" | "owner" | "due" | "action")
            })
            .map(|(name, task)| (name.trim_matches('*'), task.trim_start()))
            .unwrap_or(("", text));
        let (text, due) = deadline(text);
        if text.is_empty() {
            return None;
        }
        Some(Self {
            text: plain(text),
            owner: owner.into(),
            due: due.into(),
            done: mark.starts_with("[x") || mark.starts_with("[X"),
            range: offset..offset + raw.len(),
            original: raw.into(),
        })
    }

    fn replace(&self, notes: &str, value: &str) -> Option<String> {
        if notes.get(self.range.clone())? != self.original {
            return None;
        }
        let mut updated = notes.to_string();
        updated.replace_range(self.range.clone(), value);
        Some(updated)
    }

    pub fn toggle(&self, notes: &str) -> Option<String> {
        let mark = checkbox(&self.original).unwrap_or("");
        let next = if self.done { "[ ] " } else { "[x] " };
        self.replace(notes, &format!("{next}{}", &self.original[mark.len()..]))
    }

    pub fn edit(&self, notes: &str, text: &str, owner: &str, due: &str) -> Option<String> {
        if text == self.text && owner == self.owner && due == self.due {
            return Some(notes.to_owned());
        }
        let mark = checkbox(&self.original).unwrap_or("");
        let name = if owner.is_empty() { String::new() } else { format!("**{owner}**: ") };
        let when = if due.is_empty() { String::new() } else { format!(" (Due: {due})") };
        self.replace(notes, &format!("{mark}{name}{text}{when}"))
    }

    pub fn detail(&self) -> String {
        let mut parts = vec![self.text.clone()];
        if !self.owner.is_empty() {
            parts.push(self.owner.clone())
        }
        if !self.due.is_empty() {
            parts.push(format!("Due {}", self.due))
        }
        parts.join(" · ")
    }

    fn email_line(&self) -> String {
        let task = self.text.trim_end_matches('.');
        let mut line = if self.owner.is_empty() {
            task.to_owned()
        } else {
            let mut chars = task.chars();
            let verb = match chars.next() {
                Some(first) if chars.as_str().starts_with(char::is_lowercase) => format!("{}{}", first.to_lowercase(), chars.as_str()),
                _ => task.to_owned(),
            };
            if self.owner.eq_ignore_ascii_case("you") { format!("I’ll {verb}") } else { format!("{} will {verb}", self.owner) }
        };
        if !self.due.is_empty() {
            line.push_str(&format!(" by {}", self.due));
        }
        format!("{line}.")
    }

    pub fn ticket(&self) -> DraftTicket {
        DraftTicket {
            title: self.text.clone(),
            description: self.detail(),
            owner: (!self.owner.is_empty()).then(|| self.owner.clone()),
            // A summary is not a verbatim quote from the transcript.
            excerpt: String::new(),
            repository_ids: vec![],
            acceptance: vec![],
            questions: vec![],
        }
    }
}

fn timecode(decision: &str) -> Option<(&str, &str)> {
    let (text, time) = decision.strip_suffix(']')?.rsplit_once('[')?;
    let parts: Vec<_> = time.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts.iter().enumerate().any(|(i, part)| part.len() != 2 || !part.bytes().all(|c| c.is_ascii_digit()) || (i > 0 && *part >= "60"))
    {
        return None;
    }
    Some((text.trim_end(), time))
}

/// A timestamp is a link only if the source has that same timestamp. Local
/// plain-text transcripts have no timecodes, so never estimate from word count.
pub(super) fn citation<'a>(decision: &'a str, transcript: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let (text, time) = timecode(decision)?;
    let token = format!("[{time}]");
    let line = transcript.lines().find(|l| l.contains(&token))?;
    Some((text.trim_end(), time, line.trim()))
}

#[derive(Default)]
pub(super) struct Content {
    pub summary: String,
    pub decisions: Vec<String>,
    pub tasks: Vec<Task>,
    pub questions: String,
    pub other: String,
}

impl Content {
    pub fn parse(notes: &str) -> Self {
        let mut result = Self::default();
        let mut section = Section::Summary;
        let mut offset = 0;
        let mut fence = false;
        for full in notes.split_inclusive('\n') {
            let line = full.trim();
            let end = offset + full.trim_end().len();
            offset += full.len();
            if line.starts_with("```") || line.starts_with("~~~") {
                fence = !fence;
                section = Section::Other;
            }
            if !fence && let Some(next) = heading(line) {
                section = next;
                if next != Section::Other {
                    continue;
                }
            }
            let item = list_item(line).unwrap_or(line);
            if (section == Section::Tasks || (!fence && checkbox(item).is_some()))
                && (list_item(line).is_some() || checkbox(item).is_some())
                && result.tasks.len() < 100
                && let Some(task) = Task::parse(item, end - item.len())
            {
                result.tasks.push(task);
                continue;
            }
            match section {
                Section::Summary => result.summary.push_str(full),
                Section::Decisions if result.decisions.len() < 100 => {
                    if !item.is_empty() {
                        result.decisions.push(plain(item));
                    }
                }
                Section::Questions => result.questions.push_str(full),
                _ => result.other.push_str(full),
            }
        }
        result.summary = result.summary.trim().to_owned();
        result
    }

    pub fn add(&self, notes: &str, text: &str, owner: &str, due: &str) -> String {
        let name = if owner.is_empty() { String::new() } else { format!("**{owner}**: ") };
        let when = if due.is_empty() { String::new() } else { format!(" (Due: {due})") };
        let line = format!("- [ ] {name}{text}{when}");
        if let Some(last) = self.tasks.last() {
            let mut result = notes.to_owned();
            let at = last.range.end;
            let end = notes[at..].find('\n').map_or(notes.len(), |n| at + n);
            result.insert_str(end, &format!("\n{line}"));
            result
        } else {
            format!("{}\n\n## Action items\n{line}", notes.trim_end()).trim_start().to_owned()
        }
    }

    pub fn email(&self, selected: &[bool], short: bool) -> String {
        let mut lines = Vec::new();
        if !short {
            lines.push("Hi team,".into());
        }
        if !self.summary.is_empty() {
            let summary = plain(&self.summary);
            let summary = if short {
                let end =
                    summary.char_indices().find(|(i, c)| *c == '\n' || (matches!(c, '.' | '!' | '?') && summary[i + 1..].starts_with(char::is_whitespace)));
                end.map_or_else(|| summary.clone(), |(i, _)| summary[..=i].trim().to_string())
            } else {
                summary
            };
            lines.push(summary);
        }
        if !self.decisions.is_empty() && (!short || self.summary.is_empty()) {
            let items = self
                .decisions
                .iter()
                .map(|d| {
                    // Keep transcript controls out of the message.
                    timecode(d).map_or(d.as_str(), |(text, _)| text)
                })
                .collect::<Vec<_>>();
            lines.push(format!("Decisions\n• {}", items.join("\n• ")));
        }
        let tasks = self.tasks.iter().zip(selected).filter(|(_, on)| **on).map(|(task, _)| task.email_line()).collect::<Vec<_>>();
        if !tasks.is_empty() {
            lines.push(format!("Next steps\n• {}", tasks.join("\n• ")));
        }
        if !short && !self.questions.trim().is_empty() {
            lines.push(format!("Open questions\n{}", plain(self.questions.trim())));
        }
        if lines.len() == usize::from(!short) {
            return String::new();
        }
        if !short {
            lines.push("Thanks, everyone!".into());
        }
        lines.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOTES: &str = "## Summary\nLaunch on Thursday. Review on Friday.\n\n## Decisions\n- Start at 10%.\n\n## Action items\n- **Maya**: Check errors (by Friday).\n- [x] Leo: Alert Support.\n\n## Open questions\n- Expand when?\n\n## Links\n[plan](url)";

    #[test]
    fn keeps_sections_and_only_edits_the_requested_task() {
        let c = Content::parse(NOTES);
        assert_eq!(c.decisions, ["Start at 10%."]);
        assert_eq!(c.tasks.len(), 2);
        let t = &c.tasks[0];
        assert_eq!((&*t.text, &*t.owner, &*t.due), ("Check errors", "Maya", "Friday"));
        assert!(c.tasks[1].done && c.questions.contains("Expand") && c.other.contains("plan"));
        assert_eq!(t.toggle(NOTES).unwrap(), NOTES.replace("- **Maya", "- [x] **Maya"));
        let edit = t.edit(NOTES, "Run checks", "Lee", "June 7").unwrap();
        assert_eq!(edit, NOTES.replace("**Maya**: Check errors (by Friday).", "**Lee**: Run checks (Due: June 7)"));
        assert_eq!(Content::parse(&edit).tasks[0].due, "June 7");
        assert!(t.toggle("Other notes").is_none());
    }

    #[test]
    fn timecodes_must_appear_in_the_source() {
        assert!(citation("Launch [04:18]", "Launch on Thursday").is_none());
        assert!(citation("Launch [04:68]", "[04:68] Launch").is_none());
        assert_eq!(citation("Launch [04:18]", "Hello\nLee: [04:18] Launch"), Some(("Launch", "04:18", "Lee: [04:18] Launch")));
    }

    #[test]
    fn adds_to_existing_actions_without_replacing_other_sections() {
        let result = Content::parse(NOTES).add(NOTES, "Prepare demo", "José", "Tuesday");
        assert_eq!(Content::parse(&result).tasks.len(), 3);
        assert_eq!(result.matches("## Action items").count(), 1);
        assert!(result.ends_with("## Links\n[plan](url)"));
    }

    #[test]
    fn draft_includes_only_selected_owners_and_deadlines() {
        let c = Content::parse(NOTES);
        let full = c.email(&[true, false], false);
        let short = c.email(&[true, false], true);
        assert!(full.contains("Maya will check errors by Friday.") && !full.contains("Leo"));
        assert!(short.contains("check errors") && !short.contains("Expand when?") && short.len() < full.len());
        let ticket = c.tasks[0].ticket();
        assert_eq!(ticket.owner.as_deref(), Some("Maya"));
        assert!(ticket.description.contains("Friday") && ticket.excerpt.is_empty());
    }

    #[test]
    fn follow_up_uses_first_person_and_preserves_decimal_values() {
        let c = Content::parse("Rate is 2.5%. Watch it tomorrow.\n## Decisions\n- Ship [03:15]\n## Next steps\n- You: Notify Support by Monday");
        let short = c.email(&[true], true);
        assert!(short.contains("2.5%.") && !short.contains("tomorrow"));
        assert!(short.contains("I’ll notify Support by Monday."));
        assert!(!c.email(&[true], false).contains("[03:15]"));
    }

    #[test]
    fn bold_owner_labels_and_empty_action_lists_are_handled() {
        let parsed = Content::parse("## Action items\n- **Maya:** Write release notes by Friday\n- None stated.");
        assert_eq!(parsed.tasks.len(), 1);
        assert_eq!(parsed.tasks[0].owner, "Maya");
        assert_eq!(parsed.tasks[0].due, "Friday");
        assert!(parsed.other.contains("None stated."));
    }

    #[test]
    fn no_invented_work_or_people_for_plain_text_and_code() {
        let c = Content::parse("My notes\n- a list\n```\n## Action items\n- [ ] example\n```");
        assert!(c.tasks.is_empty() && c.summary.contains("a list") && c.other.contains("example"));
        assert!(Content::default().email(&[], false).is_empty());
        let c = Content::parse("**Próximos passos**\r\n  1. [ ] Verificar preço 🚀\r\n");
        assert_eq!(c.tasks[0].owner, "");
        assert_eq!(
            c.tasks[0].toggle("**Próximos passos**\r\n  1. [ ] Verificar preço 🚀\r\n").unwrap(),
            "**Próximos passos**\r\n  1. [x] Verificar preço 🚀\r\n"
        );
    }
}
