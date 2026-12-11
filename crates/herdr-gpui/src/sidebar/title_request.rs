//! A title an agent asks for, offered on its tab's row under the current one.
//! The check accepts it and the cross rejects it. The agent's session-title
//! hook sets the request on the session's Mac and, on the session's next
//! prompt, applies an accepted title and clears both tokens.
//!
//! The refresh icon on a hovered Claude tab asks its agent for a new title.
//! The hook passes the ask on at the session's next prompt.

use super::{
    cell::RowContext,
    layout::ROW_GROUP,
    tokens::{ResolvedToken, TextRole, TokenKind},
    trailing::Trailing,
};
use crate::{HerdrWindow, config::TokenStyle};
use gpui::{prelude::*, *};
use herdr_board::{TITLE_ANSWER, TITLE_REFRESH, TITLE_REQUEST, agent_token};
use herdr_client::{ConnectTarget, protocol::ClientShellAgent};

/// The reporter the hook writes under, so it can clear the answer too.
const SOURCE: &str = "session-title";
const GAP: f32 = 2.;
/// How long a click counts as an ask before the device's snapshot shows it.
const REFRESH_SETTLE: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Accept,
    Reject,
}

impl Answer {
    fn word(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Reject => "reject",
        }
    }
}

/// A request that has no answer yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TitleRequest<'a> {
    pub(super) pane: &'a str,
    pub(super) title: &'a str,
}

impl<'a> TitleRequest<'a> {
    pub(super) fn of(agent: &'a ClientShellAgent) -> Option<Self> {
        if agent_token(agent, TITLE_ANSWER).is_some() {
            return None;
        }
        Some(Self {
            pane: &agent.pane_id,
            title: agent_token(agent, TITLE_REQUEST)?,
        })
    }

    /// The first request among the agents in tab `tab`.
    pub(super) fn in_tab(agents: &'a [ClientShellAgent], tab: &str) -> Option<Self> {
        agents
            .iter()
            .filter(|agent| agent.tab_id == tab)
            .find_map(Self::of)
    }

    /// The row's extra line, which names the offered title.
    pub(super) fn line(self) -> Vec<ResolvedToken> {
        vec![ResolvedToken {
            kind: TokenKind::Text(format!("rename to {}", self.title).into(), TextRole::Muted),
            style: TokenStyle::default(),
        }]
    }
}

/// The room for the check and the cross, which sit on the line [`TitleRequest::line`] adds.
pub(super) fn trailing(cx: &RowContext<'_>) -> Trailing {
    Trailing::wide(cx, 2. * Trailing::new(cx).size + GAP)
}

impl HerdrWindow {
    /// Whether this window already answered `request` on device `endpoint`.
    /// The answer reaches the device's snapshot a moment after the click.
    pub(super) fn title_answered(&self, endpoint: usize, request: TitleRequest<'_>) -> bool {
        self.title_answers
            .get(&(self.endpoints[endpoint].id.clone(), request.pane.to_owned()))
            .is_some_and(|(title, _)| title == request.title)
    }

    /// The title this window accepted for `agent`, while its request stands.
    pub(super) fn title_accepted_here<'a>(
        &self,
        endpoint: usize,
        agent: &'a ClientShellAgent,
    ) -> Option<&'a str> {
        let title = agent_token(agent, TITLE_REQUEST)?;
        let key = (self.endpoints[endpoint].id.clone(), agent.pane_id.clone());
        matches!(self.title_answers.get(&key), Some((answered, Answer::Accept)) if answered == title)
            .then_some(title)
    }

    /// The check and the cross for `request` on row `key` of device `endpoint`.
    pub(super) fn title_request_controls(
        &self,
        key: &str,
        endpoint: usize,
        request: TitleRequest<'_>,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selector = format!("title-request-{key}");
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap(px(GAP))
            .child(self.title_answer_button(key, endpoint, request, Answer::Accept, size, cx))
            .child(self.title_answer_button(key, endpoint, request, Answer::Reject, size, cx))
    }

    fn title_answer_button(
        &self,
        key: &str,
        endpoint: usize,
        request: TitleRequest<'_>,
        answer: Answer,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (muted, foreground, surface) =
            (self.theme.muted, self.theme.foreground, self.theme.surface);
        let selector = format!("title-{}-{key}", answer.word());
        // The row cuts a long title, so the check's tooltip names it in full.
        let (icon, hint): (_, SharedString) = match answer {
            Answer::Accept => (
                "icons/check.svg",
                format!("Rename to {}", request.title).into(),
            ),
            Answer::Reject => ("icons/close.svg", "Keep the current name".into()),
        };
        let (pane, title) = (request.pane.to_owned(), request.title.to_owned());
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
            .child(svg().path(icon).size(px(10.)).text_color(rgb(muted)))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::usage::Hint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.answer_title(endpoint, &pane, &title, answer, cx);
            }))
    }

    /// Whether a new title was asked for `agent`, and the hook has not passed
    /// the ask on to it yet.
    pub(super) fn title_refresh_pending(&self, endpoint: usize, agent: &ClientShellAgent) -> bool {
        agent_token(agent, TITLE_REFRESH).is_some()
            || self
                .title_refreshes
                .get(&(self.endpoints[endpoint].id.clone(), agent.pane_id.clone()))
                .is_some_and(|asked| asked.elapsed() < REFRESH_SETTLE)
    }

    /// The refresh icon on row `key`, shown while the row is hovered or an
    /// ask is pending. `fill` is the row's color at rest and hovered, which
    /// the icon's square paints over the label's end.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn title_refresh_button(
        &self,
        key: &str,
        endpoint: usize,
        pane: &str,
        pending: bool,
        fill: (u32, u32),
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (muted, foreground, surface) =
            (self.theme.muted, self.theme.foreground, self.theme.surface);
        let (rest, hovered) = fill;
        let pressed = crate::config::mix(hovered, foreground, 14);
        let selector = format!("title-refresh-{key}");
        let hint: SharedString = if pending {
            "A new name is offered after your next prompt".into()
        } else {
            "Ask for a new name".into()
        };
        let pane = pane.to_owned();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded(px(crate::config::corners::SMALL))
            .bg(rgb(rest))
            .when(!pending, |button| button.opacity(0.))
            .group_hover(ROW_GROUP, move |button| button.bg(rgb(hovered)).opacity(1.))
            .hover(move |button| button.bg(rgb(pressed)))
            .cursor_pointer()
            .child(
                svg()
                    .path("icons/refresh.svg")
                    .size(px(11.))
                    .text_color(rgb(if pending { foreground } else { muted })),
            )
            .tooltip(move |_, cx| {
                cx.new(|_| crate::usage::Hint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if !pending {
                    this.ask_title(endpoint, &pane, cx);
                }
            }))
    }

    fn ask_title(&mut self, endpoint: usize, pane: &str, cx: &mut Context<Self>) {
        let Some(device) = self.endpoints.get(endpoint) else {
            return;
        };
        send(
            &device.connection.target,
            pane,
            &format!("{TITLE_REFRESH}=asked"),
        );
        self.title_refreshes.insert(
            (device.id.clone(), pane.to_owned()),
            std::time::Instant::now(),
        );
        cx.notify();
    }

    fn answer_title(
        &mut self,
        endpoint: usize,
        pane: &str,
        title: &str,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.endpoints.get(endpoint) else {
            return;
        };
        send(
            &device.connection.target,
            pane,
            &format!("{TITLE_ANSWER}={}", answer.word()),
        );
        self.title_answers.insert(
            (device.id.clone(), pane.to_owned()),
            (title.to_owned(), answer),
        );
        cx.notify();
    }
}

/// Writes `token`, `name=value`, on the pane, on the device that runs it.
fn send(target: &ConnectTarget, pane: &str, token: &str) {
    if cfg!(test) {
        return;
    }
    let host = match crate::teleport::Host::new(target) {
        Ok(host) => host,
        Err(error) => {
            tracing::warn!(category = "title-request", %error, "cannot reach the device to answer a title request");
            return;
        }
    };
    let line = crate::teleport::Host::herdr_line(&[
        "pane",
        "report-metadata",
        pane,
        "--source",
        SOURCE,
        "--token",
        token,
    ]);
    let spawned = std::thread::Builder::new()
        .name("herdr-title-answer".into())
        .spawn(move || {
            let cancelled = std::sync::atomic::AtomicBool::new(false);
            if let Err(error) = host.capture(&line, &cancelled) {
                tracing::warn!(category = "title-request", %error, "could not send a title answer");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(category = "title-request", %error, "could not start a title answer");
    }
}
