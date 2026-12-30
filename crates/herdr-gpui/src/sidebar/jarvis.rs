//! What opens the Jarvis panel from the tabs list: the icon on the row of a
//! tab that works on a request, which shows the request, and the line of a
//! project, which shows the project.

use super::{control, label_text, rail::Hint};
use crate::{HerdrWindow, jarvis::panel::Open};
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
        let open = Open::Request(id.to_owned());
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
            this.open_jarvis(open.clone(), window, cx);
        }))
    }

    /// A project's name on its line. A press leaves the tab in front alone.
    pub(super) fn jarvis_project(&self, name: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let selector = format!("jarvis-project-{name}");
        let open = Open::Project(name.to_owned());
        control::text_control(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone()),
            &self.theme,
        )
        .min_w_0()
        .truncate()
        .child(label_text(name))
        .tooltip(Hint::new(&self.theme).with(format!("Open {name} in Jarvis")))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_jarvis(open.clone(), window, cx);
        }))
    }
}
