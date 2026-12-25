//! Saved meeting associations are private profile data. Missing means a new
//! profile. A file that cannot be read must never be replaced with an empty map.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use commit_bird_core::workbench::is_id;
use serde::de::{Error, MapAccess, Visitor};
use serde::Deserializer;

type Map = BTreeMap<String, String>;
pub(crate) const UNAVAILABLE: &str = "Meeting project links could not be read. The original file was kept. Check the profile backup and reopen the app.";
const CHANGED: &str = "Meeting project links changed outside the app. Reopen the app before changing them.";

#[derive(Default)]
pub(crate) struct ProjectLinks {
    path: PathBuf,
    links: Option<Map>,
}

struct ValidLinks;

impl<'de> Visitor<'de> for ValidLinks {
    type Value = Map;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("one project per meeting")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Map, A::Error> {
        let mut links = Map::new();
        while let Some((meeting, project)) = input.next_entry::<String, String>()? {
            if !is_id(&meeting) || !is_id(&project) || links.insert(meeting, project).is_some() {
                return Err(A::Error::custom("invalid or repeated meeting link"));
            }
        }
        Ok(links)
    }
}

fn read(path: &Path) -> Option<Map> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Map::new()),
        Ok(meta) if meta.is_file() => {}
        _ => return None,
    }
    let bytes = std::fs::read(path).ok()?;
    let mut json = serde_json::Deserializer::from_slice(&bytes);
    let links = json.deserialize_map(ValidLinks).ok()?;
    json.end().ok()?;
    Some(links)
}

impl ProjectLinks {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join("meeting-projects.json");
        Self { links: read(&path), path }
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        self.links.is_none().then_some(UNAVAILABLE)
    }

    pub(crate) fn get(&self, meeting: &str) -> Option<&String> {
        self.links.as_ref()?.get(meeting)
    }

    /// Report missing records during startup without opening transcripts or
    /// modifying the original assignment. A valid UUID alone does not prove ownership.
    pub(crate) fn unresolved(
        &self,
        history: &commit_bird_core::history::MeetingHistory,
        valid: impl Fn(&str, &str) -> bool,
    ) -> usize {
        self.links.iter().flat_map(|links| links.iter())
            .filter(|(meeting, project)| !history.contains_file(meeting) || !valid(meeting, project))
            .count()
    }

    /// A stale default must not be used after another window changed this meeting.
    pub(crate) fn still_linked(&self, meeting: &str, project: Option<&str>) -> bool {
        self.links.is_some() && self.get(meeting).map(String::as_str) == project
            && read(&self.path).is_some_and(|links| links.get(meeting).map(String::as_str) == project)
    }

    pub(crate) fn set(&mut self, meeting: String, project: Option<String>) -> Result<(), String> {
        let links = self.links.as_ref().ok_or(UNAVAILABLE)?;
        if !is_id(&meeting) || project.as_deref().is_some_and(|id| !is_id(id)) {
            return Err("Check the selected meeting and project.".into());
        }
        if read(&self.path).as_ref() != Some(links) {
            return Err(CHANGED.into());
        }
        let mut next = links.clone();
        if let Some(project) = project {
            next.insert(meeting, project);
        } else {
            next.remove(&meeting);
        }
        commit_bird_core::history::write_private_json(&self.path, &next)?;
        self.links = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_core::workbench::new_id;

    #[test]
    fn missing_file_and_restarts_preserve_other_meetings() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, project) = (new_id(), new_id(), new_id());
        let mut store = ProjectLinks::load(dir.path());
        assert!(!store.path.exists());
        store.set(a.clone(), Some(project.clone())).unwrap();
        store.set(b.clone(), Some(project.clone())).unwrap();
        let mut again = ProjectLinks::load(dir.path());
        assert_eq!(again.get(&a), Some(&project));
        again.set(a.clone(), None).unwrap();
        let again = ProjectLinks::load(dir.path());
        assert_eq!(again.get(&a), None);
        assert_eq!(again.get(&b), Some(&project));
    }

    #[test]
    fn corrupt_duplicate_and_invalid_links_stay_untouched_on_every_launch() {
        let dir = tempfile::tempdir().unwrap();
        let (a, project) = (new_id(), new_id());
        let path = dir.path().join("meeting-projects.json");
        for data in ["{".into(), "{} true".into(), format!(r#"{{"{a}":"bad"}}"#),
                     format!(r#"{{"{a}":"{project}","{a}":"{project}"}}"#)] {
            std::fs::write(&path, &data).unwrap();
            for _ in 0..2 {
                let mut store = ProjectLinks::load(dir.path());
                assert_eq!(store.problem(), Some(UNAVAILABLE));
                assert!(store.set(a.clone(), Some(project.clone())).is_err());
                assert!(store.set(a.clone(), None).is_err());
                assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
            }
        }
    }

    #[test]
    fn startup_reports_missing_or_moved_destinations_without_changing_other_links() {
        let dir = tempfile::tempdir().unwrap();
        let history = commit_bird_core::history::MeetingHistory::new(dir.path().join("meetings"));
        let a = history.add(10, "first").unwrap().id;
        let b = history.add(20, "second").unwrap().id;
        let (current, moved) = (new_id(), new_id());
        let mut store = ProjectLinks::load(dir.path());
        store.set(a.clone(), Some(current.clone())).unwrap();
        store.set(b.clone(), Some(moved.clone())).unwrap();
        store.set(new_id(), Some(current.clone())).unwrap();
        let original = std::fs::read(&store.path).unwrap();
        for _ in 0..2 {
            let store = ProjectLinks::load(dir.path());
            assert_eq!(store.unresolved(&history, |_, project| project == current), 2);
            assert!(store.still_linked(&b, Some(&moved)));
            assert_eq!(std::fs::read(&store.path).unwrap(), original);
        }
        store.set(b, None).unwrap();
        assert_eq!(store.unresolved(&history, |_, _| true), 1);
        assert!(store.still_linked(&a, Some(&current)));
    }

    #[test]
    fn a_newer_assignment_survives_an_old_window_and_a_failed_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let (a, first, other) = (new_id(), new_id(), new_id());
        let mut old = ProjectLinks::load(dir.path());
        assert!(old.still_linked(&a, None));
        let unlinked = ProjectLinks::load(dir.path());
        old.set(a.clone(), Some(first.clone())).unwrap();
        assert!(!unlinked.still_linked(&a, None));
        ProjectLinks::load(dir.path()).set(a.clone(), Some(other.clone())).unwrap();
        assert!(!old.still_linked(&a, Some(&first)));
        assert!(!old.still_linked(&a, Some(&other)));
        assert_eq!(old.set(a.clone(), None), Err(CHANGED.into()));
        assert_eq!(old.get(&a), Some(&first));
        assert_eq!(ProjectLinks::load(dir.path()).get(&a), Some(&other));
    }
}
