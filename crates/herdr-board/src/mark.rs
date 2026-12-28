//! The state a row shows. Status comes from the daemon's snapshot, never from
//! guessing at terminal output.

use crate::Color;
use herdr_protocol::AgentStatus;
use serde::{Deserialize, Serialize};

/// The daemon's status, or what the daemon cannot see: that the agent's plan
/// is used up, which a client reads from the host's usage, or that an idle
/// agent left a shell running, which it reads from the host's processes.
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

impl Mark {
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
