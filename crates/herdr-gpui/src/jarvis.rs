//! The user's requests to Jarvis, each with the tabs that carry its work.
//!
//! One worker thread reads the Jarvis server's list for all windows. The UI
//! thread never waits on it.

pub(crate) mod panel;
#[cfg(test)]
pub(crate) mod tests;

use crate::{Error, Result};
use herdr_board::usage::{Window, used_up};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io::Read as _,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

const INTERVAL: Duration = Duration::from_secs(5);
/// The pace while no window shows the panel.
const HIDDEN_INTERVAL: Duration = Duration::from_secs(20);
/// A server that did not answer is asked again after this long.
const RETRY: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(4);
/// Two weeks of requests take well under a tenth of this.
const LIMIT: u64 = 4 * 1024 * 1024;
/// An answer left unread this long no longer calls for the user.
const OLD: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// Where a request stands, in the order Jarvis lists them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(from = "String")]
pub(crate) enum Group {
    NeedsYou,
    Unread,
    Running,
    Done,
}

impl From<String> for Group {
    /// A group a newer server adds asks nothing of the user, so it reads as done.
    fn from(name: String) -> Self {
        match name.as_str() {
            "needs_you" => Self::NeedsYou,
            "unread" => Self::Unread,
            "running" => Self::Running,
            _ => Self::Done,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Request {
    pub(crate) id: String,
    pub(crate) group: Group,
    #[serde(default)]
    updated: f64,
    /// A session of its waits on an answer.
    #[serde(default, deserialize_with = "present")]
    waiting: bool,
    /// The open tabs that carry its work.
    #[serde(default)]
    sessions: Vec<Tab>,
}

fn present<'de, D: serde::Deserializer<'de>>(value: D) -> std::result::Result<bool, D::Error> {
    Ok(Option::<serde::de::IgnoredAny>::deserialize(value)?.is_some())
}

/// A tab as its own daemon names it, on the device Jarvis calls `host`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Tab {
    host: String,
    tab_id: String,
}

/// One device under the names Jarvis, Herdr and the device itself use.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Device {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) machine: String,
}

/// What an agent's plan has left on the device Jarvis calls `host`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Plan {
    host: String,
    agent: String,
    windows: Vec<Window>,
}

/// The project and task Jarvis files an open tab's work under.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Filed {
    host: String,
    tab_id: String,
    pane_id: String,
    pub(crate) project: String,
    /// Empty until Jarvis names the task.
    pub(crate) task: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct List {
    pub(crate) requests: Vec<Request>,
    #[serde(default)]
    pub(crate) devices: Vec<Device>,
    /// Only the tabs Jarvis has filed. An older server sends none.
    #[serde(default)]
    tabs: Vec<Filed>,
    /// The numbers behind the limited marks of the phone's tabs.
    #[serde(default)]
    usage: Vec<Plan>,
    /// The address that answered.
    #[serde(skip)]
    pub(crate) base: Option<Url>,
    /// What this machine calls itself, which tells its own tabs from others'.
    #[serde(skip)]
    pub(crate) machine: Option<String>,
}

impl List {
    /// The request a tab works on. One tab can carry several over its life:
    /// what needs the user wins, then the latest.
    pub(crate) fn of_tab(&self, host: &str, tab: &str) -> Option<&Request> {
        self.requests
            .iter()
            .filter(|request| {
                request
                    .sessions
                    .iter()
                    .any(|carried| carried.host == host && carried.tab_id == tab)
            })
            .min_by(|a, b| a.group.cmp(&b.group).then(b.updated.total_cmp(&a.updated)))
    }

    /// Where a tab is filed. A split tab can hold the work of several
    /// projects, and the one of `pane` wins.
    pub(crate) fn filed(&self, host: &str, tab: &str, pane: Option<&str>) -> Option<&Filed> {
        let on_host = || self.tabs.iter().filter(|filed| filed.host == host);
        on_host()
            .find(|filed| Some(filed.pane_id.as_str()) == pane)
            .or_else(|| on_host().find(|filed| filed.tab_id == tab))
    }

    /// Whether `agent`'s plan on `host` is used up. None when Jarvis has no
    /// numbers for it.
    pub(crate) fn used_up(&self, host: &str, agent: &str) -> Option<bool> {
        let mut plans = self
            .usage
            .iter()
            .filter(|plan| plan.host == host && plan.agent == agent)
            .peekable();
        plans.peek()?;
        Some(plans.any(|plan| used_up(&plan.windows, SystemTime::now())))
    }

    /// Whether something calls for the user, and how: a question or an
    /// unread answer, unless it has waited for days.
    pub(crate) fn calls(&self, now: SystemTime) -> Option<Group> {
        let now = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let since = now.saturating_sub(OLD).as_secs_f64();
        self.requests
            .iter()
            .filter(|request| matches!(request.group, Group::NeedsYou | Group::Unread))
            .filter(|request| request.waiting || request.updated > since)
            .map(|request| request.group)
            .min()
    }
}

struct Server {
    agent: ureq::Agent,
    urls: Vec<Url>,
    /// The address that answered last, asked first next time.
    current: usize,
}

impl Server {
    fn new(urls: Vec<Url>) -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .max_redirects(0)
                .build()
                .into(),
            urls,
            current: 0,
        }
    }

    fn list(&mut self) -> Result<List> {
        let list = self.get("/v1/requests")?;
        Ok(List {
            base: Some(self.urls[self.current].clone()),
            ..list
        })
    }

    /// The answer of the first address that serves `path`. A standby server
    /// refuses the request, which moves on to the next address.
    fn get<T: DeserializeOwned>(&mut self, path: &str) -> Result<T> {
        let mut refusal = Error::JarvisUnset;
        for offset in 0..self.urls.len() {
            let index = (self.current + offset) % self.urls.len();
            match self.read(&self.urls[index], path) {
                Ok(answer) => {
                    self.current = index;
                    return Ok(answer);
                }
                Err(error) => refusal = error,
            }
        }
        Err(refusal)
    }

    fn read<T: DeserializeOwned>(&self, base: &Url, path: &str) -> Result<T> {
        let url = base.join(path).map_err(Error::JarvisPath)?;
        let mut response = self
            .agent
            .get(url.as_str())
            .header("X-Jarvis-Client", "herdr")
            .call()
            .map_err(network)?;
        let mut body = String::new();
        response
            .body_mut()
            .as_reader()
            .take(LIMIT)
            .read_to_string(&mut body)
            .map_err(|source| network(ureq::Error::Io(source)))?;
        serde_json::from_str(&body).map_err(Error::JarvisAnswer)
    }
}

/// One answer from the first of `urls` that serves `path`, read on the
/// caller's thread.
pub(crate) fn get<T: DeserializeOwned>(urls: Vec<Url>, path: &str) -> Result<T> {
    Server::new(urls).get(path)
}

fn network(error: ureq::Error) -> Error {
    Error::JarvisNetwork(Box::new(error))
}

/// The name this machine gives itself on the network, as `studio` in
/// `studio.local`. A Mac keeps it apart from its host name, which a router can
/// replace.
fn machine() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Ok(output) = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "LocalHostName"])
        .output()
        && output.status.success()
        && let Ok(name) = String::from_utf8(output.stdout)
        && !name.trim().is_empty()
    {
        return Some(name.trim().to_owned());
    }
    let name = sysinfo::System::host_name()?;
    Some(name.split('.').next()?.to_owned())
}

/// Dropping it ends the thread, which waits on `paces` between reads.
struct Worker {
    /// How long to wait between reads from now on.
    paces: mpsc::Sender<Duration>,
    results: mpsc::Receiver<Result<List>>,
}

fn spawn(urls: Vec<Url>, pace: Duration) -> Option<Worker> {
    let (paces, received) = mpsc::channel();
    let (sender, results) = mpsc::sync_channel(4);
    let spawned = thread::Builder::new()
        .name("herdr-jarvis".into())
        .spawn(move || run(Server::new(urls), pace, &received, &sender));
    match spawned {
        Ok(_) => Some(Worker { paces, results }),
        Err(error) => {
            tracing::warn!(category = "jarvis", %error, "could not start the Jarvis reader");
            None
        }
    }
}

fn run(
    mut server: Server,
    mut pace: Duration,
    paces: &mpsc::Receiver<Duration>,
    results: &mpsc::SyncSender<Result<List>>,
) {
    let machine = machine();
    loop {
        let result = server.list().map(|list| List {
            machine: machine.clone(),
            ..list
        });
        let read = Instant::now();
        let failed = result.is_err();
        match results.try_send(result) {
            // The UI is behind; it will take the next one.
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => return,
        }
        loop {
            let due = read + if failed { pace.max(RETRY) } else { pace };
            match paces.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(new) => pace = new,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// The last list read, which stays shown while the server does not answer.
#[derive(Clone, Default)]
pub(crate) struct Reading {
    pub(crate) list: Option<List>,
    pub(crate) failed: bool,
}

impl Reading {
    /// Whether anything shown changed.
    fn apply(&mut self, result: Result<List>) -> bool {
        match result {
            Ok(list) => {
                let changed = self.failed || self.list.as_ref() != Some(&list);
                self.failed = false;
                self.list = Some(list);
                changed
            }
            Err(error) => {
                if !self.failed {
                    tracing::warn!(category = "jarvis", %error, "could not read the Jarvis requests");
                }
                !std::mem::replace(&mut self.failed, true)
            }
        }
    }
}

type Spawner = Box<dyn Fn(Vec<Url>, Duration) -> Option<Worker>>;

struct Hub {
    next_watcher: u64,
    watchers: BTreeSet<u64>,
    /// The user's switch for the panel, one for every window. None until a
    /// window restores it or the user presses it.
    shown: Option<bool>,
    urls: Vec<Url>,
    pace: Duration,
    /// None while no window watches, or once the thread could not start.
    worker: Option<Worker>,
    reading: Arc<Reading>,
    revision: u64,
    spawner: Spawner,
}

impl Default for Hub {
    fn default() -> Self {
        Self::with_spawner(spawn)
    }
}

impl Hub {
    fn with_spawner(spawner: impl Fn(Vec<Url>, Duration) -> Option<Worker> + 'static) -> Self {
        Self {
            next_watcher: 0,
            watchers: BTreeSet::new(),
            shown: None,
            urls: Vec::new(),
            pace: HIDDEN_INTERVAL,
            worker: None,
            reading: Arc::default(),
            revision: 0,
            spawner: Box::new(spawner),
        }
    }

    fn watch(&mut self, watcher: u64, urls: &[Url]) {
        let started = !self.watchers.is_empty();
        self.watchers.insert(watcher);
        let pace = match self.shown {
            Some(true) => INTERVAL,
            _ => HIDDEN_INTERVAL,
        };
        if !started || self.urls != urls {
            self.urls = urls.to_vec();
            self.worker = (self.spawner)(self.urls.clone(), pace);
        } else if self.pace != pace
            && let Some(worker) = &self.worker
        {
            // A reader that ended has nothing left to pace.
            let _ = worker.paces.send(pace);
        }
        self.pace = pace;
    }

    fn leave(&mut self, watcher: u64) {
        if self.watchers.remove(&watcher) && self.watchers.is_empty() {
            self.worker = None;
        }
    }

    fn drain(&mut self) {
        while let Some(result) = self
            .worker
            .as_ref()
            .and_then(|worker| worker.results.try_recv().ok())
        {
            if Arc::make_mut(&mut self.reading).apply(result) {
                self.revision += 1;
            }
        }
    }
}

#[derive(Default)]
struct Shared(Rc<RefCell<Hub>>);

impl gpui::Global for Shared {}

/// One window's view of the app-shared Jarvis reader.
pub(crate) struct Jarvis {
    pub(crate) panel: panel::Panel,
    hub: Rc<RefCell<Hub>>,
    watcher: u64,
    reading: Option<(u64, Arc<Reading>)>,
}

impl Default for Jarvis {
    fn default() -> Self {
        Self::from_hub(Rc::new(RefCell::new(Hub::default())))
    }
}

impl Drop for Jarvis {
    fn drop(&mut self) {
        self.release();
    }
}

impl Jarvis {
    fn from_hub(hub: Rc<RefCell<Hub>>) -> Self {
        let watcher = {
            let mut hub = hub.borrow_mut();
            hub.next_watcher += 1;
            hub.next_watcher
        };
        Self {
            panel: panel::Panel::new(watcher > 1),
            hub,
            watcher,
            reading: None,
        }
    }

    /// A window's handle to the reader shared across all windows.
    pub(crate) fn shared(cx: &mut gpui::App) -> Self {
        Self::from_hub(cx.default_global::<Shared>().0.clone())
    }

    /// Drops this window's interest; the reader stops with the last window's.
    pub(crate) fn release(&mut self) {
        self.reading = None;
        if let Ok(mut hub) = self.hub.try_borrow_mut() {
            hub.leave(self.watcher);
        }
    }

    /// Whether the panel is on, in every window.
    pub(crate) fn shown(&self) -> bool {
        self.hub.borrow().shown == Some(true)
    }

    pub(crate) fn show(&mut self, shown: bool) {
        let mut hub = self.hub.borrow_mut();
        hub.shown = Some(shown);
        // Every other window draws the change on its next tick.
        hub.revision += 1;
    }

    /// Applies a saved switch, unless a window or the user already set it.
    pub(crate) fn restore(&mut self, shown: bool) {
        self.hub.borrow_mut().shown.get_or_insert(shown);
    }

    pub(crate) fn reading(&self) -> Option<&Reading> {
        self.reading.as_ref().map(|(_, reading)| reading.as_ref())
    }

    pub(crate) fn list(&self) -> Option<&List> {
        self.reading()?.list.as_ref()
    }

    /// Reads from `urls` and takes finished answers. Returns whether anything
    /// this window shows changed.
    pub(crate) fn poll(&mut self, urls: &[Url]) -> bool {
        if urls.is_empty() {
            let had = self.reading.is_some();
            self.release();
            return had;
        }
        let mut hub = self.hub.borrow_mut();
        hub.watch(self.watcher, urls);
        hub.drain();
        let revision = hub.revision;
        if self.reading.as_ref().map(|(seen, _)| *seen) == Some(revision) {
            return false;
        }
        self.reading = Some((revision, hub.reading.clone()));
        true
    }
}

#[cfg(any(test, feature = "integration-test"))]
impl Jarvis {
    /// Shows a fixed list with no reader behind it.
    pub(crate) fn hold(&mut self, list: List) {
        let mut hub = Hub::with_spawner(|_, _| None);
        hub.shown = Some(true);
        hub.reading = Arc::new(Reading {
            list: Some(list),
            failed: false,
        });
        self.hub = Rc::new(RefCell::new(hub));
        self.watcher = 0;
        self.reading = Some((0, self.hub.borrow().reading.clone()));
    }
}
