//! Tabs whose agent left a shell running while it waits: a background
//! command, a watch on CI, a timer. The tabs list marks such a tab as
//! monitoring, between done and idle, so an idle tab with nothing pending
//! tells apart from one that is still responsible for something.
//!
//! Every host has its own worker thread listing its processes every few
//! seconds through one long-lived `sh`: a local one for this machine, the
//! host's own over SSH for a remote one. The UI thread only starts and stops
//! workers and takes their answers on later ticks, as the port scanners do.

mod scan;

#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    listening_ports::Daemon,
    monitor_shell::{MonitorKind, MonitorShell},
    system_load::Stop,
    usage::Host,
};
#[cfg(any(test, feature = "integration-test"))]
pub(crate) use scan::{Tab, Watched};
pub(crate) use scan::{Watchers, parse};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Background work starts and ends at human pace; listing every process
/// with its environment is not free on a busy machine.
const INTERVAL: Duration = Duration::from_secs(5);
/// A host that could not be listed is tried again after this long.
const RETRY: Duration = Duration::from_secs(30);
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
/// Hosts are few; an unbounded endpoint list still cannot start more workers.
const HOST_LIMIT: usize = 16;

/// Whether a process named `name` is the agent the daemon labels `agent`.
/// Cursor's executable is `agent`; a label may be followed by a suffix, as
/// `cursor-agent` and `claude-code` are.
fn runs(agent: &str, name: &str) -> bool {
    let name = name.strip_suffix(".exe").unwrap_or(name);
    name == agent
        || name
            .strip_prefix(agent)
            .is_some_and(|rest| rest.starts_with('-'))
        || (agent == "cursor" && name == "agent")
}

fn open(host: &Host) -> Result<MonitorShell> {
    #[cfg(windows)]
    if *host == Host::Local {
        return Err(Error::MonitoringUnsupported);
    }
    crate::listening_ports::open(host, MonitorKind::Monitoring).map_err(failed)
}

fn scan(shell: &mut MonitorShell) -> Result<Watchers> {
    let output = shell.run(scan::COMMAND, STEP_TIMEOUT).map_err(failed)?;
    parse(&output.stdout)
}

fn failed(error: Error) -> Error {
    Error::Monitoring(Box::new(error))
}

struct Worker {
    stop: Arc<Stop>,
    results: mpsc::Receiver<Result<Watchers>>,
}

impl Drop for Worker {
    /// The thread ends after its current scan; nothing waits for it here.
    fn drop(&mut self) {
        self.stop.stop();
    }
}

fn spawn(host: Host) -> Option<Worker> {
    let stop = Arc::new(Stop::default());
    let (sender, results) = mpsc::sync_channel(2);
    let shared = stop.clone();
    let spawned = thread::Builder::new()
        .name("herdr-monitoring".into())
        .spawn(move || run(&host, &shared, &sender));
    match spawned {
        Ok(_) => Some(Worker { stop, results }),
        Err(error) => {
            tracing::warn!(category = "monitoring", %error, "could not start a process scanner");
            None
        }
    }
}

fn run(host: &Host, stop: &Stop, results: &mpsc::SyncSender<Result<Watchers>>) {
    let mut shell: Option<MonitorShell> = None;
    loop {
        let opened = match shell.take() {
            Some(shell) => Ok(shell),
            None => open(host),
        };
        let result = opened.and_then(|mut opened| {
            let watchers = scan(&mut opened);
            // A failed step leaves the shell unusable; a missing tool does not.
            if !matches!(watchers, Err(Error::Monitoring(_))) {
                shell = Some(opened);
            }
            watchers
        });
        let due = Instant::now() + if result.is_ok() { INTERVAL } else { RETRY };
        match results.try_send(result) {
            // The UI is behind; it will take the next one.
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => return,
        }
        if !stop.wait(due) {
            return;
        }
    }
}

/// One host's latest scan.
#[derive(Clone, Default)]
struct Reading {
    watchers: Watchers,
    /// Why the latest scan failed, as last logged; the last good scan stays
    /// shown.
    error: Option<String>,
}

impl Reading {
    /// Whether anything shown changed.
    fn apply(&mut self, result: Result<Watchers>) -> bool {
        match result {
            Ok(watchers) => {
                self.error = None;
                if watchers == self.watchers {
                    return false;
                }
                self.watchers = watchers;
                true
            }
            Err(error) => {
                // The display boundary: the cause says what went wrong.
                let mut text = error.to_string();
                let mut source = std::error::Error::source(&error);
                while let Some(cause) = source {
                    text.push(' ');
                    text.push_str(&cause.to_string());
                    source = cause.source();
                }
                // Nothing shown changes; the reason is logged once, not every retry.
                if self.error.as_deref() != Some(text.as_str()) {
                    tracing::warn!(category = "monitoring", error = %text, "could not list a host's processes");
                    self.error = Some(text);
                }
                false
            }
        }
    }
}

struct Monitor {
    /// None once its thread could not start or has ended.
    worker: Option<Worker>,
    reading: Arc<Reading>,
    revision: u64,
}

type Spawner = Box<dyn Fn(Host) -> Option<Worker>>;

struct Hub {
    next_watcher: u64,
    interests: BTreeMap<u64, Vec<Host>>,
    monitors: HashMap<Host, Monitor>,
    spawner: Spawner,
}

impl Default for Hub {
    fn default() -> Self {
        Self::with_spawner(spawn)
    }
}

impl Hub {
    fn with_spawner(spawner: impl Fn(Host) -> Option<Worker> + 'static) -> Self {
        Self {
            next_watcher: 0,
            interests: BTreeMap::new(),
            monitors: HashMap::new(),
            spawner: Box::new(spawner),
        }
    }

    fn allocate_watcher(&mut self) -> u64 {
        self.next_watcher += 1;
        self.next_watcher
    }

    fn reconcile_workers(&mut self) {
        let mut wanted: Vec<Host> = Vec::new();
        for hosts in self.interests.values() {
            for host in hosts {
                if wanted.len() == HOST_LIMIT {
                    break;
                }
                if !wanted.contains(host) {
                    wanted.push(host.clone());
                }
            }
            if wanted.len() == HOST_LIMIT {
                break;
            }
        }
        self.monitors.retain(|host, _| wanted.contains(host));
        for host in wanted {
            self.monitors
                .entry(host)
                .or_insert_with_key(|host| Monitor {
                    worker: (self.spawner)(host.clone()),
                    reading: Arc::new(Reading::default()),
                    revision: 0,
                });
        }
    }

    fn drain_workers(&mut self) {
        for monitor in self.monitors.values_mut() {
            while let Some(worker) = &monitor.worker {
                match worker.results.try_recv() {
                    Ok(result) => {
                        if let Ok(ref watchers) = result
                            && monitor.reading.error.is_none()
                            && monitor.reading.watchers == *watchers
                        {
                            continue;
                        }
                        if Arc::make_mut(&mut monitor.reading).apply(result) {
                            monitor.revision += 1;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => monitor.worker = None,
                }
            }
        }
    }
}

#[derive(Default)]
struct Shared(Rc<RefCell<Hub>>);

impl gpui::Global for Shared {}

/// One window's view of the app-shared host process scanners, keyed by host.
pub(crate) struct Monitoring {
    hub: Rc<RefCell<Hub>>,
    watcher: u64,
    shown: HashMap<Host, (u64, Arc<Reading>)>,
}

impl Default for Monitoring {
    fn default() -> Self {
        Self::from_hub(Rc::new(RefCell::new(Hub::default())))
    }
}

impl Drop for Monitoring {
    fn drop(&mut self) {
        self.release();
    }
}

impl Monitoring {
    fn from_hub(hub: Rc<RefCell<Hub>>) -> Self {
        let watcher = hub.borrow_mut().allocate_watcher();
        Self {
            hub,
            watcher,
            shown: HashMap::new(),
        }
    }

    /// A window's handle to the process scanners shared across all windows.
    pub fn shared(cx: &mut gpui::App) -> Self {
        Self::from_hub(cx.default_global::<Shared>().0.clone())
    }

    /// Drops this window's interest in every host; workers with no remaining
    /// watchers stop immediately.
    pub(crate) fn release(&mut self) {
        self.shown.clear();
        if let Ok(mut hub) = self.hub.try_borrow_mut()
            && hub.interests.remove(&self.watcher).is_some()
        {
            hub.reconcile_workers();
        }
    }

    /// Whether tab `tab` of `daemon`, whose agent the daemon labels `agent`,
    /// has a shell running under that agent or a disowned timer.
    pub fn watching(&self, daemon: &Daemon, tab: &str, agent: &str) -> bool {
        let Some((_, reading)) = self.shown.get(daemon.host()) else {
            return false;
        };
        reading.watchers.iter().any(|(owner, watched)| {
            owner.id == tab
                && daemon.owns(&owner.socket)
                && (watched.disowned || watched.under.iter().any(|name| runs(agent, name)))
        })
    }

    /// Whether the Claude session in tab `tab` of `daemon` stopped on a
    /// usage limit and has not been prompted since.
    pub fn stopped(&self, daemon: &Daemon, tab: &str) -> bool {
        self.shown.get(daemon.host()).is_some_and(|(_, reading)| {
            reading.watchers.iter().any(|(owner, watched)| {
                watched.stopped && owner.id == tab && daemon.owns(&owner.socket)
            })
        })
    }

    /// Shows `watchers` for `host` as if a scan had found them, with no worker.
    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn seed(&mut self, host: Host, watchers: Watchers) {
        let reading = Arc::new(Reading {
            watchers,
            error: None,
        });
        let mut hub = self.hub.borrow_mut();
        let revision = hub
            .monitors
            .get(&host)
            .map_or(1, |monitor| monitor.revision + 1);
        hub.monitors.insert(
            host.clone(),
            Monitor {
                worker: None,
                reading: reading.clone(),
                revision,
            },
        );
        drop(hub);
        self.shown.insert(host, (revision, reading));
    }

    /// Scans exactly `hosts` (at most [`HOST_LIMIT`]): shares one worker per
    /// host across windows, stops workers once no window watches them, and
    /// takes finished scans. Returns whether anything this window shows changed.
    pub fn poll(&mut self, hosts: impl IntoIterator<Item = Host>) -> bool {
        let mut wanted: Vec<Host> = Vec::new();
        for host in hosts {
            if wanted.len() == HOST_LIMIT {
                break;
            }
            // Several sessions on one machine share its scan.
            if !wanted.contains(&host) {
                wanted.push(host);
            }
        }
        let mut hub = self.hub.borrow_mut();
        if wanted.is_empty() {
            hub.interests.remove(&self.watcher);
        } else {
            hub.interests.insert(self.watcher, wanted.clone());
        }
        hub.reconcile_workers();
        hub.drain_workers();
        let mut changed = false;
        self.shown.retain(|host, (_, reading)| {
            let keep = wanted.contains(host);
            changed |= !keep && !reading.watchers.is_empty();
            keep
        });
        for host in wanted {
            if let Some(monitor) = hub.monitors.get(&host) {
                let seen = self.shown.get(&host).map(|(rev, _)| *rev);
                if seen != Some(monitor.revision) {
                    if seen.is_some() || !monitor.reading.watchers.is_empty() {
                        changed = true;
                    }
                    self.shown
                        .insert(host, (monitor.revision, monitor.reading.clone()));
                }
            }
        }
        changed
    }
}
