use super::*;

/// `sample` panics here when no row shows some kind of part.
#[test]
fn the_sample_has_a_tab_in_every_state_and_of_every_agent() {
    let board = sample().board;
    let spaces = &board.devices[0].spaces;
    let states: Vec<&str> = spaces[0]
        .tabs
        .iter()
        .map(|tab| tab.state.as_str())
        .collect();
    assert_eq!(states, Mark::ALL.map(status_text));
    let kinds: Vec<&str> = spaces[2]
        .tabs
        .iter()
        .filter_map(|tab| tab.agent.as_ref()?.id.as_deref())
        .collect();
    assert_eq!(kinds.len(), AgentIcon::ALL.len() - 1);
    for icon in AgentIcon::ALL {
        let kind = icon.identity().unwrap_or_default();
        assert_eq!(board.agents[kind], icon.style(), "{icon:?}");
    }
}

#[test]
fn the_sample_offers_a_close_with_and_without_a_reason_a_title_and_both() {
    let board = sample().board;
    let offers: Vec<(&str, usize)> = board.devices[0].spaces[1]
        .tabs
        .iter()
        .map(|tab| (tab.id.as_str(), tab.lines.len()))
        .collect();
    assert_eq!(
        offers,
        [
            ("shell", 1),
            ("close", 2),
            ("close-bare", 2),
            ("rename", 2),
            ("close-rename", 3),
        ]
    );
}
