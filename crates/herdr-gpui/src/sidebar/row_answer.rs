//! The check and the cross that answer a line a tab's row offers: a new title
//! or a close suggestion. Both pairs take the same room and the same shape,
//! and each answer is written on the device that runs the tab.

use super::{cell::RowContext, trailing::Trailing};
use crate::{config::Theme, teleport::Host};
use gpui::{prelude::*, *};
use herdr_client::ConnectTarget;

pub(super) const CHECK: &str = "icons/check.svg";
pub(super) const CROSS: &str = "icons/close.svg";
const GAP: f32 = 2.;
const ICON: f32 = 10.;

/// The room for the check and the cross, which sit on the offered line.
pub(super) fn trailing(cx: &RowContext<'_>) -> Trailing {
    Trailing::wide(cx, 2. * Trailing::new(cx).size + GAP)
}

/// The pair, which answers to `selector`.
pub(super) fn pair(selector: String, check: Stateful<Div>, cross: Stateful<Div>) -> Stateful<Div> {
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(check)
        .child(cross)
}

/// One square button of the pair: `icon` in `color`, with `hint` as its
/// tooltip. A press stays on the button, so the row under it neither
/// navigates nor starts a drag. The caller adds the click.
pub(super) fn button(
    selector: String,
    icon: &'static str,
    color: u32,
    hint: SharedString,
    size: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let (foreground, surface) = (theme.foreground, theme.surface);
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(crate::config::corners::SMALL))
        .hover(move |button| button.bg(rgba((foreground << 8) | 0x24)))
        .cursor_pointer()
        .child(svg().path(icon).size(px(ICON)).text_color(rgb(color)))
        .tooltip(move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: hint.clone(),
                foreground,
                surface,
            })
            .into()
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Runs the script `body` builds on the device behind `target`, off the UI
/// thread. `what` names the job in the log when it fails.
pub(super) fn on_device(
    target: &ConnectTarget,
    what: &'static str,
    body: impl FnOnce(&Host) -> String + Send + 'static,
) {
    if cfg!(test) {
        return;
    }
    let host = match Host::new(target) {
        Ok(host) => host,
        Err(error) => {
            tracing::warn!(category = "row-answer", %error, "cannot reach the device for {what}");
            return;
        }
    };
    let spawned = std::thread::Builder::new()
        .name("herdr-row-answer".into())
        .spawn(move || {
            let cancelled = std::sync::atomic::AtomicBool::new(false);
            if let Err(error) = host.capture(&body(&host), &cancelled) {
                tracing::warn!(category = "row-answer", %error, "could not run {what}");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(category = "row-answer", %error, "could not start {what}");
    }
}
