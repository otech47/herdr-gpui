#![allow(clippy::unwrap_used)]

use super::{Hub, Monitoring, Tab, Watched, Watchers, Worker};
use crate::{Result, system_load::Stop, usage::Host};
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
fn two_windows_share_one_process_scanner_and_stop_it_when_both_close() {
    let spawned = Arc::new(AtomicUsize::new(0));
    let senders: Arc<Mutex<Vec<mpsc::SyncSender<Result<Watchers>>>>> = Arc::default();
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
    let mut first = Monitoring::from_hub(hub.clone());
    let mut second = Monitoring::from_hub(hub.clone());

    assert!(!first.poll([host.clone()]));
    assert!(!second.poll([host.clone()]));
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    let tab = Tab {
        id: "w1:t1".into(),
        socket: String::new(),
    };
    let watched = Watched {
        under: vec!["claude".into()],
        ..Watched::default()
    };
    let watchers = Watchers::from_iter([(tab, watched)]);
    senders.lock().unwrap()[0]
        .send(Ok(watchers.clone()))
        .unwrap();

    assert!(first.poll([host.clone()]));
    assert_eq!(first.watchers(&host), Some(&watchers));
    assert!(!first.poll([host.clone()]));

    assert!(second.poll([host.clone()]));
    assert_eq!(second.watchers(&host), Some(&watchers));
    assert!(!second.poll([host.clone()]));

    // Identical repeat scans do not bump the revision or trigger redraws.
    senders.lock().unwrap()[0].send(Ok(watchers)).unwrap();
    assert!(!first.poll([host.clone()]));
    assert!(!second.poll([host]));

    // Closing one window keeps the scanner running; closing both stops it.
    drop(first);
    assert!(stops.lock().unwrap()[0].wait(Instant::now()));
    assert_eq!(hub.borrow().monitors.len(), 1);

    drop(second);
    assert!(!stops.lock().unwrap()[0].wait(Instant::now()));
    assert!(hub.borrow().monitors.is_empty());
}
