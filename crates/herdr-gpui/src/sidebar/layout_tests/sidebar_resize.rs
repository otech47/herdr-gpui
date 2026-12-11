use super::*;
use gpui::MouseButton;

#[gpui::test]
fn dragging_the_sidebar_edge_resizes_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = false;
        view
    });
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let edge = cx.debug_bounds("sidebar-resize").unwrap();
    let start = edge.center();
    let before = view.read_with(cx, |view, _| view.sidebar_width);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(100.), start.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(start.x + px(100.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let after = view.read_with(cx, |view, _| view.sidebar_width);
    assert_eq!(
        after,
        Some(super::super::metrics::SIDEBAR_WIDTH + 100.),
        "edge {edge:?}, width before {before:?}"
    );
}
