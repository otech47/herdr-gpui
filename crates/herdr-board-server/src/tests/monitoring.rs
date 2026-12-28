use super::*;
use crate::{
    hub::Waiting,
    monitoring::{Pace, follow},
};
use herdr_client::{
    Error,
    monitoring::{Tab, Watched, Watchers},
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const SOON: Duration = Duration::from_secs(10);

/// A tab of the daemon behind `socket` with a shell under its agent, whose
/// session has `stopped` on a usage limit or not.
fn watched(socket: &str, tab: &str, agent: &str, stopped: bool) -> (Tab, Watched) {
    let tab = Tab {
        id: tab.to_owned(),
        socket: socket.to_owned(),
    };
    let watched = Watched {
        under: vec![agent.to_owned()],
        disowned: false,
        stopped,
    };
    (tab, watched)
}

fn states(json: &str) -> Vec<String> {
    let tabs = &board(json).devices[0].spaces[0].tabs;
    tabs.iter().map(|tab| tab.state.clone()).collect()
}

#[test]
fn a_waiting_tab_shows_what_the_processes_of_its_own_daemon_say() {
    let hub = Hub::starting_at(6).unwrap();
    let devices = hub
        .set_devices(vec![Endpoint {
            route: Route::Ssh {
                target: "box".to_owned(),
                session: "default".to_owned(),
            },
            ..endpoint("ssh:box")
        }])
        .unwrap();
    let tabs = [
        ("claude", "idle", 1),
        ("claude", "done", 2),
        ("codex", "idle", 3),
        ("claude", "working", 4),
    ];
    report(&hub, &devices[0], agents(&tabs));

    let own = "/home/me/.config/herdr/herdr.sock";
    let other = "/home/me/.config/herdr/sessions/work/herdr.sock";
    for (socket, expected) in [
        (own, ["monitoring", "limited", "monitoring", "working"]),
        (other, ["idle", "done", "idle", "working"]),
    ] {
        let listed = [
            watched(socket, "t0", "claude", false),
            watched(socket, "t1", "claude", true),
            watched(socket, "t2", "codex", false),
            watched(socket, "t3", "claude", true),
        ];
        hub.update(&devices[0], |link| {
            link.watchers = Watchers::from_iter(listed);
        })
        .unwrap();
        assert_eq!(states(&hub.current().json), expected, "{socket}");
    }
}

#[test]
fn processes_are_listed_only_for_agents_whose_mark_they_can_change() {
    let (hub, devices) = hub(&["local"]);
    assert!(hub.waiting(&devices[0]).is_empty());
    let tabs = [
        ("claude", "idle", 1),
        ("claude", "done", 2),
        ("codex", "idle", 3),
        ("codex", "done", 4),
        ("claude", "working", 5),
        ("codex", "blocked", 6),
    ];
    report(&hub, &devices[0], agents(&tabs));
    let waiting: Vec<(String, u64)> = hub
        .waiting(&devices[0])
        .into_iter()
        .map(|agent| (agent.tab, agent.state_change_seq))
        .collect();
    let expected = [("t0", 1), ("t1", 2), ("t2", 3)];
    assert_eq!(waiting, expected.map(|(tab, seq)| (tab.to_owned(), seq)));
}

#[test]
fn listings_start_as_an_agent_begins_to_wait_and_then_thin_out() {
    let start = Instant::now();
    let mut pace = Pace::between(Duration::from_secs(5), Duration::from_secs(60));
    // The seconds of `from..to` that list for an agent waiting since `seq`.
    let mut listed = |from: u64, to: u64, seq: Option<u64>| -> Vec<u64> {
        (from..to)
            .filter(|second| {
                let waiting = seq.map(|state_change_seq| Waiting {
                    tab: "t0".to_owned(),
                    state_change_seq,
                });
                let now = start + Duration::from_secs(*second);
                pace.left(waiting.into_iter().collect(), now).is_zero()
            })
            .collect()
    };
    assert_eq!(listed(0, 200, Some(1)), [0, 5, 15, 35, 75, 135, 195]);
    assert_eq!(listed(200, 217, Some(2)), [200, 205, 215]);
    // Agents that begin to wait one after another do not add up.
    assert_eq!(listed(217, 222, Some(3)), [220]);
    // The same agent waits again after a lost connection.
    assert!(listed(222, 230, None).is_empty());
    assert_eq!(listed(230, 236, Some(3)), [230, 235]);
}

/// Says when a connection to the host opens and when it closes.
struct Connection(mpsc::Sender<&'static str>);

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.0.send("closed");
    }
}

#[test]
fn the_board_follows_the_listings_until_its_device_is_dropped() {
    let (hub, devices) = hub(&["local"]);
    let hub = Arc::new(hub);
    report(&hub, &devices[0], agents(&[("claude", "idle", 1)]));
    let (answer, answers) = mpsc::channel::<herdr_client::Result<Watchers>>();
    let (events, connection) = mpsc::channel();
    let follower = {
        let (hub, device) = (hub.clone(), devices[0].clone());
        thread::spawn(move || {
            let open = || {
                events.send("opened").unwrap();
                let connection = Connection(events.clone());
                let answers = &answers;
                Ok(move || {
                    let _open = &connection;
                    answers.recv().unwrap_or(Err(Error::ShellClosed))
                })
            };
            let pause = Duration::from_millis(1);
            follow(&hub, &device, Pace::between(pause, pause), open);
        })
    };
    let shows = |state: &str| {
        let deadline = Instant::now() + SOON;
        let mut latest = hub.current();
        while states(&latest.json) != [state] {
            let left = deadline.saturating_duration_since(Instant::now());
            latest = hub.newer_than(latest.revision, left).unwrap();
        }
    };
    let next = || connection.recv_timeout(SOON).unwrap();

    assert_eq!(next(), "opened");
    let watching = [watched("", "t0", "claude", false)];
    answer.send(Ok(Watchers::from_iter(watching))).unwrap();
    shows("monitoring");

    // A host that does not answer keeps its marks and is asked again.
    answer.send(Err(Error::ShellTimeout)).unwrap();
    assert_eq!([next(), next()], ["closed", "opened"]);
    shows("monitoring");
    let stopped = [watched("", "t0", "claude", true)];
    answer.send(Ok(Watchers::from_iter(stopped))).unwrap();
    shows("limited");

    report(&hub, &devices[0], agents(&[("claude", "working", 2)]));
    answer.send(Ok(Watchers::default())).unwrap();
    assert_eq!(next(), "closed");

    hub.set_devices(Vec::new()).unwrap();
    follower.join().unwrap();
}
