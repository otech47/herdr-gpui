// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::TabRow;
use crate::{
    config::Theme,
    icons::AgentIcon,
    sidebar::{
        Mark,
        layout_tests::snapshot,
        tokens::{TextRole, TokenKind},
    },
};
use herdr_board::{CLOSE_READY, CloseReady, tab_lines};
use herdr_client::protocol::{AgentStatus, ClientShellAgent};

fn agent(suggestion: &str) -> ClientShellAgent {
    let mut agent = snapshot(1).agents.remove(0);
    agent.agent_status = AgentStatus::Done;
    agent.state_change_seq = 7;
    agent.tokens = vec![(CLOSE_READY.to_owned(), suggestion.to_owned())];
    agent
}

fn drawn(agent: &ClientShellAgent, theme: &Theme) -> TabRow {
    let lines = tab_lines(
        Mark::Status(AgentStatus::Done),
        agent.agent.as_deref(),
        "worktree cleanup",
        CloseReady::of(agent),
        None,
    );
    TabRow::new(lines, theme)
}

#[test]
fn a_close_suggestion_is_the_word_then_the_reason_in_one_color() {
    let theme = Theme::default();
    let bare = &drawn(&agent("7"), &theme).offers[0];
    assert_eq!(bare.tokens.len(), 1);
    assert_eq!(bare.text(), None);
    let noted = &drawn(&agent("7 merged and deployed"), &theme).offers[0];
    let [word, reason] = &noted.tokens[..] else {
        panic!("{:?}", noted.tokens);
    };
    assert!(matches!(&word.kind, TokenKind::Tag(word, _) if word.as_ref() == CloseReady::WORD));
    assert_eq!(noted.text().map(AsRef::as_ref), Some("merged and deployed"));
    let color = word.style.fg;
    assert!(color.is_some() && color == reason.style.fg);
    assert_ne!(color, Some(theme.muted));
    for fill in [theme.background, theme.surface, theme.active] {
        assert!(crate::contrast::ratio(color.unwrap(), fill) >= 4.5);
    }
}

#[test]
fn the_number_goes_before_the_title_and_a_tag_after_it() {
    let mut row = drawn(&agent(""), &Theme::default());
    assert_eq!(row.mark, Mark::Status(AgentStatus::Done));
    assert_eq!(row.icon, AgentIcon::Claude);
    row.line.number(3);
    row.line.tag("1 page", TextRole::Secondary);
    let kinds: Vec<TokenKind> = row
        .line
        .tokens
        .into_iter()
        .map(|token| token.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            TokenKind::StateIcon,
            TokenKind::Text("3".into(), TextRole::Agent),
            TokenKind::Text("worktree cleanup".into(), TextRole::Workspace),
            TokenKind::Tag("1 page".into(), TextRole::Secondary),
        ]
    );
}
