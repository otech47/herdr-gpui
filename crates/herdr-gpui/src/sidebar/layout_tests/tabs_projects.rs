//! The view by project: the tabs of the "all" view, in the projects Jarvis
//! files them under, then the ones without a project under their space.

use super::tabs_attention::listed;
use super::tabs_views::{draw, two_devices};
use super::tabs_views_reorder::lift;
use super::*;
use crate::{
    jarvis::List,
    preferences::{TabsSort, TabsView},
    state::ConnectionStatus,
};
use gpui::MouseButton;
use herdr_client::protocol::AgentStatus;

/// What Jarvis serves with each `(host, tab, project, task)`. It calls the
/// window's local device `here` and the other one `mini`.
fn filed(tabs: &[(&str, &str, &str, &str)]) -> List {
    let mut list: List = serde_json::from_value(serde_json::json!({
        "requests": [],
        "devices": [
            {"id": "here", "name": "Studio", "machine": "This-Mac"},
            {"id": "mini", "name": "Mini", "machine": "mini"},
        ],
        "tabs": tabs.iter().map(|(host, tab, project, task)| serde_json::json!({
            "host": host, "tab_id": tab, "pane_id": format!("pane-{tab}"),
            "project": project, "task": task,
        })).collect::<Vec<_>>(),
    }))
    .unwrap();
    list.machine = Some("this-mac".into());
    list
}

/// The two-device window in the view by project, with the local tabs t0 to t3
/// and the Mini's r0 and r1.
fn window(cx: &mut gpui::TestAppContext) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = two_devices(cx);
    view.update(cx, |view, _| {
        view.sidebar_tabs_view = TabsView::ByProject;
        let local = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        for id in ["t2", "t3"] {
            let mut tab = local.tabs[1].clone();
            tab.tab_id = id.into();
            tab.number = local.tabs.len() + 1;
            local.tabs.push(tab);
        }
    });
    (view, cx)
}

const FILED: [(&str, &str, &str, &str); 5] = [
    ("here", "t0", "orchard", "pump"),
    ("here", "t2", "harbor", "lights"),
    ("here", "t3", "orchard", "fence"),
    ("mini", "r0", "orchard", "pump"),
    ("mini", "r1", "harbor", "lights"),
];

#[gpui::test]
fn projects_hold_every_devices_tabs_with_a_tasks_tabs_together(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| {
        view.jarvis.hold(filed(&FILED));
        assert_eq!(listed(view), ["t0", "r0", "t3", "t2", "r1", "t1"]);
        assert_eq!(view.listed_tab(2), Some(("ssh:test".into(), "r0".into())));
    });
    draw(cx);
    let rows: Vec<_> = [
        "tabs-group-project-orchard",
        "row-tab-t0",
        "row-tab-ssh:test-r0",
        "row-tab-t3",
        "tabs-group-project-harbor",
        "row-tab-t2",
        "row-tab-ssh:test-r1",
        "tabs-group-space-herdr",
        "row-tab-t1",
    ]
    .into_iter()
    .map(|selector| cx.debug_bounds(selector).unwrap())
    .collect();
    for pair in rows.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top());
    }
    assert!(cx.debug_bounds("tabs-group-local").is_none());
    cx.update(|_, cx| {
        let probes = &cx.global::<TextProbes>().0;
        // As in the "all" view, a row ends in its device's name.
        for text in ["orchard", "harbor", "herdr", "Local", "Mini"] {
            assert!(probes.contains_key(text), "{text} not painted");
        }
        for text in ["pump", "lights", "fence", "3"] {
            assert!(!probes.contains_key(text), "{text} painted");
        }
    });
}

#[gpui::test]
fn the_attention_sort_puts_the_project_that_waits_first(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| {
        view.jarvis.hold(filed(&FILED));
        view.sidebar_tabs_sort = TabsSort::Attention;
        let local = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        // t1 has no project. It waits too, and stays below the projects.
        for (tab, status) in local.tabs.iter_mut().zip([
            AgentStatus::Working,
            AgentStatus::Blocked,
            AgentStatus::Blocked,
            AgentStatus::Idle,
        ]) {
            tab.agent_status = status;
        }
        view.settle_attention();
        assert_eq!(listed(view), ["t2", "r1", "t0", "r0", "t3", "t1"]);
    });
}

#[gpui::test]
fn tabs_without_a_project_stand_under_their_space(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    // Before the first answer, and with a server that files nothing.
    for list in [None, Some(filed(&[]))] {
        view.update(cx, |view, _| {
            if let Some(list) = list {
                view.jarvis.hold(list);
            }
            assert_eq!(listed(view), ["t0", "t1", "t2", "t3", "r0", "r1"]);
        });
        draw(cx);
        let line = cx.debug_bounds("tabs-group-space-herdr").unwrap();
        assert!(line.bottom() <= cx.debug_bounds("row-tab-t0").unwrap().top());
    }
    // Tasks without a name are not one task, and r0 is a tab of another host.
    view.update(cx, |view, _| {
        view.jarvis.hold(filed(&[
            ("here", "t1", "orchard", ""),
            ("here", "t2", "orchard", "pump"),
            ("here", "t3", "orchard", ""),
            ("mini", "r1", "orchard", "pump"),
            ("other", "r0", "harbor", "lights"),
        ]));
        assert_eq!(listed(view), ["t1", "t2", "r1", "t3", "t0", "r0"]);
    });
}

#[gpui::test]
fn a_switched_session_stays_whole_in_its_project(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| {
        let local = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        for tab in &mut local.tabs {
            tab.tab_id = format!("w0:{}", tab.tab_id);
        }
        let task = "42c371c7-6937-4c41-b54a-d361b5ce5332";
        local.workspaces[0].tokens = vec![
            ("switch_t1".into(), format!("{task} claude previous")),
            ("switch_t3".into(), format!("{task} codex ready")),
        ];
        // Jarvis has filed one of the session's two tabs so far.
        view.jarvis.hold(filed(&[
            ("here", "w0:t2", "harbor", "lights"),
            ("here", "w0:t3", "orchard", "pump"),
            ("mini", "r0", "orchard", "pump"),
        ]));
        assert_eq!(
            listed(view),
            ["w0:t1", "w0:t3", "r0", "w0:t2", "w0:t0", "r1"]
        );
    });
    draw(cx);
    let project = cx.debug_bounds("tabs-group-project-orchard").unwrap();
    let previous = cx.debug_bounds("row-tab-w0:t1").unwrap();
    assert!(project.bottom() <= previous.top());
}

#[gpui::test]
fn a_row_does_not_drag_and_a_press_opens_its_tab(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| {
        view.jarvis.hold(filed(&FILED));
        view.live.status = ConnectionStatus::Connected;
        view.live.supports_tab_move = true;
    });
    for sort in [TabsSort::Manual, TabsSort::Attention] {
        view.update(cx, |view, _| view.sidebar_tabs_sort = sort);
        draw(cx);
        // The row below it is of its own device and space, so another view
        // would let it drag.
        let row = cx.debug_bounds("row-tab-t3").unwrap().center();
        lift(cx, row);
        view.read_with(cx, |view, _| assert!(view.tab_row_drag.is_none()));
        cx.simulate_mouse_up(row, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |view, _| {
            assert_eq!(
                view.pending_navigation,
                Some(crate::NavigationTarget::Tab("t3".into()))
            );
        });
    }
}

#[gpui::test]
fn one_device_alone_keeps_its_plain_list(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| {
        view.jarvis.hold(filed(&FILED));
        view.endpoints.truncate(1);
        assert_eq!(listed(view), ["t0", "t1", "t2", "t3"]);
    });
    draw(cx);
    assert!(cx.debug_bounds("row-tab-t0").is_some());
    assert!(cx.debug_bounds("tabs-group-project-orchard").is_none());
    assert!(cx.debug_bounds("tabs-group-space-herdr").is_none());
}

/// Needs a build that shows pages, which the panel's page is.
#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn a_press_on_a_projects_name_shows_it_in_the_panel_alone(cx: &mut gpui::TestAppContext) {
    use crate::jarvis::panel::Open;
    let (view, cx) = window(cx);
    let press = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let at = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    };
    let front = |view: &HerdrWindow| {
        let focused = view.live.snapshot.as_ref().unwrap().focused_tab_id.clone();
        (view.selected_endpoint, focused)
    };
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.jarvis.hold(filed(&FILED));
            view.jarvis.show(false);
            window.focus(&view.focus, cx);
        });
    });
    // Without an address there is no panel to open, so the name is only text.
    draw(cx);
    assert!(cx.debug_bounds("jarvis-project-orchard").is_none());
    let plain = cx.update(|_, cx| cx.global::<TextProbes>().0["orchard"].0);
    press("tabs-group-project-orchard", cx);
    view.update(cx, |view, _| {
        assert!(!view.jarvis.shown() && view.jarvis.panel.opens().is_none());
        view.config.jarvis = vec![url::Url::parse("http://jarvis.example").unwrap()];
    });
    draw(cx);
    let name = cx.update(|_, cx| cx.global::<TextProbes>().0["orchard"].0);
    assert_eq!(name, plain);
    assert!(cx.debug_bounds("jarvis-project-herdr").is_none());
    press("tabs-group-space-herdr", cx);
    let before = view.read_with(cx, |view, _| {
        assert!(!view.jarvis_shown() && view.jarvis.panel.opens().is_none());
        front(view)
    });

    // The first press opens the panel, and the second one finds it open.
    for (project, selector) in [
        ("harbor", "jarvis-project-harbor"),
        ("orchard", "jarvis-project-orchard"),
    ] {
        press(selector, cx);
        draw(cx);
        cx.update(|window, cx| {
            let view = view.read(cx);
            assert!(view.jarvis_shown());
            assert_eq!(
                view.jarvis.panel.opens(),
                Some(&Open::Project(project.into()))
            );
            assert_eq!(front(view), before);
            assert!(view.pending_navigation.is_none() && view.tab_row_drag.is_none());
            assert!(view.focus.is_focused(window));
        });
    }
}

#[gpui::test]
fn a_long_project_name_ends_inside_the_sidebar(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let name = "harbor lights and the long northern breakwater";
    view.update(cx, |view, _| {
        view.sidebar_width = Some(218.);
        view.jarvis.hold(filed(&[
            ("here", "t0", name, ""),
            ("here", "t1", "orchard", ""),
        ]));
        view.jarvis.show(false);
    });
    // As plain text, then as the name a press opens.
    for urls in [vec![], vec!["http://jarvis.example"]] {
        view.update(cx, |view, _| {
            view.config.jarvis = urls
                .into_iter()
                .map(|url| url::Url::parse(url).unwrap())
                .collect();
        });
        draw(cx);
        let row = cx.debug_bounds("row-tab-t0").unwrap();
        let sidebar = cx.debug_bounds("sidebar").unwrap();
        cx.update(|_, cx| {
            let probes = &cx.global::<TextProbes>().0;
            let (long, short) = (probes[name].0, probes["orchard"].0);
            assert!(long.right() <= sidebar.right(), "{long:?}");
            assert!(long.bottom() <= row.top());
            assert_eq!(long.left(), short.left());
            assert_eq!(long.size.height, short.size.height);
        });
    }
}
