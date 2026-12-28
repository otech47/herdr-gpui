//! The Jarvis section: off until its switch turns it on, the requests in the
//! phone app's groups, and the way between a request, its tab and its page.

use super::tabs_views::{draw, two_devices};
use super::*;
use crate::{
    NavigationTarget,
    browser::{Location, Pick, Store},
    jarvis::List,
    preferences::Section,
    state::ConnectionStatus,
};
use gpui::MouseButton;

fn tab(host: &str, workspace: &str, tab: &str) -> serde_json::Value {
    serde_json::json!({"session": format!("{host}:{tab}"), "host": host,
        "workspace_id": workspace, "tab_id": tab})
}

fn request(id: &str, group: &str, place: &str, tabs: &[serde_json::Value]) -> serde_json::Value {
    serde_json::json!({
        "id": id, "title": format!("title {id}"), "group": group, "line": format!("line\n{id}"),
        "unread": group == "unread", "updated": 1, "sessions": tabs,
        "where": {"host": "mini", "host_name": "Mini", "space": place},
    })
}

/// The two-device window, both connected, with `[jarvis]` set. Jarvis calls
/// the local device `here` and the other one `mini`.
fn window(cx: &mut gpui::TestAppContext) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = two_devices(cx);
    view.update(cx, |view, _| {
        view.config.jarvis = vec![url::Url::parse("http://jarvis.example:8787").unwrap()];
        view.live.status = ConnectionStatus::Connected;
        view.endpoints[1].live.status = ConnectionStatus::Connected;
        let mut list: List = serde_json::from_value(serde_json::json!({
            "requests": [
                request("fresh", "unread", "background", &[]),
                request("asks", "needs_you", "herdr", &[tab("mini", "w1", "r0")]),
                request("busy", "running", "herdr", &[tab("here", "w0", "t0")]),
                request("ended", "done", "herdr", &[tab("mini", "w1", "gone")]),
            ],
            "devices": [
                {"id": "here", "name": "Studio", "machine": "This-Mac"},
                {"id": "mini", "name": "Mini", "machine": "mini"},
            ],
        }))
        .unwrap();
        list.base = Some(view.config.jarvis[0].clone());
        list.machine = Some("this-mac".into());
        view.jarvis.hold(list);
    });
    (view, cx)
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let position = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

/// The pages open in both devices' spaces, each with the tab it sits beside.
fn pages(
    view: &Entity<HerdrWindow>,
    cx: &mut gpui::VisualTestContext,
) -> Vec<(String, Option<Pick>)> {
    view.read_with(cx, |view, cx| {
        let Some(store) = cx.try_global::<Store>() else {
            return Vec::new();
        };
        let mut pages = Vec::new();
        for endpoint in &view.endpoints {
            for workspace in ["w0", "w1"] {
                pages.extend(
                    store
                        .in_workspace(&crate::browser::scope(endpoint), workspace)
                        .filter_map(|tab| match &tab.location {
                            Some(Location::Web { url }) => {
                                Some((url.as_str().to_owned(), tab.session.clone()))
                            }
                            _ => None,
                        }),
                );
            }
        }
        pages
    })
}

#[gpui::test]
fn the_section_takes_no_room_until_it_is_turned_on(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| view.jarvis.shown = false);
    draw(cx);
    let tabs = cx.debug_bounds("tabs-section").unwrap();
    for absent in ["jarvis-section", "jarvis-open-tab-local-t0"] {
        assert!(cx.debug_bounds(absent).is_none(), "{absent}");
    }
    view.update(cx, |view, cx| view.toggle_jarvis(cx));
    draw(cx);
    let section = cx.debug_bounds("jarvis-section").unwrap();
    assert!(section.top() >= cx.debug_bounds("spaces-section").unwrap().bottom());
    assert!(section.bottom() <= cx.debug_bounds("tabs-section").unwrap().top());
    assert!(view.read_with(cx, |view, _| view.sidebar_sections_modified));
    view.update(cx, |view, cx| view.toggle_jarvis(cx));
    draw(cx);
    assert_eq!(cx.debug_bounds("tabs-section").unwrap(), tabs);
}

#[gpui::test]
fn without_an_address_there_is_nothing_to_turn_on(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| view.config.jarvis.clear());
    draw(cx);
    for absent in ["jarvis-section", "jarvis-open-tab-local-t0"] {
        assert!(cx.debug_bounds(absent).is_none(), "{absent}");
    }
}

#[gpui::test]
fn requests_stand_in_the_phones_groups_with_finished_ones_folded(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    let order = [
        "jarvis-group-needs-you",
        "row-jarvis-asks",
        "jarvis-group-new",
        "row-jarvis-fresh",
        "jarvis-group-at-work",
        "row-jarvis-busy",
        "jarvis-group-done",
    ]
    .map(|selector| cx.debug_bounds(selector).unwrap().top());
    assert!(order.is_sorted(), "{order:?}");
    assert!(cx.debug_bounds("row-jarvis-ended").is_none());
    let height = |cx: &mut gpui::VisualTestContext, row| cx.debug_bounds(row).unwrap().size.height;
    assert!(height(cx, "row-jarvis-asks") > height(cx, "row-jarvis-busy"));
    cx.update(|_, cx| {
        let probes = &cx.global::<TextProbes>().0;
        for text in [
            "needs you",
            "title asks",
            "line asks",
            "herdr · Mini",
            "background",
            "done 1 \u{25b8}",
        ] {
            assert!(probes.contains_key(text), "{text} not painted");
        }
        assert!(!probes.contains_key("line busy"));
    });
    click(cx, "jarvis-done");
    draw(cx);
    assert!(cx.debug_bounds("row-jarvis-ended").is_some());
    view.update(cx, |view, cx| view.toggle_section(Section::Jarvis, cx));
    draw(cx);
    assert!(cx.debug_bounds("jarvis-scroll").is_none());
    assert!(cx.debug_bounds("header-jarvis").is_some());
}

#[gpui::test]
fn the_open_tab_and_its_request_point_at_each_other(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    view.read_with(cx, |view, _| {
        let of = |endpoint, tab| {
            view.jarvis_request_of(endpoint, tab)
                .map(|request| request.id.as_str())
        };
        assert_eq!(of(0, "t0"), Some("busy"));
        assert_eq!(of(0, "t1"), None);
        assert_eq!(of(1, "r0"), Some("asks"));
        assert_eq!(of(0, "r0"), None, "the same tab id on another device");
    });
    assert!(cx.debug_bounds("jarvis-open-tab-local-t0").is_some());
    assert!(cx.debug_bounds("jarvis-open-tab-local-t1").is_none());
    let icon = cx.debug_bounds("jarvis-open-tab-local-t0").unwrap();
    let close = cx.debug_bounds("tab-close-t0").unwrap();
    assert!(icon.right() <= close.left());
}

#[gpui::test]
fn a_press_on_a_request_goes_to_its_tab(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    click(cx, "row-jarvis-asks");
    view.read_with(cx, |view, _| {
        assert_eq!(view.selected_endpoint, 1);
        assert_eq!(
            view.pending_navigation,
            Some(NavigationTarget::Tab("r0".into()))
        );
    });
    assert!(pages(&view, cx).is_empty());
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn a_request_without_a_tab_here_opens_its_conversation_once(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let url = "http://jarvis.example:8787/request/?id=fresh".to_owned();
    for _ in 0..2 {
        draw(cx);
        click(cx, "row-jarvis-fresh");
        assert_eq!(pages(&view, cx), [(url.clone(), None)]);
    }
    // A tab on a device that is not connected cannot be shown either.
    view.update(cx, |view, _| {
        view.endpoints[1].live.status = ConnectionStatus::Disconnected;
    });
    draw(cx);
    assert!(cx.debug_bounds("jarvis-open-jarvis-asks").is_none());
    click(cx, "row-jarvis-asks");
    assert_eq!(pages(&view, cx).len(), 2);
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn the_icon_opens_the_conversation_beside_the_tabs_terminal(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let beside = |id: &str, tab: &str| {
        (
            format!("http://jarvis.example:8787/request/?id={id}"),
            Some(Pick::Herdr(tab.into())),
        )
    };
    draw(cx);
    click(cx, "jarvis-open-tab-local-t0");
    assert_eq!(pages(&view, cx), [beside("busy", "t0")]);
    draw(cx);
    click(cx, "jarvis-open-jarvis-busy");
    assert_eq!(pages(&view, cx), [beside("busy", "t0")]);
    draw(cx);
    click(cx, "jarvis-open-jarvis-asks");
    assert_eq!(
        pages(&view, cx),
        [beside("busy", "t0"), beside("asks", "r0")]
    );
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn ask_opens_a_new_request(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    click(cx, "jarvis-ask");
    assert_eq!(
        pages(&view, cx),
        [("http://jarvis.example:8787/request/".to_owned(), None)]
    );
}

#[gpui::test]
fn a_silent_server_says_so_above_the_last_list(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    draw(cx);
    assert!(cx.debug_bounds("jarvis-silent").is_none());
    view.update(cx, |view, _| view.jarvis.hold_silent());
    draw(cx);
    let silent = cx.debug_bounds("jarvis-silent").unwrap();
    assert!(silent.bottom() <= cx.debug_bounds("row-jarvis-asks").unwrap().top());
}
