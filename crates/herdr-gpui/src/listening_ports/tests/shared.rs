use super::super::{Hub, ListeningPorts, Scan, Worker};
use super::{port, remote};
use crate::{
    Result,
    listening_ports::scan::{Bind, Origin, Owner},
    system_load::Stop,
    usage::Host,
};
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
fn two_windows_share_one_port_scanner_and_stop_it_when_both_close() {
    let spawned = Arc::new(AtomicUsize::new(0));
    let senders: Arc<Mutex<Vec<mpsc::SyncSender<Result<Scan>>>>> = Arc::default();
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

    let host = Host::Ssh("devbox".into());
    let daemon = remote("default");
    let mut first = ListeningPorts::from_hub(hub.clone());
    let mut second = ListeningPorts::from_hub(hub.clone());

    assert!(!first.poll([host.clone()]));
    assert!(!second.poll([host.clone()]));
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    let scan = Scan {
        ports: HashMap::from([(
            Owner {
                workspace: "w1".into(),
                socket: String::new(),
            },
            vec![port(5173, Bind::Any, "node")],
        )]),
        origin: Origin::new(&host, None),
    };
    senders.lock().unwrap()[0]
        .send(Ok(Scan {
            ports: scan.ports.clone(),
            origin: scan.origin.clone(),
        }))
        .unwrap();

    assert!(first.poll([host.clone()]));
    assert!(first.listening(&host, 5173));
    assert_eq!(first.get(&daemon, "w1").unwrap().ports.len(), 1);
    assert!(!first.poll([host.clone()]));

    assert!(second.poll([host.clone()]));
    assert!(second.listening(&host, 5173));
    assert_eq!(second.get(&daemon, "w1").unwrap().ports.len(), 1);
    assert!(!second.poll([host.clone()]));

    // Identical repeat scans stay silent for both windows.
    senders.lock().unwrap()[0].send(Ok(scan)).unwrap();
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
