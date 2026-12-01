use super::*;

#[gpui::test]
fn successful_resize_reassert_waits_for_the_next_retry_interval(cx: &mut gpui::TestAppContext) {
    let (endpoint, mut server) = connected_endpoint("resize-reassert");
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.read_with(cx, |fixture, _| fixture.0.clone());
    let start = Instant::now();
    view.update(cx, |view, _| {
        view.endpoints = vec![endpoint];
        view.options = ConnectOptions::default();
        view.reset_selected();
        view.options.surface_size.cols += 1;
        view.last_queued_options = Some(view.options);
        view.pending_resize = None;
        // Without local input, a stale frame is never reasserted even after the retry interval.
        view.resize_at(start);
        view.resize_at(start + Duration::from_secs(2));
        // Local input arms one reassert; subsequent input inside the retry window
        // waits out RESIZE_REASSERT so a delayed frame cannot flood the daemon.
        let sent = start + Duration::from_secs(3);
        view.note_local_input();
        view.resize_at(sent);
        view.note_local_input();
        for tick in 1..30 {
            view.resize_at(sent + Duration::from_millis(16 * tick));
        }
        view.endpoints[0]
            .connection
            .handle
            .as_ref()
            .unwrap()
            .set_focus(&snapshot().boot_id, false)
            .unwrap();
    });
    assert!(matches!(
        server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing focus claim after resize");
    };
    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["method"], "tab.focus");
    server.respond(&request);
    assert!(
        matches!(
            server.receive(),
            ClientMessage::ClientShellFocus { focused: false }
        ),
        "a delayed frame must not queue a resize/focus pair on every UI tick"
    );

    view.update(cx, |view, _| {
        view.resize_at(start + Duration::from_secs(4));
        let mut frame = (**view.live.surface.as_ref().unwrap()).clone();
        frame.frame.width = view.options.surface_size.cols;
        frame.frame.cells.resize(
            usize::from(frame.frame.width) * usize::from(frame.frame.height),
            CellData {
                symbol: " ".into(),
                fg: 0,
                bg: 0,
                modifier: 0,
                skip: false,
                hyperlink: None,
            },
        );
        view.live.surface = Some(Arc::new(frame));
        view.resize_at(start + Duration::from_secs(5));
        assert!(view.pending_resize.is_none());
        assert!(!view.stale_reassert_armed);
        view.endpoints[0]
            .connection
            .handle
            .as_ref()
            .unwrap()
            .set_focus(&snapshot().boot_id, true)
            .unwrap();
    });
    assert!(matches!(
        server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing focus claim after retry interval");
    };
    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["method"], "tab.focus");
    server.respond(&request);
    assert!(matches!(
        server.receive(),
        ClientMessage::ClientShellFocus { focused: true }
    ));
}

#[gpui::test]
fn idle_active_windows_do_not_fight_while_real_resizes_still_send_when_inactive(
    cx: &mut gpui::TestAppContext,
) {
    let (endpoint, mut server) = connected_endpoint("resize-idle");
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.read_with(cx, |fixture, _| fixture.0.clone());
    let start = Instant::now();
    view.update(cx, |view, _| {
        view.endpoints = vec![endpoint];
        view.options = ConnectOptions::default();
        view.reset_selected();
        view.active = true;
        // Input before a stale frame appeared does not arm a later reassert.
        view.note_local_input();
        assert!(!view.stale_reassert_armed);
        // Simulate another client resizing the tab while this active window stays idle.
        view.options.surface_size.cols += 4;
        view.last_queued_options = Some(view.options);
        for second in 0..5 {
            view.resize_at(start + Duration::from_secs(second));
        }
        view.endpoints[0]
            .connection
            .handle
            .as_ref()
            .unwrap()
            .set_focus(&snapshot().boot_id, true)
            .unwrap();
    });
    assert!(
        matches!(
            server.receive(),
            ClientMessage::ClientShellFocus { focused: true }
        ),
        "idle active window must not send stale resize reasserts"
    );

    // An actual size change still goes out even when the window is inactive and idle.
    view.update(cx, |view, _| {
        view.active = false;
        view.options.surface_size.cols += 2;
        view.resize_at(start + Duration::from_secs(6));
        view.resize_at(start + Duration::from_secs(6) + Duration::from_millis(200));
    });
    assert!(matches!(
        server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing focus claim after real resize");
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&request).unwrap()["method"],
        "tab.focus"
    );
}
