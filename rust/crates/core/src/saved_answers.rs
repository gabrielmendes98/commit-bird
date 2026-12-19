//! Local bookmarks are independent of recorded meetings. Only the displayed
//! answer is saved, with no prompt, screenshot, transcript or provider context.
use std::{fs, io::ErrorKind, path::Path, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::history::{now_ms, write_private_json};

const FILE: &str = "saved-answers.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAnswer {
    pub id: String,
    pub saved_at: i64,
    pub text: String,
}

/// Shared by window snapshots. Publish changes only after the atomic write.
#[derive(Clone, Debug, Default)]
pub struct SavedAnswers(Arc<Vec<SavedAnswer>>);

impl SavedAnswers {
    pub fn load(dir: &Path) -> Result<Self, String> {
        match fs::read(dir.join(FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(|items| Self(Arc::new(items)))
                .map_err(|_| "Saved answers could not be read. The file was left unchanged.".into()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Could not read saved answers. {e}")),
        }
    }

    pub fn items(&self) -> &[SavedAnswer] {
        &self.0
    }

    pub fn find(&self, text: &str) -> Option<&SavedAnswer> {
        self.0.iter().find(|item| item.text == text)
    }

    pub fn save(&mut self, dir: &Path, text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            return Err("There is no answer to save.".into());
        }
        if self.find(text).is_some() {
            return Ok(());
        }
        let item = SavedAnswer {
            id: uuid::Uuid::new_v4().to_string(),
            saved_at: now_ms(),
            text: text.into(),
        };
        let mut next = self.items().to_vec();
        next.insert(0, item);
        self.commit(dir, next)
    }

    pub fn remove(&mut self, dir: &Path, id: &str) -> Result<(), String> {
        let Some(index) = self.0.iter().position(|item| item.id == id) else {
            return Err("This answer is no longer saved.".into());
        };
        let mut next = self.items().to_vec();
        next.remove(index);
        self.commit(dir, next)
    }

    fn commit(&mut self, dir: &Path, next: Vec<SavedAnswer>) -> Result<(), String> {
        write_private_json(&dir.join(FILE), &next)?;
        self.0 = Arc::new(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_versions_survive_restart_and_can_be_removed_independently() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let mut answers = SavedAnswers::load(dir).unwrap();
        let long = "Review **Friday**.\n\nKeep the launch at 10% until then.";
        let short = "Friday · 10%";
        for text in [long, short, long] {
            answers.save(dir, text).unwrap();
        }
        let mut restored = SavedAnswers::load(dir).unwrap();
        assert_eq!(restored.items(), answers.items());
        assert_eq!(restored.items().len(), 2);
        assert_eq!(restored.items()[0].text, short);
        restored.remove(dir, &answers.items()[0].id).unwrap();
        assert_eq!(SavedAnswers::load(dir).unwrap().items(), &answers.items()[1..]);
    }

    #[test]
    fn failed_changes_leave_the_existing_library_alone() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let mut answers = SavedAnswers::default();
        assert!(answers.save(dir, "   ").is_err());
        answers.save(dir, "first").unwrap();
        let bad_dir = dir.join(FILE);
        assert!(answers.save(&bad_dir, "second").is_err());
        assert!(answers.remove(&bad_dir, &answers.items()[0].id.clone()).is_err());
        assert_eq!(answers.items(), SavedAnswers::load(dir).unwrap().items());
        fs::write(&bad_dir, b"damaged").unwrap();
        assert!(SavedAnswers::load(dir).is_err());
        assert_eq!(fs::read(&bad_dir).unwrap(), b"damaged");
    }
}
