//! Project-first view of format 1. The owner fields remain authorization
//! boundaries. Never rewrite a meeting, ticket, checkout or credential to
//! implement navigation. Rebuild links from their canonical IDs on each open.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn labels(w: &WorkbenchState) -> BTreeMap<String, String> {
    let mut counts = BTreeMap::new();
    for project in w.all_projects.iter() {
        *counts.entry(project.name.to_lowercase()).or_insert(0usize) += 1;
    }
    let mut labels = BTreeMap::new();
    let mut occurrences = BTreeMap::new();
    for p in w.all_projects.iter().filter(|p| counts[&p.name.to_lowercase()] > 1) {
        let owner = w.workspace(&p.workspace);
        let location = p.repositories.iter().find_map(|r| {
            r.github.clone().or_else(|| r.path.as_ref()?.file_name().map(|s| s.to_string_lossy().into_owned()))
        });
        let mut title = format!("{} · {}", p.name, owner.name);
        if let Some(location) = location { title.push_str(&format!(" · {location}")); }
        let title = one_line(&title);
        *occurrences.entry(title.to_lowercase()).or_insert(0usize) += 1;
        labels.insert(p.id.clone(), title);
    }
    // Two checkouts can have both the same project name and the same folder
    // name. Distinguish these without putting a full local path in a menu.
    let mut prefixes = BTreeMap::new();
    for id in labels.keys() {
        *prefixes.entry(id.chars().take(8).collect::<String>()).or_insert(0usize) += 1;
    }
    for (id, title) in &mut labels {
        if occurrences[&title.to_lowercase()] > 1 {
            let short = id.chars().take(8).collect::<String>();
            title.push_str(" · ");
            title.push_str(if prefixes[&short] == 1 { &short } else { id });
        }
    }
    labels
}

impl WorkbenchState {
    pub fn project_label(&self, p: &Project) -> String {
        self.project_names
            .get(&p.id)
            .cloned()
            .unwrap_or_else(|| one_line(&p.name))
    }

    /// History can point across project owners. Hidden shared tickets remain
    /// in the local store for synchronization but are no longer destinations.
    pub fn visible_ticket(&self, owner: &str, id: &str) -> bool {
        self.all_tickets.iter().any(|t| t.id == id && t.workspace == owner && !t.remote.as_ref().is_some_and(|r| r.hidden))
    }

    pub fn meeting_project(&self) -> Option<&Project> {
        let (owner, id) = match self.settings.meeting_project.as_deref() {
            Some("none") => return None,
            Some(id) => (None, id),
            None if self.settings.auto_tickets.len() == 1 => {
                let (owner, id) = self.settings.auto_tickets.first_key_value()?;
                // A saved preference in a different account was never consent
                // to draft all future meetings there. Require a direct choice.
                if owner != &self.active_workspace {
                    return None;
                }
                (Some(owner), id.as_str())
            }
            None => return None,
        };
        self.all_projects.iter().find(|p| {
            p.id == id
                && owner.is_none_or(|o| &p.workspace == o)
                && self.workspaces.iter().any(|w| w.id == p.workspace)
        })
    }

    /// A direct selection never switches the visible board. Only the owner
    /// already recorded for a live or paused meeting may receive its drafts.
    pub(super) fn destination_owner(&self, project: Option<&str>) -> Option<String> {
        let Some(id) = project else { return Some(self.listening_destination().id) };
        let target = self.all_projects.iter().find(|p| p.id == id)?;
        (self.known_owner(&target.workspace)
            && self.listening_workspace.as_ref().is_none_or(|owner| *owner == target.workspace))
            .then(|| target.workspace.clone())
    }

    pub fn needs_destination(&self) -> bool {
        match self.settings.meeting_project.as_deref() {
            Some("none") => false,
            None if self.settings.auto_tickets.is_empty() => false,
            _ => self.meeting_project().is_none(),
        }
    }
}

impl WorkbenchServices {
    pub(super) fn choose_destination(
        &mut self,
        w: &mut WorkbenchState,
        env: &Env,
        owner: &str,
        project: Option<&str>,
    ) -> Result<(), String> {
        if !self.workspaces.exists(owner)
            || project.is_some_and(|id| {
                !w.all_projects
                    .iter()
                    .any(|p| p.id == id && p.workspace == owner)
            })
        {
            return Err("The selected project changed. Choose a destination again.".into());
        }
        // One atomic settings update keeps older readers on the same target.
        self.save_workbench_settings(env, |s| {
            s.meeting_project = Some(project.unwrap_or("none").to_owned());
            if let Some(id) = project {
                s.auto_tickets.insert(owner.to_owned(), id.to_owned());
            } else {
                s.auto_tickets.remove(owner);
            }
        })?;
        self.publish(w);
        Ok(())
    }
}

pub(super) fn migrate(service: &mut WorkbenchServices, w: &mut WorkbenchState) {
    let owners: BTreeSet<_> = w.workspaces.iter().map(|o| &o.id).collect();
    let projects: BTreeMap<_, _> = w
        .all_projects
        .iter()
        .map(|p| (&p.id, &p.workspace))
        .collect();
    let tickets: BTreeMap<_, _> = w
        .all_tickets
        .iter()
        .map(|t| (&t.id, &t.workspace))
        .collect();
    let missing = projects.values().filter(|o| !owners.contains(**o)).count()
        + w.meeting_workspaces
            .values()
            .filter(|o| !owners.contains(*o))
            .count()
        + w.all_tickets
            .iter()
            .filter(|t| {
                !owners.contains(&t.workspace)
                    || t.project_id
                        .as_ref()
                        .is_some_and(|id| projects.get(id).copied() != Some(&t.workspace))
            })
            .count()
        + w.code
            .sessions
            .iter()
            .filter(|s| !s.closed && tickets.get(&s.ticket_id).copied() != Some(&s.workspace))
            .count();
    if missing > 0 {
        service.problems.push(format!("{missing} saved records have unresolved project or account links. Originals were kept. Check Projects before resuming work."));
    }
    if w.needs_destination() {
        service.problems.push("Choose a project or No tickets on Meeting. Automatic drafts are paused until you choose.".into());
    } else if w.settings.meeting_project.is_none()
        && let Some(target) = w.meeting_project()
    {
        // Promote the unambiguous ID in memory first. Normal settings saves
        // persist it. Merely opening an older profile leaves its files intact.
        let id = target.id.clone();
        service.settings.meeting_project = Some(id.clone());
        w.settings.meeting_project = Some(id);
    }
}
