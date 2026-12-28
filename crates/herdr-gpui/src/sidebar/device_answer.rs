//! The user's answer to what a tab offers, written on the device that runs
//! the tab. The daemon takes a token whatever its agent offers by then, so
//! the script that writes an answer looks at the agent first.

use crate::{HerdrWindow, teleport::Host};
use gpui::{App, Context, Task};
use herdr_client::{ConnectTarget, shell_quote};
use std::{collections::HashMap, sync::atomic::AtomicBool};

/// What the script prints once the answer is written.
const WRITTEN: &str = "written\n";

/// One kind of answer this window gave, by device id and pane.
type Answers<V> = HashMap<(String, String), V>;

/// The script that runs the line `write` if the agent in `pane` still makes
/// the offer. `stands` says so, a shell condition made of [`shows`].
pub(super) fn while_offered(pane: &str, stands: &str, write: &str) -> String {
    let agent = Host::herdr_line(&["agent", "get", pane]);
    let write = write.trim_end();
    format!(
        r#"agent=$({agent})
shows() {{ case $agent in *"$1"*) ;; *) return 1 ;; esac; }}
if {stands}; then
{write} >/dev/null
printf {}
fi
"#,
        shell_quote(WRITTEN)
    )
}

/// The condition that `text` stands in the agent's JSON, which the command
/// prints without spaces.
pub(super) fn shows(text: &str) -> String {
    format!("shows {}", shell_quote(text))
}

/// Runs the script `body` builds on the device behind `target`, off the UI
/// thread, and gives what it printed, or `None` when it failed. `what` names
/// the job in the log.
pub(super) fn on_device(
    target: &ConnectTarget,
    what: &'static str,
    body: impl FnOnce(&Host) -> String + Send + 'static,
    cx: &App,
) -> Task<Option<Vec<u8>>> {
    #[cfg(not(test))]
    let host = Host::new(target);
    // A test that brings no device has every answer written.
    #[cfg(test)]
    let Some(host) = tests::host(target, cx) else {
        return Task::ready(Some(WRITTEN.into()));
    };
    let host = match host {
        Ok(host) => host,
        Err(error) => {
            tracing::warn!(category = "row-answer", %error, "cannot reach the device for {what}");
            return Task::ready(None);
        }
    };
    cx.background_executor().spawn(async move {
        let printed = host.capture(&body(&host), &AtomicBool::new(false));
        if let Err(error) = &printed {
            tracing::warn!(category = "row-answer", %error, "could not run {what}");
        }
        printed.ok()
    })
}

impl HerdrWindow {
    /// Shows `answer` at once and has `script`, from [`while_offered`], write
    /// it on the device. An answer that was not written is taken back, so the
    /// row shows what the agent offers.
    pub(super) fn answer_on_device<V: Clone + PartialEq + 'static>(
        &mut self,
        endpoint: usize,
        pane: &str,
        script: String,
        answers: fn(&mut Self) -> &mut Answers<V>,
        answer: V,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.endpoints.get(endpoint) else {
            return;
        };
        let target = &device.connection.target;
        let printed = on_device(target, "an answer", |_| script, cx);
        let key = (device.id.clone(), pane.to_owned());
        answers(self).insert(key.clone(), answer.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let printed = printed.await;
            if printed.is_some_and(|printed| printed.ends_with(WRITTEN.as_bytes())) {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                // The user may have answered a newer offer in the meantime.
                if answers(this).get(&key) == Some(&answer) {
                    answers(this).remove(&key);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(super) mod tests;
