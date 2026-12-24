//! Record committed views, never commands or credentials.
use crate::model::Page;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    pub page: Page,
    pub meeting: Option<String>,
    pub answers: bool,
    pub section: Option<crate::ui::settings::Section>,
    pub ticket: Option<String>,
    pub project: Option<String>,
    pub pull: Option<(String, u64)>,
    pub tab: Option<String>,
    pub owner: Option<String>,
}

#[derive(Default)]
pub(crate) struct History {
    entries: Vec<Visit>,
    index: usize,
    offsets: Vec<gpui_kit::Point<gpui_kit::Pixels>>,
}

impl History {
    pub fn offset(&self) -> gpui_kit::Point<gpui_kit::Pixels> {
        self.offsets.get(self.index).copied().unwrap_or_default()
    }

    pub fn remember(&mut self, point: gpui_kit::Point<gpui_kit::Pixels>) {
        if let Some(offset) = self.offsets.get_mut(self.index) {
            *offset = point;
        }
    }

    pub fn record(&mut self, visit: Visit) {
        if self.entries.get(self.index) == Some(&visit) {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.offsets.truncate(self.index + 1);
        self.offsets.push(Default::default());
        self.entries.push(visit);
        if self.entries.len() > 128 {
            self.entries.remove(0);
            self.offsets.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    pub fn target(&self, forward: bool) -> Option<&Visit> {
        self.entries.get(if forward {
            self.index + 1
        } else {
            self.index.checked_sub(1)?
        })
    }

    pub fn discard_target(&mut self, forward: bool) {
        if self.target(forward).is_none() {
            return;
        }
        let at = if forward { self.index + 1 } else { self.index - 1 };
        self.entries.remove(at);
        self.offsets.remove(at);
        if !forward {
            self.index -= 1;
        }
    }

    pub fn step(&mut self, forward: bool) -> Option<Visit> {
        let visit = self.target(forward)?.clone();
        self.index = if forward {
            self.index + 1
        } else {
            self.index - 1
        };
        Some(visit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_has_a_memory_bound_and_keeps_offsets_aligned() {
        let mut history = History::default();
        for n in 0..160 {
            history.record(Visit {
                page: Page::History,
                meeting: Some(n.to_string()),
                answers: false,
                section: None,
                ticket: None,
                project: None,
                pull: None,
                tab: None,
                owner: None,
            });
            history.remember(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(n as f32)));
        }
        assert_eq!(history.entries.len(), 128);
        history.discard_target(false);
        assert_eq!(history.offset().y, gpui_kit::px(159.));
        assert_eq!(history.step(false).unwrap().meeting.as_deref(), Some("157"));
        history.discard_target(true);
        assert!(history.target(true).is_none());
        assert_eq!(history.offset().y, gpui_kit::px(157.));
        while history.step(false).is_some() {}
        assert_eq!(history.offset().y, gpui_kit::px(32.));
        assert_eq!(history.entries[0].meeting.as_deref(), Some("32"));
    }

    #[test]
    fn only_new_destinations_replace_forward_history() {
        let mut h = History::default();
        let page = |page| Visit {
            page,
            meeting: None,
            answers: false,
            section: None,
            ticket: None,
            project: None,
            pull: None,
            tab: None,
            owner: None,
        };
        h.record(page(Page::Meeting));
        h.record(page(Page::Meeting));
        assert!(h.step(false).is_none());
        h.record(page(Page::History));
        let detail = Visit {
            meeting: Some("stable".into()),
            ..page(Page::History)
        };
        h.record(detail.clone());
        assert_eq!(h.step(false), Some(page(Page::History)));
        h.record(page(Page::History));
        assert_eq!(h.step(true), Some(detail));
        h.step(false);
        h.record(page(Page::Settings));
        assert!(h.step(true).is_none());
    }
}
