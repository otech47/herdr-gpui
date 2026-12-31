//! A title an agent asks for, offered on its tab's row under the current one.
//! The check accepts it and the cross rejects it. The agent's session-title
//! hook sets the request on the session's Mac and, on the session's next
//! prompt, applies an accepted title and clears both tokens.
//!
//! The refresh icon on a hovered Claude tab has the session-title script on
//! the session's Mac name the session, and offers that name the same way.

use super::{
    device_answer::{on_device, shows, while_offered},
    layout::ROW_GROUP,
};
use crate::{HerdrWindow, teleport::Host};
use gpui::{prelude::*, *};
use herdr_board::{TITLE_ANSWER, TITLE_REFRESH, TITLE_REQUEST, TitleRequest, agent_token};
use herdr_client::{protocol::ClientShellAgent, shell_quote};

/// The reporter the hook writes under, so it can clear the answer too.
const SOURCE: &str = "session-title";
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

    /// Whether the session-title script is naming `agent`'s session.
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
            "Finding a new name".into()
        } else {
            "Suggest a new name".into()
        };
        let pane = pane.to_owned();
        div()
            .id(SharedString::from(selector.clone()))
            .capture_any_mouse_down(crate::activity::control("title-refresh"))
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
                    this.refresh_title(endpoint, &pane, cx);
                }
            }))
    }

    fn refresh_title(&mut self, endpoint: usize, pane: &str, cx: &mut Context<Self>) {
        let Some(device) = self.endpoints.get(endpoint) else {
            return;
        };
        let pane_id = pane.to_owned();
        let target = &device.connection.target;
        let line = move |host: &Host| refresh_line(&pane_id, host.session());
        on_device(target, "a title refresh", line, cx).detach();
        self.title_refreshes.insert(
            (device.id.clone(), pane.to_owned()),
            std::time::Instant::now(),
        );
        cx.notify();
    }

    pub(super) fn answer_title(
        &mut self,
        endpoint: usize,
        pane: &str,
        title: &str,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let script = while_offered(pane, &stands(title), &answer_line(pane, answer));
        self.answer_on_device(
            endpoint,
            pane,
            script,
            |this| &mut this.title_answers,
            (title.to_owned(), answer),
            cx,
        );
    }
}

/// Whether the agent on the device still asks for `title`, with no answer yet.
fn stands(title: &str) -> String {
    let title = serde_json::Value::from(title);
    let asked = shows(&format!("\"{TITLE_REQUEST}\":{title}"));
    let answered = shows(&format!("\"{TITLE_ANSWER}\":"));
    format!("{asked} && ! {answered}")
}

fn answer_line(pane: &str, answer: Answer) -> String {
    Host::herdr_line(&[
        "pane",
        "report-metadata",
        pane,
        "--source",
        SOURCE,
        "--token",
        &format!("{TITLE_ANSWER}={}", answer.word()),
    ])
}

/// The script line that has the device's session-title script name the
/// session in `pane` and offer the name as a title request.
fn refresh_line(pane: &str, session: Option<&str>) -> String {
    let session = session
        .map(|session| format!(" --session {}", shell_quote(session)))
        .unwrap_or_default();
    format!(
        "python3 \"$HOME/.agents/hooks/session-title.py\" refresh {}{session}\n",
        shell_quote(pane)
    )
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn a_title_is_answered_only_while_the_agent_asks_for_it() {
        use super::{Answer, answer_line, stands};
        use crate::sidebar::device_answer::{tests::FakeDevice, while_offered};
        use serde_json::json;
        let title = r#"Fix "it's" \ a * [z] née"#;
        for (tokens, answered) in [
            (json!({"title_request": title}), true),
            (json!({"title_request": format!("{title} again")}), false),
            (json!({"title_request": "Another name"}), false),
            (
                json!({"title_request": title, "title_answer": "reject"}),
                false,
            ),
            (json!({}), false),
        ] {
            let device = FakeDevice::new(7, tokens.clone());
            let line = answer_line("p0", Answer::Accept);
            let script = while_offered("p0", &stands(title), &line);
            assert!(device.run(&script).is_some());
            let written = "pane report-metadata p0 --source session-title \
                           --token title_answer=accept\n";
            let expected = answered.then_some(written);
            assert_eq!(device.reported().as_deref(), expected, "{tokens}");
        }
    }

    #[test]
    fn the_refresh_line_names_the_pane_and_the_herdr_session() {
        let line = super::refresh_line("w2:p6", Some("work"));
        assert!(line.starts_with("python3 \"$HOME/.agents/hooks/session-title.py\" refresh "));
        assert!(line.contains("w2:p6") && line.contains("--session") && line.contains("work"));
        assert!(!super::refresh_line("w2:p6", None).contains("--session"));
    }
}
