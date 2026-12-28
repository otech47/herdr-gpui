//! A tab's row in the sidebar's own terms. The board says what is on each
//! line, and this window adds what only it knows: the number cmd-1 to cmd-9
//! count the row by, or its device's name, and the tags after them.

use crate::{
    config::{Theme, TokenStyle},
    icons::AgentIcon,
    sidebar::{
        agents::Mark,
        close_ready,
        tokens::{ResolvedToken, TextRole, TokenKind},
    },
};
use gpui::SharedString;
use herdr_board::{Button, Line, Part, Role};
use herdr_client::protocol::AgentStatus;

/// The lines of one tab, with the state and the icon that stand for the row.
pub(super) struct TabRow {
    pub(super) mark: Mark,
    pub(super) icon: AgentIcon,
    pub(super) line: TabLine,
    /// What the tab offers, below its own line.
    pub(super) offers: Vec<TabLine>,
}

#[derive(Default)]
pub(in crate::sidebar) struct TabLine {
    pub(super) tokens: Vec<ResolvedToken>,
    pub(in crate::sidebar) buttons: Vec<Button>,
}

impl TabRow {
    pub(super) fn new(lines: Vec<Line>, theme: &Theme) -> Self {
        let mut row = Self {
            mark: Mark::Status(AgentStatus::Unknown),
            icon: AgentIcon::Generic,
            line: TabLine::default(),
            offers: Vec::new(),
        };
        let mut lines = lines.into_iter();
        row.line = row.draw(lines.next().unwrap_or_default(), theme);
        row.offers = lines.map(|line| row.draw(line, theme)).collect();
        row
    }

    fn draw(&mut self, line: Line, theme: &Theme) -> TabLine {
        let mut drawn = TabLine::default();
        for part in line {
            match part {
                Part::Dot { mark } => {
                    self.mark = mark;
                    drawn.tokens.push(plain(TokenKind::StateIcon));
                }
                Part::Icon { agent } => self.icon = AgentIcon::from_identity(agent.as_deref()),
                Part::Text { role, text } => {
                    let (role, style) = look(role, theme);
                    let kind = TokenKind::Text(text.into(), role);
                    drawn.tokens.push(ResolvedToken { kind, style });
                }
                Part::Tag { role, text } => {
                    let (role, style) = look(role, theme);
                    let kind = TokenKind::Tag(text.into(), role);
                    let bold = Some(true);
                    let style = TokenStyle { bold, ..style };
                    drawn.tokens.push(ResolvedToken { kind, style });
                }
                Part::Button(button) => drawn.buttons.push(button),
            }
        }
        drawn
    }
}

impl TabLine {
    /// The first of its texts, which is the whole of what an offer says.
    pub(in crate::sidebar) fn text(&self) -> Option<&SharedString> {
        self.tokens.iter().find_map(|token| token.kind.text())
    }

    /// The position cmd-`number` counts. It goes before the title, in the
    /// agent role beside the agent's icon.
    pub(super) fn number(&mut self, number: usize) {
        let title = self
            .tokens
            .iter()
            .position(|token| token.kind.text().is_some())
            .unwrap_or(self.tokens.len());
        let number = SharedString::from(number.to_string());
        let number = plain(TokenKind::Text(number, TextRole::Agent));
        self.tokens.insert(title, number);
    }

    /// A small text at the line's end. A list across devices or spaces names
    /// each row's own there, so the titles line up.
    pub(super) fn tag(&mut self, text: impl Into<SharedString>, role: TextRole) {
        self.tokens.push(plain(TokenKind::Tag(text.into(), role)));
    }
}

fn plain(kind: TokenKind) -> ResolvedToken {
    ResolvedToken {
        kind,
        style: TokenStyle::default(),
    }
}

/// A title takes the name color without an agent row's bold.
fn look(role: Role, theme: &Theme) -> (TextRole, TokenStyle) {
    let (role, fg, bold) = match role {
        Role::Title => (TextRole::Workspace, None, Some(false)),
        Role::Close => (TextRole::Muted, Some(close_ready::color(theme)), None),
        Role::Rename => (TextRole::Muted, None, None),
    };
    let style = TokenStyle {
        fg,
        bold,
        ..TokenStyle::default()
    };
    (role, style)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
