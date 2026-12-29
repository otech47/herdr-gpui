//! The daemon moves every attached window when a CLI focuses a tab, or
//! creates one with focus. A window that did not ask for the move asks for
//! its own space back. A space ends with its last tab, and the daemon then
//! shows another one. A window that lists the space's tabs on every device
//! moves to a device that still has it.

use super::HerdrWindow;
use crate::NavigationTarget;
use gpui::Context;
use herdr_board::workspace_label_by_id;
use herdr_client::protocol::ClientShellSnapshot;
use std::time::{Duration, Instant};

/// A space change this long after the window's own focus request is that
/// request's answer, whatever the request was for.
const ASKED_GRACE: Duration = Duration::from_secs(5);
/// How long a window waits for its space to come back before it follows
/// the daemon.
const RESTORE_WAIT: Duration = Duration::from_secs(5);

/// The daemon and space a window shows, and the requests that explain a
/// snapshot showing another one.
#[derive(Debug, Default)]
pub(crate) struct KeptSpace {
    shown: Option<(String, String)>,
    /// The shown space's name, which outlives the space.
    label: Option<String>,
    asked: Option<Instant>,
    /// A fenced focus request `(boot, request_id)` still waiting on its
    /// surface activation acknowledgement.
    fenced: Option<(String, String)>,
    restoring: Option<Instant>,
}

/// What a window does with a snapshot that focuses another space.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    Accept,
    /// A restore is in flight and this snapshot predates its answer.
    Wait,
    Restore(String),
}

impl KeptSpace {
    pub(crate) fn asked(&mut self) {
        self.asked = Some(Instant::now());
        self.fenced = None;
    }

    /// Records a focus request fenced by a surface activation barrier. The
    /// grace timer starts once that activation resolves rather than at enqueue.
    pub(crate) fn asked_fenced(&mut self, boot: String, request: String) {
        self.fenced = Some((boot, request));
        self.asked = None;
    }

    pub(crate) fn observe_activation(
        &mut self,
        activation: Option<&crate::state::SurfaceActivation>,
        now: Instant,
    ) {
        let Some((fenced_boot, fenced_request)) = &self.fenced else {
            return;
        };
        match activation {
            Some(a)
                if a.boot == *fenced_boot
                    && a.request == *fenced_request
                    && a.active
                    && !a.failed =>
            {
                if a.revision.is_some() {
                    self.fenced = None;
                    self.asked = Some(now);
                }
            }
            _ => {
                self.fenced = None;
            }
        }
    }

    pub(crate) fn decide(
        &self,
        (boot, focused): (&str, &str),
        exists: impl FnOnce(&str) -> bool,
        now: Instant,
    ) -> Keep {
        let Some((kept_boot, kept)) = &self.shown else {
            return Keep::Accept;
        };
        if kept_boot != boot || kept == focused || !exists(kept) {
            return Keep::Accept;
        }
        let within = |since: Option<Instant>, limit| {
            since.is_some_and(|since| now.duration_since(since) <= limit)
        };
        if self
            .fenced
            .as_ref()
            .is_some_and(|(fenced_boot, _)| fenced_boot == boot)
            || within(self.asked, ASKED_GRACE)
        {
            Keep::Accept
        } else if within(self.restoring, RESTORE_WAIT) {
            Keep::Wait
        } else {
            Keep::Restore(kept.clone())
        }
    }

    pub(crate) fn accept(&mut self, boot: &str, focused: &str) {
        self.restoring = None;
        if self
            .shown
            .as_ref()
            .is_none_or(|(kept_boot, kept)| kept_boot != boot || kept != focused)
        {
            self.shown = Some((boot.to_owned(), focused.to_owned()));
            self.asked = None;
            self.fenced = None;
        }
    }

    /// The name of the space the window showed, once `snapshot` no longer has it.
    pub(crate) fn closed(&self, snapshot: &ClientShellSnapshot) -> Option<&str> {
        let (boot, kept) = self.shown.as_ref()?;
        (*boot == snapshot.boot_id && workspace_label_by_id(snapshot, kept).is_none())
            .then_some(self.label.as_deref())?
    }

    /// Takes the shown space's current name, which a rename changes.
    pub(crate) fn name(&mut self, snapshot: &ClientShellSnapshot) {
        if let Some((_, kept)) = &self.shown {
            let label = workspace_label_by_id(snapshot, kept);
            if self.label.as_deref() != label {
                self.label = label.map(str::to_owned);
            }
        }
    }

    fn restoring(&mut self) {
        self.restoring = Some(Instant::now());
        // Cleared so the restore itself does not excuse the next foreign space.
        self.asked = None;
        self.fenced = None;
    }
}

impl HerdrWindow {
    /// Follows the space the snapshot just taken focuses when the window asked
    /// for it or its own space is gone, and otherwise asks for its space back.
    pub(crate) fn keep_space(&mut self, cx: &mut Context<Self>) {
        if self.follow_closed_space(cx) {
            return;
        }
        let now = Instant::now();
        self.kept_space
            .observe_activation(self.live.activation.as_ref(), now);
        let Some(snapshot) = &self.live.snapshot else {
            return;
        };
        let Some(focused) = snapshot.focused_workspace_id.clone() else {
            return;
        };
        let boot = snapshot.boot_id.clone();
        let exists = |kept: &str| {
            snapshot
                .workspaces
                .iter()
                .any(|workspace| workspace.workspace_id == kept)
        };
        match self.kept_space.decide((&boot, &focused), exists, now) {
            Keep::Wait => {}
            Keep::Restore(kept)
                if self.request_focus_change(
                    "Keep space",
                    Some(NavigationTarget::Workspace(kept.clone())),
                    |handle, boot| handle.focus_workspace(boot, &kept),
                ) =>
            {
                self.kept_space.restoring();
            }
            Keep::Accept | Keep::Restore(_) => {
                self.kept_space.accept(&boot, &focused);
                if let Some(snapshot) = &self.live.snapshot {
                    self.kept_space.name(snapshot);
                }
            }
        }
    }

    /// Moves the window to another device's space of the same name when the
    /// one it shows closed, so its list keeps those tabs.
    fn follow_closed_space(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.lists_every_device() {
            return false;
        }
        let Some((device, space)) = self
            .live
            .snapshot
            .as_ref()
            .filter(|snapshot| !self.asked_for_open_space(snapshot))
            .and_then(|snapshot| self.kept_space.closed(snapshot))
            .and_then(|label| self.namesake_elsewhere(label))
        else {
            return false;
        };
        self.move_to_device(&device, Some(NavigationTarget::Workspace(&space)), cx)
    }

    /// Whether the window's last focus request names something this device
    /// still has, as a click on another space while its own closes does.
    fn asked_for_open_space(&self, snapshot: &ClientShellSnapshot) -> bool {
        let asked = self.live.activation.as_ref().and_then(|a| a.focus.as_ref());
        asked.is_some_and(|target| match target.as_deref() {
            NavigationTarget::Workspace(id) => workspace_label_by_id(snapshot, id).is_some(),
            NavigationTarget::Tab(id) => snapshot.tabs.iter().any(|tab| tab.tab_id == id),
            NavigationTarget::Pane(id) => snapshot.panes.iter().any(|pane| pane.pane_id == id),
        })
    }
}
