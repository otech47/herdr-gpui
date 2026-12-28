//! An answer hides its line at once. It comes back when the device refused
//! the answer, since its agent offers something else by then, or never got it.

use super::*;
use crate::{
    config::{Density, LayoutMode, Style},
    sidebar::{
        TitleAnswer,
        device_answer::tests::{FakeDevice, TestHost},
    },
};
use gpui::MouseButton;
use serde_json::json;

/// Tab t0 offers to close and asks for a title.
fn fixture<'a>(
    cx: &'a mut gpui::TestAppContext,
    device: &FakeDevice,
) -> (Entity<HerdrWindow>, &'a mut gpui::VisualTestContext) {
    let host = device.host();
    cx.update(|cx| cx.set_global(TestHost(host)));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_sidebar_tabs = true;
        view.config.layout.mode = LayoutMode::Classic {
            density: Density::Comfortable,
            style: Style::Rounded,
        };
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_workspace_id = Some("w0".into());
        let agent = &mut snapshot.agents[0];
        agent.agent_status = AgentStatus::Done;
        agent.state_change_seq = 3;
        agent.tokens = vec![
            ("close_ready".into(), "3 merged".into()),
            ("title_request".into(), "Nightly restart".into()),
        ];
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    (view, cx)
}

fn key(view: &HerdrWindow) -> (String, String) {
    (view.endpoints[0].id.clone(), "p0".to_owned())
}

#[gpui::test]
fn an_answer_the_device_did_not_take_is_offered_again(cx: &mut gpui::TestAppContext) {
    let offered = json!({"close_ready": "3 merged", "title_request": "Nightly restart"});
    let replaced = json!({"close_ready": "4 pushed", "title_request": "Weekly restart"});
    for (button, line, token) in [
        ("close-keep-tab-t0", "close-ready-tab-t0", "close_kept=3"),
        (
            "title-accept-tab-t0",
            "title-request-tab-t0",
            "title_answer=accept",
        ),
        (
            "title-reject-tab-t0",
            "title-request-tab-t0",
            "title_answer=reject",
        ),
    ] {
        for (device, taken) in [
            (FakeDevice::new(3, offered.clone()), true),
            (FakeDevice::new(4, replaced.clone()), false),
            (FakeDevice::without_agent(), false),
        ] {
            let (view, cx) = fixture(cx, &device);
            let at = cx.debug_bounds(button).unwrap().center();
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            cx.update(|window, cx| full_draw(window, cx).clear(cx));
            let written = device.reported();
            assert_eq!(written.is_some(), taken, "{button}");
            assert!(written.is_none_or(|written| written.contains(token)));
            assert_eq!(cx.debug_bounds(line).is_none(), taken, "{button}");
            let own = view.read_with(cx, |view, _| {
                let key = key(view);
                view.close_kept.contains_key(&key) || view.title_answers.contains_key(&key)
            });
            assert_eq!(own, taken, "{button}");
        }
    }
}

#[gpui::test]
fn an_answer_shows_before_the_device_replies(cx: &mut gpui::TestAppContext) {
    let device = FakeDevice::without_agent();
    let (view, cx) = fixture(cx, &device);
    view.update(cx, |view, cx| {
        view.keep_tab_open(0, "p0", "3", cx);
        view.answer_title(0, "p0", "Nightly restart", TitleAnswer::Accept, cx);
        let agent = view.live.snapshot.as_ref().unwrap().agents[0].clone();
        assert_eq!(view.close_kept.get(&key(view)).unwrap(), "3");
        assert_eq!(view.title_accepted_here(0, &agent), Some("Nightly restart"));
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.close_kept.is_empty());
        assert!(view.title_answers.is_empty());
    });
}

#[gpui::test]
fn a_refusal_leaves_the_answer_to_a_newer_offer(cx: &mut gpui::TestAppContext) {
    let device = FakeDevice::new(4, json!({"close_ready": "4 pushed"}));
    let (view, cx) = fixture(cx, &device);
    view.update(cx, |view, cx| {
        view.keep_tab_open(0, "p0", "3", cx);
        view.keep_tab_open(0, "p0", "4", cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.close_kept.get(&key(view)).unwrap(), "4");
    });
}
