use super::*;

#[cfg(unix)]
#[test]
fn a_local_daemon_owns_the_api_socket_beside_its_client_socket() {
    let daemon = PaneOwner::from(&ConnectTarget::Socket(
        "/cfg/herdr/sessions/work/herdr-client.sock".into(),
    ));
    assert!(daemon.owns("/cfg/herdr/sessions/work/herdr.sock"));
    assert!(!daemon.owns("/cfg/herdr/herdr.sock"));
    assert!(!daemon.owns("/cfg/herdr-dev/sessions/work/herdr.sock"));
    assert!(daemon.owns(""));
    let custom = PaneOwner::from(&ConnectTarget::Socket("/run/x/dev-client.sock".into()));
    assert!(custom.owns("/run/x/dev.sock"));
    assert!(!custom.owns("/run/x/herdr.sock"));
}

#[test]
fn a_remote_daemon_owns_the_sockets_of_its_session() {
    let remote = |session: &str| {
        PaneOwner::from(&ConnectTarget::Ssh {
            target: "devbox".into(),
            session: session.into(),
        })
    };
    let work = "/home/u/.config/herdr/sessions/work/herdr.sock";
    let default = "/home/u/.config/herdr/herdr.sock";
    assert!(remote("work").owns(work));
    assert!(!remote("work").owns(default));
    assert!(remote("default").owns(default));
    assert!(!remote("default").owns(work));
    assert!(remote("work").owns(""));
}
