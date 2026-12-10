// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::{CloseReady, HINT, NOTE_LIMIT, TOKEN};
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

#[test]
fn a_report_at_the_current_seq_holds_while_idle_or_done() {
    for status in [AgentStatus::Idle, AgentStatus::Done] {
        let bare = agent(status, 7, Some("7"));
        assert_eq!(CloseReady::of(&bare), Some(CloseReady { note: None }));
        let noted = agent(status, 7, Some("7 shipped the sidebar pill"));
        assert_eq!(
            CloseReady::of(&noted),
            Some(CloseReady {
                note: Some("shipped the sidebar pill")
            })
        );
    }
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
fn the_hint_names_the_report_and_a_bounded_note() {
    assert_eq!(CloseReady { note: None }.hint().as_ref(), HINT);
    let short = CloseReady {
        note: Some("tests pass"),
    };
    assert_eq!(short.hint().as_ref(), format!("{HINT}\ntests pass"));
    let long = "x".repeat(NOTE_LIMIT + 30);
    let hint = CloseReady { note: Some(&long) }.hint();
    let note = hint.lines().nth(1).unwrap();
    assert_eq!(note.chars().count(), NOTE_LIMIT + 1);
    assert!(note.ends_with('\u{2026}'));
}
