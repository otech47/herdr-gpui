//! Plan usage of the AI services signed in on the selected host, for the
//! status bar and its panel. Each host keeps its last answers, so a failed
//! refresh keeps its numbers, marked stale.

mod access;
mod cookies;
mod focus;
mod icons;
mod jarvis;
mod model;
mod panel;
mod probe;
mod providers;
mod registry;
mod render;
mod service;
mod settings;
mod ui;
mod values;

#[cfg(test)]
mod tests;

pub(crate) use access::KeychainGrants;
pub(crate) use model::{Host, Provider};
pub(crate) use panel::PANEL_WIDTH;
pub(crate) use probe::{Output, Shell};
pub(crate) use render::Hint;
pub use settings::UsageConfig;

use cookies::CookieJar;
use model::Report;
use probe::{Consent, Exec, Probe};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// The services rate limit these endpoints, and the numbers move slowly.
const REFRESH: Duration = Duration::from_secs(10 * 60);
const RATE_LIMITED: Duration = Duration::from_secs(30 * 60);
/// A host that could not be reached is retried sooner than a full refresh.
const ERROR_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// A click cannot queue reads back to back.
const MANUAL_SPACING: Duration = Duration::from_secs(10);
/// Hosts are few; an unbounded catalog still cannot grow the cache past this.
const HOST_LIMIT: usize = 16;

pub(crate) fn icon(path: &str) -> Option<&'static [u8]> {
    icons::PROVIDER_ICONS
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, bytes)| *bytes)
}

pub(crate) fn icon_paths() -> impl Iterator<Item = &'static str> {
    icons::PROVIDER_ICONS.iter().map(|(name, _)| *name)
}

/// One provider on the shown host: its last good report, and why the latest
/// refresh failed if it did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub provider: Provider,
    pub report: Option<Report>,
    pub error: Option<String>,
    /// Set when the sign-in sits behind a Keychain prompt the user has not
    /// allowed, or denied, so the panel can offer to allow it.
    pub access: Option<Access>,
}

/// Where a provider stands on a read that makes macOS ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// Waiting for the user to press Allow.
    Needed,
    /// Allowed, then denied in the macOS prompt.
    Denied,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub readings: Vec<Reading>,
    /// Why the host itself could not be read, such as SSH failing.
    pub error: Option<String>,
    pub updated: Option<SystemTime>,
    due: Option<Instant>,
    requested: Option<Instant>,
    /// Providers heard from in the read under way, so ones that went
    /// silent (signed out) can be dropped when it ends.
    round: HashSet<Provider>,
    rate_limited: bool,
}

/// How many providers the status bar has room for while no agent is in the
/// focused pane; the panel lists all.
pub(crate) const HEADLINE: usize = 2;

impl Entry {
    /// The providers the status bar shows: `lead`, the focused pane's agent,
    /// alone whenever this host read it, numbers or not; else the ones
    /// closest to a limit, at most `limit`, while one without numbers waits
    /// in the panel.
    pub fn headline(&self, limit: usize, lead: Option<Provider>) -> Vec<&Reading> {
        if let Some(reading) = self
            .readings
            .iter()
            .find(|reading| Some(reading.provider) == lead)
        {
            return vec![reading];
        }
        let mut shown: Vec<&Reading> = self
            .readings
            .iter()
            .filter(|reading| has_numbers(reading) || reading.access.is_some())
            .collect();
        // Stable: equally used providers keep the registry's order.
        shown.sort_by(|a, b| urgency(b).total_cmp(&urgency(a)));
        shown.truncate(limit);
        shown
    }
}

impl Entry {
    /// The providers the panel offers as tabs: those with numbers to show,
    /// and those the config asked for, whose panel then says what to set up.
    /// A detected sign-in that yields nothing, such as an account without a
    /// plan, is left out.
    pub fn tabs(&self, config: &UsageConfig) -> Vec<&Reading> {
        self.readings
            .iter()
            .filter(|reading| has_numbers(reading) || config.shown(reading.provider))
            .collect()
    }
}

fn has_numbers(reading: &Reading) -> bool {
    reading
        .report
        .as_ref()
        .is_some_and(|report| !report.windows.is_empty() || !report.balances.is_empty())
}

fn urgency(reading: &Reading) -> f32 {
    reading
        .report
        .as_ref()
        .and_then(|report| report.tightest())
        .map_or(0., |window| window.used)
}

enum Message {
    Reading(Host, Provider, crate::Result<Report>),
    Done(Host, crate::Result<()>),
}

/// One read of one host.
struct Job {
    host: Host,
    config: Arc<UsageConfig>,
    granted: HashSet<Provider>,
    retry: HashSet<Provider>,
}

struct Worker {
    requests: mpsc::SyncSender<Job>,
    results: mpsc::Receiver<Message>,
}

/// The answers every window reads from: one worker, and one entry per host,
/// so windows showing the same host share its reads.
#[derive(Default)]
struct Hub {
    entries: HashMap<Host, Entry>,
    worker: Option<Worker>,
    busy: Option<Host>,
    /// Providers just allowed, whose remembered refusals the next read
    /// forgets so macOS asks again.
    retry: HashSet<Provider>,
    /// Providers denied in a macOS prompt, for a window to take back the
    /// saved grant.
    denied: Vec<Provider>,
    /// Counts changes, so a window copies its host's entry only when it moved.
    generation: u64,
}

#[derive(Default)]
struct Shared(Rc<RefCell<Hub>>);

impl gpui::Global for Shared {}

/// One window's view of the shared answers: the host it shows and a copy
/// of that host's entry.
#[derive(Default)]
pub(crate) struct Usage {
    host: Option<Host>,
    hub: Rc<RefCell<Hub>>,
    shown: Option<Entry>,
    seen: Option<u64>,
    minute: u64,
    revision: Option<u64>,
}

impl Usage {
    /// A window's usage, reading from the answers every window shares.
    pub fn shared(cx: &mut gpui::App) -> Self {
        Self {
            hub: cx.default_global::<Shared>().0.clone(),
            ..Self::default()
        }
    }

    /// What the status bar shows for the tracked host.
    pub fn current(&self) -> Option<&Entry> {
        self.shown.as_ref()
    }

    /// Shows `providers`, by id, each with a session and a weekly window
    /// that full, for `host`, as if a read had answered, with no worker.
    #[cfg(test)]
    pub(crate) fn seed(&mut self, host: Host, providers: &[(&str, f64)]) {
        use model::{Account, Kind, Window};
        self.host = Some(host.clone());
        let mut hub = self.hub.borrow_mut();
        hub.entries.entry(host).or_default().readings = providers
            .iter()
            .filter_map(|&(id, used)| {
                let provider = registry::find(id)?;
                let windows = vec![
                    Window::new(Kind::Session, used, None, None),
                    Window::new(Kind::Weekly, used, None, None),
                ];
                Some(Reading {
                    provider,
                    report: Some(Report::new(provider, Account::default(), windows)),
                    error: None,
                    access: None,
                })
            })
            .collect();
        hub.generation += 1;
        drop(hub);
        self.sync();
    }

    /// Whether a window of `agent`'s provider on `host` is used up, by the
    /// last reading that answered, which can be hours old on a host that is
    /// not shown.
    pub fn limited(&self, host: &Host, agent: &str) -> bool {
        let Some(provider) = registry::for_agent(agent) else {
            return false;
        };
        let now = SystemTime::now();
        self.hub.borrow().entries.get(host).is_some_and(|entry| {
            entry
                .readings
                .iter()
                .filter(|reading| reading.provider == provider)
                .filter_map(|reading| reading.report.as_ref())
                .any(|report| herdr_board::usage::used_up(&report.windows, now))
        })
    }

    /// Whether the tracked host is being read right now.
    pub fn busy(&self) -> bool {
        self.host.is_some() && self.hub.borrow().busy == self.host
    }

    /// The user pressed Allow for `provider`: read the tracked host on the
    /// next poll, even if it was just read, so macOS asks right away.
    pub fn allow(&mut self, provider: Provider, now: Instant) {
        let mut hub = self.hub.borrow_mut();
        hub.retry.insert(provider);
        if let Some(host) = self.host.clone() {
            hub.entries.entry(host).or_default().due = Some(now);
            hub.generation += 1;
        }
        drop(hub);
        self.sync();
    }

    /// Providers denied since the last call, whose grants should be dropped.
    pub fn take_denied(&mut self) -> Vec<Provider> {
        std::mem::take(&mut self.hub.borrow_mut().denied)
    }

    /// Reads the tracked host on the next poll, unless it was just read.
    pub fn refresh(&mut self, now: Instant) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let mut hub = self.hub.borrow_mut();
        let entry = hub.entries.entry(host).or_default();
        if entry
            .requested
            .is_none_or(|requested| now.duration_since(requested) >= MANUAL_SPACING)
        {
            entry.due = Some(now);
            hub.generation += 1;
        }
        drop(hub);
        self.sync();
    }

    /// Follows `host`, where None hides usage. Starts a due read only when
    /// `reads` is set.
    /// `granted` lists the providers allowed to make macOS ask.
    pub fn poll(
        &mut self,
        host: Option<Host>,
        config: &UsageConfig,
        granted: &HashSet<Provider>,
        revision: u64,
        reads: bool,
        now: Instant,
    ) -> bool {
        let mut changed = self.host != host;
        if changed {
            self.host = host;
            self.seen = None;
        }
        let mut hub = self.hub.borrow_mut();
        if self
            .revision
            .replace(revision)
            .is_some_and(|last| last != revision)
        {
            for entry in hub.entries.values_mut() {
                entry.due = Some(now);
            }
            hub.generation += 1;
        }
        hub.drain(now);
        if reads
            && hub.busy.is_none()
            && let Some(host) = self.host.clone()
        {
            hub.dispatch(host, config, granted, now);
        }
        drop(hub);
        changed |= self.sync();
        let minute = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 60;
        if minute != self.minute {
            self.minute = minute;
            changed |= self
                .current()
                .is_some_and(|entry| !entry.readings.is_empty());
        }
        changed
    }

    /// Copies the tracked host's entry when the shared answers moved, and
    /// says whether the copy changed.
    fn sync(&mut self) -> bool {
        let hub = self.hub.borrow();
        if self.seen == Some(hub.generation) {
            return false;
        }
        self.seen = Some(hub.generation);
        let shown = self
            .host
            .as_ref()
            .and_then(|host| hub.entries.get(host))
            .cloned();
        drop(hub);
        let changed = shown != self.shown;
        self.shown = shown;
        changed
    }

    #[cfg(test)]
    fn begin(&mut self, host: Host, now: Instant) {
        let shown = self.host.clone();
        self.hub.borrow_mut().begin(host, shown.as_ref(), now);
        self.sync();
    }

    #[cfg(test)]
    fn apply(&mut self, message: Message, now: Instant) {
        self.hub.borrow_mut().apply(message, now);
        self.sync();
    }
}

impl Hub {
    fn drain(&mut self, now: Instant) {
        while let Some(worker) = &self.worker {
            match worker.results.try_recv() {
                Ok(message) => self.apply(message, now),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.busy = None;
                    self.generation += 1;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }

    fn dispatch(
        &mut self,
        host: Host,
        config: &UsageConfig,
        granted: &HashSet<Provider>,
        now: Instant,
    ) {
        if self
            .entries
            .get(&host)
            .and_then(|entry| entry.due)
            .is_some_and(|due| due > now)
        {
            return;
        }
        if self.worker.is_none() {
            self.worker = spawn();
        }
        let Some(worker) = &self.worker else {
            self.entries.entry(host).or_default().due = Some(now + ERROR_BACKOFF);
            self.generation += 1;
            return;
        };
        let job = Job {
            host: host.clone(),
            config: Arc::new(config.clone()),
            granted: granted.clone(),
            retry: self.retry.clone(),
        };
        match worker.requests.try_send(job) {
            Ok(()) => {
                self.retry.clear();
                self.begin(host.clone(), Some(&host), now);
            }
            Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => self.worker = None,
        }
    }

    /// Marks `host` as being read, making room for it in the cache while
    /// keeping `shown`.
    fn begin(&mut self, host: Host, shown: Option<&Host>, now: Instant) {
        if self.entries.len() >= HOST_LIMIT && !self.entries.contains_key(&host) {
            self.entries
                .retain(|kept, _| *kept == host || Some(kept) == shown);
        }
        let entry = self.entries.entry(host.clone()).or_default();
        entry.requested = Some(now);
        entry.round.clear();
        entry.rate_limited = false;
        // Due again only once this read answers.
        entry.due = Some(now + REFRESH);
        self.busy = Some(host);
        self.generation += 1;
    }

    fn apply(&mut self, message: Message, now: Instant) {
        self.generation += 1;
        match message {
            Message::Reading(host, provider, report) => {
                let Some(entry) = self.entries.get_mut(&host) else {
                    return;
                };
                entry.round.insert(provider);
                let previous = entry
                    .readings
                    .iter()
                    .position(|reading| reading.provider == provider);
                let reading = match report {
                    Ok(report) => Reading {
                        provider,
                        report: Some(report),
                        error: None,
                        access: None,
                    },
                    Err(error) => {
                        entry.rate_limited |= matches!(error, crate::Error::UsageRateLimited);
                        let access = match error {
                            crate::Error::UsageKeychainAccess => Some(Access::Needed),
                            crate::Error::UsageKeychainDenied => Some(Access::Denied),
                            _ => None,
                        };
                        if access == Some(Access::Denied) {
                            self.denied.push(provider);
                        }
                        // The sign-in is gone, or now belongs to another
                        // account, so its old numbers are not kept.
                        let signed_out = matches!(
                            error,
                            crate::Error::UsageRejected
                                | crate::Error::UsageKeychainLocked
                                | crate::Error::UsageNotSignedIn
                                | crate::Error::UsageNoPlan
                        );
                        Reading {
                            provider,
                            report: previous
                                .filter(|_| !signed_out)
                                .and_then(|index| entry.readings[index].report.clone()),
                            error: Some(error.to_string()),
                            access,
                        }
                    }
                };
                match previous {
                    Some(index) => entry.readings[index] = reading,
                    None => {
                        entry.readings.push(reading);
                        entry
                            .readings
                            .sort_by_key(|reading| registry::position(reading.provider));
                    }
                }
            }
            Message::Done(host, result) => {
                if self.busy.as_ref() == Some(&host) {
                    self.busy = None;
                }
                let Some(entry) = self.entries.get_mut(&host) else {
                    return;
                };
                match result {
                    Ok(()) => {
                        let heard = std::mem::take(&mut entry.round);
                        // A provider that stopped answering has been signed out.
                        entry
                            .readings
                            .retain(|reading| heard.contains(&reading.provider));
                        entry.error = None;
                        entry.updated = Some(SystemTime::now());
                        entry.due = Some(
                            now + if entry.rate_limited {
                                RATE_LIMITED
                            } else {
                                REFRESH
                            },
                        );
                    }
                    Err(error) => {
                        entry.round.clear();
                        entry.error = Some(error.to_string());
                        entry.due = Some(now + ERROR_BACKOFF);
                    }
                }
            }
        }
    }
}

fn spawn() -> Option<Worker> {
    let (requests, incoming) = mpsc::sync_channel::<Job>(1);
    let (outgoing, results) = mpsc::sync_channel(256);
    let spawned = thread::Builder::new()
        .name("herdr-usage".into())
        .spawn(move || {
            // Browser cookie keys are kept for the worker's life, so a
            // browser asks for Keychain access once.
            let mut cookies = CookieJar::default();
            for job in incoming {
                for provider in &job.retry {
                    cookies.forgive(*provider);
                }
                let host = job.host;
                let done = read(
                    &host,
                    &job.config,
                    &job.granted,
                    &mut cookies,
                    |provider, report| {
                        outgoing
                            .send(Message::Reading(host.clone(), provider, report))
                            .is_ok()
                    },
                );
                if outgoing.send(Message::Done(host, done)).is_err() {
                    break;
                }
            }
        });
    match spawned {
        Ok(_) => Some(Worker { requests, results }),
        Err(error) => {
            tracing::warn!(category = "usage", %error, "could not start the usage worker");
            None
        }
    }
}

/// Reports what Jarvis read on a host SSH did not reach, or fails with why
/// SSH did not.
fn read_through_jarvis(
    target: &str,
    config: &UsageConfig,
    unreachable: crate::Error,
    mut report: impl FnMut(Provider, crate::Result<Report>) -> bool,
) -> crate::Result<()> {
    if config.jarvis.is_empty() {
        return Err(unreachable);
    }
    let reports = jarvis::reports(&config.jarvis, target).unwrap_or_else(|error| {
        tracing::warn!(category = "usage", %error, "could not read usage through Jarvis");
        Vec::new()
    });
    if reports.is_empty() {
        return Err(unreachable);
    }
    for answer in reports {
        if !config.hidden(answer.provider) && !report(answer.provider, Ok(answer)) {
            break;
        }
    }
    Ok(())
}

/// Reads every provider on `host`, reporting each through `report` as it
/// answers. A provider the config lists but the host has no sign-in for
/// answers with what to set up, or that it waits on Keychain access.
fn read(
    host: &Host,
    config: &UsageConfig,
    granted: &HashSet<Provider>,
    cookies: &mut CookieJar,
    mut report: impl FnMut(Provider, crate::Result<Report>) -> bool,
) -> crate::Result<()> {
    let mut exec = match host {
        Host::Local => Exec::Local,
        Host::Ssh(target) => match Shell::connect(target) {
            Ok(shell) => Exec::Remote(shell),
            Err(error) => return read_through_jarvis(target, config, error, report),
        },
    };
    for provider in registry::all() {
        if config.hidden(provider) {
            continue;
        }
        let requested = config.shown(provider);
        let consent = match (
            requested,
            granted.contains(&provider),
            config.browser_cookies,
        ) {
            (false, _, _) => Consent::Quiet,
            (true, false, browsers) => Consent::Ask { browsers },
            (true, true, false) => Consent::Keychain,
            (true, true, true) => Consent::Browsers,
        };
        let mut probe = Probe::new(
            &mut exec,
            provider,
            config.settings(provider),
            cookies,
            consent,
        );
        let answer = match provider.service().fetch(&mut probe) {
            Some(answer) => answer,
            None if requested => Err(probe.missing()),
            None => continue,
        };
        if !report(provider, answer) {
            break;
        }
    }
    Ok(())
}
