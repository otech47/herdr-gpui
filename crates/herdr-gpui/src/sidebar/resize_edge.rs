//! The grip that resizes the expanded sidebar. It reaches further toward the
//! terminal than into the sidebar, so the pointer finds it coming from either
//! side.

use super::SidebarDrag;
use crate::HerdrWindow;
use gpui::{prelude::*, *};

/// How far the grip reaches into the sidebar.
const INSIDE: f32 = 6.;
/// How far it reaches toward the terminal. The terminal keeps at least this
/// gap beside the expanded sidebar, so a press at a line's start selects text.
pub(crate) const REACH: f32 = 10.;

impl HerdrWindow {
    pub(crate) fn sidebar_resize_edge(&self, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("sidebar-resize")
            .debug_selector(|| "sidebar-resize".into())
            .absolute()
            .left(px(width - INSIDE))
            .top_0()
            .h_full()
            .w(px(INSIDE + REACH))
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(|s| s.bg(rgba(crate::panel_resize::RESIZE_HOVER)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.sidebar_modified = true;
                    if event.click_count == 2 {
                        this.sidebar_drag = None;
                        this.sidebar_width = None;
                        this.save_sidebar_width();
                    } else {
                        this.sidebar_drag = Some(SidebarDrag::Width {
                            start: f32::from(event.position.x),
                            width,
                        });
                    }
                    cx.notify();
                }),
            )
    }
}
