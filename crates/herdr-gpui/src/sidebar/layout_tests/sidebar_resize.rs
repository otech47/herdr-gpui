use super::*;
use gpui::{MouseButton, Pixels, Point};

fn drag(cx: &mut gpui::VisualTestContext, from: Point<Pixels>, by: f32) {
    let to = point(from.x + px(by), from.y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

#[gpui::test]
fn the_sidebar_edge_drags_from_either_side(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = false;
        view
    });
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let width = super::super::metrics::SIDEBAR_WIDTH;
    let y = cx.debug_bounds("sidebar-resize").unwrap().center().y;
    let width_now =
        |cx: &mut gpui::VisualTestContext| view.read_with(cx, |view, _| view.sidebar_width);

    drag(cx, point(px(width - 3.), y), 100.);
    assert_eq!(width_now(cx), Some(width + 100.));

    // Over the terminal, past the sidebar's own edge.
    drag(cx, point(px(width + 100. + 8.), y), -50.);
    assert_eq!(width_now(cx), Some(width + 50.));
    view.read_with(cx, |view, _| assert!(view.selection.is_none()));
}
