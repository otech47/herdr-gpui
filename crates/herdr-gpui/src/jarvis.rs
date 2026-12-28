//! The user's requests to Jarvis, each with the tabs that carry its work.
//!
//! While a window shows the sidebar's Jarvis section, one worker thread shared
//! by every window reads the list from the Jarvis server every few seconds.
//! The UI thread only starts and stops it and takes its answers on later
//! ticks, so a slow or unreachable server never blocks rendering.

#[cfg(test)]
mod tests;

use crate::{Error, Result};
use serde::Deserialize;
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io::Read as _,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use url::Url;

const INTERVAL: Duration = Duration::from_secs(5);
/// A server that did not answer is asked again after this long.
const RETRY: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(4);
/// Two weeks of requests take well under a tenth of this.
const LIMIT: u64 = 4 * 1024 * 1024;

/// Where a request stands, in the order Jarvis lists them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(from = "String")]
pub(crate) enum Group {
    NeedsYou,
    Unread,
    Running,
    Done,
}

impl Group {
    pub(crate) const ALL: [Self; 4] = [Self::NeedsYou, Self::Unread, Self::Running, Self::Done];

    /// The heading, in the words the phone app uses.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs you",
            Self::Unread => "new",
            Self::Running => "at work",
            Self::Done => "done",
        }
    }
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
    pub(crate) title: String,
    pub(crate) group: Group,
    /// What was last said or asked.
    #[serde(default)]
    pub(crate) line: String,
    #[serde(default)]
    pub(crate) unread: bool,
    #[serde(default)]
    updated: f64,
    #[serde(default, rename = "where")]
    pub(crate) place: Option<Place>,
    #[serde(default)]
    waiting: Option<Waiting>,
    /// The open tabs that carry its work, the latest one last.
    #[serde(default)]
    pub(crate) sessions: Vec<Tab>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Place {
    pub(crate) host: String,
    pub(crate) host_name: String,
    pub(crate) space: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Waiting {
    session: String,
}

/// A tab as its own daemon names it, on the device Jarvis calls `host`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Tab {
    session: String,
    pub(crate) host: String,
    pub(crate) workspace_id: String,
    pub(crate) tab_id: String,
}

/// One device under the names Jarvis, Herdr and the device itself use.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Device {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) machine: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct List {
    pub(crate) requests: Vec<Request>,
    #[serde(default)]
    pub(crate) devices: Vec<Device>,
    /// The address that answered.
    #[serde(skip)]
    pub(crate) base: Option<Url>,
    /// What this machine calls itself, which tells its own tabs from others'.
    #[serde(skip)]
    pub(crate) machine: Option<String>,
}

impl Request {
    /// Its tabs, the one to show first: where it waits for the user, then the
    /// latest.
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Tab> {
        let waiting = self.waiting.as_ref().map(|waiting| &waiting.session);
        let waits = move |tab: &&Tab| Some(&tab.session) == waiting;
        self.sessions
            .iter()
            .filter(waits)
            .chain(self.sessions.iter().rev().filter(move |tab| !waits(tab)))
    }
}

impl List {
    pub(crate) fn in_group(&self, group: Group) -> impl Iterator<Item = &Request> {
        self.requests
            .iter()
            .filter(move |request| request.group == group)
    }

    pub(crate) fn request(&self, id: &str) -> Option<&Request> {
        self.requests.iter().find(|request| request.id == id)
    }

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

    /// The page of one request, or of a new one.
    pub(crate) fn page(&self, id: Option<&str>) -> Option<Url> {
        let mut url = self.base.as_ref()?.join("/request/").ok()?;
        if let Some(id) = id {
            url.query_pairs_mut().append_pair("id", id);
        }
        Some(url)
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

    /// The list from the first address that serves it. A standby server
    /// refuses the request, which moves on to the next address.
    fn list(&mut self) -> Result<List> {
        let mut refusal = Error::JarvisUnset;
        for offset in 0..self.urls.len() {
            let index = (self.current + offset) % self.urls.len();
            match self.read(&self.urls[index]) {
                Ok(mut list) => {
                    self.current = index;
                    list.base = Some(self.urls[index].clone());
                    return Ok(list);
                }
                Err(error) => refusal = error,
            }
        }
        Err(refusal)
    }

    fn read(&self, base: &Url) -> Result<List> {
        let url = base.join("/v1/requests").map_err(Error::JarvisPath)?;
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

    fn seen(&self, id: &str) -> Result<()> {
        let mut url = self.urls[self.current].clone();
        url.path_segments_mut()
            .map_err(|()| Error::JarvisUnset)?
            .clear()
            .extend(["v1", "requests", id, "seen"]);
        self.agent
            .post(url.as_str())
            .header("Content-Type", "application/json")
            .header("X-Jarvis-Client", "herdr")
            .send("{}")
            .map_err(network)?;
        Ok(())
    }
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

/// The user read this request.
struct Seen(String);

/// Dropping it ends the thread, which waits on `orders` between reads.
struct Worker {
    orders: mpsc::Sender<Seen>,
    results: mpsc::Receiver<Result<List>>,
}

fn spawn(urls: Vec<Url>) -> Option<Worker> {
    let (orders, received) = mpsc::channel();
    let (sender, results) = mpsc::sync_channel(4);
    let spawned = thread::Builder::new()
        .name("herdr-jarvis".into())
        .spawn(move || run(Server::new(urls), &received, &sender));
    match spawned {
        Ok(_) => Some(Worker { orders, results }),
        Err(error) => {
            tracing::warn!(category = "jarvis", %error, "could not start the Jarvis reader");
            None
        }
    }
}

fn run(
    mut server: Server,
    orders: &mpsc::Receiver<Seen>,
    results: &mpsc::SyncSender<Result<List>>,
) {
    let machine = machine();
    loop {
        let result = server.list().map(|list| List {
            machine: machine.clone(),
            ..list
        });
        let due = Instant::now() + if result.is_ok() { INTERVAL } else { RETRY };
        match results.try_send(result) {
            // The UI is behind; it will take the next one.
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => return,
        }
        match orders.recv_timeout(due.saturating_duration_since(Instant::now())) {
            // Read again at once, so the list agrees with what was just read.
            Ok(Seen(id)) => {
                if let Err(error) = server.seen(&id) {
                    tracing::warn!(category = "jarvis", %error, "could not mark a request read");
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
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

    /// Shows a request as read before the server says so.
    fn see(&mut self, id: &str) {
        for request in self.list.iter_mut().flat_map(|list| &mut list.requests) {
            if request.id == id {
                request.unread = false;
                if request.group == Group::Unread {
                    request.group = Group::Done;
                }
            }
        }
    }
}

type Spawner = Box<dyn Fn(Vec<Url>) -> Option<Worker>>;

struct Hub {
    next_watcher: u64,
    watchers: BTreeSet<u64>,
    urls: Vec<Url>,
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
    fn with_spawner(spawner: impl Fn(Vec<Url>) -> Option<Worker> + 'static) -> Self {
        Self {
            next_watcher: 0,
            watchers: BTreeSet::new(),
            urls: Vec::new(),
            worker: None,
            reading: Arc::default(),
            revision: 0,
            spawner: Box::new(spawner),
        }
    }

    fn watch(&mut self, watcher: u64, urls: &[Url]) {
        let started = !self.watchers.is_empty();
        self.watchers.insert(watcher);
        if !started || self.urls != urls {
            self.urls = urls.to_vec();
            self.worker = (self.spawner)(self.urls.clone());
        }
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
    /// The user's switch for this whole view, off until they turn it on.
    pub(crate) shown: bool,
    /// Whether finished requests are listed under their heading.
    pub(crate) done_open: bool,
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
            shown: false,
            done_open: false,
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

    pub(crate) fn reading(&self) -> Option<&Reading> {
        self.reading.as_ref().map(|(_, reading)| reading.as_ref())
    }

    pub(crate) fn list(&self) -> Option<&List> {
        self.reading()?.list.as_ref()
    }

    /// Reads from `urls` while this window shows the section, and takes
    /// finished answers. Returns whether anything this window shows changed.
    pub(crate) fn poll(&mut self, urls: &[Url]) -> bool {
        if !self.shown || urls.is_empty() {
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

    /// Marks a request read, here and on the phone.
    pub(crate) fn see(&mut self, id: &str) {
        let mut hub = self.hub.borrow_mut();
        if let Some(worker) = &hub.worker {
            // A reader that just ended leaves the request unread, as it was.
            let _ = worker.orders.send(Seen(id.to_owned()));
        }
        Arc::make_mut(&mut hub.reading).see(id);
        hub.revision += 1;
        self.reading = Some((hub.revision, hub.reading.clone()));
    }
}

#[cfg(test)]
impl Jarvis {
    /// Shows a fixed list with no reader behind it.
    pub(crate) fn hold(&mut self, list: List) {
        self.shown = true;
        let mut hub = Hub::with_spawner(|_| None);
        hub.reading = Arc::new(Reading {
            list: Some(list),
            failed: false,
        });
        self.hub = Rc::new(RefCell::new(hub));
        self.watcher = 0;
        self.reading = Some((0, self.hub.borrow().reading.clone()));
    }

    /// Keeps the fixed list and marks the server silent.
    pub(crate) fn hold_silent(&mut self) {
        if let Some((_, reading)) = &mut self.reading {
            Arc::make_mut(reading).failed = true;
        }
    }
}
