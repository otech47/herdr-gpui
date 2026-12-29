//! The Jarvis panel in a window with two devices: its place beside the
//! terminal, the icon on tabs that carry a request, and the way to a tab.

use super::tabs_views::{draw, two_devices};
use super::*;
use crate::{jarvis::List, state::ConnectionStatus};

fn request(id: &str, host: &str, tab: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "group": "running", "updated": 1,
        "sessions": [{"host": host, "tab_id": tab}]})
}

/// What Jarvis serves with `usage`. It calls the window's local device `here`
/// and the other one `mini`.
fn list(usage: serde_json::Value) -> List {
    let mut list: List = serde_json::from_value(serde_json::json!({
        "requests": [request("busy", "here", "t0"), request("far", "mini", "r0")],
        "devices": [
            {"id": "here", "name": "Studio", "machine": "This-Mac"},
            {"id": "mini", "name": "Mini", "machine": "mini"},
        ],
        "usage": usage,
    }))
    .unwrap();
    list.base = Some(url::Url::parse("http://jarvis.example:8787").unwrap());
    list.machine = Some("this-mac".into());
    list
}

/// The two-device window, both connected, with the panel on.
fn window(cx: &mut gpui::TestAppContext) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = two_devices(cx);
    view.update(cx, |view, _| {
        let list = list(serde_json::json!([]));
        view.config.jarvis = list.base.clone().into_iter().collect();
        view.live.status = ConnectionStatus::Connected;
        view.endpoints[1].live.status = ConnectionStatus::Connected;
        view.jarvis.hold(list);
    });
    (view, cx)
}

#[gpui::test]
fn the_panel_sits_at_the_right_edge_and_leaves_the_sidebar_as_it_is(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    cx.simulate_resize(size(px(1200.), px(700.)));
    draw(cx);
    let (panel, sidebar) = (
        cx.debug_bounds("jarvis-panel").unwrap(),
        cx.debug_bounds("sidebar").unwrap(),
    );
    assert_eq!(panel.right(), px(1200.));
    assert_eq!(panel.size.width, px(380.));
    let terminal = cx.debug_bounds("terminal").unwrap();
    assert!(terminal.left() >= sidebar.right() && terminal.right() <= panel.left());
    view.update(cx, |view, _| view.jarvis.show(false));
    draw(cx);
    assert!(cx.debug_bounds("jarvis-panel").is_none());
    assert_eq!(cx.debug_bounds("sidebar").unwrap(), sidebar);
    assert!(cx.debug_bounds("terminal").unwrap().right() > panel.left());
}

#[gpui::test]
fn dragging_the_edge_sets_the_width_and_a_double_click_takes_it_back(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    cx.simulate_resize(size(px(1200.), px(700.)));
    draw(cx);
    let edge = cx.debug_bounds("jarvis-resize").unwrap().center();
    cx.simulate_mouse_down(edge, gpui::MouseButton::Left, Modifiers::default());
    for x in [780., 700.] {
        let to = point(px(x), edge.y);
        cx.simulate_mouse_move(to, gpui::MouseButton::Left, Modifiers::default());
    }
    let end = point(px(700.), edge.y);
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, Modifiers::default());
    draw(cx);
    assert_eq!(cx.debug_bounds("jarvis-panel").unwrap().left(), px(700.));
    view.read_with(cx, |view, _| assert_eq!(view.jarvis_width(), 500.));
    let edge = cx.debug_bounds("jarvis-resize").unwrap().center();
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: edge,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    view.read_with(cx, |view, _| assert_eq!(view.jarvis_width(), 380.));
}

#[gpui::test]
fn a_tab_that_carries_a_request_shows_the_icon_only_while_the_panel_is_on(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    draw(cx);
    assert!(cx.debug_bounds("jarvis-open-tab-local-t0").is_some());
    assert!(cx.debug_bounds("jarvis-open-tab-local-t1").is_none());
    view.update(cx, |view, _| {
        assert_eq!(view.jarvis_request_of(1, "r0").unwrap().id, "far");
        assert!(view.jarvis_request_of(1, "t0").is_none());
        view.jarvis.show(false);
    });
    draw(cx);
    assert!(cx.debug_bounds("jarvis-open-tab-local-t0").is_none());
}

/// Needs a build that shows pages, which the panel's page is.
#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn the_page_moves_the_window_to_a_tab_that_is_still_open(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let go = |host: &str, workspace: &str, tab: &str, cx: &mut gpui::VisualTestContext| {
        let body = serde_json::json!({"kind": "jarvis", "action": "go", "host": host,
            "workspace": workspace, "tab": tab});
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.jarvis_posted(r#"{"action":"loaded"}"#, window, cx);
                view.jarvis_loaded("http://jarvis.example:8787/panel/", cx);
                view.jarvis_posted(&body.to_string(), window, cx);
            });
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| view.selected_endpoint)
    };
    assert_eq!(
        go("mini", "w1", "r0", cx),
        0,
        "a page that was not asked for"
    );
    view.update(cx, |view, _| {
        let base = view.config.jarvis[0].clone();
        view.jarvis.panel.ask(base);
    });
    assert_eq!(go("mini", "w1", "gone", cx), 0);
    assert!(view.read_with(cx, |view, _| view.flash.is_some()));
    assert_eq!(go("mini", "w1", "r0", cx), 1);
}

#[gpui::test]
fn the_panel_says_when_jarvis_is_silent(cx: &mut gpui::TestAppContext) {
    let (_, cx) = window(cx);
    draw(cx);
    assert!(cx.debug_bounds("jarvis-note").is_some());
}

#[gpui::test]
fn a_used_up_plan_goes_by_the_numbers_jarvis_has_before_the_windows_own(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{sidebar::agents::Mark, usage::Host};
    use herdr_client::protocol::AgentStatus::Idle;
    let (view, cx) = window(cx);
    let mut codex = snapshot(1).agents[0].clone();
    codex.agent = Some("codex".into());
    let plan = |host: &str, used: u32, resets_at: Option<u64>| {
        serde_json::json!({"host": host, "agent": "codex", "name": "Codex",
            "windows": [{"kind": "week", "label": "Week", "used": used, "resets_at": resets_at}]})
    };
    // On `here`, whose plan this window read as used up, and on `mini`, whose
    // plan it never read.
    let mut marks = |usage: Vec<serde_json::Value>| {
        view.update(cx, |view, _| {
            view.usage.seed(Host::Local, &[("codex", 100.)]);
            view.jarvis.hold(list(usage.into()));
            [0, 1].map(|endpoint| view.mark(endpoint, Some(&codex), Idle))
        })
    };
    let idle = Mark::Status(Idle);
    assert_eq!(marks(vec![]), [Mark::Limited, idle]);
    let used_up = plan("mini", 100, None);
    assert_eq!(marks(vec![used_up.clone()]), [Mark::Limited, Mark::Limited]);
    let left = plan("here", 40, None);
    assert_eq!(marks(vec![left, used_up]), [idle, Mark::Limited]);
    assert_eq!(
        marks(vec![plan("mini", 100, Some(1))]),
        [Mark::Limited, idle]
    );
}
