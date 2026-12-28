//! What a tab's row says, line by line. The sidebar and a client in another
//! process draw the same lines, and each adds what only it knows: the number
//! cmd-1 to cmd-9 count the row by, its close button, its page count.

use crate::{
    CloseReady, Mark, TitleRequest,
    text::{TEXT_LIMIT, safe_text},
};
use serde::{Deserialize, Serialize};

/// One line of a row, its parts in drawing order.
pub type Line = Vec<Part>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Part {
    /// The tab's state, drawn as [`Mark::style`] says.
    Dot {
        mark: Mark,
    },
    /// The icon of an agent kind, or of a tab with no agent.
    Icon {
        agent: Option<String>,
    },
    Text {
        role: Role,
        text: String,
    },
    /// A text that stays whole while the texts beside it are cut.
    Tag {
        role: Role,
        text: String,
    },
    /// Placed at the end of its line.
    Button(Button),
}

/// What a text is about, which a client chooses its color by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Title,
    /// The suggestion to close the tab.
    Close,
    /// The title the agent asks for.
    Rename,
}

/// An answer to what its line offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub action: Action,
    pub label: String,
    /// The pane whose agent made the offer. In a tab with several agents it
    /// can be another pane than the row's.
    pub pane_id: String,
    /// What the agent offered: the `state_change_seq` of a close suggestion,
    /// or the title as its token holds it. A client that drew the row some
    /// time ago answers only while the agent still offers the same.
    pub offer: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    CloseAccept,
    /// Keeps the tab open until its agent's state changes.
    CloseDismiss,
    TitleAccept,
    TitleDismiss,
}

/// A tab's row: its state, its agent and `title`, then a line for each offer.
/// A tab about to close needs no new title, so that offer comes first.
pub fn tab_lines(
    mark: Mark,
    agent: Option<&str>,
    title: &str,
    close: Option<CloseReady<'_>>,
    request: Option<TitleRequest<'_>>,
) -> Vec<Line> {
    let row = vec![
        Part::Dot { mark },
        Part::Icon {
            agent: agent.map(|kind| safe_text(kind, TEXT_LIMIT)),
        },
        Part::Text {
            role: Role::Title,
            text: safe_text(title, TEXT_LIMIT),
        },
    ];
    std::iter::once(row)
        .chain(close.map(close_line))
        .chain(request.map(title_line))
        .collect()
}

fn close_line(ready: CloseReady<'_>) -> Line {
    let word = Part::Tag {
        role: Role::Close,
        text: CloseReady::WORD.to_owned(),
    };
    let reason = ready.note().map(|text| Part::Text {
        role: Role::Close,
        text,
    });
    let button = |action, label: &str| {
        Part::Button(Button {
            action,
            label: label.to_owned(),
            pane_id: ready.pane.to_owned(),
            offer: ready.seq.to_string(),
        })
    };
    std::iter::once(word)
        .chain(reason)
        .chain([
            button(Action::CloseAccept, CloseReady::ACCEPT),
            button(Action::CloseDismiss, "Keep tab open"),
        ])
        .collect()
}

fn title_line(request: TitleRequest<'_>) -> Line {
    let title = request.title;
    let button = |action, label: &str| {
        Part::Button(Button {
            action,
            label: safe_text(label, TEXT_LIMIT),
            pane_id: request.pane.to_owned(),
            offer: title.to_owned(),
        })
    };
    vec![
        Part::Text {
            role: Role::Rename,
            text: safe_text(&format!("rename to {title}"), TEXT_LIMIT),
        },
        button(Action::TitleAccept, &format!("Rename to {title}")),
        button(Action::TitleDismiss, "Keep the current name"),
    ]
}
