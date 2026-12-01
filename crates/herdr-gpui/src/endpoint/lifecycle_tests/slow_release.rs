use super::*;

#[gpui::test]
fn slow_release_extends_activation_deadline_and_completes_after_eight_seconds(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let (source, mut source_server) = connected_endpoint("ssh:source");
    let (mut target, mut target_server) = connected_endpoint("ssh:target");
    target.initial_surface = false;
    let source_inbox = source.connection.inbox.clone();

    view.update(cx, |view, cx| {
        view.endpoints[0].detached = true;
        view.endpoints.extend([source, target]);
        view.selected_endpoint = 1;
        view.reset_selected();
        assert!(view.select_endpoint("ssh:target", cx));
        assert_eq!(view.pending_releases.len(), 1);
    });

    assert!(matches!(
        source_server.receive(),
        ClientMessage::ClientShellFocus { focused: false }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = source_server.receive() else {
        panic!("missing source release request");
    };
    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["method"], Method::ClientShellSurfaceSet.as_str());

    // Simulate 8 s elapsed: past the 5 s activation timeout, still within the 20 s release cap.
    view.update(cx, |view, cx| {
        let now = Instant::now();
        view.pending_releases[0].deadline = now + (RELEASE_WAIT_CAP - Duration::from_secs(8));
        view.activation_deadline = Some(now);
        view.poll_endpoints(cx);
        assert_eq!(view.selected_endpoint, 2);
        assert!(view.local_error.is_none());
        assert!(!view.endpoints[2].initial_surface);
        assert!(view.activation_deadline.unwrap() > now);
    });

    source_inbox.lock().unwrap().apply(ClientEvent::Response {
        request_id: request["id"].as_str().unwrap().into(),
        response: serde_json::json!({
            "result": {
                "type": "client_shell_surface_set",
                "active": false,
                "projection_revision": 7
            }
        }),
    });

    view.update(cx, |view, cx| {
        project_until(
            view,
            cx,
            "destination activates after slow release",
            |view| view.endpoints[2].initial_surface,
        );
        assert_eq!(view.selected_endpoint, 2);
        assert!(view.pending_releases.is_empty());
        assert!(view.local_error.is_none());
    });

    assert!(matches!(
        target_server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = target_server.receive() else {
        panic!("missing destination activation");
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&request).unwrap()["method"],
        Method::ClientShellSurfaceSet.as_str()
    );
}

#[gpui::test]
fn stuck_release_disconnects_at_wait_cap_so_destination_activates(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let (source, mut source_server) = connected_endpoint("ssh:source");
    let (mut target, mut target_server) = connected_endpoint("ssh:target");
    target.initial_surface = false;
    let source_handle = source.connection.handle.clone().unwrap();
    let source_drained = source.connection.drained.clone();

    view.update(cx, |view, cx| {
        view.endpoints[0].detached = true;
        view.endpoints.extend([source, target]);
        view.selected_endpoint = 1;
        view.reset_selected();
        assert!(view.select_endpoint("ssh:target", cx));
        assert_eq!(view.pending_releases.len(), 1);
    });

    assert!(matches!(
        source_server.receive(),
        ClientMessage::ClientShellFocus { focused: false }
    ));
    assert!(matches!(
        source_server.receive(),
        ClientMessage::ClientShellEndpointRequest { .. }
    ));

    // Expire the release wait cap without ever answering the release request.
    view.update(cx, |view, cx| {
        view.pending_releases[0].deadline = Instant::now();
        view.poll_endpoints(cx);
        assert!(source_handle.is_disconnected());
    });

    wait_until(|| source_drained.load(Ordering::Acquire));

    view.update(cx, |view, cx| {
        project_until(
            view,
            cx,
            "destination activates after cap disconnect",
            |view| view.endpoints[2].initial_surface,
        );
        assert_eq!(view.selected_endpoint, 2);
        assert!(view.pending_releases.is_empty());
        assert!(view.local_error.is_none());
    });

    assert!(matches!(
        target_server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = target_server.receive() else {
        panic!("missing destination activation");
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&request).unwrap()["method"],
        Method::ClientShellSurfaceSet.as_str()
    );
}
