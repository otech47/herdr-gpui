//! What a tab offers on its row: to close, once its agent's work is over, or
//! to take the title its agent asks for. Another program sets each offer as a
//! token on the agent, and the user's answer goes back as a token.

use crate::{TITLE_ANSWER, TITLE_REQUEST, agent_token, safe_text};
use herdr_protocol::{AgentStatus, ClientShellAgent};

/// The token that suggests closing the tab: the agent's `state_change_seq`
/// it was made at, then the reason if there is one.
pub const CLOSE_READY: &str = "close_ready";
/// The answer that keeps the tab: the seq the suggestion was made at.
pub const CLOSE_KEPT: &str = "close_kept";
/// The reason comes from outside the app, so a bounded part is shown.
const NOTE_LIMIT: usize = 120;

/// A suggestion to close the tab that has no answer yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseReady<'a> {
    pub pane: &'a str,
    pub seq: u64,
    note: Option<&'a str>,
}

impl<'a> CloseReady<'a> {
    /// The word that stands for a suggestion on a row or a pill.
    pub const WORD: &'static str = "close";
    /// The label of the button that takes it.
    pub const ACCEPT: &'static str = "Close tab";

    /// The agent's suggestion, or `None` when it has none, the suggestion is
    /// stale or unreadable, or the tab was kept at this seq.
    pub fn of(agent: &'a ClientShellAgent) -> Option<Self> {
        if !matches!(agent.agent_status, AgentStatus::Idle | AgentStatus::Done) {
            return None;
        }
        let seq = agent.state_change_seq;
        let kept = agent_token(agent, CLOSE_KEPT).and_then(seq_and_rest);
        if kept.is_some_and(|(kept, _)| kept == seq) {
            return None;
        }
        let (at, note) = seq_and_rest(agent_token(agent, CLOSE_READY)?)?;
        (at == seq).then_some(Self {
            pane: &agent.pane_id,
            seq,
            note: (!note.is_empty()).then_some(note),
        })
    }

    /// The first suggestion among the agents in tab `tab`.
    pub fn in_tab(agents: &'a [ClientShellAgent], tab: &str) -> Option<Self> {
        agents
            .iter()
            .filter(|agent| agent.tab_id == tab)
            .find_map(Self::of)
    }

    /// What an answer to this suggestion names.
    pub fn offer(&self) -> String {
        self.seq.to_string()
    }

    /// The reason, cut to a length a row or a tooltip can show.
    pub fn note(&self) -> Option<String> {
        let note = self.note?;
        let mut text = safe_text(note, NOTE_LIMIT);
        if note.chars().nth(NOTE_LIMIT).is_some() {
            text.push('\u{2026}');
        }
        Some(text)
    }
}

/// A token value's leading seq and the text after it.
fn seq_and_rest(value: &str) -> Option<(u64, &str)> {
    let value = value.trim();
    let (seq, rest) = value.split_once(' ').unwrap_or((value, ""));
    // `u64::from_str` also takes a leading `+`, which the contract does not.
    if seq.is_empty() || !seq.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((seq.parse().ok()?, rest.trim()))
}

/// A title an agent asks for that has no answer yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleRequest<'a> {
    pub pane: &'a str,
    pub title: &'a str,
}

impl<'a> TitleRequest<'a> {
    pub fn of(agent: &'a ClientShellAgent) -> Option<Self> {
        if agent_token(agent, TITLE_ANSWER).is_some() {
            return None;
        }
        Some(Self {
            pane: &agent.pane_id,
            title: agent_token(agent, TITLE_REQUEST)?,
        })
    }

    /// The first request among the agents in tab `tab`.
    pub fn in_tab(agents: &'a [ClientShellAgent], tab: &str) -> Option<Self> {
        agents
            .iter()
            .filter(|agent| agent.tab_id == tab)
            .find_map(Self::of)
    }
}
