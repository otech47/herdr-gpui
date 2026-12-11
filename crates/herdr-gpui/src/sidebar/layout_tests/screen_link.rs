use super::*;
use crate::preferences::TabsView;
use unicode_width::UnicodeWidthStr;

const STUDIO: &str = "0123456789abcdef0123456789abcdef";
const MINI: &str = "fedcba9876543210fedcba9876543210";
/// `debug_bounds` takes static selectors: the parts of the two devices' rows.
const STUDIO_ICON: &str = "host-screen-ssh:0123456789abcdef0123456789abcdef";
const STUDIO_ARROW: &str = "collapse-host-ssh:0123456789abcdef0123456789abcdef";
const STUDIO_STATUS: &str = "host-status-ssh:0123456789abcdef0123456789abcdef";
const MINI_ICON: &str = "host-screen-ssh:fedcba9876543210fedcba9876543210";
const MINI_STATUS: &str = "host-status-ssh:fedcba9876543210fedcba9876543210";
const MINI_GROUP: &str = "tabs-group-ssh:fedcba9876543210fedcba9876543210";
const MINI_TABS_ICON: &str = "tabs-screen-ssh:fedcba9876543210fedcba9876543210";

fn screen(profile: &str) -> (String, crate::config::DeviceSettings) {
    (
        profile.into(),
        crate::config::DeviceSettings {
            screen: url::Url::parse("vnc://studio.example").ok(),
            ..Default::default()
        },
    )
}

#[gpui::test]
fn a_devices_screen_icon_opens_its_address(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.live.snapshot = Some(Arc::new(snapshot(1)));
            view.config.devices.extend([screen(STUDIO)]);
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

    // The icon follows the name, and the status dot keeps its column.
    let font = view.read_with(cx, |view, _| view.config.sidebar.clone());
    let name = ("Studio".width() as f32 * crate::sidebar::metrics::glyph_width(&font)).ceil();
    let after_name = f32::from(cx.debug_bounds(STUDIO_ARROW).unwrap().right())
        + crate::sidebar::HOST_GAP
        + name
        + crate::sidebar::HOST_GAP;
    let icon_left = f32::from(cx.debug_bounds(STUDIO_ICON).unwrap().left());
    assert!(
        (icon_left - after_name).abs() < 1.,
        "{icon_left} {after_name}"
    );
    assert_eq!(
        cx.debug_bounds(STUDIO_STATUS).unwrap().left(),
        cx.debug_bounds(MINI_STATUS).unwrap().left()
    );

    let icon = cx.debug_bounds(STUDIO_ICON).unwrap().center();
    cx.simulate_click(icon, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("vnc://studio.example"));
    // The press opened the screen without selecting the device.
    view.read_with(cx, |view, _| assert_eq!(view.selected_endpoint, 0));
}

#[gpui::test]
fn the_by_device_tabs_view_shows_the_icon_beside_the_devices_name(cx: &mut gpui::TestAppContext) {
    let (view, cx) = tabs_views::two_devices(cx);
    view.update(cx, |view, _| {
        view.endpoints[1].id = format!("ssh:{MINI}");
        view.config.devices.extend([screen(MINI)]);
        view.sidebar_tabs_view = TabsView::ByDevice;
    });
    tabs_views::draw(cx);
    assert!(cx.debug_bounds("tabs-screen-local").is_none());
    let group = cx.debug_bounds(MINI_GROUP).unwrap();
    let icon = cx.debug_bounds(MINI_TABS_ICON).unwrap();
    assert!(icon.top() >= group.top() && icon.bottom() <= group.bottom());
    let font = view.read_with(cx, |view, _| view.config.sidebar.clone());
    let name = "Mini".width() as f32 * crate::sidebar::metrics::glyph_width(&font);
    assert!(f32::from(icon.left() - group.left()) < 2. * name + 40.);

    cx.simulate_click(icon.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("vnc://studio.example"));
}
