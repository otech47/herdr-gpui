//! An agent that reports its work done gets a close pill on its row, and on
//! its tab's row in the tabs list in place of the x there. The pill asks
//! before closing and never navigates to the row under it.

use super::*;
use crate::{
    close_modal::CloseConfirmation,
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
        assert_eq!(
            view.menu.close,
            CloseConfirmation::capture_tab(snapshot, "t0")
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
fn a_done_agents_tab_row_trades_its_x_for_the_pill(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx, true);
    draw(cx);
    let row = cx.debug_bounds("row-tab-t0").unwrap();
    let pill = cx.debug_bounds("close-ready-tab-t0").unwrap();
    assert_eq!(pill.center().y, row.center().y);
    assert!(pill.right() <= row.right());
    assert!(cx.debug_bounds("column-tab-t0").unwrap().right() <= pill.left());
    assert!(cx.debug_bounds("tab-close-t0").is_none());
    assert!(cx.debug_bounds("tab-close-t1").is_some());
    assert!(cx.debug_bounds("close-ready-tab-t1").is_none());

    set_seq(&view, cx, 4);
    assert!(cx.debug_bounds("close-ready-tab-t0").is_none());
    assert!(cx.debug_bounds("tab-close-t0").is_some());
    assert_eq!(cx.debug_bounds("row-tab-t0").unwrap().size, row.size);

    set_seq(&view, cx, 3);
    click(cx, "close-ready-tab-t0");
    assert_asks_to_close_t0(&view, cx);
}
