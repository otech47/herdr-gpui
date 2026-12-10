//! The close pill a row shows once its agent reports its work done. Another
//! program sets the pane's `close_ready` metadata token to `<seq>` or
//! `<seq> <note>`, and this app only reads it. The report holds while `seq` is
//! the agent's current `state_change_seq` and the agent is idle or done, so the
//! daemon's next state change retires it without anyone clearing it. The
//! Jarvis phone app reads the token by the same rule.

use super::{glyph_width, label_text, row::TAG_SCALE};
use crate::{HerdrWindow, browser::Pick, config::FontConfig};
use gpui::{prelude::*, *};
use herdr_client::protocol::{AgentStatus, ClientShellAgent};

const TOKEN: &str = "close_ready";
const LABEL: &str = "close";
const HINT: &str = "The agent reports this work is done";
/// The note comes from outside the app, so the tooltip shows a bounded part.
const NOTE_LIMIT: usize = 120;
const PADDING: f32 = 4.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CloseReady<'a> {
    note: Option<&'a str>,
}

impl<'a> CloseReady<'a> {
    /// The agent's report, or `None` when it has none or the report is stale
    /// or unreadable.
    pub(super) fn of(agent: &'a ClientShellAgent) -> Option<Self> {
        if !matches!(agent.agent_status, AgentStatus::Idle | AgentStatus::Done) {
            return None;
        }
        let (_, value) = agent.tokens.iter().find(|(name, _)| name == TOKEN)?;
        let value = value.trim();
        let (seq, note) = value.split_once(' ').unwrap_or((value, ""));
        // `u64::from_str` also takes a leading `+`, which the contract does not.
        if seq.is_empty() || !seq.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let note = note.trim();
        (seq.parse::<u64>().ok()? == agent.state_change_seq).then_some(Self {
            note: (!note.is_empty()).then_some(note),
        })
    }

    /// The first report among the agents in tab `tab`.
    pub(super) fn in_tab(agents: &'a [ClientShellAgent], tab: &str) -> Option<Self> {
        agents
            .iter()
            .filter(|agent| agent.tab_id == tab)
            .find_map(Self::of)
    }

    fn hint(self) -> SharedString {
        let Some(note) = self.note else {
            return HINT.into();
        };
        let mut text = format!("{HINT}\n");
        text.extend(note.chars().take(NOTE_LIMIT));
        if note.chars().nth(NOTE_LIMIT).is_some() {
            text.push('\u{2026}');
        }
        text.into()
    }
}

/// The pill's width: its word at the tag size, and a little room either side.
pub(super) fn width(font: &FontConfig) -> f32 {
    (LABEL.len() as f32 * glyph_width(font) * TAG_SCALE).ceil() + 2. * PADDING
}

impl HerdrWindow {
    /// The pill for `ready`, on the row `key` names. A click asks to close
    /// `tab` with the confirmation Command-W opens, and a press stays on the
    /// pill rather than focusing or lifting the row under it.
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
        let hint = ready.hint();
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
