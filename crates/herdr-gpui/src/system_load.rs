//! CPU and memory of each host the window lists, for the status bar and the
//! sidebar's host rows. Every host has its own worker thread sampling it every
//! couple of seconds: this machine through `sysinfo`, a remote host over one
//! SSH shell kept open between samples. The UI thread only starts and stops
//! workers and takes their samples on later ticks, so a slow or unreachable
//! host never blocks rendering or delays another host.

mod render;
mod sample;

#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    monitor_shell::{MonitorKind, MonitorShell},
    usage::Host,
};
pub(crate) use render::{compact, tooltip};
use sample::{Memory, Os, Sample, Ticks};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    sync::{Arc, Condvar, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(2);
/// A host that could not be reached is tried again after this long.
const RETRY: Duration = Duration::from_secs(30);
/// macOS hosts spend one second of this measuring CPU.
const STEP_TIMEOUT: Duration = Duration::from_secs(10);
/// CPU samples kept for the sparklines.
pub(crate) const HISTORY: usize = 16;
/// Hosts are few; an unbounded endpoint list still cannot start more workers.
const HOST_LIMIT: usize = 16;

/// Where samples come from.
enum Source {
    Local {
        /// Boxed: far larger than a remote shell's state.
        system: Box<sysinfo::System>,
        /// CPU usage is measured between two refreshes, so the first has none.
        primed: bool,
    },
    Remote {
        shell: MonitorShell,
        os: Os,
        ticks: Option<Ticks>,
    },
}

impl Source {
    fn open(host: &Host) -> Result<Self> {
        match host {
            Host::Local => Ok(Self::Local {
                system: Box::new(sysinfo::System::new()),
                primed: false,
            }),
            Host::Ssh(target) => {
                let mut shell =
                    MonitorShell::remote(target, MonitorKind::SystemLoad).map_err(remote)?;
                let uname = shell.run("uname -s", STEP_TIMEOUT).map_err(remote)?;
                let os = Os::from_uname(&uname.stdout).ok_or_else(|| {
                    Error::SystemLoadUnsupported(uname.stdout.trim().chars().take(32).collect())
                })?;
                Ok(Self::Remote {
                    shell,
                    os,
                    ticks: None,
                })
            }
        }
    }

    fn sample(&mut self) -> Result<Sample> {
        match self {
            Self::Local { system, primed } => {
                system.refresh_cpu_usage();
                system.refresh_memory();
                let cpu = std::mem::replace(primed, true)
                    .then(|| system.global_cpu_usage().clamp(0., 100.));
                let load = sysinfo::System::load_average();
                Ok(Sample {
                    cpu,
                    memory: Some(Memory {
                        used: system.used_memory(),
                        total: system.total_memory(),
                    })
                    .filter(|memory| memory.total > 0),
                    cores: u32::try_from(system.cpus().len())
                        .ok()
                        .filter(|cores| *cores > 0),
                    // Windows keeps no load average; sysinfo reports zeros.
                    load: (!cfg!(windows)).then_some([
                        load.one as f32,
                        load.five as f32,
                        load.fifteen as f32,
                    ]),
                })
            }
            Self::Remote { shell, os, ticks } => {
                let output = shell.run(os.command(), STEP_TIMEOUT).map_err(remote)?;
                let answer = sample::parse(&output.stdout, *ticks)?;
                *ticks = answer.ticks;
                Ok(answer.sample)
            }
        }
    }
}

fn remote(error: Error) -> Error {
    Error::SystemLoadRemote(Box::new(error))
}

/// Tells a worker to stop, waking it from its wait between samples. The
/// listening-port scanners stop the same way.
#[derive(Default)]
pub(crate) struct Stop {
    stopped: Mutex<bool>,
    changed: Condvar,
}

impl Stop {
    pub(crate) fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_all();
    }

    /// Waits until `due`; false once stopped.
    pub(crate) fn wait(&self, due: Instant) -> bool {
        let mut stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if *stopped {
                return false;
            }
            let now = Instant::now();
            if now >= due {
                return true;
            }
            stopped = self
                .changed
                .wait_timeout(stopped, due - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

struct Worker {
    stop: Arc<Stop>,
    results: mpsc::Receiver<Result<Sample>>,
}

impl Drop for Worker {
    /// The thread ends after its current sample; nothing waits for it here.
    fn drop(&mut self) {
        self.stop.stop();
    }
}

fn spawn(host: Host) -> Option<Worker> {
    let stop = Arc::new(Stop::default());
    let (sender, results) = mpsc::sync_channel(4);
    let shared = stop.clone();
    let spawned = thread::Builder::new()
        .name("herdr-system-load".into())
        .spawn(move || run(&host, &shared, &sender));
    match spawned {
        Ok(_) => Some(Worker { stop, results }),
        Err(error) => {
            tracing::warn!(category = "system-load", %error, "could not start a CPU and memory worker");
            None
        }
    }
}

fn run(host: &Host, stop: &Stop, results: &mpsc::SyncSender<Result<Sample>>) {
    let mut source: Option<Source> = None;
    loop {
        let opened = match source.take() {
            Some(source) => Ok(source),
            None => Source::open(host),
        };
        let result = opened.and_then(|mut opened| {
            let sample = opened.sample();
            // A failed remote step leaves the shell unusable; reconnect.
            if sample.is_ok() || matches!(opened, Source::Local { .. }) {
                source = Some(opened);
            }
            sample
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

/// One host's samples: the latest, and recent CPU usage for a sparkline.
#[derive(Clone, Default)]
pub(crate) struct Reading {
    latest: Option<Sample>,
    /// Recent CPU usage, oldest first.
    history: VecDeque<f32>,
    /// Why the latest sample failed; the last good one stays shown.
    error: Option<String>,
}

impl Reading {
    pub fn latest(&self) -> Option<&Sample> {
        self.latest.as_ref()
    }

    pub fn history(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.history.iter().copied()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn apply(&mut self, result: Result<Sample>) {
        match result {
            Ok(sample) => {
                if let Some(cpu) = sample.cpu {
                    if self.history.len() == HISTORY {
                        self.history.pop_front();
                    }
                    self.history.push_back(cpu);
                }
                self.latest = Some(sample);
                self.error = None;
            }
            Err(error) => {
                // The display boundary: the cause says what went wrong remotely.
                let mut text = error.to_string();
                let mut source = std::error::Error::source(&error);
                while let Some(cause) = source {
                    text.push(' ');
                    text.push_str(&cause.to_string());
                    source = cause.source();
                }
                self.error = Some(text);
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
                        Arc::make_mut(&mut monitor.reading).apply(result);
                        monitor.revision += 1;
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

/// One window's view of the app-shared host load monitors, keyed by host.
pub(crate) struct SystemLoad {
    hub: Rc<RefCell<Hub>>,
    watcher: u64,
    shown: HashMap<Host, (u64, Arc<Reading>)>,
}

impl Default for SystemLoad {
    fn default() -> Self {
        Self::from_hub(Rc::new(RefCell::new(Hub::default())))
    }
}

impl Drop for SystemLoad {
    fn drop(&mut self) {
        self.release();
    }
}

impl SystemLoad {
    fn from_hub(hub: Rc<RefCell<Hub>>) -> Self {
        let watcher = hub.borrow_mut().allocate_watcher();
        Self {
            hub,
            watcher,
            shown: HashMap::new(),
        }
    }

    /// A window's handle to the host load workers shared across all windows.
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

    pub fn get(&self, host: &Host) -> Option<&Reading> {
        self.shown.get(host).map(|(_, reading)| reading.as_ref())
    }

    /// Samples exactly `hosts` (at most [`HOST_LIMIT`]): shares one worker per
    /// host across windows, stops workers once no window watches them, and
    /// takes finished samples. Returns whether anything this window shows changed.
    pub fn poll(&mut self, hosts: impl IntoIterator<Item = Host>) -> bool {
        let mut wanted: Vec<Host> = Vec::new();
        for host in hosts {
            if wanted.len() == HOST_LIMIT {
                break;
            }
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
        let before = self.shown.len();
        self.shown.retain(|host, _| wanted.contains(host));
        let mut changed = self.shown.len() != before;
        for host in wanted {
            if let Some(monitor) = hub.monitors.get(&host) {
                let seen = self.shown.get(&host).map(|(rev, _)| *rev);
                if seen != Some(monitor.revision) {
                    if seen.is_some() || monitor.revision > 0 {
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

#[cfg(test)]
impl SystemLoad {
    /// Shows `host` at a fixed load with no worker sampling it.
    pub(crate) fn hold(&mut self, host: Host, cpu: f32, memory: f32) {
        let mut reading = Reading::default();
        reading.apply(Ok(Sample {
            cpu: Some(cpu),
            memory: Some(Memory {
                used: (memory * 1024.) as u64,
                total: 100 * 1024,
            }),
            cores: None,
            load: None,
        }));
        let reading = Arc::new(reading);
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
}
