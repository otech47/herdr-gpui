//! The model and reasoning effort each agent runs on, and the report pages
//! the agents on screen linked. One worker thread per daemon runs
//! `scripts/agent_models.py` on the agents' host through a long-lived `sh`,
//! as the port scanners do.

mod render;

#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    monitor_shell::{MonitorKind, MonitorShell},
    system_load::Stop,
    usage::Host,
};
use herdr_client::{ConnectTarget, shell_quote};
pub(crate) use render::tooltip;
use serde::Deserialize;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

const HELPER: &str = include_str!("../../../scripts/agent_models.py");
/// A switched model shows within this long; an unchanged transcript costs
/// the helper one `stat`.
const INTERVAL: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(30);
/// How soon a worker notices that other agents are on screen.
const GLANCE: Duration = Duration::from_millis(500);
/// Panes whose reports stay known after they leave the screen, so going
/// back to one shows its list at once.
const REPORT_PANES: usize = 64;
const STEP_TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const SHOW_DELAY: Duration = Duration::ZERO;
/// Daemons are few; an unbounded endpoint list still cannot start more workers.
const SOURCE_LIMIT: usize = 16;
/// Bytes of a refusal kept for the log.
const REFUSAL_LIMIT: usize = 120;

/// A daemon whose agents are read: the host they run on, and the session
/// its CLI names, none for the host's default.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Source {
    host: Host,
    session: Option<String>,
}

impl Source {
    /// None for a daemon the release CLI cannot be pointed at: one behind a
    /// custom socket, or a development installation's session.
    pub(crate) fn of(target: &ConnectTarget) -> Option<Self> {
        match target {
            ConnectTarget::Local => Some(Self {
                host: Host::Local,
                session: None,
            }),
            ConnectTarget::Session {
                name,
                development: false,
            } => Some(Self {
                host: Host::Local,
                session: Some(name.clone()),
            }),
            ConnectTarget::Ssh { target, session } => Some(Self {
                host: Host::Ssh(target.clone()),
                session: Some(session.clone()),
            }),
            ConnectTarget::Session { .. } | ConnectTarget::Socket(_) => None,
        }
    }

    fn cli(&self) -> Vec<&str> {
        let mut cli = vec!["herdr"];
        if let Some(session) = &self.session {
            cli.extend(["--session", session]);
        }
        cli
    }
}

/// What one agent runs on, as people say it: `Opus 5.5` and `xhigh`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) model: String,
    /// Empty when the transcript names none.
    #[serde(default)]
    pub(crate) effort: String,
}

/// A page an agent linked in what it wrote to its user.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) url: String,
    /// The page's own title; empty when its file is not on the agent's host.
    #[serde(default)]
    pub(crate) title: String,
    /// When the agent last linked it, in Unix seconds; 0 when unknown.
    #[serde(default)]
    pub(crate) at: u64,
}

type Panes = HashMap<String, Model>;
type Reports = HashMap<String, Vec<Report>>;
/// The panes on screen, whose agents' reports a worker reads.
type Viewed = Arc<Mutex<Vec<String>>>;

#[derive(Deserialize)]
struct Answer {
    panes: Panes,
    /// Newest first, for the panes asked about that hold an agent.
    #[serde(default)]
    reports: Reports,
    /// What the helper learned about each transcript, handed back next time.
    known: serde_json::Value,
}

/// One answer, with the panes whose reports it was asked for.
struct Pass {
    panes: Panes,
    asked: Vec<String>,
    reports: Reports,
}

fn ask(
    shell: &mut MonitorShell,
    source: &Source,
    known: &serde_json::Value,
    reports: &[String],
) -> Result<Answer> {
    let request = serde_json::json!({ "herdr": source.cli(), "known": known, "reports": reports });
    let step = format!(
        "python3 -c {} {}",
        shell_quote(HELPER),
        shell_quote(&request.to_string())
    );
    let output = shell.run(&step, STEP_TIMEOUT).map_err(failed)?;
    if !output.success {
        let text = output.stdout.trim();
        let end = text.floor_char_boundary(REFUSAL_LIMIT);
        return Err(Error::AgentModelsRefused(text[..end].to_owned()));
    }
    serde_json::from_str(&output.stdout).map_err(Error::AgentModelsAnswer)
}

fn failed(error: Error) -> Error {
    Error::AgentModels(Box::new(error))
}

struct Worker {
    stop: Arc<Stop>,
    results: mpsc::Receiver<Result<Pass>>,
}

impl Drop for Worker {
    /// The thread ends after its current pass; nothing waits for it here.
    fn drop(&mut self) {
        self.stop.stop();
    }
}

fn spawn(source: Source, viewed: Viewed) -> Option<Worker> {
    let stop = Arc::new(Stop::default());
    let (sender, results) = mpsc::sync_channel(2);
    let shared = stop.clone();
    let spawned = thread::Builder::new()
        .name("herdr-agent-models".into())
        .spawn(move || run(&source, &shared, &viewed, &sender));
    match spawned {
        Ok(_) => Some(Worker { stop, results }),
        Err(error) => {
            tracing::warn!(category = "agent-models", %error, "could not start an agent model reader");
            None
        }
    }
}

fn run(
    source: &Source,
    stop: &Stop,
    viewed: &Mutex<Vec<String>>,
    results: &mpsc::SyncSender<Result<Pass>>,
) {
    let on_screen = || {
        viewed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    };
    let mut shell: Option<MonitorShell> = None;
    let mut known = serde_json::Value::Null;
    loop {
        let asked = on_screen();
        let opened = match shell.take() {
            Some(shell) => Ok(shell),
            None => {
                crate::listening_ports::open(&source.host, MonitorKind::AgentModels).map_err(failed)
            }
        };
        let result = opened.and_then(|mut opened| {
            let answer = ask(&mut opened, source, &known, &asked);
            // A failed step leaves the shell unusable; a refusal does not.
            if !matches!(answer, Err(Error::AgentModels(_))) {
                shell = Some(opened);
            }
            answer
        });
        let result = result.map(|answer| {
            known = answer.known;
            Pass {
                panes: answer.panes,
                asked: asked.clone(),
                reports: answer.reports,
            }
        });
        let due = Instant::now() + if result.is_ok() { INTERVAL } else { RETRY };
        match results.try_send(result) {
            // The UI is behind; it will take the next one.
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => return,
        }
        // A tab that just came on screen is read without waiting out the interval.
        loop {
            let now = Instant::now();
            if !stop.wait(due.min(now + GLANCE)) {
                return;
            }
            if Instant::now() >= due || on_screen().iter().any(|pane| !asked.contains(pane)) {
                break;
            }
        }
    }
}

#[derive(Clone, Default)]
struct Reading {
    panes: Panes,
    reports: Reports,
    /// Why the latest pass failed, as last logged; the last good answer
    /// stays shown.
    error: Option<String>,
}

impl Reading {
    fn unchanged(&self, pass: &Pass) -> bool {
        self.error.is_none()
            && self.panes == pass.panes
            && self.reports.len() <= REPORT_PANES
            && pass.asked.iter().all(|pane| {
                let found = pass.reports.get(pane).filter(|found| !found.is_empty());
                self.reports.get(pane) == found
            })
    }

    /// Whether anything shown changed.
    fn apply(&mut self, result: Result<Pass>) -> bool {
        match result {
            Ok(mut pass) => {
                self.error = None;
                let mut changed = pass.panes != self.panes;
                self.panes = pass.panes;
                for pane in &pass.asked {
                    let found = pass.reports.remove(pane).filter(|found| !found.is_empty());
                    if self.reports.get(pane) != found.as_ref() {
                        changed = true;
                        match found {
                            Some(found) => self.reports.insert(pane.clone(), found),
                            None => self.reports.remove(pane),
                        };
                    }
                }
                if self.reports.len() > REPORT_PANES {
                    self.reports.retain(|pane, _| pass.asked.contains(pane));
                }
                changed
            }
            Err(error) => {
                let mut text = error.to_string();
                let mut source = std::error::Error::source(&error);
                while let Some(cause) = source {
                    text.push(' ');
                    text.push_str(&cause.to_string());
                    source = cause.source();
                }
                if self.error.as_deref() != Some(text.as_str()) {
                    tracing::warn!(category = "agent-models", error = %text, "could not read agent models");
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
    viewed: Viewed,
    reading: Arc<Reading>,
    revision: u64,
}

type Spawner = Box<dyn Fn(Source, Viewed) -> Option<Worker>>;

struct Hub {
    next_watcher: u64,
    interests: BTreeMap<u64, Vec<Source>>,
    /// The daemon and on-screen panes each open window currently displays.
    viewed: BTreeMap<u64, (Source, Vec<String>)>,
    monitors: HashMap<Source, Monitor>,
    spawner: Spawner,
}

impl Default for Hub {
    fn default() -> Self {
        Self::with_spawner(spawn)
    }
}

impl Hub {
    fn with_spawner(spawner: impl Fn(Source, Viewed) -> Option<Worker> + 'static) -> Self {
        Self {
            next_watcher: 0,
            interests: BTreeMap::new(),
            viewed: BTreeMap::new(),
            monitors: HashMap::new(),
            spawner: Box::new(spawner),
        }
    }

    fn allocate_watcher(&mut self) -> u64 {
        self.next_watcher += 1;
        self.next_watcher
    }

    fn union_viewed(&self, source: &Source) -> Vec<String> {
        let mut panes = Vec::new();
        for (watched_source, window_panes) in self.viewed.values() {
            if watched_source == source {
                for pane in window_panes {
                    if !panes.contains(pane) {
                        panes.push(pane.clone());
                    }
                }
            }
        }
        panes
    }

    fn sync_all_viewed(&self) {
        for (source, monitor) in &self.monitors {
            let panes = self.union_viewed(source);
            let mut current = monitor
                .viewed
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *current != panes {
                *current = panes;
            }
        }
    }

    fn reconcile_workers(&mut self) {
        let mut wanted: Vec<Source> = Vec::new();
        for sources in self.interests.values() {
            for source in sources {
                if wanted.len() == SOURCE_LIMIT {
                    break;
                }
                if !wanted.contains(source) {
                    wanted.push(source.clone());
                }
            }
            if wanted.len() == SOURCE_LIMIT {
                break;
            }
        }
        self.monitors.retain(|source, _| wanted.contains(source));
        for source in wanted {
            if !self.monitors.contains_key(&source) {
                let viewed = Arc::new(Mutex::new(self.union_viewed(&source)));
                let worker = (self.spawner)(source.clone(), viewed.clone());
                self.monitors.insert(
                    source,
                    Monitor {
                        worker,
                        viewed,
                        reading: Arc::new(Reading::default()),
                        revision: 0,
                    },
                );
            }
        }
    }

    fn drain_workers(&mut self) {
        for monitor in self.monitors.values_mut() {
            while let Some(worker) = &monitor.worker {
                match worker.results.try_recv() {
                    Ok(result) => {
                        if let Ok(ref pass) = result
                            && monitor.reading.unchanged(pass)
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

/// One window's view of the app-shared agent model readers, keyed by daemon.
pub(crate) struct AgentModels {
    hub: Rc<RefCell<Hub>>,
    watcher: u64,
    shown: HashMap<Source, (u64, Arc<Reading>)>,
}

impl Default for AgentModels {
    fn default() -> Self {
        Self::from_hub(Rc::new(RefCell::new(Hub::default())))
    }
}

impl Drop for AgentModels {
    fn drop(&mut self) {
        self.release();
    }
}

impl AgentModels {
    fn from_hub(hub: Rc<RefCell<Hub>>) -> Self {
        let watcher = hub.borrow_mut().allocate_watcher();
        Self {
            hub,
            watcher,
            shown: HashMap::new(),
        }
    }

    /// A window's handle to the agent model readers shared across all windows.
    pub fn shared(cx: &mut gpui::App) -> Self {
        Self::from_hub(cx.default_global::<Shared>().0.clone())
    }

    /// Drops this window's watched daemons and on-screen panes; workers with
    /// no remaining watchers stop immediately.
    pub(crate) fn release(&mut self) {
        self.shown.clear();
        if let Ok(mut hub) = self.hub.try_borrow_mut() {
            let dropped_interest = hub.interests.remove(&self.watcher).is_some();
            let dropped_viewed = hub.viewed.remove(&self.watcher).is_some();
            if dropped_interest {
                hub.reconcile_workers();
            }
            if dropped_viewed {
                hub.sync_all_viewed();
            }
        }
    }

    /// What the agent in `pane` of the daemon behind `target` runs on; None
    /// before the first answer or when its transcript names no model.
    pub fn get(&self, target: &ConnectTarget, pane: &str) -> Option<&Model> {
        let source = Source::of(target)?;
        self.shown.get(&source)?.1.panes.get(pane)
    }

    /// The pages the agent in `pane` of the daemon behind `target` linked,
    /// newest first; empty until the pane has been on screen.
    pub fn reports(&self, target: &ConnectTarget, pane: &str) -> &[Report] {
        Source::of(target)
            .and_then(|source| self.shown.get(&source)?.1.reports.get(pane))
            .map_or(&[], Vec::as_slice)
    }

    /// Records the on-screen panes this window shows on `target`. Each shared
    /// daemon worker reads the union of every open window's on-screen panes.
    pub fn view(&mut self, target: &ConnectTarget, panes: &[String]) {
        let desired = Source::of(target)
            .filter(|_| !panes.is_empty())
            .map(|source| (source, panes.to_vec()));
        let mut hub = self.hub.borrow_mut();
        if hub.viewed.get(&self.watcher) == desired.as_ref() {
            return;
        }
        match desired {
            Some(entry) => {
                hub.viewed.insert(self.watcher, entry);
            }
            None => {
                hub.viewed.remove(&self.watcher);
            }
        }
        hub.sync_all_viewed();
    }

    /// Reads exactly `sources` (at most [`SOURCE_LIMIT`]): shares one worker
    /// per daemon across windows, stops workers once no window watches them,
    /// and takes finished answers. Returns whether anything this window shows changed.
    pub fn poll(&mut self, sources: impl IntoIterator<Item = Source>) -> bool {
        let mut wanted: Vec<Source> = Vec::new();
        for source in sources {
            if wanted.len() == SOURCE_LIMIT {
                break;
            }
            if !wanted.contains(&source) {
                wanted.push(source);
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
        self.shown.retain(|source, (_, reading)| {
            let keep = wanted.contains(source);
            let shown = !reading.panes.is_empty() || !reading.reports.is_empty();
            changed |= shown && !keep;
            keep
        });
        for source in wanted {
            if let Some(monitor) = hub.monitors.get(&source) {
                let seen = self.shown.get(&source).map(|(rev, _)| *rev);
                if seen != Some(monitor.revision) {
                    let has_data =
                        !monitor.reading.panes.is_empty() || !monitor.reading.reports.is_empty();
                    if seen.is_some() || has_data {
                        changed = true;
                    }
                    self.shown
                        .insert(source, (monitor.revision, monitor.reading.clone()));
                }
            }
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn seed(&mut self, source: Source, panes: Panes, reports: Reports) {
        let reading = Arc::new(Reading {
            panes,
            reports,
            error: None,
        });
        let mut hub = self.hub.borrow_mut();
        let revision = hub
            .monitors
            .get(&source)
            .map_or(1, |monitor| monitor.revision + 1);
        let viewed = Arc::new(Mutex::new(hub.union_viewed(&source)));
        hub.monitors.insert(
            source.clone(),
            Monitor {
                worker: None,
                viewed,
                reading: reading.clone(),
                revision,
            },
        );
        drop(hub);
        self.shown.insert(source, (revision, reading));
    }

    /// The panes whose reports are read on the daemon behind `target`.
    #[cfg(test)]
    pub(crate) fn viewed(&self, target: &ConnectTarget) -> Option<Vec<String>> {
        let hub = self.hub.borrow();
        let monitor = hub.monitors.get(&Source::of(target)?)?;
        let viewed = monitor.viewed.lock().ok()?;
        Some(viewed.clone())
    }
}
