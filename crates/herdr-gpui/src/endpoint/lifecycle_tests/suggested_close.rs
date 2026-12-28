use super::*;
use crate::{close_modal::Suggestion, menu::Page};

#[gpui::test]
fn a_suggested_close_reaches_the_daemon_only_while_its_offer_stands(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    for (asks, moved_on) in [(true, false), (true, true), (false, false), (false, true)] {
        let (endpoint, mut server) = connected_endpoint("ssh:suggested-close");
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.endpoints.truncate(1);
                view.endpoints.push(endpoint);
                view.selected_endpoint = 1;
                view.options = ConnectOptions::default();
                view.reset_selected();
                view.activation_deadline = None;
                view.config.confirm_close_tab = asks;
                let agent = &mut Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0];
                agent.agent_status = AgentStatus::Done;
                agent.state_change_seq = 3;
                agent.tokens = vec![("close_ready".into(), "3 merged".into())];
                let (tab, pane) = (agent.tab_id.clone(), agent.pane_id.clone());
                let offer = "3".to_owned();
                let turn = |view: &mut HerdrWindow| {
                    let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
                    snapshot.agents[0].agent_status = AgentStatus::Working;
                    snapshot.agents[0].state_change_seq = 4;
                };
                if moved_on && !asks {
                    turn(view);
                }
                view.ask_suggested_close(&tab, Suggestion { pane, offer }, window, cx);
                if asks {
                    assert_eq!(view.menu.page, Some(Page::ConfirmClose));
                    if moved_on {
                        turn(view);
                    }
                    for key in ["tab", "enter"] {
                        let press = gpui::KeyDownEvent {
                            keystroke: gpui::Keystroke::parse(key).unwrap(),
                            is_held: false,
                            prefer_character_input: false,
                        };
                        view.close_confirmation_key(&press, window, cx);
                    }
                }
                // A refusal keeps the dialog open, where it says why.
                let page = moved_on.then_some(Page::ConfirmClose);
                assert_eq!(view.menu.page, page, "asks {asks}, moved on {moved_on}");
                // An ordered marker, behind whatever the close sent.
                let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
                let handle = view.endpoints[1].connection.handle.as_ref().unwrap();
                handle.set_focus(&boot, false).unwrap();
            })
        });
        match server.receive() {
            ClientMessage::ClientShellFocus { focused: false } => assert!(moved_on),
            ClientMessage::ClientShellEndpointRequest { request, .. } => {
                let request: serde_json::Value = serde_json::from_str(&request).unwrap();
                assert_eq!(request["method"], Method::TabClose.as_str());
                assert!(!moved_on);
            }
            message => panic!("unexpected {message:?}"),
        }
    }
}
