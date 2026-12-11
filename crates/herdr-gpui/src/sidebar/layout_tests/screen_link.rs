use super::*;

const STUDIO: &str = "0123456789abcdef0123456789abcdef";
const MINI: &str = "fedcba9876543210fedcba9876543210";
/// `debug_bounds` takes static selectors: the icons' ids for the two devices.
const STUDIO_ICON: &str = "host-screen-ssh:0123456789abcdef0123456789abcdef";
const MINI_ICON: &str = "host-screen-ssh:fedcba9876543210fedcba9876543210";

#[gpui::test]
fn a_devices_screen_icon_opens_its_address(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.live.snapshot = Some(Arc::new(snapshot(1)));
            view.config.devices.insert(
                STUDIO.into(),
                crate::config::DeviceSettings {
                    screen: url::Url::parse("vnc://studio.example").ok(),
                    ..Default::default()
                },
            );
            for (profile, label) in [(STUDIO, "Studio"), (MINI, "Mini")] {
                let mut remote = crate::endpoint::Endpoint::new(
                    format!("ssh:{profile}"),
                    label.into(),
                    ConnectTarget::Ssh {
                        target: "unused".into(),
                        session: "default".into(),
                    },
                    true,
                );
                remote.live.snapshot = view.live.snapshot.clone();
                view.endpoints.push(remote);
            }
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    assert!(cx.debug_bounds(STUDIO_ICON).is_some());
    for missing in ["host-screen-local", MINI_ICON] {
        assert!(cx.debug_bounds(missing).is_none(), "{missing}");
    }

    let icon = cx.debug_bounds(STUDIO_ICON).unwrap().center();
    cx.simulate_click(icon, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("vnc://studio.example"));
    // The press opened the screen without selecting the device.
    view.read_with(cx, |view, _| assert_eq!(view.selected_endpoint, 0));
}
