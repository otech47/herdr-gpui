//! The Jarvis icon on the row of a tab that works on a request, which shows
//! the request in the panel.

use super::control;
use crate::HerdrWindow;
use gpui::{prelude::*, *};

impl HerdrWindow {
    pub(super) fn jarvis_button(
        &self,
        key: &str,
        id: &str,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        let selector = format!("jarvis-open-{key}");
        let id = id.to_owned();
        control::icon_control(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone()),
            &self.theme,
        )
        .group("jarvis-open")
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .child(control::icon(
            "icons/jarvis.svg",
            12.,
            "jarvis-open",
            &self.theme,
        ))
        .tooltip(move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: "Show the request".into(),
                foreground,
                surface,
            })
            .into()
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_jarvis(&id, window, cx);
        }))
    }
}
