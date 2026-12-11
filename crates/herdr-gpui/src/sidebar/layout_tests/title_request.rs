//! An agent's title request adds a line to its tab's row naming the title,
//! with a check and a cross at its end. Either answer removes the line at
//! once and never navigates to the row under it. Without a request, a Claude
//! tab offers a refresh icon that asks its agent for a new title.

use super::*;
use crate::{
    config::{Density, LayoutMode, Style},
    sidebar::TitleAnswer,
};
use gpui::MouseButton;

fn fixture(cx: &mut gpui::TestAppContext) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = true;
        view.config.layout.mode = LayoutMode::Classic {
            density: Density::Comfortable,
            style: Style::Rounded,
        };
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_workspace_id = Some("w0".into());
        snapshot.agents[0].tokens = vec![("title_request".into(), "Nightly restart".into())];
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    (view, cx)
}

fn draw(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let button = cx.debug_bounds(selector).unwrap();
    cx.simulate_mouse_down(button.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(button.center(), MouseButton::Left, Modifiers::default());
    draw(cx);
}

fn answered(view: &Entity<HerdrWindow>, cx: &mut gpui::VisualTestContext) -> Option<TitleAnswer> {
    view.read_with(cx, |view, _| {
        assert!(view.pending_navigation.is_none());
        assert!(view.tab_row_drag.is_none());
        let key = (view.endpoints[0].id.clone(), "p0".to_owned());
        view.title_answers.get(&key).map(|(title, answer)| {
            assert_eq!(title, "Nightly restart");
            *answer
        })
    })
}

#[gpui::test]
fn a_title_request_adds_a_line_with_a_check_and_a_cross(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    draw(cx);
    let row = cx.debug_bounds("row-tab-t0").unwrap();
    let plain = cx.debug_bounds("row-tab-t1").unwrap();
    let controls = cx.debug_bounds("title-request-tab-t0").unwrap();
    let close = cx.debug_bounds("tab-close-t0").unwrap();
    assert!(row.size.height > plain.size.height);
    assert!(controls.top() >= close.bottom());
    assert!(controls.bottom() <= row.bottom());
    assert!(controls.right() <= row.right());
    assert!(cx.debug_bounds("column-tab-t0").unwrap().right() <= controls.left());
    let accept = cx.debug_bounds("title-accept-tab-t0").unwrap();
    let reject = cx.debug_bounds("title-reject-tab-t0").unwrap();
    assert!(accept.right() <= reject.left());
    assert!(cx.debug_bounds("title-request-tab-t1").is_none());

    click(cx, "title-accept-tab-t0");
    assert_eq!(answered(&view, cx), Some(TitleAnswer::Accept));
    assert!(cx.debug_bounds("title-request-tab-t0").is_none());
    assert_eq!(
        cx.debug_bounds("row-tab-t0").unwrap().size.height,
        plain.size.height
    );
}

#[gpui::test]
fn the_cross_rejects_the_request(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    draw(cx);
    click(cx, "title-reject-tab-t0");
    assert_eq!(answered(&view, cx), Some(TitleAnswer::Reject));
    assert!(cx.debug_bounds("title-request-tab-t0").is_none());
}

#[gpui::test]
fn an_answered_request_shows_no_line(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0]
            .tokens
            .push(("title_answer".into(), "accept".into()));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("title-request-tab-t0").is_none());
    assert_eq!(answered(&view, cx), None);
}

fn without_request(view: &Entity<HerdrWindow>, cx: &mut gpui::VisualTestContext) {
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].tokens.clear();
        cx.notify();
    });
    draw(cx);
}

#[gpui::test]
fn a_claude_tab_has_a_refresh_icon_left_of_its_close_x(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    draw(cx);
    // The rename line has its own controls, so the icon waits for an answer.
    assert!(cx.debug_bounds("title-refresh-tab-t0").is_none());
    without_request(&view, cx);
    let refresh = cx.debug_bounds("title-refresh-tab-t0").unwrap();
    let close = cx.debug_bounds("tab-close-t0").unwrap();
    assert!(refresh.right() <= close.left());
    assert_eq!(refresh.center().y, close.center().y);
    // Tab t1 runs no agent, so nothing can take a new title there.
    assert!(cx.debug_bounds("title-refresh-tab-t1").is_none());

    click(cx, "title-refresh-tab-t0");
    view.read_with(cx, |view, _| {
        assert!(view.pending_navigation.is_none());
        let key = (view.endpoints[0].id.clone(), "p0".to_owned());
        assert!(view.title_refreshes.contains_key(&key));
    });
}

#[gpui::test]
fn an_ask_on_the_device_keeps_the_refresh_icon_pending(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    without_request(&view, cx);
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0]
            .tokens
            .push(("title_refresh".into(), "asked".into()));
        cx.notify();
    });
    draw(cx);
    view.read_with(cx, |view, _| {
        let agent = &view.live.snapshot.as_ref().unwrap().agents[0];
        assert!(view.title_refresh_pending(0, agent));
    });
    assert!(cx.debug_bounds("title-refresh-tab-t0").is_some());
}
