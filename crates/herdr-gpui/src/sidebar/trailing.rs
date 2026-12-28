//! A control at a row's trailing edge: the room it takes from the row's label
//! budget, and the spot in that room, on the row's first line, it is placed at.

use super::{cell::RowContext, line_height};
use gpui::{Div, Stateful, Styled, px};

pub(super) struct Trailing {
    pub(super) size: f32,
    width: f32,
    right: f32,
    top: f32,
    reserve: f32,
}

impl Trailing {
    /// A square control, as tall as the row's first line allows.
    pub(super) fn new(cx: &RowContext<'_>) -> Self {
        let look = cx.look;
        let line = line_height(cx.font);
        let size = line.min(18.);
        Self {
            size,
            width: size,
            right: look.content_x(),
            top: look.row_padding() + look.spacing() / 2. + (line - size) / 2.,
            reserve: size + look.density.gap(),
        }
    }

    /// A control as tall as the square one and `width` wide.
    pub(super) fn wide(cx: &RowContext<'_>, width: f32) -> Self {
        Self {
            width,
            reserve: width + cx.look.density.gap(),
            ..Self::new(cx)
        }
    }

    /// The same control on line `index` of the row, lines stacking with no gap.
    pub(super) fn on_line(self, index: usize, cx: &RowContext<'_>) -> Self {
        Self {
            top: self.top + index as f32 * line_height(cx.font),
            ..self
        }
    }

    /// A square control just left of this one. It takes no room from the
    /// label, so it covers the label's end while it shows.
    pub(super) fn left_of(&self, cx: &RowContext<'_>) -> Self {
        Self {
            right: self.right + self.width + cx.look.density.gap() / 2.,
            reserve: 0.,
            ..Self::new(cx)
        }
    }

    /// A square control just left of this one that always shows, so it keeps
    /// its own room next to this one's.
    pub(super) fn beside(&self, cx: &RowContext<'_>) -> Self {
        let left = self.left_of(cx);
        Self {
            reserve: self.reserve + left.width + cx.look.density.gap() / 2.,
            ..left
        }
    }

    /// Whichever of `self` and `other` takes more room from the label.
    pub(super) fn wider<'t>(&'t self, other: &'t Self) -> &'t Self {
        if other.reserve > self.reserve {
            other
        } else {
            self
        }
    }

    /// The row's context with the control's room taken off the width its
    /// label budget is measured from, so the row's own columns end before it.
    pub(super) fn context<'a>(&self, cx: &RowContext<'a>) -> RowContext<'a> {
        RowContext {
            width: cx.width - self.reserve,
            ..*cx
        }
    }

    /// `control` in the reserved room. The row is positioned, so its own
    /// edge is the reference.
    pub(super) fn place(&self, control: Stateful<Div>) -> Stateful<Div> {
        control
            .absolute()
            .right(px(self.right))
            .top(px(self.top))
            .w(px(self.width))
            .h(px(self.size))
    }
}
