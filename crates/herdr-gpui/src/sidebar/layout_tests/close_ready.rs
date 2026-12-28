//! A close suggestion adds a line to its tab's row in the tabs list: the
//! reason, a check that asks before closing and a cross that keeps the tab.
//! The agents list shows the suggestion as a pill on the agent's row. Neither
//! navigates to the row under it.

use super::*;
use crate::{
    close_modal::{CloseConfirmation, Suggestion},
    config::{Density, LayoutMode, Style},
    menu::Page,
};
use gpui::MouseButton;

fn fixture(
    cx: &mut gpui::TestAppContext,
    tabs: bool,
) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = tabs;
        view.config.layout.mode = LayoutMode::Classic {
            density: Density::Comfortable,
            style: Style::Rounded,
        };
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_workspace_id = Some("w0".into());
        let agent = &mut snapshot.agents[0];
        agent.agent_status = AgentStatus::Done;
        agent.state_change_seq = 3;
        agent.tokens = vec![("close_ready".into(), "3 sidebar pill shipped".into())];
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    (view, cx)
}

fn draw(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn set_seq(view: &Entity<HerdrWindow>, cx: &mut gpui::VisualTestContext, seq: u64) {
    view.update(cx, |view, cx| {
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0].state_change_seq = seq;
        cx.notify();
    });
    draw(cx);
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let pill = cx.debug_bounds(selector).unwrap();
    cx.simulate_mouse_down(pill.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(pill.center(), MouseButton::Left, Modifiers::default());
    draw(cx);
}

fn assert_asks_to_close_t0(view: &Entity<HerdrWindow>, cx: &mut gpui::VisualTestContext) {
    view.read_with(cx, |view, _| {
        let snapshot = view.live.snapshot.as_ref().unwrap();
        assert_eq!(view.menu.page, Some(Page::ConfirmClose));
        let suggestion = Suggestion {
            pane: "p0".into(),
            offer: "3".into(),
        };
        assert_eq!(
            view.menu.close,
            CloseConfirmation::capture_suggested(snapshot, "t0", suggestion)
        );
        assert!(view.pending_navigation.is_none());
        assert!(view.tab_row_drag.is_none());
    });
}

#[gpui::test]
fn a_done_agent_row_offers_a_close_pill_that_asks_first(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx, false);
    draw(cx);
    let row = cx.debug_bounds("row-agent-p0").unwrap();
    let pill = cx.debug_bounds("close-ready-agent-p0").unwrap();
    let column = cx.debug_bounds("column-agent-p0").unwrap();
    assert!(pill.right() <= row.right());
    assert!(pill.top() >= row.top() && pill.bottom() <= row.bottom());
    assert!(column.right() <= pill.left());
    assert!(cx.debug_bounds("close-ready-agent-p1").is_none());

    // A new state retires the report, and the row keeps its height.
    set_seq(&view, cx, 4);
    assert!(cx.debug_bounds("close-ready-agent-p0").is_none());
    assert_eq!(
        cx.debug_bounds("row-agent-p0").unwrap().size.height,
        row.size.height
    );

    set_seq(&view, cx, 3);
    click(cx, "close-ready-agent-p0");
    assert_asks_to_close_t0(&view, cx);
}

#[gpui::test]
fn a_suggestion_adds_a_line_with_a_check_and_a_cross(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx, true);
    draw(cx);
    let row = cx.debug_bounds("row-tab-t0").unwrap();
    let plain = cx.debug_bounds("row-tab-t1").unwrap();
    let controls = cx.debug_bounds("close-ready-tab-t0").unwrap();
    let close = cx.debug_bounds("tab-close-t0").unwrap();
    assert!(row.size.height > plain.size.height);
    assert!(controls.top() >= close.bottom());
    assert!(controls.bottom() <= row.bottom());
    assert!(controls.right() <= row.right());
    assert!(cx.debug_bounds("column-tab-t0").unwrap().right() <= controls.left());
    let accept = cx.debug_bounds("close-accept-tab-t0").unwrap();
    let keep = cx.debug_bounds("close-keep-tab-t0").unwrap();
    assert!(accept.right() <= keep.left());
    assert!(cx.debug_bounds("close-ready-tab-t1").is_none());

    // A new state retires the suggestion, and the row loses the line.
    set_seq(&view, cx, 4);
    assert!(cx.debug_bounds("close-ready-tab-t0").is_none());
    assert_eq!(cx.debug_bounds("row-tab-t0").unwrap().size, plain.size);

    set_seq(&view, cx, 3);
    click(cx, "close-accept-tab-t0");
    assert_asks_to_close_t0(&view, cx);
}

#[gpui::test]
fn the_cross_keeps_the_tab_and_removes_the_line(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx, true);
    draw(cx);
    let plain = cx.debug_bounds("row-tab-t1").unwrap();
    click(cx, "close-keep-tab-t0");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, None);
        assert!(view.pending_navigation.is_none());
        assert!(view.tab_row_drag.is_none());
        let key = (view.endpoints[0].id.clone(), "p0".to_owned());
        assert_eq!(view.close_kept.get(&key).map(String::as_str), Some("3"));
    });
    assert!(cx.debug_bounds("close-ready-tab-t0").is_none());
    assert_eq!(cx.debug_bounds("row-tab-t0").unwrap().size, plain.size);

    // The agent's next turn can be suggested again.
    view.update(cx, |view, cx| {
        let agent = &mut Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0];
        agent.state_change_seq = 4;
        agent.tokens = vec![("close_ready".into(), "4 follow-up merged".into())];
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("close-ready-tab-t0").is_some());
}

#[gpui::test]
fn the_suggestion_sits_above_a_title_request(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx, true);
    view.update(cx, |view, cx| {
        let agent = &mut Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0];
        agent
            .tokens
            .push(("title_request".into(), "Nightly restart".into()));
        cx.notify();
    });
    draw(cx);
    let close = cx.debug_bounds("close-ready-tab-t0").unwrap();
    let title = cx.debug_bounds("title-request-tab-t0").unwrap();
    assert!(close.bottom() <= title.top());
    assert_eq!(close.left(), title.left());
    assert!(title.bottom() <= cx.debug_bounds("row-tab-t0").unwrap().bottom());
}
