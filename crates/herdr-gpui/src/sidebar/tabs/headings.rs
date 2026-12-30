//! The line each group of rows stands under in the views that group the
//! list, and the order that keeps a project's rows together.

use super::{ListedTab, switches::Members, views::workspace_label_by_id};
use crate::{HerdrWindow, preferences::TabsView};
use herdr_board::tab_agent;
use std::collections::HashMap;

/// What a group's line names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::sidebar) enum Heading<'a> {
    /// A device, by its index among the window's endpoints.
    Device(usize),
    /// A project, as Jarvis calls it.
    Project(&'a str),
    /// The space of the tabs Jarvis has filed under no project.
    Space(&'a str),
}

/// The rows that move as one: a tab alone, or the tabs of a switched session.
fn units<'l, 'a>(
    listed: &'l [ListedTab<'a>],
    members: &Members<'_>,
) -> impl Iterator<Item = &'l [ListedTab<'a>]> {
    listed.chunk_by(|_, next| {
        members
            .get(&(next.endpoint, next.tab.tab_id.as_str()))
            .is_some_and(|member| !member.first)
    })
}

impl HerdrWindow {
    /// Whether the list groups its rows by project. One device alone has no
    /// view to choose, so it keeps its plain list.
    pub(in crate::sidebar) fn lists_by_project(&self) -> bool {
        self.sidebar_tabs_view == TabsView::ByProject && self.endpoints.len() > 1
    }

    /// The line each listed row stands under, or none in a view without lines.
    pub(super) fn headings<'a>(
        &'a self,
        listed: &[ListedTab<'a>],
        members: &Members<'_>,
    ) -> Option<Vec<Heading<'a>>> {
        if self.lists_by_project() {
            return Some(
                units(listed, members)
                    .flat_map(|unit| std::iter::repeat_n(self.filed(unit).0, unit.len()))
                    .collect(),
            );
        }
        (self.sidebar_tabs_view == TabsView::ByDevice && self.endpoints.len() > 1).then(|| {
            listed
                .iter()
                .map(|row| Heading::Device(row.endpoint))
                .collect()
        })
    }

    /// The rows by project, the tabs of one task side by side in it, and the
    /// tabs without a project after them. A project and a task each take the
    /// place of their first row, so the list's sort orders them too.
    pub(super) fn by_project<'a>(
        &'a self,
        listed: &[ListedTab<'a>],
        members: &Members<'_>,
    ) -> Vec<ListedTab<'a>> {
        let (mut groups, mut tasks) = (HashMap::new(), HashMap::new());
        let mut placed: Vec<_> = units(listed, members)
            .enumerate()
            .map(|(place, unit)| {
                let (heading, task) = self.filed(unit);
                let group = *groups.entry(heading).or_insert(place);
                let task =
                    task.map_or(place, |task| *tasks.entry((heading, task)).or_insert(place));
                let unfiled = matches!(heading, Heading::Space(_));
                ((unfiled, group, task), unit)
            })
            .collect();
        placed.sort_by_key(|(key, _)| *key);
        placed
            .into_iter()
            .flat_map(|(_, unit)| unit)
            .copied()
            .collect()
    }

    /// The group and the task of rows that move as one. A switched session's
    /// new tab is not filed at first, so any of its tabs places the others.
    fn filed<'a>(&'a self, unit: &[ListedTab<'a>]) -> (Heading<'a>, Option<&'a str>) {
        let filed = unit.iter().find_map(|row| {
            let pane = tab_agent(row.snapshot, &row.tab.tab_id).map(|agent| agent.pane_id.as_str());
            self.jarvis_filed(row.endpoint, &row.tab.tab_id, pane)
        });
        match filed {
            Some(filed) => (
                Heading::Project(&filed.project),
                Some(filed.task.as_str()).filter(|task| !task.is_empty()),
            ),
            None => {
                let space = unit
                    .first()
                    .and_then(|row| workspace_label_by_id(row.snapshot, &row.tab.workspace_id));
                (Heading::Space(space.unwrap_or_default()), None)
            }
        }
    }
}
