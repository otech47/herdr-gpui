//! The hover the sidebar's clickable header and footer controls share: the
//! pointer, and the background the device footer's buttons take.

use crate::config::Theme;
use gpui::{prelude::*, *};

/// How far the hover background reaches past a text control's text.
pub(super) const PAD_X: f32 = 4.;
const PAD_Y: f32 = 1.;

/// The gap between two text controls, so their hover backgrounds stay apart.
pub(super) const GAP: f32 = 2. * PAD_X + 2.;

/// A word such as "new tab" or "menu". The padding hangs into the space
/// around it, so the text stays where the layout puts it.
pub(super) fn text_control(control: Stateful<Div>, theme: &Theme) -> Stateful<Div> {
    icon_control(control, theme)
        .px(px(PAD_X))
        .mx(px(-PAD_X))
        .py(px(PAD_Y))
        .my(px(-PAD_Y))
}

/// A control that is an icon, already sized and centered by the caller.
pub(super) fn icon_control(control: Stateful<Div>, theme: &Theme) -> Stateful<Div> {
    let (active, foreground) = (theme.active, theme.foreground);
    control
        .cursor_pointer()
        .rounded(px(crate::config::corners::SMALL))
        .hover(move |style| style.bg(rgb(active)).text_color(rgb(foreground)))
}

/// A muted icon that brightens while the control named `group` is hovered.
/// An svg paints with its own color, so the control's hover color does not reach it.
pub(super) fn icon(path: &'static str, size: f32, group: &str, theme: &Theme) -> Svg {
    let foreground = theme.foreground;
    svg()
        .path(path)
        .size(px(size))
        .text_color(rgb(theme.muted))
        .group_hover(SharedString::from(group.to_owned()), move |style| {
            style.text_color(rgb(foreground))
        })
}
