//! A record of what the person at this computer does in the app: the commands
//! they run, where they press, the windows they look at and the errors they
//! are shown. An agent reads it to see what led to a problem, so nobody has
//! to describe it. `.agents/diagnostics.py` queries it.
//!
//! An event holds names written in this source and numbers, never text from
//! the running app. Workspace and tab names, terminal output, typed keys,
//! searches and page addresses have no field they could be put in.
//!
//! Only the app a person started records. Fixtures and native test modes
//! install nothing, and then every function here does nothing.

mod store;

use crate::{
    HerdrWindow,
    controls::{COMMANDS, Command},
    menu::Page,
    state::ConnectionStatus,
    window::Tone,
};
use gpui::{
    App, Context, DispatchPhase, Global, MouseButton, MouseDownEvent, Window, WindowId,
    WindowVisibility,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

/// Events waiting for the writer; beyond this, they are counted and dropped
/// rather than making the interface wait.
const QUEUE: usize = 1024;

/// How each message the app shows begins, up to where the names of the
/// person's own things start. A message is recorded by its beginning alone.
const ERRORS: &[&str] = &[
    "Activate",
    "Apply system appearance",
    "Browser tabs need macOS or Windows",
    "Clear Pane needs a newer Herdr daemon",
    "Copy mode motion failed",
    "Copy mode motion not sent",
    "Copy mode needs a newer Herdr daemon",
    "Could not open document",
    "Could not reach the agent",
    "Current endpoint does not support surface switching",
    "Dismiss announcement",
    "Files not pasted",
    "Find needs a newer Herdr daemon",
    "Host catalog",
    "Image not sent",
    "Input not sent",
    "Load GUI config",
    "Load shared settings",
    "Mouse input not sent",
    "Mouse release not sent",
    "Moving tabs needs a newer Herdr daemon",
    "No agent runs in that pane",
    "No local checkout to review",
    "Not an http or https address",
    "Not connected: input not sent",
    "Open a local workspace",
    "Open a workspace before opening a session",
    "Open a workspace first",
    "Opening scrollback needs a newer Herdr daemon",
    "Pane resize not sent",
    "Release notes",
    "Reload config",
    "Remove worktree",
    "Resize",
    "Save GUI config",
    "Save host selection",
    "Screenshots could not be saved",
    "Scroll not sent",
    "Selection not copied",
    "Send or remove notes before adding more",
    "Set the [jarvis] urls to use the Jarvis panel",
    "Tab move not sent",
    "Teleport failed",
    "That tab is no longer open",
    "The agent is not ready",
    "The agent's pane is not here",
    "Too many browser tabs are open",
    "Too many tabs are open",
    "Wheel input not sent",
    "Workspace move not sent",
    "Write what should change first",
    // Why a connection ended, from the client and the system under it.
    "Broken pipe",
    "Connection refused",
    "Connection reset by peer",
    "Connection state reset after internal error",
    "Herdr server closed the connection without answering",
    "No such file or directory",
    "SSH bridge closed",
    "SSH connection cancelled",
    "SSH did not connect in time",
    "SSH discovery timed out",
    "client I/O failed",
    "client command queue is full",
    "client stopped",
    "endpoint boot changed or snapshot revision regressed",
    "endpoint health check timed out",
    "endpoint request timed out",
    "handshake/snapshot timed out",
    "invalid frame length",
    "invalid frame prefix",
    "partial frame timed out",
    "socket closed",
    "terminal input write timed out",
    "this Herdr server predates the endpoint protocol",
];

/// How a command was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Via {
    Click,
    Shortcut,
    MenuBar,
    Palette,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Start,
    Quit,
    Command {
        name: &'static str,
        /// Which of the numbered launchers.
        number: Option<usize>,
        via: Via,
        /// False when an open menu kept the command from running.
        ran: bool,
    },
    Click(Click),
    Window(Change),
    Error(Shown),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Click {
    button: MouseButton,
    region: &'static str,
    control: Option<&'static str>,
    page: Option<Page>,
    /// Whole pixels from the window's top left corner, and its size.
    at: (i32, i32),
    view: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Opened,
    Visible,
    Hidden,
    Focused,
    Unfocused,
    Closed,
}

/// An error on screen. Its name is `None` when `ERRORS` does not list it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    place: Place,
    name: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    StatusBar(ConnectionStatus),
    Message,
    Dialog(Page),
}

struct Entry {
    /// Milliseconds since 1970.
    at: i64,
    seq: u64,
    window: Option<(&'static str, u32)>,
    event: Event,
}

struct Watched {
    name: &'static str,
    number: u32,
    /// What the window's last frame showed, so an error is recorded once.
    errors: [Option<Shown>; 3],
}

struct Activity {
    /// `None` once the app quits.
    queue: RefCell<Option<SyncSender<Entry>>>,
    lost: Arc<AtomicU64>,
    seq: Cell<u64>,
    /// Set just before a command by a caller that knows how it was started.
    via: Cell<Option<Via>>,
    /// The press being dispatched. The parts of the window under the pointer
    /// add their names, outermost first, before it is recorded.
    press: Cell<Option<(WindowId, Click)>>,
    windows: RefCell<HashMap<WindowId, Watched>>,
    opened: Cell<u32>,
}

impl Global for Activity {}

impl Activity {
    fn new(queue: SyncSender<Entry>, lost: Arc<AtomicU64>) -> Self {
        Self {
            queue: RefCell::new(Some(queue)),
            lost,
            seq: Cell::new(0),
            via: Cell::new(None),
            press: Cell::new(None),
            windows: RefCell::new(HashMap::new()),
            opened: Cell::new(0),
        }
    }

    fn install(self, writer: Option<JoinHandle<()>>, cx: &mut App) {
        self.record(None, Event::Start);
        cx.set_global(self);
        cx.on_window_closed(|cx, window| {
            if let Some(activity) = cx.try_global::<Self>() {
                activity.record(Some(window), Event::Window(Change::Closed));
                activity.windows.borrow_mut().remove(&window);
            }
        })
        .detach();
        let writer = Cell::new(writer);
        cx.on_app_quit(move |cx| {
            if let Some(activity) = cx.try_global::<Self>() {
                activity.record(None, Event::Quit);
                activity.queue.take();
            }
            let writer = writer.take();
            cx.background_executor().spawn(async move {
                if writer.is_some_and(|writer| writer.join().is_err()) {
                    tracing::warn!("Activity writer panicked");
                }
            })
        })
        .detach();
    }

    fn record(&self, window: Option<WindowId>, event: Event) {
        // A press can start a command at once, and it came first.
        self.finish_press();
        self.push(window, event);
    }

    fn finish_press(&self) {
        if let Some((window, click)) = self.press.take() {
            self.push(Some(window), Event::Click(click));
        }
    }

    fn push(&self, window: Option<WindowId>, event: Event) {
        let seq = self.seq.get() + 1;
        self.seq.set(seq);
        let window = window.and_then(|id| {
            let windows = self.windows.borrow();
            windows.get(&id).map(|window| (window.name, window.number))
        });
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as i64);
        if let Some(queue) = self.queue.borrow().as_ref()
            && queue
                .try_send(Entry {
                    at,
                    seq,
                    window,
                    event,
                })
                .is_err()
        {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Starts the record. Called once, by an app a person started.
pub(crate) fn install(cx: &mut App) {
    let Some(path) = crate::preferences::state_dir().map(|dir| dir.join("activity.sqlite")) else {
        return;
    };
    let (queue, queued) = mpsc::sync_channel(QUEUE);
    let lost = Arc::new(AtomicU64::new(0));
    let writer_lost = lost.clone();
    match thread::Builder::new()
        .name("gpui-activity-writer".into())
        .spawn(move || store::write(path, &queued, &writer_lost))
    {
        Ok(writer) => Activity::new(queue, lost).install(Some(writer), cx),
        Err(error) => tracing::warn!(%error, "Cannot record activity"),
    }
}

/// Records when a window opens, shows, hides, and gains or loses focus.
pub(crate) fn watch<V: 'static>(name: &'static str, window: &mut Window, cx: &mut Context<V>) {
    let Some(activity) = cx.try_global::<Activity>() else {
        return;
    };
    let id = window.window_handle().window_id();
    let number = activity.opened.get() + 1;
    activity.opened.set(number);
    activity.windows.borrow_mut().insert(
        id,
        Watched {
            name,
            number,
            errors: [None; 3],
        },
    );
    activity.record(Some(id), Event::Window(Change::Opened));
    let changed = move |change, cx: &App| {
        if let Some(activity) = cx.try_global::<Activity>() {
            activity.record(Some(id), Event::Window(change));
        }
    };
    cx.observe_window_activation(window, move |_, window, cx| {
        let change = if window.is_window_active() {
            Change::Focused
        } else {
            Change::Unfocused
        };
        changed(change, cx);
    })
    .detach();
    cx.observe_window_visibility(window, move |_, visibility, _, cx| {
        let change = match visibility {
            WindowVisibility::Visible => Change::Visible,
            WindowVisibility::Hidden => Change::Hidden,
        };
        changed(change, cx);
    })
    .detach();
}

/// Says how the command that runs next was started, where the last input
/// alone does not tell.
pub(crate) fn via(via: Via, cx: &App) {
    if let Some(activity) = cx.try_global::<Activity>() {
        activity.via.set(Some(via));
    }
}

pub(crate) fn command(command: Command, ran: bool, window: &Window, cx: &App) {
    let name = COMMANDS
        .iter()
        .find(|info| info.command == command)
        .map_or("unlisted_command", |info| info.name);
    started(name, None, ran, window, cx);
}

/// An action that is not one of the app's commands, such as a launcher.
pub(crate) fn action(name: &'static str, number: Option<usize>, window: &Window, cx: &App) {
    started(name, number, true, window, cx);
}

/// A palette choice that is not one of the app's commands.
pub(crate) fn from_palette(name: &'static str, window: &Window, cx: &App) {
    via(Via::Palette, cx);
    started(name, None, true, window, cx);
}

fn started(name: &'static str, number: Option<usize>, ran: bool, window: &Window, cx: &App) {
    let Some(activity) = cx.try_global::<Activity>() else {
        return;
    };
    let via = match activity.via.take() {
        Some(Via::Palette) => Via::Palette,
        // A shortcut and its menu bar item dispatch the same action.
        _ if window.last_input_was_keyboard() => Via::Shortcut,
        said => said.unwrap_or(Via::Click),
    };
    activity.record(
        Some(window.window_handle().window_id()),
        Event::Command {
            name,
            number,
            via,
            ran,
        },
    );
}

/// Every press in a window, before any element handles or covers it.
pub(crate) fn press(
    event: &MouseDownEvent,
    phase: DispatchPhase,
    window: &mut Window,
    cx: &mut App,
) {
    if phase == DispatchPhase::Capture {
        pressed(event, window, cx, |_| ());
    }
}

/// Names the part of the window an element is, for `capture_any_mouse_down`.
pub(crate) fn region(name: &'static str) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) {
    move |event, window, cx| {
        pressed(event, window, cx, |click| {
            click.region = name;
            click.control = None;
        });
    }
}

/// As `region`, for the menu or dialog that shows `page`.
pub(crate) fn dialog(page: Page) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) {
    move |event, window, cx| {
        pressed(event, window, cx, |click| {
            click.region = "dialog";
            click.control = None;
            click.page = Some(page);
        });
    }
}

/// Names the control an element is, for `capture_any_mouse_down`.
pub(crate) fn control(name: &'static str) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) {
    move |event, window, cx| {
        pressed(event, window, cx, |click| click.control = Some(name));
    }
}

fn pressed(event: &MouseDownEvent, window: &Window, cx: &mut App, name: impl FnOnce(&mut Click)) {
    let Some(activity) = cx.try_global::<Activity>() else {
        return;
    };
    let pixels = |x: gpui::Pixels, y: gpui::Pixels| {
        (f32::from(x).round() as i32, f32::from(y).round() as i32)
    };
    let started = activity.press.take();
    let first = started.is_none();
    let (id, mut click) = started.unwrap_or_else(|| {
        let view = window.viewport_size();
        let click = Click {
            button: event.button,
            region: "window",
            control: None,
            page: None,
            at: pixels(event.position.x, event.position.y),
            view: pixels(view.width, view.height),
        };
        (window.window_handle().window_id(), click)
    });
    name(&mut click);
    activity.press.set(Some((id, click)));
    if first {
        // Runs once the whole press is dispatched.
        cx.defer(|cx| {
            if let Some(activity) = cx.try_global::<Activity>() {
                activity.finish_press();
            }
        });
    }
}

/// Records each error a frame shows that the frame before it did not.
pub(crate) fn errors(view: &HerdrWindow, window: &Window, cx: &App) {
    let Some(activity) = cx.try_global::<Activity>() else {
        return;
    };
    let status = view.live.status;
    let shown = |place, text: &str| Shown {
        place,
        name: ERRORS.iter().copied().find(|known| text.starts_with(known)),
    };
    let mut now = [
        view.local_error
            .as_deref()
            .filter(|_| status.is_connected())
            .or(view.live.error.as_deref())
            .map(|text| shown(Place::StatusBar(status), text)),
        view.flash
            .as_ref()
            .filter(|(flash, _)| flash.tone == Tone::Warning)
            .map(|(flash, _)| shown(Place::Message, &flash.text)),
        view.menu
            .page
            .zip(view.menu.error.as_deref())
            .map(|(page, text)| shown(Place::Dialog(page), text)),
    ];
    let id = window.window_handle().window_id();
    let before = match activity.windows.borrow_mut().get_mut(&id) {
        Some(window) => {
            // Each attempt to reconnect clears the error and fails with it again.
            if !status.is_connected() && now[0].is_none() {
                now[0] = window.errors[0];
            }
            std::mem::replace(&mut window.errors, now)
        }
        None => return,
    };
    for (now, before) in now.into_iter().zip(before) {
        if let Some(shown) = now.filter(|_| now != before) {
            activity.record(Some(id), Event::Error(shown));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
