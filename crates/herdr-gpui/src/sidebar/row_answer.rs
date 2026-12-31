//! The check and the cross that answer a line a tab's row offers: a new title
//! or a close suggestion. Both pairs take the same room and the same shape.

use super::{TitleAnswer, cell::RowContext, close_ready, tabs::lines::TabLine, trailing::Trailing};
use crate::{HerdrWindow, close_modal::Suggestion, config::Theme};
use gpui::{prelude::*, *};
use herdr_board::{Action, Button};

const CHECK: &str = "icons/check.svg";
const CROSS: &str = "icons/close.svg";
const GAP: f32 = 2.;
const ICON: f32 = 10.;

/// The room for the check and the cross, which sit on the offered line.
pub(super) fn trailing(cx: &RowContext<'_>) -> Trailing {
    Trailing::wide(cx, 2. * Trailing::new(cx).size + GAP)
}

impl HerdrWindow {
    /// The check and the cross that answer `offer`, a line of row `key`. The
    /// row stands for tab `tab` of device `endpoint`. A line without buttons
    /// has nothing to answer.
    pub(super) fn answers(
        &self,
        key: &str,
        endpoint: usize,
        tab: &str,
        offer: &TabLine,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let selector = match offer.buttons.first()?.action {
            Action::CloseAccept | Action::CloseDismiss => format!("close-ready-{key}"),
            Action::TitleAccept | Action::TitleDismiss => format!("title-request-{key}"),
        };
        let buttons = offer.buttons.iter().map(|answer| {
            let (name, icon, color, reason) = match answer.action {
                Action::CloseAccept => {
                    let color = close_ready::color(theme);
                    ("close-accept", CHECK, color, offer.text())
                }
                Action::CloseDismiss => ("close-keep", CROSS, theme.muted, None),
                Action::TitleAccept => ("title-accept", CHECK, theme.muted, None),
                Action::TitleDismiss => ("title-reject", CROSS, theme.muted, None),
            };
            let hint = close_ready::hint(&answer.label, reason.map(AsRef::as_ref));
            let (tab, answer) = (tab.to_owned(), answer.clone());
            button(format!("{name}-{key}"), icon, color, hint, size, theme)
                .capture_any_mouse_down(crate::activity::control(name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.answer(endpoint, &tab, &answer, window, cx);
                }))
        });
        let pair = div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .gap(px(GAP))
            .children(buttons);
        Some(pair)
    }

    /// The check of a close suggestion opens the dialog that asks first.
    fn answer(
        &mut self,
        endpoint: usize,
        tab: &str,
        button: &Button,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pane, offer) = (&button.pane_id, &button.offer);
        match button.action {
            Action::CloseAccept => {
                let suggestion = Suggestion {
                    pane: pane.clone(),
                    offer: offer.clone(),
                };
                self.ask_suggested_close(tab, suggestion, window, cx);
            }
            Action::CloseDismiss => self.keep_tab_open(endpoint, pane, offer, cx),
            Action::TitleAccept => {
                self.answer_title(endpoint, pane, offer, TitleAnswer::Accept, cx);
            }
            Action::TitleDismiss => {
                self.answer_title(endpoint, pane, offer, TitleAnswer::Reject, cx);
            }
        }
    }
}

/// One square button of the pair: `icon` in `color`, with `hint` as its
/// tooltip. A press stays on the button, so the row under it neither
/// navigates nor starts a drag. The caller adds the click.
fn button(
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
