//! TCP ports each workspace's processes listen on, for the sidebar and the
//! status bar, where clicking one opens it in a browser tab.
//!
//! Every host has its own worker thread scanning it every few seconds through
//! one long-lived `sh`: a local one for this machine, the host's own over SSH
//! for a remote one. The UI thread only starts and stops workers and takes
//! their answers on later ticks, so a slow `lsof` or an unreachable host never
//! blocks rendering or delays another host.

mod render;
mod scan;
mod tunnel;

#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    monitor_shell::{MonitorKind, MonitorShell},
    system_load::Stop,
    usage::{Host, Shell},
};
use herdr_client::ConnectTarget;
pub(crate) use render::menu;
pub(crate) use scan::{Link, Origin, Port, Ports, parse};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
#[cfg(test)]
pub(crate) use tunnel::Key as TunnelKey;
pub(crate) use tunnel::Tunnels;

/// Ports open and close at human pace; `lsof` is not free on a busy machine.
const INTERVAL: Duration = Duration::from_secs(5);
/// A host that could not be scanned is tried again after this long.
const RETRY: Duration = Duration::from_secs(30);
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
/// Hosts are few; an unbounded endpoint list still cannot start more workers.
const HOST_LIMIT: usize = 16;

/// The daemon an endpoint shows. A port is listed under one of its
/// workspaces only when the port's pane belongs to this daemon, so two
/// sessions on one machine never claim each other's servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Daemon {
    host: Host,
    identity: Option<Identity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Identity {
    /// This machine's daemon, by the client socket the endpoint dials.
    Client(PathBuf),
    /// A remote daemon, by its session name; its paths are the remote's own.
    Session(String),
}

impl From<&ConnectTarget> for Daemon {
    fn from(target: &ConnectTarget) -> Self {
        let identity = match target {
            ConnectTarget::Ssh { session, .. } => Some(Identity::Session(session.clone())),
            local => local.socket_path().ok().map(Identity::Client),
        };
        Self {
            host: Host::from(target),
            identity,
        }
    }
}

impl Daemon {
    pub(crate) fn host(&self) -> &Host {
        &self.host
    }

    /// Whether a pane whose `HERDR_SOCKET_PATH` was `socket` is this daemon's.
    /// A pane that did not say, from an older Herdr, is given the benefit of
    /// the doubt, as is a daemon whose socket cannot be named.
    pub(crate) fn owns(&self, socket: &str) -> bool {
        let (false, Some(identity)) = (socket.is_empty(), &self.identity) else {
            return true;
        };
        let api = Path::new(socket);
        match identity {
            Identity::Client(client) => client_socket(api).as_deref() == Some(client.as_path()),
            Identity::Session(name) => session_name(api) == Some(name.as_str()),
        }
    }
}

/// The client socket a daemon serves beside its API socket, `herdr.sock`
/// beside `herdr-client.sock`, as herdr-client's discovery derives it.
fn client_socket(api: &Path) -> Option<PathBuf> {
    let stem = api.file_stem()?.to_str()?;
    Some(api.parent()?.join(format!("{stem}-client.sock")))
}

/// `…/sessions/<name>/herdr.sock` belongs to session `name`; the socket in
/// the configuration root belongs to `default`.
fn session_name(api: &Path) -> Option<&str> {
    let directory = api.parent()?;
    if directory.parent()?.file_name()? == "sessions" {
        directory.file_name()?.to_str()
    } else {
        Some("default")
    }
}

/// The shell a host is scanned through, here and by the process scanners.
pub(crate) fn open(host: &Host, kind: MonitorKind) -> Result<MonitorShell> {
    match host {
        Host::Local => local_shell().map(MonitorShell::local),
        Host::Ssh(target) => MonitorShell::remote(target, kind),
    }
}

#[cfg(unix)]
fn local_shell() -> Result<Shell> {
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-s")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    Shell::start(command)
}

/// Windows has neither `ss` nor `lsof`, and its own tools are not wired up.
#[cfg(windows)]
fn local_shell() -> Result<Shell> {
    Err(Error::ListeningPortsUnsupported)
}

/// Where a browser finds `host`. Resolving an SSH alias reads configuration
/// only, but runs `ssh -G`, so it happens on the worker, once per worker.
fn origin(host: &Host) -> Origin {
    let resolved = match host {
        Host::Local => None,
        Host::Ssh(target) => herdr_client::resolve_destination(target)
            .inspect_err(|error| {
                tracing::debug!(category = "listening-ports", %error, "could not resolve an SSH host name");
            })
            .ok()
            .map(|destination| destination.host),
    };
    Origin::new(host, resolved.as_deref())
}

/// One scan of a host, with where its ports open.
#[derive(Debug, PartialEq)]
struct Scan {
    ports: Ports,
    origin: Origin,
}

fn scan(shell: &mut MonitorShell) -> Result<Ports> {
    let output = shell.run(scan::COMMAND, STEP_TIMEOUT).map_err(failed)?;
    parse(&output.stdout)
}

fn failed(error: Error) -> Error {
    Error::ListeningPorts(Box::new(error))
}

struct Worker {
    stop: Arc<Stop>,
    results: mpsc::Receiver<Result<Scan>>,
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
        .name("herdr-listening-ports".into())
        .spawn(move || run(&host, &shared, &sender));
    match spawned {
        Ok(_) => Some(Worker { stop, results }),
        Err(error) => {
            tracing::warn!(category = "listening-ports", %error, "could not start a port scanner");
            None
        }
    }
}

fn run(host: &Host, stop: &Stop, results: &mpsc::SyncSender<Result<Scan>>) {
    let origin = origin(host);
    let mut shell: Option<MonitorShell> = None;
    loop {
        let opened = match shell.take() {
            Some(shell) => Ok(shell),
            None => open(host, MonitorKind::ListeningPorts).map_err(failed),
        };
        let result = opened.and_then(|mut opened| {
            let ports = scan(&mut opened);
            // A failed step leaves the shell unusable; a missing tool does not.
            if !matches!(ports, Err(Error::ListeningPorts(_))) {
                shell = Some(opened);
            }
            ports.map(|ports| Scan {
                ports,
                origin: origin.clone(),
            })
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
    ports: Ports,
    origin: Origin,
    /// Why the latest scan failed, as last logged; the last good ports stay
    /// shown.
    error: Option<String>,
}

impl Reading {
    /// Whether anything shown changed.
    fn apply(&mut self, result: Result<Scan>) -> bool {
        match result {
            Ok(Scan { ports, origin }) => {
                self.error = None;
                if ports == self.ports && origin == self.origin {
                    return false;
                }
                self.ports = ports;
                self.origin = origin;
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
                    tracing::warn!(category = "listening-ports", error = %text, "could not scan listening ports");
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
                        if let Ok(ref scan) = result
                            && monitor.reading.error.is_none()
                            && monitor.reading.ports == scan.ports
                            && monitor.reading.origin == scan.origin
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

/// One workspace's ports and where a browser finds them.
#[derive(Clone, Copy)]
pub(crate) struct Listed<'a> {
    pub ports: &'a [Port],
    pub origin: &'a Origin,
}

/// One window's view of the app-shared listening-port scanners, keyed by host.
pub(crate) struct ListeningPorts {
    hub: Rc<RefCell<Hub>>,
    watcher: u64,
    shown: HashMap<Host, (u64, Arc<Reading>)>,
}

impl Default for ListeningPorts {
    fn default() -> Self {
        Self::from_hub(Rc::new(RefCell::new(Hub::default())))
    }
}

impl Drop for ListeningPorts {
    fn drop(&mut self) {
        self.release();
    }
}

impl ListeningPorts {
    fn from_hub(hub: Rc<RefCell<Hub>>) -> Self {
        let watcher = hub.borrow_mut().allocate_watcher();
        Self {
            hub,
            watcher,
            shown: HashMap::new(),
        }
    }

    /// A window's handle to the port scanners shared across all windows.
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

    /// The ports `workspace` of `daemon` listens on, lowest first, and where
    /// they open; None while it listens on none.
    pub fn get(&self, daemon: &Daemon, workspace: &str) -> Option<Listed<'_>> {
        let (_, reading) = self.shown.get(&daemon.host)?;
        reading.ports.iter().find_map(|(owner, ports)| {
            (owner.workspace == workspace && daemon.owns(&owner.socket) && !ports.is_empty())
                .then_some(Listed {
                    ports,
                    origin: &reading.origin,
                })
        })
    }

    /// Whether any workspace on `host` still listens on `port`.
    pub fn listening(&self, host: &Host, port: u16) -> bool {
        self.shown.get(host).is_some_and(|(_, reading)| {
            reading
                .ports
                .values()
                .flatten()
                .any(|listed| listed.number == port)
        })
    }

    /// Shows `ports` for `host` as if a scan had found them, with no worker.
    #[cfg(test)]
    pub(crate) fn seed(&mut self, host: Host, ports: Ports) {
        let reading = Arc::new(Reading {
            origin: Origin::new(&host, None),
            ports,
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
            changed |= !keep && !reading.ports.is_empty();
            keep
        });
        for host in wanted {
            if let Some(monitor) = hub.monitors.get(&host) {
                let seen = self.shown.get(&host).map(|(rev, _)| *rev);
                if seen != Some(monitor.revision) {
                    if seen.is_some() || !monitor.reading.ports.is_empty() {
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
