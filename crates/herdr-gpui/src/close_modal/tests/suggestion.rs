use super::*;

type Change = fn(&mut ClientShellSnapshot);

/// The fixture's one tab, whose agent suggests closing it.
fn suggested() -> ClientShellSnapshot {
    let mut snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../herdr-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    let agent = &mut snapshot.agents[0];
    agent.agent_status = AgentStatus::Done;
    agent.state_change_seq = 3;
    agent.tokens = vec![("close_ready".into(), "3 merged".into())];
    snapshot
}

#[test]
fn a_suggested_close_ends_with_its_offer_and_an_ordinary_one_does_not() {
    let offered = suggested();
    let agent = &offered.agents[0];
    let suggestion = Suggestion {
        pane: agent.pane_id.clone(),
        offer: "3".into(),
    };
    let taken = CloseConfirmation::capture_suggested(&offered, &agent.tab_id, suggestion).unwrap();
    let ordinary = CloseConfirmation::capture_tab(&offered, &agent.tab_id).unwrap();
    let close = (Method::TabClose, json!({"tab_id": agent.tab_id}));
    assert_eq!(taken.request(&offered).unwrap(), close);

    let changes: [(&str, Change); 7] = [
        ("a new turn", |snapshot| {
            snapshot.agents[0].agent_status = AgentStatus::Working;
            snapshot.agents[0].state_change_seq = 4;
        }),
        ("a turn since then", |snapshot| {
            snapshot.agents[0].state_change_seq = 5;
        }),
        ("a newer suggestion", |snapshot| {
            snapshot.agents[0].state_change_seq = 5;
            snapshot.agents[0].tokens = vec![("close_ready".into(), "5 merged".into())];
        }),
        ("a withdrawn suggestion", |snapshot| {
            snapshot.agents[0].tokens.clear();
        }),
        ("a tab kept from another client", |snapshot| {
            let kept = ("close_kept".into(), "3".into());
            snapshot.agents[0].tokens.push(kept);
        }),
        ("an agent in another tab", |snapshot| {
            snapshot.agents[0].tab_id = "w1:t9".into();
        }),
        ("another pane's suggestion", |snapshot| {
            snapshot.agents[0].pane_id = "w1:p9".into();
        }),
    ];
    for (change, apply) in changes {
        let mut snapshot = offered.clone();
        apply(&mut snapshot);
        assert!(
            matches!(taken.request(&snapshot), Err(Error::StaleCloseSuggestion)),
            "{change}"
        );
        assert_eq!(ordinary.request(&snapshot).unwrap(), close, "{change}");
    }
}
