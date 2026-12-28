use super::*;

/// The lines of tab `t1`, whose agents the test has set up.
fn row(snapshot: &ClientShellSnapshot) -> Vec<Line> {
    let devices = [DeviceInput {
        source: source("local", "Local", snapshot),
        connecting: false,
        detail: None,
        route: &[],
    }];
    let board = build(&devices, &AttentionLedger::default(), daemon_mark, &[]);
    board.devices[0].spaces[0].tabs[0].lines.clone()
}

fn done(tokens: &[(&str, &str)]) -> ClientShellSnapshot {
    let mut snapshot = device(
        &[("w1", "herdr")],
        &[("t1", "w1", "done")],
        &[("t1", "claude", "worktree cleanup")],
    );
    snapshot.agents[0].state_change_seq = 7;
    snapshot.agents[0].tokens = tokens
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    snapshot
}

fn text(role: Role, text: &str) -> Part {
    Part::Text {
        role,
        text: text.to_owned(),
    }
}

fn button(action: Action, label: &str, pane: &str, offer: &str) -> Part {
    Part::Button(Button {
        action,
        label: label.to_owned(),
        pane_id: pane.to_owned(),
        offer: offer.to_owned(),
    })
}

fn first(agent: Option<&str>, title: &str) -> Line {
    vec![
        Part::Dot {
            mark: Mark::Status(AgentStatus::Done),
        },
        Part::Icon {
            agent: agent.map(str::to_owned),
        },
        text(Role::Title, title),
    ]
}

fn close(reason: Option<&str>, pane: &str) -> Line {
    let word = Part::Tag {
        role: Role::Close,
        text: "close".to_owned(),
    };
    std::iter::once(word)
        .chain(reason.map(|reason| text(Role::Close, reason)))
        .chain([
            button(Action::CloseAccept, "Close tab", pane, "7"),
            button(Action::CloseDismiss, "Keep tab open", pane, "7"),
        ])
        .collect()
}

fn rename(title: &str, pane: &str) -> Line {
    vec![
        text(Role::Rename, &format!("rename to {title}")),
        button(
            Action::TitleAccept,
            &format!("Rename to {title}"),
            pane,
            title,
        ),
        button(Action::TitleDismiss, "Keep the current name", pane, title),
    ]
}

#[test]
fn a_tab_says_its_state_agent_and_title() {
    assert_eq!(row(&done(&[])), [first(Some("claude"), "worktree cleanup")]);
    let mut shell = done(&[]);
    shell.agents.clear();
    assert_eq!(row(&shell), [first(None, "t1")]);
}

#[test]
fn each_offer_is_a_line_and_the_close_comes_first() {
    let title = "worktree cleanup";
    assert_eq!(
        row(&done(&[("close_ready", "7")])),
        [first(Some("claude"), title), close(None, "p-t1")]
    );
    assert_eq!(
        row(&done(&[
            ("title_request", "Prune stale worktrees"),
            ("close_ready", "7 14 worktrees removed"),
        ])),
        [
            first(Some("claude"), title),
            close(Some("14 worktrees removed"), "p-t1"),
            rename("Prune stale worktrees", "p-t1"),
        ]
    );
}

#[test]
fn the_longest_title_an_agent_can_ask_for_is_whole() {
    // A daemon cuts the value of a token to 80 characters.
    let title = "x".repeat(80);
    assert_eq!(
        row(&done(&[("title_request", &title)])),
        [
            first(Some("claude"), "worktree cleanup"),
            rename(&title, "p-t1"),
        ]
    );
}

#[test]
fn a_button_names_the_pane_that_made_the_offer() {
    let mut snapshot = done(&[]);
    let mut second = done(&[("close_ready", "7"), ("title_request", "Nightly")]).agents;
    second[0].pane_id = "p-second".into();
    snapshot.agents.append(&mut second);
    assert_eq!(
        row(&snapshot),
        [
            first(Some("claude"), "worktree cleanup"),
            close(None, "p-second"),
            rename("Nightly", "p-second"),
        ]
    );
}

/// A client compares the offer with the agent's token, so nothing is
/// stripped from it as it is from a text.
#[test]
fn an_offer_is_the_value_the_agent_reported() {
    let title = "Nightly \u{202e}build";
    let lines = row(&done(&[("title_request", title), ("close_ready", "007")]));
    let offers: Vec<&str> = lines
        .iter()
        .flatten()
        .filter_map(|part| match part {
            Part::Button(button) => Some(button.offer.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(offers, ["7", "7", title, title]);
}

#[test]
fn every_text_of_a_row_is_stripped_and_bounded() {
    let long = format!("\u{202e}{}\u{7}", "x".repeat(500));
    let mut snapshot = done(&[
        ("title_request", long.as_str()),
        ("close_ready", &format!("7 {long}")),
    ]);
    snapshot.agents[0].terminal_title_stripped = Some(long.clone());
    snapshot.agents[0].agent = Some(long);
    let texts: Vec<String> = row(&snapshot)
        .into_iter()
        .flatten()
        .flat_map(|part| match part {
            Part::Dot { .. } => None,
            Part::Icon { agent } => agent,
            Part::Text { text, .. } | Part::Tag { text, .. } => Some(text),
            Part::Button(button) => Some(button.label),
        })
        .collect();
    assert_eq!(texts.len(), 9);
    for text in texts {
        assert!(text.chars().count() <= 200, "{text}");
        assert!(!text.contains(['\u{202e}', '\u{7}']), "{text}");
    }
}

#[test]
fn the_json_of_an_offer_is_the_contract() {
    let lines = row(&done(&[
        ("title_request", "Prune stale worktrees"),
        ("close_ready", "7 14 worktrees removed"),
    ]));
    let json = serde_json::to_value(&lines).unwrap();
    assert_eq!(
        json[1],
        serde_json::json!([
            { "part": "tag", "role": "close", "text": "close" },
            { "part": "text", "role": "close", "text": "14 worktrees removed" },
            {
                "part": "button", "action": "close_accept",
                "label": "Close tab", "pane_id": "p-t1", "offer": "7"
            },
            {
                "part": "button", "action": "close_dismiss",
                "label": "Keep tab open", "pane_id": "p-t1", "offer": "7"
            }
        ])
    );
    assert_eq!(
        json[2],
        serde_json::json!([
            { "part": "text", "role": "rename", "text": "rename to Prune stale worktrees" },
            {
                "part": "button", "action": "title_accept",
                "label": "Rename to Prune stale worktrees", "pane_id": "p-t1",
                "offer": "Prune stale worktrees"
            },
            {
                "part": "button", "action": "title_dismiss",
                "label": "Keep the current name", "pane_id": "p-t1",
                "offer": "Prune stale worktrees"
            }
        ])
    );
    assert_eq!(serde_json::from_value::<Vec<Line>>(json).unwrap(), lines);
}

#[test]
fn a_mark_crosses_as_its_word() {
    for mark in Mark::ALL {
        let json = serde_json::to_value(mark).unwrap();
        assert_eq!(json, status_text(mark));
        assert_eq!(serde_json::from_value::<Mark>(json).unwrap(), mark);
    }
    assert!(serde_json::from_value::<Mark>("asleep".into()).is_err());
}
