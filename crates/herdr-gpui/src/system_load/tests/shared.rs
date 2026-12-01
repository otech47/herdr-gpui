use super::super::{Hub, Shared, Stop, SystemLoad, Worker, sample::Sample};
use crate::{Result, usage::Host};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Instant,
};

#[test]
fn two_windows_share_one_worker_and_stop_it_when_both_close() {
    let spawned = Arc::new(AtomicUsize::new(0));
    let senders: Arc<Mutex<Vec<mpsc::SyncSender<Result<Sample>>>>> = Arc::default();
    let stops: Arc<Mutex<Vec<Arc<Stop>>>> = Arc::default();

    let hub = Rc::new(RefCell::new(Hub::with_spawner({
        let spawned = spawned.clone();
        let senders = senders.clone();
        let stops = stops.clone();
        move |_| {
            spawned.fetch_add(1, Ordering::Relaxed);
            let stop = Arc::new(Stop::default());
            let (sender, results) = mpsc::sync_channel(4);
            senders.lock().unwrap().push(sender);
            stops.lock().unwrap().push(stop.clone());
            Some(Worker { stop, results })
        }
    })));

    let host = Host::Ssh("studio".into());
    let mut first = SystemLoad::from_hub(hub.clone());
    let mut second = SystemLoad::from_hub(hub.clone());

    assert!(!first.poll([host.clone()]));
    assert!(!second.poll([host.clone()]));
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    senders.lock().unwrap()[0]
        .send(Ok(Sample {
            cpu: Some(42.),
            ..Sample::default()
        }))
        .unwrap();

    // Both windows observe the sample once and stay quiet on the next poll.
    assert!(first.poll([host.clone()]));
    assert_eq!(
        first.get(&host).and_then(|r| r.latest()).unwrap().cpu,
        Some(42.)
    );
    assert!(!first.poll([host.clone()]));

    assert!(second.poll([host.clone()]));
    assert_eq!(
        second.get(&host).and_then(|r| r.latest()).unwrap().cpu,
        Some(42.)
    );
    assert!(!second.poll([host.clone()]));

    // Closing the first window leaves the shared worker running for the second.
    drop(first);
    assert!(stops.lock().unwrap()[0].wait(Instant::now()));
    assert_eq!(hub.borrow().monitors.len(), 1);

    // Closing the second window stops and drops the worker immediately.
    drop(second);
    assert!(!stops.lock().unwrap()[0].wait(Instant::now()));
    assert!(hub.borrow().monitors.is_empty());
}

#[gpui::test]
fn shared_global_delivers_existing_reading_to_a_newly_opened_window(cx: &mut gpui::TestAppContext) {
    let host = Host::Ssh("studio".into());
    let sender_slot: Arc<Mutex<Option<mpsc::SyncSender<Result<Sample>>>>> = Arc::default();
    let spawned = Arc::new(AtomicUsize::new(0));
    cx.update(|cx| {
        let sender_slot = sender_slot.clone();
        let spawned = spawned.clone();
        cx.set_global(Shared(Rc::new(RefCell::new(Hub::with_spawner(
            move |_| {
                spawned.fetch_add(1, Ordering::Relaxed);
                let stop = Arc::new(Stop::default());
                let (sender, results) = mpsc::sync_channel(4);
                *sender_slot.lock().unwrap() = Some(sender);
                Some(Worker { stop, results })
            },
        )))));
    });

    let mut first = cx.update(SystemLoad::shared);
    assert!(!first.poll([host.clone()]));
    sender_slot
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .send(Ok(Sample {
            cpu: Some(33.),
            ..Sample::default()
        }))
        .unwrap();
    assert!(first.poll([host.clone()]));

    let mut second = cx.update(SystemLoad::shared);
    assert!(second.poll([host.clone()]));
    assert_eq!(
        second.get(&host).and_then(|r| r.latest()).unwrap().cpu,
        Some(33.)
    );
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    first.release();
    second.release();
}
