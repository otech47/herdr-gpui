//! The tabs list draws every row of the board's sample, part by part, and
//! says nothing about a tab that the board does not. A client in another
//! process draws from the same lines, so a text only this window painted
//! would be missing there.

use super::*;
use crate::{
    icons::AgentIcon,
    monitoring::{Tab, Watched, Watchers},
    sidebar::agents::status_text,
    usage::Host,
};
use herdr_board::{Action, Line, Mark, Part, Sample};

/// The gaps between two texts of a line.
const GAPS: [&str; 2] = [" ", " · "];

/// The marks a window gives a tab beyond what its daemon reports.
fn seed_marks(view: &mut HerdrWindow) {
    let tab = |mark| Tab {
        id: status_text(mark).into(),
        socket: String::new(),
    };
    let stopped = Watched {
        stopped: true,
        ..Watched::default()
    };
    let watching = Watched {
        under: vec!["claude".into()],
        ..Watched::default()
    };
    view.monitoring.seed(
        Host::Local,
        Watchers::from_iter([
            (tab(Mark::Limited), stopped),
            (tab(Mark::Monitoring), watching),
        ]),
    );
}

/// Draws a frame whose rows [`assert_row_shows`] can read.
pub(super) fn draw(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| {
        cx.set_global(PaintLog::default());
        full_draw(window, cx).clear(cx);
    });
}

/// Asserts that row `key` shows every part of `lines`, and no other text but
/// the number cmd-1 to cmd-9 count it by.
pub(super) fn assert_row_shows(
    cx: &mut gpui::VisualTestContext,
    key: &str,
    number: Option<usize>,
    lines: &[Line],
) {
    let Some(row) = cx.debug_bounds(format!("row-{key}").leak()) else {
        panic!("{key} is not drawn");
    };
    let mut texts = Vec::new();
    for part in lines.iter().flatten() {
        let probe = match part {
            Part::Dot { mark } => format!("dot-{key}-{mark:?}"),
            Part::Icon { agent } => {
                let icon = AgentIcon::from_identity(agent.as_deref());
                format!("agent-icon-{key}-{icon:?}")
            }
            Part::Text { text, .. } | Part::Tag { text, .. } => {
                texts.push(text.as_str());
                continue;
            }
            Part::Button(button) => {
                let name = match button.action {
                    Action::CloseAccept => "close-accept",
                    Action::CloseDismiss => "close-keep",
                    Action::TitleAccept => "title-accept",
                    Action::TitleDismiss => "title-reject",
                };
                format!("{name}-{key}")
            }
        };
        let drawn = cx.debug_bounds(probe.clone().leak());
        assert!(
            drawn.is_some_and(|drawn| row.contains(&drawn.center())),
            "{key} does not show {part:?} as {probe}"
        );
    }
    let number = number.map(|number| number.to_string());
    let painted: Vec<SharedString> = cx.update(|_, cx| {
        let log = cx.global::<PaintLog>().0.iter();
        log.filter(|(_, bounds)| row.contains(&bounds.center()))
            .map(|(text, _)| text.clone())
            .filter(|text| {
                number.as_deref() != Some(text.as_ref()) && !GAPS.contains(&text.as_ref())
            })
            .collect()
    });
    assert_eq!(painted, texts, "the texts of {key}");
}

#[gpui::test]
fn every_sample_row_shows_its_parts_and_no_other_text(cx: &mut gpui::TestAppContext) {
    let Sample { snapshot, board } = herdr_board::sample();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = true;
        seed_marks(&mut view);
        view
    });
    // A row below the window's edge would not paint.
    cx.simulate_resize(size(px(800.), px(2400.)));
    for space in &board.devices[0].spaces {
        view.update(cx, |view, _| {
            let mut snapshot = snapshot.clone();
            snapshot.focused_workspace_id = Some(space.id.clone());
            view.live.snapshot = Some(Arc::new(snapshot));
        });
        draw(cx);
        for (index, tab) in space.tabs.iter().enumerate() {
            let key = format!("tab-{}", tab.id);
            assert_row_shows(cx, &key, Some(index + 1), &tab.lines);
        }
    }
}
