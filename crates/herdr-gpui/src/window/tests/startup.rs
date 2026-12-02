use crate::{
    NavigationTarget,
    sidebar::layout_tests::snapshot,
    window::{Startup, startup::shown_navigation},
};

#[test]
fn a_shown_target_navigates_to_its_tab_when_the_snapshot_lists_it() {
    let mut snapshot = snapshot(2);
    snapshot.focused_workspace_id = Some("w0".into());
    snapshot.focused_tab_id = Some("t0".into());
    assert_eq!(
        shown_navigation(&snapshot, "w1".into(), None),
        Some(NavigationTarget::Workspace("w1".into()))
    );
    assert_eq!(shown_navigation(&snapshot, "w0".into(), None), None);
    assert_eq!(shown_navigation(&snapshot, "w9".into(), None), None);
    assert_eq!(
        shown_navigation(&snapshot, "w0".into(), Some("t1".into())),
        Some(NavigationTarget::Tab("t1".into()))
    );
    assert_eq!(
        shown_navigation(&snapshot, "w0".into(), Some("t0".into())),
        None
    );
    assert_eq!(
        shown_navigation(&snapshot, "w1".into(), Some("t1".into())),
        Some(NavigationTarget::Workspace("w1".into()))
    );
    assert_eq!(
        shown_navigation(&snapshot, "w1".into(), Some("t9".into())),
        Some(NavigationTarget::Workspace("w1".into()))
    );
}

#[test]
fn a_new_space_goes_to_the_device_its_window_showed() {
    let on_device = Startup::NewWorkspace {
        device: Some("ssh:studio".into()),
    };
    assert_eq!(on_device.pending_device("local"), Some("ssh:studio"));
    assert_eq!(on_device.pending_device("ssh:studio"), None);
    assert_eq!(
        Startup::NewWorkspace { device: None }.pending_device("local"),
        None
    );
    let shown = Startup::Show {
        workspace: "w1".into(),
        tab: None,
        device: Some("ssh:mini".into()),
    };
    assert_eq!(shown.pending_device("ssh:studio"), Some("ssh:mini"));
}
