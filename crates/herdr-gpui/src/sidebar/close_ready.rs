//! A close suggestion for a tab whose work is over. Another program sets the
//! token: the agent through the `close-ready` command, or Jarvis after it
//! reads the session. The tab's row offers it on a line of its own, with the
//! reason, a check that asks to close the tab and a cross that keeps it. The
//! agents list shows the same suggestion as a pill.

use super::{
    glyph_width, label_text,
    row::TAG_SCALE,
    row_answer::{self, on_device},
    tokens::{ResolvedToken, TextRole, TokenKind},
};
use crate::{
    HerdrWindow,
    browser::Pick,
    config::{FontConfig, Theme, TokenStyle},
    teleport::Host,
};
use gpui::{prelude::*, *};
use herdr_board::agent_token;
use herdr_client::protocol::{AgentStatus, ClientShellAgent};

const TOKEN: &str = "close_ready";
/// The answer that keeps the tab: the seq the suggestion was made at.
const KEPT: &str = "close_kept";
/// The reporter both tokens are written under.
const SOURCE: &str = "close-ready";
const LABEL: &str = "close";
const CLOSE_HINT: &str = "Close tab";
const KEEP_HINT: &str = "Keep tab open";
/// The reason comes from outside the app, so the row and the tooltip show a
/// bounded part.
const NOTE_LIMIT: usize = 120;
const PADDING: f32 = 4.;
/// The line is read as text, so its color keeps text contrast on every fill.
const TEXT_RATIO: f32 = 4.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CloseReady<'a> {
    pub(super) pane: &'a str,
    pub(super) seq: u64,
    note: Option<&'a str>,
}

impl<'a> CloseReady<'a> {
    /// The agent's suggestion, or `None` when it has none, the suggestion is
    /// stale or unreadable, or the tab was kept at this seq.
    pub(super) fn of(agent: &'a ClientShellAgent) -> Option<Self> {
        if !matches!(agent.agent_status, AgentStatus::Idle | AgentStatus::Done) {
            return None;
        }
        let seq = agent.state_change_seq;
        let kept = agent_token(agent, KEPT).and_then(seq_and_rest);
        if kept.is_some_and(|(kept, _)| kept == seq) {
            return None;
        }
        let (at, note) = seq_and_rest(agent_token(agent, TOKEN)?)?;
        (at == seq).then_some(Self {
            pane: &agent.pane_id,
            seq,
            note: (!note.is_empty()).then_some(note),
        })
    }

    /// The first suggestion among the agents in tab `tab`.
    pub(super) fn in_tab(agents: &'a [ClientShellAgent], tab: &str) -> Option<Self> {
        agents
            .iter()
            .filter(|agent| agent.tab_id == tab)
            .find_map(Self::of)
    }

    /// The row's extra line: the word, then the reason. The word is a tag, so
    /// it stays whole while a long reason is cut.
    pub(super) fn line(self, theme: &Theme) -> Vec<ResolvedToken> {
        let style = TokenStyle {
            fg: Some(color(theme)),
            ..TokenStyle::default()
        };
        let word = ResolvedToken {
            kind: TokenKind::Tag(LABEL.into(), TextRole::Muted),
            style: TokenStyle {
                bold: Some(true),
                ..style
            },
        };
        let reason = self.note.map(|note| ResolvedToken {
            kind: TokenKind::Text(bounded(note).into(), TextRole::Muted),
            style,
        });
        std::iter::once(word).chain(reason).collect()
    }

    /// `action`, then the reason in full, which the row may have cut.
    fn hint(self, action: &str) -> SharedString {
        match self.note {
            Some(note) => format!("{action}\n{}", bounded(note)).into(),
            None => action.to_owned().into(),
        }
    }
}

/// A token value's leading seq and the text after it.
fn seq_and_rest(value: &str) -> Option<(u64, &str)> {
    let value = value.trim();
    let (seq, rest) = value.split_once(' ').unwrap_or((value, ""));
    // `u64::from_str` also takes a leading `+`, which the contract does not.
    if seq.is_empty() || !seq.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((seq.parse().ok()?, rest.trim()))
}

fn bounded(note: &str) -> String {
    let mut text: String = note.chars().take(NOTE_LIMIT).collect();
    if note.chars().nth(NOTE_LIMIT).is_some() {
        text.push('\u{2026}');
    }
    text
}

/// The suggestion's color: the theme's green, which no other line of a tab's
/// row uses, moved until it reads as text on every sidebar fill.
fn color(theme: &Theme) -> u32 {
    crate::contrast::ink_on_chrome(
        theme.palette[2],
        [theme.background, theme.surface, theme.active],
        TEXT_RATIO.max(theme.contrast.mark_ratio()),
    )
}

/// The pill's width: its word at the tag size, and a little room either side.
pub(super) fn width(font: &FontConfig) -> f32 {
    (LABEL.len() as f32 * glyph_width(font) * TAG_SCALE).ceil() + 2. * PADDING
}

impl HerdrWindow {
    /// Whether this window already kept the tab of `ready` open on device
    /// `endpoint`. The answer reaches the device's snapshot a moment after
    /// the click.
    pub(super) fn close_kept_here(&self, endpoint: usize, ready: CloseReady<'_>) -> bool {
        let key = (self.endpoints[endpoint].id.clone(), ready.pane.to_owned());
        self.close_kept.get(&key) == Some(&ready.seq)
    }

    /// The check and the cross for `ready` on row `key` of device `endpoint`.
    /// The check asks to close `tab`, and the cross keeps it.
    pub(super) fn close_ready_controls(
        &self,
        key: &str,
        endpoint: usize,
        tab: &str,
        ready: CloseReady<'_>,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let tab = tab.to_owned();
        let close = row_answer::button(
            format!("close-accept-{key}"),
            row_answer::CHECK,
            color(theme),
            ready.hint(CLOSE_HINT),
            size,
            theme,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.ask_session_close(Pick::Herdr(tab.clone()), window, cx);
        }));
        let (pane, seq) = (ready.pane.to_owned(), ready.seq);
        let keep = row_answer::button(
            format!("close-keep-{key}"),
            row_answer::CROSS,
            theme.muted,
            KEEP_HINT.into(),
            size,
            theme,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.keep_tab_open(endpoint, &pane, seq, cx);
        }));
        row_answer::pair(format!("close-ready-{key}"), close, keep)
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
        let hint = ready.hint(CLOSE_HINT);
        let selector = format!("close-ready-{key}");
        let tab = tab.to_owned();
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
            .child(label_text(LABEL))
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
                this.ask_session_close(Pick::Herdr(tab.clone()), window, cx);
            }))
    }

    /// Records that the tab stays open at `seq`, on the device and here, and
    /// withdraws the suggestion. The record lasts until the agent's next
    /// turn, so whoever suggested the close does not ask again before then.
    fn keep_tab_open(&mut self, endpoint: usize, pane: &str, seq: u64, cx: &mut Context<Self>) {
        let Some(device) = self.endpoints.get(endpoint) else {
            return;
        };
        let (pane_id, kept) = (pane.to_owned(), format!("{KEPT}={seq}"));
        on_device(&device.connection.target, "a close answer", move |_| {
            keep_line(&pane_id, &kept)
        });
        self.close_kept
            .insert((device.id.clone(), pane.to_owned()), seq);
        cx.notify();
    }
}

/// The script line that writes the kept answer `kept`, `name=value`, on
/// `pane` and clears the suggestion it answers.
fn keep_line(pane: &str, kept: &str) -> String {
    Host::herdr_line(&[
        "pane",
        "report-metadata",
        pane,
        "--source",
        SOURCE,
        "--token",
        kept,
        "--clear-token",
        TOKEN,
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
