// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::{CLOSE_HINT, LABEL, hint, keep_line, line};
use crate::config::Theme;
use crate::sidebar::{layout_tests::snapshot, tokens::TokenKind};
use herdr_board::{CLOSE_READY, CloseReady};
use herdr_client::protocol::{AgentStatus, ClientShellAgent};

fn agent(suggestion: &str) -> ClientShellAgent {
    let mut agent = snapshot(1).agents.remove(0);
    agent.agent_status = AgentStatus::Done;
    agent.state_change_seq = 7;
    agent.tokens = vec![(CLOSE_READY.to_owned(), suggestion.to_owned())];
    agent
}

#[test]
fn the_hint_names_the_action_and_the_reason() {
    let bare = agent("7");
    let ready = CloseReady::of(&bare).unwrap();
    assert_eq!(hint(ready, CLOSE_HINT).as_ref(), CLOSE_HINT);
    let noted = agent("7 tests pass");
    let ready = CloseReady::of(&noted).unwrap();
    assert_eq!(
        hint(ready, CLOSE_HINT).as_ref(),
        format!("{CLOSE_HINT}\ntests pass")
    );
}

#[test]
fn the_line_is_the_word_then_the_reason_in_one_color() {
    let theme = Theme::default();
    let bare = agent("7");
    let bare = line(CloseReady::of(&bare).unwrap(), &theme);
    assert_eq!(bare.len(), 1);
    assert!(matches!(&bare[0].kind, TokenKind::Tag(word, _) if word.as_ref() == LABEL));
    let noted = agent("7 merged and deployed");
    let noted = line(CloseReady::of(&noted).unwrap(), &theme);
    assert_eq!(noted.len(), 2);
    assert_eq!(
        noted[1].kind.text().map(AsRef::as_ref),
        Some("merged and deployed")
    );
    let color = noted[0].style.fg;
    assert!(color.is_some() && color == noted[1].style.fg);
    assert_ne!(color, Some(theme.muted));
    for fill in [theme.background, theme.surface, theme.active] {
        assert!(crate::contrast::ratio(color.unwrap(), fill) >= 4.5);
    }
}

#[test]
fn keeping_writes_the_answer_and_clears_the_suggestion() {
    let line = keep_line("w2:p6", "close_kept=7");
    assert!(line.contains("report-metadata") && line.contains("w2:p6"));
    assert!(line.contains("--source") && line.contains("close-ready"));
    assert!(line.contains("close_kept=7"));
    let clear = line.split("--clear-token").nth(1).unwrap();
    assert!(clear.contains(CLOSE_READY));
}
