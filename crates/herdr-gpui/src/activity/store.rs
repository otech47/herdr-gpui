//! The record on disk: one SQLite file in the app's state directory, with the
//! table of the shared app-diagnostics tool, written by a thread of its own.
//! It stays in SQLite's rollback journal mode, where a reader needs no second
//! file and so writes nothing, over ssh as well.

use super::{Change, Click, Entry, Event, Place, Shown, Via};
use crate::{APP_VERSION, RELEASE_BUILD};
use gpui::MouseButton;
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

const KEPT_MS: i64 = 30 * 86_400_000;
/// About 40 MB. The app is in use all day, so this has to hold a month of it.
const MAX_EVENTS: i64 = 100_000;
const BATCH: usize = 256;
const PRUNE_EVERY: Duration = Duration::from_secs(3600);
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS diagnostics_events(
        cursor INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT UNIQUE NOT NULL, received INTEGER NOT NULL,
        actor TEXT NOT NULL, kind TEXT NOT NULL, session TEXT, request TEXT, action TEXT, trace TEXT,
        failed INTEGER NOT NULL, data TEXT NOT NULL, person INTEGER NOT NULL DEFAULT 0);
    CREATE INDEX IF NOT EXISTS diag_session ON diagnostics_events(session,cursor);
    CREATE INDEX IF NOT EXISTS diag_time ON diagnostics_events(received);
    CREATE INDEX IF NOT EXISTS diag_person ON diagnostics_events(person,cursor);
    CREATE TABLE IF NOT EXISTS diagnostics_runtime(id INTEGER PRIMARY KEY CHECK(id=1),data TEXT NOT NULL);";

/// Writes what is queued until the app quits.
pub(super) fn write(path: PathBuf, queued: &Receiver<Entry>, lost: &AtomicU64) {
    let mut store = Store::new(path);
    while let Ok(first) = queued.recv() {
        let mut batch = vec![first];
        batch.extend(queued.try_iter().take(BATCH - 1));
        if let Err(error) = store.append(&batch, lost.load(Ordering::Relaxed)) {
            // One line in the log, not one per press on a full disk.
            if lost.fetch_add(batch.len() as u64, Ordering::Relaxed) == 0 {
                tracing::warn!(%error, "Cannot write the activity record");
            }
        }
    }
}

pub(super) struct Store {
    path: PathBuf,
    /// One run of the app.
    session: String,
    release: String,
    /// The open file and when old events were last removed from it. Closed
    /// after a failure, so the next batch opens it again.
    open: Option<(Connection, Instant)>,
}

impl Store {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            session: uuid::Uuid::new_v4().to_string(),
            release: release(),
            open: None,
        }
    }

    pub(super) fn append(&mut self, batch: &[Entry], lost: u64) -> anyhow::Result<()> {
        let (mut db, mut pruned) = match self.open.take() {
            Some(open) => open,
            None => {
                let db = connect(&self.path)?;
                prune(&db)?;
                (db, Instant::now())
            }
        };
        let now = chrono::Utc::now().timestamp_millis();
        let transaction = db.transaction()?;
        for entry in batch {
            let event = entry.json(&self.session, &self.release);
            transaction.execute(
                "INSERT INTO diagnostics_events(id,received,actor,kind,session,failed,data,person)
                 VALUES(?1,?2,'owner',?3,?4,?5,?6,1)",
                params![
                    event["id"].as_str(),
                    now,
                    entry.event.kind(),
                    self.session,
                    matches!(entry.event, Event::Error(_)),
                    event.to_string(),
                ],
            )?;
        }
        let state = json!({"dropped": lost, "observedAt": now, "release": self.release});
        transaction.execute(
            "INSERT OR REPLACE INTO diagnostics_runtime VALUES(1,?1)",
            [state.to_string()],
        )?;
        transaction.commit()?;
        if pruned.elapsed() > PRUNE_EVERY {
            prune(&db)?;
            pruned = Instant::now();
        }
        self.open = Some((db, pruned));
        Ok(())
    }
}

fn connect(path: &Path) -> anyhow::Result<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?;
    let db = Connection::open(path)?;
    // Another copy of the app, or an agent, can hold the file for a moment.
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch(SCHEMA)?;
    Ok(db)
}

fn prune(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM diagnostics_events WHERE received<?1",
        [chrono::Utc::now().timestamp_millis() - KEPT_MS],
    )?;
    db.execute(
        "DELETE FROM diagnostics_events WHERE cursor<=
            (SELECT cursor FROM diagnostics_events ORDER BY cursor DESC LIMIT 1 OFFSET ?1)",
        [MAX_EVENTS],
    )?;
    Ok(())
}

/// The published version, or for a local build, which has none, the time its
/// executable was made.
fn release() -> String {
    if RELEASE_BUILD {
        return APP_VERSION.into();
    }
    std::env::current_exe()
        .and_then(|path| path.metadata()?.modified())
        .map_or_else(
            |_| APP_VERSION.into(),
            |made| {
                let made = chrono::DateTime::<chrono::Utc>::from(made);
                format!("{APP_VERSION} {}", made.format("%Y-%m-%dT%H:%MZ"))
            },
        )
}

impl Entry {
    pub(super) fn json(&self, session: &str, release: &str) -> Value {
        json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "at": self.at,
            "seq": self.seq,
            "kind": self.event.kind(),
            "source": "app",
            "release": release,
            "route": self.window.map_or_else(|| "app".into(), |(name, number)| format!("{name} {number}")),
            "sessionId": session,
            "details": self.event.details(),
        })
    }
}

impl Event {
    fn kind(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Quit => "quit",
            Self::Command { .. } => "command",
            Self::Click(_) => "click",
            Self::Window(_) => "window",
            Self::Error(_) => "error",
        }
    }

    fn details(self) -> Map<String, Value> {
        let mut details = Map::new();
        let mut put = |key: &str, value: Value| {
            details.insert(key.into(), value);
        };
        match self {
            Self::Start => {
                put("os", std::env::consts::OS.into());
                put("arch", std::env::consts::ARCH.into());
            }
            Self::Quit => {}
            Self::Command {
                name,
                number,
                via,
                ran,
            } => {
                put("label", name.into());
                if let Some(number) = number {
                    put("number", number.into());
                }
                put(
                    "via",
                    match via {
                        Via::Click => "click",
                        Via::Shortcut => "shortcut",
                        Via::MenuBar => "menu bar",
                        Via::Palette => "palette",
                    }
                    .into(),
                );
                if !ran {
                    put("ignored", true.into());
                }
            }
            Self::Click(Click {
                button,
                region,
                control,
                page,
                at: (x, y),
                view: (width, height),
            }) => {
                if let Some(control) = control {
                    put("label", control.into());
                }
                put("region", region.into());
                if let Some(page) = page {
                    put("page", format!("{page:?}").into());
                }
                match button {
                    MouseButton::Left => {}
                    MouseButton::Right => put("button", "right".into()),
                    MouseButton::Middle => put("button", "middle".into()),
                    MouseButton::Navigate(_) => put("button", "navigate".into()),
                }
                put("x", x.into());
                put("y", y.into());
                put("view", json!([width, height]));
            }
            Self::Window(change) => put(
                "phase",
                match change {
                    Change::Opened => "opened",
                    Change::Visible => "shown",
                    Change::Hidden => "hidden",
                    Change::Focused => "focused",
                    Change::Unfocused => "left",
                    Change::Closed => "closed",
                }
                .into(),
            ),
            Self::Error(Shown { place, name }) => {
                put("error", name.unwrap_or("an error without a name").into());
                match place {
                    Place::StatusBar(status) => {
                        put("place", "status bar".into());
                        put("connection", format!("{status:?}").into());
                    }
                    Place::Message => put("place", "message".into()),
                    Place::Dialog(page) => {
                        put("place", "dialog".into());
                        put("page", format!("{page:?}").into());
                    }
                }
            }
        }
        details
    }
}
