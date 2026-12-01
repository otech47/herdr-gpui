use super::*;
use std::sync::mpsc;

fn poison_mutex<T: Send + 'static>(lock: Arc<Mutex<T>>) {
    let moved = lock.clone();
    let _ = std::thread::spawn(move || {
        let _guard = moved.lock().unwrap();
        panic!("simulated state panic");
    })
    .join();
    assert!(lock.is_poisoned());
}

#[test]
fn poisoned_inbox_resets_connection_and_isolates_old_state() {
    let mut bridge = bridge();
    let old_inbox = bridge.inbox.clone();
    old_inbox.lock().unwrap().status = ConnectionStatus::Connected;
    old_inbox.lock().unwrap().dirty = false;

    poison_mutex(old_inbox.clone());

    assert!(bridge.has_update());
    assert_eq!(bridge.reports_connected(), Some(false));

    let update = bridge.take_update().unwrap();
    assert_eq!(update.status, ConnectionStatus::Disconnected);
    assert!(update.error.is_some());
    assert!(bridge.handle.is_none());
    assert!(!Arc::ptr_eq(&old_inbox, &bridge.inbox));
    assert!(bridge.drained.load(Ordering::Acquire));

    assert!(!bridge.has_update());
    assert!(bridge.take_update().is_none());
}

#[test]
fn poisoned_auxiliary_lock_triggers_connection_reset() {
    let mut bridge = bridge();
    bridge.inbox.lock().unwrap().dirty = false;
    let old_links = bridge.links.clone();

    poison_mutex(old_links.clone());

    assert!(bridge.has_update());
    assert_eq!(bridge.reports_connected(), Some(false));
    let update = bridge.take_update().unwrap();
    assert_eq!(update.status, ConnectionStatus::Disconnected);
    assert!(!Arc::ptr_eq(&old_links, &bridge.links));
}

#[test]
fn reader_guard_drops_events_before_marking_drained_on_panic() {
    let (tx, rx) = mpsc::channel::<u8>();
    let drained = Arc::new(AtomicBool::new(false));
    let drained_for_thread = drained.clone();

    let result = std::thread::spawn(move || {
        let _guard = ReaderGuard {
            events: Some(rx),
            handle: None,
            drained: drained_for_thread,
        };
        panic!("simulated reader panic");
    })
    .join();

    assert!(result.is_err());
    assert!(drained.load(Ordering::Acquire));
    assert!(tx.send(1).is_err());
}
