//! One thread per device, finding the agents that left a shell running or
//! stopped on a usage limit. A daemon knows neither.

use crate::hub::{Followed, Hub, Waiting};
use herdr_client::monitoring::{self, Watchers};
use std::{
    mem,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// The Herdr app lists a host's processes this often.
const SHORTEST: Duration = Duration::from_secs(5);
/// How long a change can go unseen that no agent's state shows: a shell that
/// ended without waking its agent, or a limit that reset.
const LONGEST: Duration = Duration::from_secs(60);

/// When to list a host's processes: at once for an agent that began to wait,
/// then after a pause that doubles while the same agents wait. The second
/// listing comes soon, because hooks that run as a turn ends look like shells
/// left running.
pub(crate) struct Pace {
    shortest: Duration,
    longest: Duration,
    pause: Duration,
    last: Option<Instant>,
    /// The agents the last listing was for.
    covered: Vec<Waiting>,
}

impl Pace {
    pub(crate) fn between(shortest: Duration, longest: Duration) -> Self {
        Self {
            shortest,
            longest,
            pause: shortest,
            last: None,
            covered: Vec::new(),
        }
    }

    /// How long until the next listing. Zero means now, and counts it as done.
    pub(crate) fn left(&mut self, waiting: Vec<Waiting>, now: Instant) -> Duration {
        if waiting.is_empty() {
            self.covered.clear();
            return self.longest;
        }
        let began = waiting.iter().any(|agent| !self.covered.contains(agent));
        if began {
            self.pause = self.shortest;
        }
        let left = self.last.map_or(Duration::ZERO, |last| {
            (last + self.pause).saturating_duration_since(now)
        });
        if left.is_zero() {
            if !began {
                self.pause = (self.pause * 2).min(self.longest);
            }
            self.covered = waiting;
            self.last = Some(now);
        }
        left
    }
}

pub(crate) fn watch(hub: Arc<Hub>, device: Followed) {
    thread::spawn(move || {
        let open = || {
            let mut shell = device.endpoint.route.shell()?;
            Ok(move || {
                let output = shell.run(monitoring::COMMAND, monitoring::TIMEOUT)?;
                monitoring::parse(&output.stdout)
            })
        };
        follow(&hub, &device, Pace::between(SHORTEST, LONGEST), open);
    });
}

/// Keep the marks of `device` current until it is dropped. `open` connects to
/// its host and returns what lists the processes there, which is kept only
/// while an agent waits.
pub(crate) fn follow<L>(
    hub: &Hub,
    device: &Followed,
    mut pace: Pace,
    open: impl Fn() -> herdr_client::Result<L>,
) where
    L: FnMut() -> herdr_client::Result<Watchers>,
{
    let id = &device.endpoint.id;
    let mut lister = None;
    let mut failing = false;
    while hub.follows(device) {
        // Read before the agents, so a change to them ends the wait below.
        let revision = hub.current().revision;
        let waiting = hub.waiting(device);
        if waiting.is_empty() {
            lister = None;
        }
        let left = pace.left(waiting, Instant::now());
        if !left.is_zero() {
            hub.newer_than(revision, left);
            continue;
        }
        let listed = lister.take().map_or_else(&open, Ok).and_then(|mut list| {
            let watchers = list()?;
            lister = Some(list);
            Ok(watchers)
        });
        match listed {
            Ok(watchers) => {
                if mem::take(&mut failing) {
                    eprintln!("herdr-board-server: {id}: processes listed");
                }
                if let Err(error) = hub.update(device, |link| link.watchers = watchers) {
                    eprintln!("herdr-board-server: {id}: {error}");
                }
            }
            Err(error) => {
                if !mem::replace(&mut failing, true) {
                    eprintln!(
                        "herdr-board-server: {id}: processes not listed, keeping the last marks: {error}"
                    );
                }
            }
        }
    }
}
