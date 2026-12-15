// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::{CLOSE_HINT, CloseReady, KEPT, LABEL, NOTE_LIMIT, TOKEN, keep_line};
use crate::config::Theme;
use crate::sidebar::tokens::TokenKind;
use herdr_client::protocol::{AgentStatus, ClientShellAgent};

fn agent(status: AgentStatus, seq: u64, token: Option<&str>) -> ClientShellAgent {
    ClientShellAgent {
        pane_id: "p1".into(),
        workspace_id: "w1".into(),
        tab_id: "t1".into(),
        name: None,
        display_agent: None,
        agent: Some("claude".into()),
        title: None,
        terminal_title: None,
        terminal_title_stripped: None,
        agent_status: status,
        state_change_seq: seq,
        state_labels: Vec::new(),
        tokens: token
            .map(|value| vec![(TOKEN.to_owned(), value.to_owned())])
            .unwrap_or_default(),
        focused: false,
    }
}

fn ready(note: Option<&str>) -> CloseReady<'_> {
    CloseReady {
        pane: "p1",
        seq: 7,
        note,
    }
}

#[test]
fn a_report_at_the_current_seq_holds_while_idle_or_done() {
    for status in [AgentStatus::Idle, AgentStatus::Done] {
        let bare = agent(status, 7, Some("7"));
        assert_eq!(CloseReady::of(&bare), Some(ready(None)));
        let noted = agent(status, 7, Some("7 shipped the sidebar pill"));
        assert_eq!(
            CloseReady::of(&noted),
            Some(ready(Some("shipped the sidebar pill")))
        );
    }
}

#[test]
fn a_tab_kept_at_this_seq_shows_nothing_until_the_next_turn() {
    let mut kept = agent(AgentStatus::Done, 7, Some("7 merged and deployed"));
    kept.tokens.push((KEPT.to_owned(), "7".to_owned()));
    assert_eq!(CloseReady::of(&kept), None);
    // An answer from an earlier turn does not cover a new suggestion.
    kept.tokens[1].1 = "6".to_owned();
    assert!(CloseReady::of(&kept).is_some());
    kept.tokens[1].1 = "seven".to_owned();
    assert!(CloseReady::of(&kept).is_some());
}

#[test]
fn a_report_from_an_earlier_state_is_stale() {
    assert_eq!(
        CloseReady::of(&agent(AgentStatus::Idle, 8, Some("7"))),
        None
    );
    assert_eq!(
        CloseReady::of(&agent(AgentStatus::Done, 6, Some("7 done"))),
        None
    );
}

#[test]
fn a_working_or_blocked_agent_shows_nothing() {
    for status in [
        AgentStatus::Working,
        AgentStatus::Blocked,
        AgentStatus::Unknown,
    ] {
        assert_eq!(CloseReady::of(&agent(status, 7, Some("7"))), None);
    }
}

#[test]
fn an_agent_without_the_token_shows_nothing() {
    assert_eq!(CloseReady::of(&agent(AgentStatus::Idle, 0, None)), None);
    let mut other = agent(AgentStatus::Idle, 0, None);
    other.tokens = vec![("close-ready".into(), "0".into())];
    assert_eq!(CloseReady::of(&other), None);
}

#[test]
fn an_unreadable_value_shows_nothing() {
    for value in [
        "",
        " ",
        "seven",
        "+7",
        "-7",
        "7x",
        "7.0",
        "0x7",
        "99999999999999999999",
    ] {
        assert_eq!(
            CloseReady::of(&agent(AgentStatus::Idle, 7, Some(value))),
            None,
            "{value:?}"
        );
    }
}

#[test]
fn the_tab_takes_any_of_its_agents_report() {
    let working = agent(AgentStatus::Working, 3, None);
    let mut done = agent(AgentStatus::Done, 4, Some("4"));
    done.pane_id = "p2".into();
    let agents = [working, done];
    assert!(CloseReady::in_tab(&agents, "t1").is_some());
    assert!(CloseReady::in_tab(&agents, "t2").is_none());
}

#[test]
fn the_hint_names_the_action_and_a_bounded_note() {
    assert_eq!(ready(None).hint(CLOSE_HINT).as_ref(), CLOSE_HINT);
    let short = ready(Some("tests pass"));
    assert_eq!(
        short.hint(CLOSE_HINT).as_ref(),
        format!("{CLOSE_HINT}\ntests pass")
    );
    let long = "x".repeat(NOTE_LIMIT + 30);
    let hint = ready(Some(&long)).hint(CLOSE_HINT);
    let note = hint.lines().nth(1).unwrap();
    assert_eq!(note.chars().count(), NOTE_LIMIT + 1);
    assert!(note.ends_with('\u{2026}'));
}

#[test]
fn the_line_is_the_word_then_the_reason_in_one_color() {
    let theme = Theme::default();
    let bare = ready(None).line(&theme);
    assert_eq!(bare.len(), 1);
    assert!(matches!(&bare[0].kind, TokenKind::Tag(word, _) if word.as_ref() == LABEL));
    let noted = ready(Some("merged and deployed")).line(&theme);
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
    assert!(clear.contains(TOKEN));
}
