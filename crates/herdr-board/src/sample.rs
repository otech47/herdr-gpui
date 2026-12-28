//! A board of invented tabs with a row of every kind, for a client to check
//! its drawing against. It asks no daemon.

use crate::{
    Action, AgentIcon, AttentionLedger, Board, Button, CLOSE_READY, DeviceInput, Mark, Part, Role,
    Source, TITLE_REQUEST, build, status_text,
};
use herdr_protocol::{
    AgentStatus, ClientShellAgent, ClientShellPane, ClientShellSnapshot, ClientShellTab,
    ClientShellWorkspace,
};

/// Lists every kind of part once, for the match that tells them apart and for
/// the kinds the sample is held to. A new mark, part, role or action does not
/// compile until it is listed, and then a tab below has to show it.
macro_rules! kinds {
    ($($kind:pat,)+) => {
        const KINDS: &[&str] = &[$(stringify!($kind)),+];

        fn kind(part: &Part) -> &'static str {
            match part {
                $($kind => stringify!($kind),)+
            }
        }
    };
}

kinds! {
    Part::Dot { mark: Mark::Status(AgentStatus::Blocked) },
    Part::Dot { mark: Mark::Status(AgentStatus::Working) },
    Part::Dot { mark: Mark::Status(AgentStatus::Done) },
    Part::Dot { mark: Mark::Status(AgentStatus::Idle) },
    Part::Dot { mark: Mark::Status(AgentStatus::Unknown) },
    Part::Dot { mark: Mark::Limited },
    Part::Dot { mark: Mark::Monitoring },
    Part::Icon { agent: Some(_) },
    Part::Icon { agent: None },
    Part::Text { role: Role::Title, .. },
    Part::Text { role: Role::Close, .. },
    Part::Text { role: Role::Rename, .. },
    Part::Tag { .. },
    Part::Button(Button { action: Action::CloseAccept, .. }),
    Part::Button(Button { action: Action::CloseDismiss, .. }),
    Part::Button(Button { action: Action::TitleAccept, .. }),
    Part::Button(Button { action: Action::TitleDismiss, .. }),
}

/// The board, and the daemon's snapshot its rows were made from.
pub struct Sample {
    pub snapshot: ClientShellSnapshot,
    pub board: Board,
}

pub fn sample() -> Sample {
    let snapshot = snapshot();
    let device = DeviceInput {
        source: Source {
            id: "local",
            label: "Local",
            enabled: true,
            visible: true,
            connected: true,
            snapshot: Some(&snapshot),
        },
        connecting: false,
        detail: None,
        route: &[],
    };
    let mut board = build(&[device], &AttentionLedger::default(), mark, &[]);
    board.revision = 1;
    debug_assert_eq!(missing(&board), [""; 0], "kinds of part with no sample row");
    Sample { snapshot, board }
}

/// The kinds of part no row of `board` has.
fn missing(board: &Board) -> Vec<&'static str> {
    let shown: Vec<&str> = board
        .devices
        .iter()
        .flat_map(|device| &device.spaces)
        .flat_map(|space| &space.tabs)
        .flat_map(|tab| tab.lines.iter().flatten())
        .map(kind)
        .collect();
    KINDS
        .iter()
        .copied()
        .filter(|kind| !shown.contains(kind))
        .collect()
}

/// A daemon reports only a status, so a tab named after a mark shows the mark.
fn mark(_: usize, agent: Option<&ClientShellAgent>, status: AgentStatus) -> Mark {
    Mark::ALL
        .into_iter()
        .find(|mark| agent.is_some_and(|agent| agent.tab_id == status_text(*mark)))
        .unwrap_or(Mark::Status(status))
}

struct Tab {
    id: &'static str,
    status: AgentStatus,
    title: &'static str,
    agent: Option<&'static str>,
    /// The reason of the agent's close suggestion, empty for one without.
    close: Option<&'static str>,
    rename: Option<&'static str>,
}

impl Tab {
    fn new(id: &'static str, status: AgentStatus, title: &'static str) -> Self {
        Self {
            id,
            status,
            title,
            agent: Some("claude"),
            close: None,
            rename: None,
        }
    }

    fn of_mark(mark: Mark) -> Self {
        let (status, title) = match mark {
            Mark::Status(status) => (
                status,
                match status {
                    AgentStatus::Blocked => "Migrate the orders table",
                    AgentStatus::Working => "Add an index to the search",
                    AgentStatus::Done => "Review the checkout form",
                    AgentStatus::Idle => "Explain the cache layer",
                    AgentStatus::Unknown => "Compare two parsers",
                },
            ),
            Mark::Limited => (AgentStatus::Idle, "Translate the settings page"),
            Mark::Monitoring => (AgentStatus::Idle, "Watch the nightly build"),
        };
        Self::new(status_text(mark), status, title)
    }
}

fn snapshot() -> ClientShellSnapshot {
    let states = Mark::ALL.map(Tab::of_mark).into();
    let offers = vec![
        Tab {
            agent: None,
            ..Tab::new("shell", AgentStatus::Unknown, "dev server")
        },
        Tab {
            close: Some("14 worktrees removed"),
            ..Tab::new("close", AgentStatus::Done, "Clean up worktrees")
        },
        Tab {
            close: Some(""),
            ..Tab::new("close-bare", AgentStatus::Idle, "Read the changelog")
        },
        Tab {
            rename: Some("Fix the flaky login test"),
            ..Tab::new("rename", AgentStatus::Working, "New session")
        },
        Tab {
            close: Some("released as 2.4"),
            rename: Some("Release 2.4"),
            ..Tab::new("close-rename", AgentStatus::Done, "Prepare the release")
        },
    ];
    let agents = AgentIcon::ALL
        .iter()
        .filter_map(|icon| icon.identity())
        .map(|kind| Tab {
            agent: Some(kind),
            ..Tab::new(kind, AgentStatus::Idle, kind)
        })
        .collect();
    let spaces: [(&str, Vec<Tab>); 3] =
        [("states", states), ("offers", offers), ("agents", agents)];

    let mut snapshot = ClientShellSnapshot {
        boot_id: "sample".into(),
        revision: 1,
        config_diagnostic: None,
        product_announcement: None,
        update_available: None,
        update_install_command: String::new(),
        server_keybindings_toml: None,
        latest_release_notes_available: false,
        integration_updates_available: false,
        worktree_directory: String::new(),
        release_notes: None,
        focused_workspace_id: None,
        focused_tab_id: None,
        focused_pane_id: None,
        tab_bar_right: Vec::new(),
        tab_bar_right_separator: String::new(),
        agent_view_label: None,
        agent_order: Vec::new(),
        workspaces: Vec::new(),
        tabs: Vec::new(),
        panes: Vec::new(),
        agents: Vec::new(),
        commands: Vec::new(),
    };
    for (space, tabs) in spaces {
        snapshot.workspaces.push(ClientShellWorkspace {
            workspace_id: space.into(),
            active_tab_id: tabs.first().map(|tab| tab.id.into()).unwrap_or_default(),
            new_workspace_cwd: "/work".into(),
            number: snapshot.workspaces.len() + 1,
            label: space.into(),
            custom_label: true,
            branch: None,
            git_ahead_behind: None,
            tokens: Vec::new(),
            worktree: None,
            focused: false,
            agent_status: AgentStatus::Unknown,
        });
        for (index, tab) in tabs.iter().enumerate() {
            add(&mut snapshot, space, index + 1, tab);
        }
    }
    snapshot
}

fn add(snapshot: &mut ClientShellSnapshot, space: &str, number: usize, tab: &Tab) {
    let pane = format!("{}:pane", tab.id);
    snapshot.tabs.push(ClientShellTab {
        tab_id: tab.id.into(),
        workspace_id: space.into(),
        number,
        label: tab.title.into(),
        custom_label: tab.agent.is_none(),
        zoomed: false,
        focused: false,
        agent_status: tab.status,
    });
    snapshot.panes.push(ClientShellPane {
        pane_id: pane.clone(),
        workspace_id: space.into(),
        tab_id: tab.id.into(),
        label: None,
        cwd: Some("/work".into()),
        foreground_cwd: None,
        focused: false,
        right_click_passthrough: false,
    });
    let Some(agent) = tab.agent else {
        return;
    };
    let seq = snapshot.agents.len() as u64 + 1;
    let close = tab
        .close
        .map(|reason| (CLOSE_READY.into(), format!("{seq} {reason}")));
    let rename = tab.rename.map(|title| (TITLE_REQUEST.into(), title.into()));
    snapshot.agents.push(ClientShellAgent {
        pane_id: pane,
        workspace_id: space.into(),
        tab_id: tab.id.into(),
        name: None,
        display_agent: None,
        agent: Some(agent.into()),
        title: None,
        terminal_title: None,
        terminal_title_stripped: Some(tab.title.into()),
        agent_status: tab.status,
        state_change_seq: seq,
        state_labels: Vec::new(),
        tokens: close.into_iter().chain(rename).collect(),
        focused: false,
    });
}
