#![allow(clippy::unwrap_used)]

use crate::{
    args::Args,
    devices::{Endpoint, Route},
    hub::{Followed, Hub},
};
use herdr_client::protocol::{ClientShellAgent, ClientShellSnapshot, ClientShellTab};
use std::sync::Arc;

mod args;
mod busy;
mod devices;
mod http;
mod hub;
mod monitoring;
mod usage;

fn endpoint(id: &str) -> Endpoint {
    Endpoint {
        id: id.to_owned(),
        label: id.to_uppercase(),
        enabled: true,
        route: Route::Local,
    }
}

/// One space holding one tab in the given state.
fn snapshot(status: &str) -> Arc<ClientShellSnapshot> {
    let snapshot = serde_json::from_value(serde_json::json!({
        "boot_id": "server-test", "revision": 1,
        "update_install_command": "", "latest_release_notes_available": false,
        "integration_updates_available": false, "worktree_directory": "",
        "tab_bar_right": [], "tab_bar_right_separator": "", "agent_order": [],
        "commands": [], "panes": [], "agents": [],
        "workspaces": [{
            "workspace_id": "w0", "active_tab_id": "t0", "new_workspace_cwd": "/work",
            "number": 1, "label": "space", "custom_label": false, "branch": null,
            "worktree": null, "tokens": [], "focused": true, "agent_status": status
        }],
        "tabs": [{
            "tab_id": "t0", "workspace_id": "w0", "number": 1, "label": "tab",
            "custom_label": false, "zoomed": false, "focused": true, "agent_status": status
        }]
    }))
    .unwrap();
    Arc::new(snapshot)
}

/// One space with a tab `t0`, `t1` and so on for each agent, given by its
/// kind, state and last state change.
fn agents(agents: &[(&str, &str, u64)]) -> Arc<ClientShellSnapshot> {
    let mut snapshot = ClientShellSnapshot::clone(&snapshot("idle"));
    let tab = snapshot.tabs.remove(0);
    for (index, (kind, status, seq)) in agents.iter().enumerate() {
        let agent: ClientShellAgent = serde_json::from_value(serde_json::json!({
            "pane_id": format!("p{index}"), "workspace_id": "w0", "tab_id": format!("t{index}"),
            "agent": kind, "agent_status": status, "state_change_seq": seq,
            "state_labels": [], "tokens": [], "focused": false
        }))
        .unwrap();
        snapshot.tabs.push(ClientShellTab {
            tab_id: agent.tab_id.clone(),
            agent_status: agent.agent_status,
            ..tab.clone()
        });
        snapshot.agents.push(agent);
    }
    Arc::new(snapshot)
}

/// A hub following `devices`, which publishes revision 7.
fn hub(devices: &[&str]) -> (Hub, Vec<Followed>) {
    let hub = Hub::starting_at(6).unwrap();
    let followed = hub
        .set_devices(devices.iter().map(|id| endpoint(id)).collect())
        .unwrap();
    (hub, followed)
}

fn connect(hub: &Hub, device: &Followed, status: &str) {
    report(hub, device, snapshot(status));
}

fn report(hub: &Hub, device: &Followed, snapshot: Arc<ClientShellSnapshot>) {
    hub.update(device, |link| {
        link.connected = true;
        link.snapshot = Some(snapshot);
    })
    .unwrap();
}

fn board(json: &str) -> herdr_board::Board {
    serde_json::from_str(json).unwrap()
}

/// The state of each tab in the first space of a device.
fn states(hub: &Hub, device: usize) -> Vec<String> {
    let tabs = &board(&hub.current().json).devices[device].spaces[0].tabs;
    tabs.iter().map(|tab| tab.state.clone()).collect()
}
