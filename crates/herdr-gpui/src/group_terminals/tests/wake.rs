use super::*;
use crate::endpoint::wake::{NetworkChanges, Trigger};
use herdr_client::ConnectTarget;
use std::time::SystemTime;

fn ssh_target() -> ConnectTarget {
    ConnectTarget::Ssh {
        target: "user@host".into(),
        session: "default".into(),
    }
}

#[gpui::test]
fn wake_schedules_recovery_for_parked_groups_and_clears_retry_wait(cx: &mut TestAppContext) {
    let (view, cx) = fixture_window_on_t0(cx);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let peer = MockPeer::new();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(Command::SplitEditor, window, cx);
            let slots = view.group_slots();
            let key = view.browser_key().unwrap();
            view.ensure_layout()
                .unwrap()
                .choose(slots[0].id, Pick::Herdr("t1".into()));
            view.ensure_layout().unwrap().activate(slots[1].id);
            let mut on_t1 = snapshot(40);
            on_t1.focused_workspace_id = Some("w0".into());
            on_t1.focused_tab_id = Some("t1".into());
            let mut entry = parked(slots[0].id, key, ssh_target(), &peer, on_t1);
            entry.connection.target = ssh_target();
            {
                let mut inbox = entry.connection.inbox.lock().unwrap();
                *inbox = entry.live.clone();
                inbox.dirty = false;
            }
            let handle = entry.connection.handle.clone().unwrap();
            view.browser.terminals.parked.push(entry);
            view.browser
                .terminals
                .retry
                .push((slots[0].id, Instant::now() + Duration::from_secs(30)));

            // Path change flags parked recovery but preserves retry backoff.
            let now = Instant::now();
            let wall = SystemTime::now();
            assert!(view.recover_connections(
                now,
                wall,
                NetworkChanges {
                    restored: 0,
                    changed: 1,
                },
            ));
            assert_eq!(
                view.browser.terminals.parked[0].recovery,
                Some(Trigger::PathChanged)
            );
            assert_eq!(view.browser.terminals.retry.len(), 1);

            view.poll_group_terminals();
            assert_eq!(view.browser.terminals.parked[0].recovery, None);
            assert!(!handle.is_disconnected());

            // Sleep clears retry backoff and schedules a thorough recovery.
            assert!(view.recover_connections(
                now + Duration::from_secs(1),
                wall + Duration::from_secs(15),
                NetworkChanges {
                    restored: 0,
                    changed: 1,
                },
            ));
            assert!(view.browser.terminals.retry.is_empty());
            assert_eq!(
                view.browser.terminals.parked[0].recovery,
                Some(Trigger::Sleep)
            );

            // A connected parked link stays up after probing.
            view.poll_group_terminals();
            assert_eq!(view.browser.terminals.parked.len(), 1);
            assert_eq!(view.browser.terminals.parked[0].recovery, None);
            assert!(!handle.is_disconnected());
        });
    });
}

#[gpui::test]
fn wake_abandons_dialing_ssh_parked_group_without_retry_wait_and_skips_focused_tab(
    cx: &mut TestAppContext,
) {
    let (view, cx) = fixture_window_on_t0(cx);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let peer = MockPeer::new();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(Command::SplitEditor, window, cx);
            let slots = view.group_slots();
            let key = view.browser_key().unwrap();
            // Both groups hold the window's own focused tab `t0` so reconcile
            // must never dial a second client for it.
            view.ensure_layout()
                .unwrap()
                .choose(slots[0].id, Pick::Herdr("t0".into()));
            view.ensure_layout().unwrap().activate(slots[1].id);

            let mut entry = parked(slots[0].id, key, ssh_target(), &peer, snapshot(40));
            entry.live.status = ConnectionStatus::Connecting;
            entry.connection.inbox.lock().unwrap().status = ConnectionStatus::Connecting;
            let handle = entry.connection.handle.clone().unwrap();
            let inbox = entry.connection.inbox.clone();
            view.browser.terminals.parked.push(entry);

            // While the inbox is locked, recovery waits for a later poll.
            view.recover_group_terminals(Trigger::Sleep);
            let busy = inbox.lock().unwrap();
            view.poll_group_terminals();
            assert!(!handle.is_disconnected());
            assert_eq!(
                view.browser.terminals.parked[0].recovery,
                Some(Trigger::Sleep)
            );
            drop(busy);

            // Once unlocked, the dialing SSH link is dropped for immediate redial
            // (not pushed onto `retry`), and reconcile still skips the focused tab.
            assert!(view.poll_group_terminals());
            assert!(handle.is_disconnected());
            assert!(view.browser.terminals.parked.is_empty());
            assert!(view.browser.terminals.retry.is_empty());

            view.reconcile_group_terminals(cx);
            assert!(view.browser.terminals.parked.is_empty());
        });
    });
}
