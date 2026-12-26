//! A short, local title for the first request in an unnamed project CLI.
//! Only the title reaches the store. Discard ambiguous edits and credential-like input.
use commit_bird_term::{Key, Modifiers};

#[derive(Default)]
pub(super) struct FirstPrompt {
    line: String,
    skip: bool,
}

impl FirstPrompt {
    pub fn append(&mut self, text: &str) {
        if self.skip { return; }
        if text.chars().any(|c| c.is_control() && !c.is_whitespace()) {
            self.discard();
            return;
        }
        // Keep only a bounded prefix, even for a large paste.
        let room = 256 - self.line.chars().count();
        self.line.extend(text.chars().take(room));
    }

    fn discard(&mut self) {
        self.line.clear();
        self.skip = true;
    }

    pub fn key(&mut self, key: Key, held: Modifiers) -> Option<String> {
        match (key, held) {
            (Key::Enter, Modifiers::NONE) => {
                let submitted = std::mem::take(self);
                return title(&submitted.line);
            }
            (Key::Enter, Modifiers::SHIFT | Modifiers::ALT) => self.append(" "),
            (Key::Backspace, Modifiers::NONE) => {
                if self.line.chars().count() == 256 { self.discard(); } else { self.line.pop(); }
            }
            (Key::Char('c' | 'u'), Modifiers::CTRL) => *self = Self::default(),
            // The app cannot know which completion, history entry or edit the CLI applied.
            _ => self.discard(),
        }
        None
    }
}

fn title(input: &str) -> Option<String> {
    let first = input.trim().lines().next()?.trim();
    if !first.starts_with(char::is_alphabetic) { return None; }
    let lower = first.to_lowercase();
    if ["git ", "npm ", "cargo ", "curl ", "ssh ", "sudo ", "export ", "set ", "gh ", "claude ", "codex "]
        .iter().any(|cmd| lower.starts_with(cmd))
        || first.contains(['@', '=', '\\', '/', '\x60', '{', '}', '|'])
        || ["password", "secret", "api key", "api_key", "api-key", "bearer ", "token", "sk-", "ghp_",
            "github_pat_", "authorization:", "senha", "private key", "oauth", "passcode"]
            .iter().any(|s| lower.contains(s))
        || first.split_whitespace().any(|word| word.chars().count() > 28
            || word.chars().filter(char::is_ascii_digit).count() >= 5)
    {
        return None;
    }
    let words = first.split_whitespace().collect::<Vec<_>>();
    let mut words = words.as_slice();
    while let Some(n) = ["hey codex", "hey claude", "please", "can you", "could you", "would you",
        "help me", "i would like you to", "por favor", "você pode", "pode"].iter().find_map(|prefix| {
            let n = prefix.split_whitespace().count();
            (words.len() > n && words[..n].join(" ").trim_end_matches(',').to_lowercase() == *prefix).then_some(n)
        }) {
        words = &words[n..];
    }
    let mut name = String::new();
    for word in words.iter().take(8) {
        if name.chars().count() + 1 + word.chars().count() > 48 { break; }
        if !name.is_empty() { name.push(' '); }
        name.push_str(word.trim_end_matches(['.', '!', '?', ',', ':', ';']));
        if word.ends_with(['.', '!', '?', ';']) { break; }
    }
    if name.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count() < 2 { return None; }
    let mut chars = name.chars();
    Some(format!("{}{}", chars.next()?.to_uppercase(), chars.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_local_titles_keep_the_task_and_language() {
        assert_eq!(title("Could you please fix checkout retries? Then run tests.").as_deref(), Some("Fix checkout retries"));
        assert_eq!(title("Por favor, corrigir a conexão\nMore context").as_deref(), Some("Corrigir a conexão"));
        assert!(title("Please improve the readability of the meeting controls on all screens").unwrap().chars().count() <= 48);
        for value in ["", "/login", "git status", "yes", "sk-abc def", "my password is hello", "API_KEY=value", "email personal@example.com", "abc 123456", "https://example.com"] {
            assert_eq!(title(value), None, "{value}");
        }
    }

    #[test]
    fn use_only_a_submitted_request_with_known_edits() {
        let mut prompt = FirstPrompt::default();
        prompt.append("FiX");
        prompt.key(Key::Backspace, Modifiers::NONE);
        prompt.append("x audio");
        assert_eq!(prompt.key(Key::Enter, Modifiers::NONE).as_deref(), Some("Fix audio"));
        prompt.append("Discard this");
        prompt.key(Key::Up, Modifiers::NONE);
        assert_eq!(prompt.key(Key::Enter, Modifiers::NONE), None);
        prompt.append("Rename meetings");
        prompt.key(Key::Char('c'), Modifiers::CTRL);
        assert_eq!(prompt.key(Key::Enter, Modifiers::NONE), None);
    }
}
