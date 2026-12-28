//! The state a row shows. Status comes from the daemon's snapshot, never from
//! guessing at terminal output.

use crate::Color;
use herdr_protocol::{AgentStatus, ClientShellAgent};
use serde::{Deserialize, Serialize};

/// The daemon's status, or what the daemon cannot see of an agent that waits:
/// that a usage limit stopped it, or that it left a shell running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Limited,
    Monitoring,
    #[serde(untagged)]
    Status(AgentStatus),
}

impl From<AgentStatus> for Mark {
    fn from(status: AgentStatus) -> Self {
        Self::Status(status)
    }
}

/// What a client saw of an agent beside the daemon's status: in the processes
/// of the agent's host, and in the plan it draws on there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Its session is stopped on a usage limit.
    pub stopped: bool,
    /// A window of its plan has nothing left.
    pub used_up: bool,
    /// A shell it left running still runs.
    pub watching: bool,
}

impl Mark {
    /// The mark of a tab. `seen` is asked only about an agent that waits, by
    /// the kind the daemon knows it by.
    pub fn of(
        agent: Option<&ClientShellAgent>,
        status: AgentStatus,
        seen: impl FnOnce(&ClientShellAgent, &str) -> Seen,
    ) -> Self {
        let busy = matches!(status, AgentStatus::Blocked | AgentStatus::Working);
        let waiting = agent.filter(|_| !busy);
        let Some((agent, kind)) = waiting.and_then(|agent| Some((agent, agent.agent.as_deref()?)))
        else {
            return Self::Status(status);
        };
        let seen = seen(agent, kind);
        // Another model can carry a Claude session past one model's limit, so
        // a used-up plan says nothing of the session.
        let limited = if kind == "claude" {
            seen.stopped
        } else {
            seen.used_up
        };
        if limited {
            Self::Limited
        } else if seen.watching && status == AgentStatus::Idle {
            Self::Monitoring
        } else {
            Self::Status(status)
        }
    }

    /// Every mark, in the order of [`Mark::index`].
    pub const ALL: [Self; 7] = [
        Self::Status(AgentStatus::Unknown),
        Self::Status(AgentStatus::Idle),
        Self::Status(AgentStatus::Working),
        Self::Status(AgentStatus::Done),
        Self::Status(AgentStatus::Blocked),
        Self::Limited,
        Self::Monitoring,
    ];

    /// A dense index, for a palette with one slot per mark.
    pub fn index(self) -> usize {
        match self {
            Self::Status(AgentStatus::Unknown) => 0,
            Self::Status(AgentStatus::Idle) => 1,
            Self::Status(AgentStatus::Working) => 2,
            Self::Status(AgentStatus::Done) => 3,
            Self::Status(AgentStatus::Blocked) => 4,
            Self::Limited => 5,
            Self::Monitoring => 6,
        }
    }

    /// Upstream draws status from its own palette, defaulting to Catppuccin
    /// Mocha, and never from the terminal's ANSI colors. Matching those
    /// literals keeps a dot the same color in every client whatever terminal
    /// theme is loaded, where ANSI slots would drift: Xcode Dark paints its
    /// cyan purple. Limited takes Mocha's overlay1 gray.
    pub fn style(self) -> MarkStyle {
        let (color, filled) = match self {
            Self::Status(AgentStatus::Working) => (0xf9e2af, true),
            Self::Status(AgentStatus::Blocked) => (0xf38ba8, true),
            Self::Status(AgentStatus::Done) => (0x94e2d5, true),
            Self::Status(AgentStatus::Idle) => (0xa6e3a1, false),
            Self::Status(AgentStatus::Unknown) => (0x6c7086, true),
            Self::Limited => (0x7f849c, true),
            Self::Monitoring => (0x89b4fa, false),
        };
        MarkStyle {
            color: Color(color),
            filled,
            small: self == Self::Status(AgentStatus::Unknown),
        }
    }
}

/// How a mark's dot is drawn. A client moves the color only as far as its
/// own background needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkStyle {
    pub color: Color,
    /// A disc rather than a ring.
    pub filled: bool,
    /// Less than half as wide as the other dots.
    pub small: bool,
}

/// Attention first, then the most recent change, as upstream orders it.
pub fn status_priority(status: AgentStatus) -> u8 {
    match status {
        AgentStatus::Blocked => 4,
        AgentStatus::Done => 3,
        AgentStatus::Working => 2,
        AgentStatus::Idle => 1,
        AgentStatus::Unknown => 0,
    }
}

pub fn status_symbol(mark: impl Into<Mark>) -> &'static str {
    match mark.into() {
        Mark::Status(AgentStatus::Working) => "\u{25d0}",
        Mark::Status(AgentStatus::Blocked) => "\u{d7}",
        Mark::Status(AgentStatus::Done) => "\u{2713}",
        Mark::Status(AgentStatus::Idle) => "\u{25cb}",
        Mark::Status(AgentStatus::Unknown) => "\u{b7}",
        Mark::Limited => "\u{2298}",
        Mark::Monitoring => "\u{25ce}",
    }
}

/// The word the daemon's `state_text` token shows for a status when its
/// sidebar config asks for it. Lowercase, matching the daemon's status names
/// and what the terminal client prints.
pub fn status_text(mark: impl Into<Mark>) -> &'static str {
    match mark.into() {
        Mark::Status(AgentStatus::Working) => "working",
        Mark::Status(AgentStatus::Blocked) => "blocked",
        Mark::Status(AgentStatus::Done) => "done",
        Mark::Status(AgentStatus::Idle) => "idle",
        Mark::Status(AgentStatus::Unknown) => "unknown",
        Mark::Limited => "limited",
        Mark::Monitoring => "monitoring",
    }
}
