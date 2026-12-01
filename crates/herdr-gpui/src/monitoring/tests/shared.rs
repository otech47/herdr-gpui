use super::super::{Hub, Monitoring, Watchers, Worker};
use super::{tab, under};
use crate::{Result, listening_ports::Daemon, system_load::Stop, usage::Host};
use herdr_client::ConnectTarget;
use std::{
    cell::RefCell,
    collections::HashMap,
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
    let daemon = Daemon::from(&ConnectTarget::Ssh {
        target: "studio".into(),
        session: "default".into(),
    });
    let mut first = Monitoring::from_hub(hub.clone());
    let mut second = Monitoring::from_hub(hub.clone());

    assert!(!first.poll([host.clone()]));
    assert!(!second.poll([host.clone()]));
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    let watchers = HashMap::from([(tab("w1:t1"), under("claude"))]);
    senders.lock().unwrap()[0]
        .send(Ok(watchers.clone()))
        .unwrap();

    assert!(first.poll([host.clone()]));
    assert!(first.watching(&daemon, "w1:t1", "claude"));
    assert!(!first.poll([host.clone()]));

    assert!(second.poll([host.clone()]));
    assert!(second.watching(&daemon, "w1:t1", "claude"));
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
