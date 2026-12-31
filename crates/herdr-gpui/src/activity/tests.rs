use super::*;
use crate::{
    RunCommand,
    sidebar::layout_tests::{fixture_window, full_draw, snapshot},
    window::Flash,
};
use gpui::{Entity, MenuItem, Modifiers, Point, TestAppContext, VisualTestContext, point, px};
use serde_json::{Value, json};
use std::sync::mpsc::Receiver;

/// Everything a person could mind reading back, marked so a leak is found by
/// its text wherever it lands.
const PRIVATE: &str = "zebra";

fn window(
    cx: &mut TestAppContext,
) -> (Entity<HerdrWindow>, Receiver<Entry>, &mut VisualTestContext) {
    let (queue, queued) = mpsc::sync_channel(QUEUE);
    cx.update(|cx| {
        crate::bind_keys(cx);
        Activity::new(queue, Default::default()).install(None, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        watch("main", window, cx);
        let mut view = fixture_window(window, cx);
        let mut shown = snapshot(6);
        for workspace in &mut shown.workspaces {
            workspace.label = format!("{PRIVATE} {}", workspace.label);
        }
        for agent in &mut shown.agents {
            agent.name = Some(format!("{PRIVATE} agent"));
        }
        for tab in &mut shown.tabs {
            tab.label = format!("{PRIVATE} {}", tab.label);
        }
        view.live.snapshot = Some(Arc::new(shown));
        view.endpoints[0].live = view.live.clone();
        view
    });
    cx.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        window.activate_window();
    });
    cx.run_until_parked();
    draw(cx);
    recorded(&queued);
    (view, queued, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn center(cx: &mut VisualTestContext, selector: &'static str) -> Point<gpui::Pixels> {
    cx.debug_bounds(selector).unwrap().center()
}

/// What was recorded since the last call, as an agent reads it.
fn recorded(queued: &Receiver<Entry>) -> Vec<Value> {
    queued
        .try_iter()
        .map(|entry| entry.json("session", "release"))
        .collect()
}

/// Kind and details of each event but the window's own changes.
fn done(queued: &Receiver<Entry>) -> Vec<(String, Value)> {
    recorded(queued)
        .into_iter()
        .filter(|event| event["kind"] != "window")
        .map(|mut event| {
            let details = event["details"].as_object_mut().unwrap();
            for measured in ["x", "y", "view"] {
                details.remove(measured);
            }
            (
                event["kind"].as_str().unwrap().to_owned(),
                event["details"].take(),
            )
        })
        .collect()
}

fn command_event(label: &str, via: &str) -> (String, Value) {
    ("command".into(), json!({"label": label, "via": via}))
}

#[gpui::test]
fn an_event_has_every_field_an_agent_queries(cx: &mut TestAppContext) {
    let (_, queued, cx) = window(cx);
    let toggle = center(cx, "toggle-sidebar");
    cx.simulate_click(toggle, Modifiers::default());
    let events = recorded(&queued);
    let click = &events[0];
    for field in ["id", "at", "seq", "source", "release", "route", "sessionId"] {
        assert!(!click[field].is_null(), "{field} is missing");
    }
    assert!(click["at"].as_i64().unwrap() > 1_700_000_000_000);
    assert_eq!(click["kind"], "click");
    assert_eq!(click["route"], "main 1");
    let place = |axis: &str| click["details"][axis].as_f64().unwrap() as f32;
    assert!((point(px(place("x")), px(place("y"))) - toggle).magnitude() < 1.);
    assert_eq!(click["details"]["view"].as_array().unwrap().len(), 2);
    assert_eq!(
        events[1]["seq"].as_u64(),
        click["seq"].as_u64().map(|seq| seq + 1)
    );
}

#[gpui::test]
fn a_command_says_how_it_was_started(cx: &mut TestAppContext) {
    let (_, queued, cx) = window(cx);
    let toggle = center(cx, "toggle-sidebar");
    cx.simulate_click(toggle, Modifiers::default());
    assert_eq!(
        done(&queued).last(),
        Some(&command_event("toggle_sidebar", "click"))
    );

    cx.simulate_keystrokes("cmd-b");
    assert_eq!(done(&queued), [command_event("toggle_sidebar", "shortcut")]);

    // The menu bar dispatches the shortcut's own action, after the pointer
    // crossed the window to reach it.
    cx.simulate_mouse_move(point(px(300.), px(300.)), None, Modifiers::default());
    cx.dispatch_action(RunCommand {
        command: Command::ToggleSidebar,
    });
    assert_eq!(done(&queued), [command_event("toggle_sidebar", "menu bar")]);

    cx.simulate_keystrokes("cmd-shift-p");
    draw(cx);
    cx.simulate_input("toggle sidebar");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(
        done(&queued),
        [
            command_event("command_palette", "shortcut"),
            command_event("toggle_sidebar", "palette"),
        ]
    );
}

#[gpui::test]
fn a_command_an_open_menu_stops_is_marked(cx: &mut TestAppContext) {
    let (view, queued, cx) = window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_about(window, cx);
            view.command(Command::ToggleSidebar, window, cx);
        });
    });
    let events = done(&queued);
    assert_eq!(events.last().unwrap().1["ignored"], true);
}

#[gpui::test]
fn a_press_names_the_part_of_the_window(cx: &mut TestAppContext) {
    let (view, queued, cx) = window(cx);
    let pressed = |cx: &mut VisualTestContext, at| {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        let events = done(&queued);
        assert_eq!(events[0].0, "click", "{events:?}");
        events[0].1.clone()
    };
    let workspace = center(cx, "row-zebra herdr");
    assert_eq!(
        pressed(cx, workspace),
        json!({"region": "sidebar", "label": "workspace"})
    );
    let status = center(cx, "connection-status");
    assert_eq!(pressed(cx, status), json!({"region": "status bar"}));

    // An open dialog covers the rest, and no element below it is named.
    cx.update(|window, cx| view.update(cx, |view, cx| view.open_about(window, cx)));
    draw(cx);
    assert_eq!(
        pressed(cx, workspace),
        json!({"region": "dialog", "page": "About"})
    );
}

#[gpui::test]
fn an_error_is_recorded_once_by_its_beginning(cx: &mut TestAppContext) {
    let (view, queued, cx) = window(cx);
    let show = |cx: &mut VisualTestContext, error: Option<&str>| {
        let error = error.map(str::to_owned);
        view.update(cx, |view, cx| {
            view.live.status = ConnectionStatus::Connected;
            view.local_error = error;
            cx.notify();
        });
        draw(cx);
        done(&queued)
    };
    let private = format!("Files not pasted: /Users/{PRIVATE}/plan.pdf");
    let event = |error: &str| {
        let details = json!({"error": error, "place": "status bar", "connection": "Connected"});
        vec![("error".to_owned(), details)]
    };
    assert_eq!(show(cx, Some(&private)), event("Files not pasted"));
    assert_eq!(show(cx, Some(&private)), []);
    assert_eq!(show(cx, None), []);
    assert_eq!(show(cx, Some(&private)), event("Files not pasted"));
    let unlisted = format!("Remove {PRIVATE}: refused");
    assert_eq!(show(cx, Some(&unlisted)), event("an error without a name"));
}

#[gpui::test]
fn attempts_to_reconnect_do_not_repeat_the_error(cx: &mut TestAppContext) {
    let (view, queued, cx) = window(cx);
    let show = |cx: &mut VisualTestContext, status, error: Option<&str>| {
        let error = error.map(str::to_owned);
        view.update(cx, |view, cx| {
            view.live.status = status;
            view.live.error = error;
            cx.notify();
        });
        draw(cx);
        done(&queued).len()
    };
    let lost = Some("Connection refused (os error 61)");
    assert_eq!(show(cx, ConnectionStatus::Disconnected, lost), 1);
    for _ in 0..3 {
        assert_eq!(show(cx, ConnectionStatus::Connecting, None), 0);
        assert_eq!(show(cx, ConnectionStatus::Disconnected, lost), 0);
    }
    assert_eq!(show(cx, ConnectionStatus::Connected, None), 0);
    assert_eq!(show(cx, ConnectionStatus::Disconnected, lost), 1);
}

#[gpui::test]
fn focus_and_visibility_of_a_window_are_recorded(cx: &mut TestAppContext) {
    let (_, queued, cx) = window(cx);
    let phases = || -> Vec<Value> {
        recorded(&queued)
            .into_iter()
            .map(|mut event| event["details"]["phase"].take())
            .collect()
    };
    cx.deactivate_window();
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(phases(), ["left", "hidden", "shown", "focused"]);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(phases(), ["closed"]);
}

/// Works through the window with private text in every place that has some,
/// then checks that the record holds none of it and no key pressed.
#[gpui::test]
fn no_text_of_the_person_is_recorded(cx: &mut TestAppContext) {
    let (view, queued, cx) = window(cx);
    let mut events = Vec::new();
    cx.simulate_input(PRIVATE);
    for selector in [
        "row-zebra herdr",
        "row-agent-p0",
        "terminal",
        "connection-status",
    ] {
        for button in [MouseButton::Left, MouseButton::Right] {
            let at = center(cx, selector);
            cx.simulate_mouse_down(at, button, Modifiers::default());
            cx.simulate_mouse_up(at, button, Modifiers::default());
            draw(cx);
            cx.simulate_keystrokes("escape");
            draw(cx);
        }
    }
    cx.simulate_keystrokes("cmd-shift-p");
    draw(cx);
    cx.simulate_input(PRIVATE);
    cx.run_until_parked();
    draw(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.local_error = Some(format!("{PRIVATE}: failed"));
        view.show_flash(Flash::warning(format!("{PRIVATE} failed")), cx);
    });
    draw(cx);
    events.extend(recorded(&queued));
    assert!(events.len() > 10, "{events:?}");
    for event in &events {
        let text = event.to_string();
        assert!(!text.contains(PRIVATE), "{text}");
        for key in event["details"].as_object().unwrap().keys() {
            assert!(
                [
                    "label",
                    "number",
                    "via",
                    "ignored",
                    "region",
                    "page",
                    "button",
                    "x",
                    "y",
                    "view",
                    "phase",
                    "error",
                    "place",
                    "connection",
                ]
                .contains(&key.as_str()),
                "{text}"
            );
        }
    }
}

#[test]
fn every_command_in_the_menu_bar_has_a_name() {
    fn check(items: &[MenuItem]) {
        for item in items {
            match item {
                MenuItem::Action { action, .. } => {
                    if let Some(run) = action.as_any().downcast_ref::<RunCommand>() {
                        assert!(COMMANDS.iter().any(|info| info.command == run.command));
                    }
                }
                MenuItem::Submenu(menu) => check(&menu.items),
                _ => {}
            }
        }
    }
    for menu in crate::menus(Default::default()) {
        check(&menu.items);
    }
}

fn entry(seq: u64) -> Entry {
    Entry {
        at: 1,
        seq,
        window: None,
        event: Event::Start,
    }
}

#[test]
fn the_file_is_private_and_keeps_a_month() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gpui/activity.sqlite");
    let mut store = store::Store::new(path.clone());
    store.append(&[entry(1), entry(2)], 0).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "UPDATE diagnostics_events SET received=1 WHERE cursor=1",
        [],
    )
    .unwrap();
    // The next run of the app removes what is older than a month.
    let mut store = store::Store::new(path);
    store.append(&[entry(3)], 4).unwrap();
    let kept: Vec<(i64, bool)> = db
        .prepare("SELECT cursor, person FROM diagnostics_events ORDER BY cursor")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, [(2, true), (3, true)]);
    let state: String = db
        .query_row("SELECT data FROM diagnostics_runtime", [], |row| row.get(0))
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&state).unwrap()["dropped"], 4);
}

#[test]
fn quitting_writes_what_is_queued() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("activity.sqlite");
    let (queue, queued) = mpsc::sync_channel(QUEUE);
    for seq in 0..600 {
        queue.try_send(entry(seq)).unwrap();
    }
    drop(queue);
    store::write(path.clone(), &queued, &AtomicU64::new(0));
    let count: i64 = rusqlite::Connection::open(path)
        .unwrap()
        .query_row("SELECT count(*) FROM diagnostics_events", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 600);
}
