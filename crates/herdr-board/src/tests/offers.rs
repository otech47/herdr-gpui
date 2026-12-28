use super::*;

fn agent(status: AgentStatus, seq: u64, token: Option<&str>) -> ClientShellAgent {
    let mut agent = device(&[("w1", "herdr")], &[], &[("t1", "claude", "")])
        .agents
        .remove(0);
    agent.agent_status = status;
    agent.state_change_seq = seq;
    agent.tokens = token
        .map(|value| vec![(CLOSE_READY.to_owned(), value.to_owned())])
        .unwrap_or_default();
    agent
}

#[test]
fn a_report_at_the_current_seq_holds_while_idle_or_done() {
    for status in [AgentStatus::Idle, AgentStatus::Done] {
        let bare = agent(status, 7, Some("7"));
        let ready = CloseReady::of(&bare).unwrap();
        assert_eq!((ready.pane, ready.seq, ready.note()), ("p-t1", 7, None));
        let noted = agent(status, 7, Some("7 shipped the sidebar pill"));
        assert_eq!(
            CloseReady::of(&noted).unwrap().note().as_deref(),
            Some("shipped the sidebar pill")
        );
    }
}

#[test]
fn a_tab_kept_at_this_seq_shows_nothing_until_the_next_turn() {
    let mut kept = agent(AgentStatus::Done, 7, Some("7 merged and deployed"));
    kept.tokens.push((CLOSE_KEPT.to_owned(), "7".to_owned()));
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
    assert_eq!(CloseReady::in_tab(&agents, "t1").unwrap().pane, "p2");
    assert!(CloseReady::in_tab(&agents, "t2").is_none());
}

#[test]
fn a_long_or_unprintable_reason_is_cut() {
    let long = agent(
        AgentStatus::Idle,
        7,
        Some(&format!("7 {}", "x".repeat(150))),
    );
    let note = CloseReady::of(&long).unwrap().note().unwrap();
    assert_eq!(note, format!("{}\u{2026}", "x".repeat(120)));
    let bidi = agent(
        AgentStatus::Idle,
        7,
        Some("7 merged\u{202e} and\u{7} deployed"),
    );
    assert_eq!(
        CloseReady::of(&bidi).unwrap().note().as_deref(),
        Some("merged and deployed")
    );
}

#[test]
fn a_title_request_stands_until_it_is_answered() {
    let mut asking = agent(AgentStatus::Working, 1, None);
    assert_eq!(TitleRequest::of(&asking), None);
    asking.tokens = vec![(TITLE_REQUEST.to_owned(), " Nightly restart ".to_owned())];
    let request = TitleRequest::in_tab(std::slice::from_ref(&asking), "t1").unwrap();
    assert_eq!((request.pane, request.title), ("p-t1", "Nightly restart"));
    assert_eq!(
        TitleRequest::in_tab(std::slice::from_ref(&asking), "t2"),
        None
    );
    asking
        .tokens
        .push((TITLE_ANSWER.to_owned(), "reject".to_owned()));
    assert_eq!(TitleRequest::of(&asking), None);
}
