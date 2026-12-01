use super::super::{AgentModels, Hub, Pass, Source, Worker};
use super::{model, pass, report};
use crate::{Result, system_load::Stop};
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
fn two_windows_share_one_reader_union_their_viewed_panes_and_stop_on_close() {
    let spawned = Arc::new(AtomicUsize::new(0));
    let senders: Arc<Mutex<Vec<mpsc::SyncSender<Result<Pass>>>>> = Arc::default();
    let stops: Arc<Mutex<Vec<Arc<Stop>>>> = Arc::default();

    let hub = Rc::new(RefCell::new(Hub::with_spawner({
        let spawned = spawned.clone();
        let senders = senders.clone();
        let stops = stops.clone();
        move |_, _| {
            spawned.fetch_add(1, Ordering::Relaxed);
            let stop = Arc::new(Stop::default());
            let (sender, results) = mpsc::sync_channel(4);
            senders.lock().unwrap().push(sender);
            stops.lock().unwrap().push(stop.clone());
            Some(Worker { stop, results })
        }
    })));

    let target = ConnectTarget::Local;
    let source = Source::of(&target).unwrap();
    let mut first = AgentModels::from_hub(hub.clone());
    let mut second = AgentModels::from_hub(hub.clone());

    assert!(!first.poll([source.clone()]));
    assert!(!second.poll([source.clone()]));
    assert_eq!(spawned.load(Ordering::Relaxed), 1);

    // Each window views a different pane; the shared worker reads their union.
    first.view(&target, &["w1:p1".into()]);
    second.view(&target, &["w1:p2".into(), "w1:p1".into()]);
    assert_eq!(
        first.viewed(&target).unwrap(),
        vec!["w1:p1".to_owned(), "w1:p2".to_owned()]
    );

    let panes = HashMap::from([("w1:p1".into(), model("Opus 5.5", "max"))]);
    let reports = vec![("w1:p2", vec![report("a.html", "A", 7)])];
    senders.lock().unwrap()[0]
        .send(Ok(pass(&panes, &["w1:p1", "w1:p2"], &reports)))
        .unwrap();

    assert!(first.poll([source.clone()]));
    assert_eq!(first.get(&target, "w1:p1"), Some(&model("Opus 5.5", "max")));
    assert_eq!(first.reports(&target, "w1:p2"), [report("a.html", "A", 7)]);
    assert!(!first.poll([source.clone()]));

    assert!(second.poll([source.clone()]));
    assert_eq!(
        second.get(&target, "w1:p1"),
        Some(&model("Opus 5.5", "max"))
    );
    assert_eq!(second.reports(&target, "w1:p2"), [report("a.html", "A", 7)]);
    assert!(!second.poll([source.clone()]));

    // Identical repeat pass does not redraw either window.
    senders.lock().unwrap()[0]
        .send(Ok(pass(&panes, &["w1:p1", "w1:p2"], &reports)))
        .unwrap();
    assert!(!first.poll([source.clone()]));
    assert!(!second.poll([source]));

    // Closing the first window drops its pane from the union while keeping the worker.
    drop(first);
    assert!(stops.lock().unwrap()[0].wait(Instant::now()));
    assert_eq!(hub.borrow().monitors.len(), 1);
    assert_eq!(
        second.viewed(&target).unwrap(),
        vec!["w1:p2".to_owned(), "w1:p1".to_owned()]
    );
    second.view(&target, &["w1:p2".into()]);
    assert_eq!(second.viewed(&target).unwrap(), vec!["w1:p2".to_owned()]);

    // Closing the second window stops and drops the worker immediately.
    drop(second);
    assert!(!stops.lock().unwrap()[0].wait(Instant::now()));
    assert!(hub.borrow().monitors.is_empty());
}
