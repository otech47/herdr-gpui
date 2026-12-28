//! A window and the board server show the same of every tab when both know
//! the same snapshots, processes and plans. The parts that belong to one
//! window are written out below, so any other difference fails.

use super::board_sample::{assert_row_shows, draw};
use super::tabs_views::two_devices;
use super::*;
use crate::{
    monitoring::{Tab, Watched, Watchers},
    preferences::TabsView,
    state::ConnectionStatus,
    usage::Host,
};
use herdr_board::{Board, Line, Part, Role, TabRow};
use herdr_board_server::{Endpoint, Hub, Route};
use herdr_client::protocol::{
    AgentStatus::{self, Blocked, Done, Idle, Unknown, Working},
    ClientShellAgent, ClientShellTab,
};

/// The kind and the tokens of each agent in a tab.
type Agents = &'static [(&'static str, &'static [(&'static str, &'static str)])];

const CLAUDE: Agents = &[("claude", &[])];
const CODEX: Agents = &[("codex", &[])];
const OFFERS: Agents = &[(
    "claude",
    &[("close_ready", "7 released"), ("title_request", "Release")],
)];
const ANSWERED: Agents = &[(
    "claude",
    &[
        ("close_ready", "7 merged"),
        ("close_kept", "7"),
        ("title_request", "Merge"),
        ("title_answer", "accept"),
    ],
)];
const SPLIT: Agents = &[
    ("claude", &[]),
    (
        "codex",
        &[("close_ready", "7"), ("title_request", "Review")],
    ),
];
const ASKS: Agents = &[("claude", &[("title_request", "Ask")])];

/// The tabs of both devices by id, space, status and agents, and the state
/// each device's observations give them. A window lists space `w0`.
const TABS: [(&str, &str, AgentStatus, Agents, [&str; 2]); 11] = [
    ("stopped", "w0", Idle, CLAUDE, ["limited", "monitoring"]),
    ("watching", "w0", Idle, CLAUDE, ["monitoring", "idle"]),
    ("spent", "w0", Done, CODEX, ["limited", "done"]),
    ("busy", "w0", Working, CODEX, ["working", "working"]),
    ("shell", "w0", Unknown, &[], ["unknown", "unknown"]),
    ("offers", "w0", Done, OFFERS, ["done", "done"]),
    ("answered", "w0", Idle, ANSWERED, ["idle", "idle"]),
    ("split", "w0", Done, SPLIT, ["done", "done"]),
    ("w0:from", "w0", Idle, CLAUDE, ["idle", "idle"]),
    ("w0:to", "w0", Idle, CODEX, ["limited", "idle"]),
    ("waits", "w1", Blocked, ASKS, ["blocked", "blocked"]),
];

/// The provider and the state of each tab above that belongs to one switched
/// session.
const SWITCHED: [(&str, &str, &str); 2] = [
    ("w0:from", "Claude", "Previous"),
    ("w0:to", "Codex", "Ready"),
];

/// How much of its Codex plan each device has used, in percent.
const USED: [f64; 2] = [100., 40.];

fn reported() -> ClientShellSnapshot {
    let mut snapshot = snapshot(2);
    let (tab, agent) = (snapshot.tabs.remove(0), snapshot.agents.remove(0));
    snapshot.tabs.clear();
    snapshot.agents.clear();
    for (id, space, status, agents, _) in TABS {
        snapshot.tabs.push(ClientShellTab {
            tab_id: id.into(),
            workspace_id: space.into(),
            label: format!("Tab {id}"),
            custom_label: true,
            agent_status: status,
            ..tab.clone()
        });
        for (kind, tokens) in agents {
            let tokens = tokens.iter().copied();
            snapshot.agents.push(ClientShellAgent {
                pane_id: format!("{id}/{kind}"),
                tab_id: id.into(),
                workspace_id: space.into(),
                agent: Some((*kind).into()),
                agent_status: status,
                state_change_seq: 7,
                tokens: tokens
                    .map(|(key, value)| (key.into(), value.into()))
                    .collect(),
                ..agent.clone()
            });
        }
    }
    snapshot.workspaces[0].tokens = [("from", "claude previous"), ("to", "codex ready")]
        .map(|(tab, member)| {
            let session = "42c371c7-6937-4c41-b54a-d361b5ce5332";
            (format!("switch_{tab}"), format!("{session} {member}"))
        })
        .into();
    snapshot.focused_workspace_id = Some("w0".into());
    snapshot
}

/// The processes of each device. On the second, the tab `watching` is of
/// another Herdr session.
fn processes() -> [Watchers; 2] {
    let tab = |id: &str, socket: &str| Tab {
        id: id.into(),
        socket: socket.into(),
    };
    let stopped = Watched {
        stopped: true,
        ..Default::default()
    };
    let watching = Watched {
        under: vec!["claude".into()],
        ..Default::default()
    };
    [
        Watchers::from_iter([
            (tab("stopped", ""), stopped.clone()),
            (tab("watching", ""), watching.clone()),
            (tab("busy", ""), stopped),
        ]),
        Watchers::from_iter([
            (tab("stopped", "/run/herdr/herdr.sock"), watching.clone()),
            (
                tab("watching", "/run/herdr/sessions/other/herdr.sock"),
                watching,
            ),
        ]),
    ]
}

/// What the board server sends about the two devices of [`two_devices`].
fn served(snapshot: &Arc<ClientShellSnapshot>) -> Board {
    let ssh = Route::Ssh {
        target: "unused".into(),
        session: "default".into(),
    };
    let devices = [("local", "Local", Route::Local), ("ssh:test", "Mini", ssh)];
    let plans = std::iter::zip(&devices, USED).map(|((id, ..), used)| {
        serde_json::json!({
            "device_id": id, "agent": "codex", "name": "Codex",
            "windows": [{"kind": "week", "label": "Week", "used": used}]
        })
    });
    let plans = serde_json::from_value(plans.collect()).unwrap();
    let endpoints = devices.map(|(id, label, route)| Endpoint {
        id: id.into(),
        label: label.into(),
        enabled: true,
        route,
    });
    let hub = Hub::new().unwrap();
    let followed = hub.set_devices(endpoints.into()).unwrap();
    for (device, watchers) in followed.iter().zip(processes()) {
        hub.update(device, |link| {
            link.connected = true;
            link.snapshot = Some(snapshot.clone());
            link.watchers = watchers;
        })
        .unwrap();
    }
    hub.set_plans(plans).unwrap();
    serde_json::from_str(&hub.current().json).unwrap()
}

/// The served lines of `tab` as the list shows them, on the device a window
/// has selected or on another.
fn listed_lines(tab: &TabRow, selected: bool) -> Vec<Line> {
    let mut lines = tab.lines.clone();
    if !selected {
        // Only the selected device's rows take an answer.
        lines.retain(|line| {
            !matches!(
                line[0],
                Part::Text {
                    role: Role::Rename,
                    ..
                }
            )
        });
        for line in &mut lines {
            line.retain(|part| !matches!(part, Part::Button(_)));
        }
    }
    if let Some((_, provider, state)) = SWITCHED.iter().find(|(id, ..)| *id == tab.id) {
        // The line above the group has the title.
        for part in &mut lines[0] {
            if let Part::Text { text, .. } = part {
                *text = (*provider).into();
            }
        }
        lines[0].push(tag(state));
    }
    lines
}

fn tag(text: &str) -> Part {
    Part::Tag {
        role: Role::Title,
        text: text.into(),
    }
}

#[gpui::test]
fn a_window_and_the_board_server_show_the_same_of_every_tab(cx: &mut gpui::TestAppContext) {
    let snapshot = Arc::new(reported());
    let board = served(&snapshot);
    for (index, device) in board.devices.iter().enumerate() {
        let tabs = device.spaces.iter().flat_map(|space| &space.tabs);
        let states: Vec<_> = tabs
            .map(|tab| (tab.id.as_str(), tab.state.as_str()))
            .collect();
        assert_eq!(states, TABS.map(|(id, .., states)| (id, states[index])));
    }

    let (view, cx) = two_devices(cx);
    // A row below the window's edge would not paint.
    cx.simulate_resize(size(px(800.), px(4000.)));
    view.update(cx, |view, _| {
        view.sidebar_tabs_view = TabsView::ByDevice;
        let hosts = [Host::Local, Host::Ssh("unused".into())];
        for ((host, watchers), used) in hosts.into_iter().zip(processes()).zip(USED) {
            view.monitoring.seed(host.clone(), watchers);
            view.usage.seed(host, &[("codex", used)]);
        }
        let devices = view.endpoints.iter_mut().map(|endpoint| &mut endpoint.live);
        for live in devices.chain([&mut view.live]) {
            live.status = ConnectionStatus::Connected;
            live.snapshot = Some(snapshot.clone());
        }
    });
    for selected in 0..board.devices.len() {
        view.update(cx, |view, _| view.selected_endpoint = selected);
        draw(cx);
        let order: Vec<_> = view.read_with(cx, |view, _| {
            let listed = view.listed_tabs().into_iter();
            listed
                .map(|row| (row.endpoint, row.tab.tab_id.clone()))
                .collect()
        });
        for (index, device) in board.devices.iter().enumerate() {
            for tab in &device.spaces[0].tabs {
                let key = if index == selected {
                    format!("tab-{}", tab.id)
                } else {
                    format!("tab-{}-{}", device.id, tab.id)
                };
                let place = order.iter().position(|row| *row == (index, tab.id.clone()));
                let lines = listed_lines(tab, index == selected);
                assert_row_shows(cx, &key, place.map(|place| place + 1), &lines);
            }
        }
        assert_eq!(board.waiting.len(), 2);
        for waiting in &board.waiting {
            let row = &waiting.row;
            // Its offers are answered in the window that lists the tab.
            let mut line = row.lines[0].clone();
            line.push(tag(&waiting.place));
            assert_row_shows(
                cx,
                &format!("waiting-{}-{}", row.device_id, row.id),
                None,
                &[line],
            );
        }
    }
}
