use super::*;
use crate::{NavigationTarget, preferences::TabsView};

/// `snapshot` with its one space renamed, or replaced by the blank one the
/// daemon opens once a device has none.
fn with_space(id: &str, label: &str, revision: u64) -> ClientShellSnapshot {
    let mut snapshot = snapshot();
    snapshot.revision = revision;
    let (tab, pane) = (format!("{id}:t1"), format!("{id}:p1"));
    snapshot.workspaces[0].workspace_id = id.into();
    snapshot.workspaces[0].active_tab_id = tab.clone();
    snapshot.workspaces[0].label = label.into();
    snapshot.tabs[0].tab_id = tab.clone();
    snapshot.tabs[0].workspace_id = id.into();
    snapshot.panes[0].pane_id = pane.clone();
    snapshot.panes[0].tab_id = tab.clone();
    snapshot.panes[0].workspace_id = id.into();
    snapshot.agents.clear();
    snapshot.focused_workspace_id = Some(id.into());
    snapshot.focused_tab_id = Some(tab);
    snapshot.focused_pane_id = Some(pane);
    snapshot
}

/// Delivers `snapshot` with the frame it waits for, as the socket worker does.
fn deliver(view: &HerdrWindow, snapshot: ClientShellSnapshot) {
    let mut inbox = view.endpoints[1].connection.inbox.lock().unwrap();
    let frame = surface(&snapshot);
    inbox.apply(ClientEvent::Snapshot(Arc::new(snapshot)));
    inbox.apply(ClientEvent::Surface(frame));
}

#[gpui::test]
fn a_window_whose_space_closed_moves_to_its_namesake_on_another_device(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let elsewhere = Some(("ssh:first", "w5"));
    for (tabs_view, connected, clicked, moved) in [
        (TabsView::ByDevice, true, None, elsewhere),
        (TabsView::All, true, None, elsewhere),
        // The closed tab was itself the last one clicked.
        (TabsView::ByDevice, true, Some("w1"), elsewhere),
        // The user is already on the way to a space this device still has.
        (TabsView::ByDevice, true, Some("w9"), None),
        (TabsView::Device, true, None, None),
        (TabsView::ByDevice, false, None, None),
    ] {
        let (shown, _server) = connected_endpoint("ssh:shown");
        let (mut last, _last_server) = connected_endpoint("ssh:last");
        let (mut first, _first_server) = connected_endpoint("ssh:first");
        for (endpoint, space) in [(&mut last, "w3"), (&mut first, "w5")] {
            endpoint.initial_surface = false;
            endpoint.live.snapshot = Some(Arc::new(with_space(space, "projects", 7)));
            if !connected {
                endpoint.live.status = ConnectionStatus::Detached;
            }
        }
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.endpoints.truncate(1);
                view.endpoints.extend([shown, last, first]);
                view.config.show_sidebar_tabs = true;
                view.config.device_order = vec!["ssh:first".into(), "ssh:shown".into()];
                view.sidebar_tabs_view = tabs_view;
                view.selected_endpoint = 1;
                view.options = ConnectOptions::default();
                view.kept_space = Default::default();
                view.reset_selected();
                view.keep_space(cx);

                // The space was renamed since the window first showed it.
                deliver(view, with_space("w1", "projects", 8));
                let shows = |id: &'static str, label: &'static str| {
                    move |view: &HerdrWindow| {
                        view.live.snapshot.as_ref().is_some_and(|snapshot| {
                            snapshot.workspaces[0].workspace_id == id
                                && snapshot.workspaces[0].label == label
                        })
                    }
                };
                project_until(view, cx, "the rename", shows("w1", "projects"));
                view.keep_space(cx);
                assert_eq!(view.selected_endpoint, 1);

                deliver(view, with_space("w9", "~", 9));
                project_until(view, cx, "the blank space", shows("w9", "~"));
                view.live.activation = clicked.map(|id| crate::state::SurfaceActivation {
                    request: "clicked".into(),
                    boot: "boot-v1".into(),
                    revision: None,
                    failed: false,
                    focus: Some(NavigationTarget::Workspace(id.into())),
                    active: true,
                });
                view.keep_space(cx);

                let device = view.endpoints[view.selected_endpoint].id.as_str();
                let case = format!("{tabs_view:?}, connected {connected}, clicked {clicked:?}");
                assert_eq!(device, moved.map_or("ssh:shown", |(id, _)| id), "{case}");
                let target = moved.map(|(_, id)| NavigationTarget::Workspace(id.to_owned()));
                assert_eq!(view.pending_navigation, target, "{case}");
                // The move is the window's, not the device chosen for new ones.
                assert!(view.catalog.queued_write.is_none());
            })
        });
    }
}
