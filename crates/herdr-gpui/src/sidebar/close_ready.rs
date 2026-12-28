//! A close suggestion for a tab whose work is over. Another program sets the
//! token: the agent through the `close-ready` command, or Jarvis after it
//! reads the session. The tab's row offers it on a line of its own, with the
//! reason, a check that asks to close the tab and a cross that keeps it. The
//! agents list shows the same suggestion as a pill.

use super::{
    device_answer::{shows, while_offered},
    glyph_width, label_text,
    row::TAG_SCALE,
};
use crate::{
    HerdrWindow,
    close_modal::Suggestion,
    config::{FontConfig, Theme},
    teleport::Host,
};
use gpui::{prelude::*, *};
use herdr_board::{CLOSE_KEPT, CLOSE_READY, CloseReady};

/// The reporter both tokens are written under.
const SOURCE: &str = "close-ready";
const PADDING: f32 = 4.;
/// The line is read as text, so its color keeps text contrast on every fill.
const TEXT_RATIO: f32 = 4.5;

/// `action`, then the reason in full, which the row may have cut.
pub(super) fn hint(action: &str, reason: Option<&str>) -> SharedString {
    match reason {
        Some(reason) => format!("{action}\n{reason}").into(),
        None => action.to_owned().into(),
    }
}

/// The suggestion's color: the theme's green, which no other line of a tab's
/// row uses, moved until it reads as text on every sidebar fill.
pub(super) fn color(theme: &Theme) -> u32 {
    crate::contrast::ink_on_chrome(
        theme.palette[2],
        [theme.background, theme.surface, theme.active],
        TEXT_RATIO.max(theme.contrast.mark_ratio()),
    )
}

/// The pill's width: its word at the tag size, and a little room either side.
pub(super) fn width(font: &FontConfig) -> f32 {
    (CloseReady::WORD.len() as f32 * glyph_width(font) * TAG_SCALE).ceil() + 2. * PADDING
}

impl HerdrWindow {
    /// Whether this window already kept the tab of `ready` open on device
    /// `endpoint`. The answer reaches the device's snapshot a moment after
    /// the click.
    pub(super) fn close_kept_here(&self, endpoint: usize, ready: CloseReady<'_>) -> bool {
        let key = (self.endpoints[endpoint].id.clone(), ready.pane.to_owned());
        self.close_kept
            .get(&key)
            .is_some_and(|offer| *offer == ready.offer())
    }

    /// The pill for `ready` on row `key`. A click asks to close `tab`, and a press stays on the pill.
    pub(super) fn close_ready_pill(
        &self,
        key: &str,
        tab: &str,
        ready: CloseReady<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let color = theme.ink(theme.palette[2]);
        let (foreground, surface) = (theme.foreground, theme.surface);
        let hint = hint(CloseReady::ACCEPT, ready.note().as_deref());
        let selector = format!("close-ready-{key}");
        let tab = tab.to_owned();
        let suggestion = Suggestion {
            pane: ready.pane.to_owned(),
            offer: ready.offer(),
        };
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::config::corners::SMALL))
            .bg(rgba((color << 8) | 0x20))
            .hover(move |pill| pill.bg(rgba((color << 8) | 0x40)))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(px(self.config.sidebar.size * TAG_SCALE))
            .text_color(rgb(color))
            .child(label_text(CloseReady::WORD))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::usage::Hint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.ask_suggested_close(&tab, suggestion.clone(), window, cx);
            }))
    }

    /// Withdraws the suggestion `offer`. It stays withdrawn until the agent's
    /// next turn.
    pub(super) fn keep_tab_open(
        &mut self,
        endpoint: usize,
        pane: &str,
        offer: &str,
        cx: &mut Context<Self>,
    ) {
        let script = while_offered(pane, &stands(offer), &keep_line(pane, offer));
        self.answer_on_device(
            endpoint,
            pane,
            script,
            |this| &mut this.close_kept,
            offer.to_owned(),
            cx,
        );
    }
}

/// Whether the suggestion stands on the device: the token is still there,
/// with or without a reason, and the agent's state has not changed since.
fn stands(offer: &str) -> String {
    let state = shows(&format!("\"state_change_seq\":{offer},"));
    let reason = shows(&format!("\"{CLOSE_READY}\":\"{offer} "));
    let bare = shows(&format!("\"{CLOSE_READY}\":\"{offer}\""));
    format!("{state} && {{ {reason} || {bare}; }}")
}

fn keep_line(pane: &str, offer: &str) -> String {
    Host::herdr_line(&[
        "pane",
        "report-metadata",
        pane,
        "--source",
        SOURCE,
        "--token",
        &format!("{CLOSE_KEPT}={offer}"),
        "--clear-token",
        CLOSE_READY,
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
