//! Lets the page that has the keyboard edit text with it.
//!
//! AppKit offers a key with Command, Control or Fn, which includes every arrow
//! key, to the window's views from the outside in, before the view with the
//! keyboard sees it. GPUI's view comes first there and takes the key for the
//! terminal, so a page would never see an arrow key or a paste. An event
//! monitor runs before that and gives the page the keys that edit text. The
//! app keeps its own shortcuts.
//!
//! `unsafe` is needed because `objc2-app-kit` marks the monitor's block and the
//! dispatch by selector as unchecked. gpui and wry offer no hook for either.
#![allow(unsafe_code)]

use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained, runtime::Sel, sel};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSView, NSWindow};
use objc2_web_kit::WKWebView;
use std::ptr::NonNull;
use wry::WebViewExtMacOS as _;

const RETURN: u16 = 36;
const TAB: u16 = 48;
const BACKSPACE: u16 = 51;
const HOME: u16 = 115;
const END: u16 = 119;

#[derive(Debug, PartialEq, Eq)]
enum Turn {
    /// AppKit delivers it, as if there were no monitor.
    App,
    Page,
    /// The page's own command, as the Edit menu sends it.
    Command(Sel),
}

/// Who gets a key while a page has the keyboard. `text` is what the key types
/// with Command held.
fn turn(flags: NSEventModifierFlags, key: u16, text: &str) -> Turn {
    let holds = |flag| flags.contains(flag);
    let shift = holds(NSEventModifierFlags::Shift);
    let function = holds(NSEventModifierFlags::Function);
    if !holds(NSEventModifierFlags::Command) {
        // WebKit types a character for these two in a field that cannot scroll.
        match (key, shift) {
            (HOME, false) => return Turn::Command(sel!(scrollToBeginningOfDocument:)),
            (END, false) => return Turn::Command(sel!(scrollToEndOfDocument:)),
            _ => {}
        }
        // Ctrl-Tab moves between tabs. No other of these keys is a shortcut
        // here, and the terminal would take them.
        let control = holds(NSEventModifierFlags::Control) && key != TAB;
        return if control || function {
            Turn::Page
        } else {
            Turn::App
        };
    }
    if holds(NSEventModifierFlags::Control) || holds(NSEventModifierFlags::Option) {
        return Turn::App;
    }
    match (text, shift) {
        ("x", false) => Turn::Command(sel!(cut:)),
        ("c", false) => Turn::Command(sel!(copy:)),
        ("v", false) => Turn::Command(sel!(paste:)),
        ("a", false) => Turn::Command(sel!(selectAll:)),
        ("z", false) => Turn::Command(sel!(undo:)),
        ("z", true) => Turn::Command(sel!(redo:)),
        _ if function || key == BACKSPACE || (key == RETURN && !shift) => Turn::Page,
        _ => Turn::App,
    }
}

/// The page that has the keyboard in a window.
fn page(window: &NSWindow) -> Option<Retained<WKWebView>> {
    let mut view = window.firstResponder()?.downcast::<NSView>().ok()?;
    loop {
        view = match view.downcast::<WKWebView>() {
            Ok(page) => return Some(page),
            // SAFETY: the view is in a window, and views stay on the main thread.
            Err(view) => unsafe { view.superview() }?,
        };
    }
}

/// Whether keys go to this page.
pub(crate) fn has_keyboard(view: &wry::WebView) -> bool {
    let view = view.webview();
    let Some(page) = view.window().and_then(|window| page(&window)) else {
        return false;
    };
    let ours: &WKWebView = &view;
    std::ptr::eq(&*page, ours)
}

/// Watches the app's key presses for as long as it runs.
pub(crate) fn install() {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let monitor = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a valid event for the length of the call.
        let key = unsafe { event.as_ref() };
        let Some(page) = key.window(main_thread).and_then(|window| page(&window)) else {
            return event.as_ptr();
        };
        let text = key
            .charactersByApplyingModifiers(NSEventModifierFlags::Command)
            .map(|text| text.to_string().to_lowercase())
            .unwrap_or_default();
        match turn(key.modifierFlags(), key.keyCode(), &text) {
            Turn::App => return event.as_ptr(),
            Turn::Page => page.keyDown(key),
            // SAFETY: each selector takes one object, the sender, which may be nil.
            Turn::Command(action) => unsafe {
                page.tryToPerform_with(action, None);
            },
        }
        std::ptr::null_mut()
    });
    // SAFETY: the block returns the event it was given or null.
    let kept = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &monitor)
    };
    // The monitor ends with the app.
    std::mem::forget(kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
    const SHIFT: NSEventModifierFlags = NSEventModifierFlags::Shift;
    const OPTION: NSEventModifierFlags = NSEventModifierFlags::Option;
    const CONTROL: NSEventModifierFlags = NSEventModifierFlags::Control;
    const COMMAND: NSEventModifierFlags = NSEventModifierFlags::Command;
    const LETTER: u16 = 0;

    #[test]
    fn an_arrow_key_moves_in_the_page() {
        let arrow = NSEventModifierFlags::Function.union(NSEventModifierFlags::NumericPad);
        for held in [NONE, SHIFT, OPTION, CONTROL, COMMAND, COMMAND.union(SHIFT)] {
            assert_eq!(turn(arrow.union(held), 123, "\u{f702}"), Turn::Page);
        }
        // Moves between panes.
        let panes = arrow.union(COMMAND).union(OPTION);
        assert_eq!(turn(panes, 123, "\u{f702}"), Turn::App);
    }

    #[test]
    fn home_and_end_scroll_the_page() {
        let function = NSEventModifierFlags::Function;
        let scroll = |key| turn(function, key, "");
        assert_eq!(
            scroll(HOME),
            Turn::Command(sel!(scrollToBeginningOfDocument:))
        );
        assert_eq!(scroll(END), Turn::Command(sel!(scrollToEndOfDocument:)));
        assert_eq!(turn(function.union(SHIFT), END, ""), Turn::Page);
    }

    #[test]
    fn an_edit_command_is_the_pages() {
        for (flags, text, action) in [
            (COMMAND, "x", sel!(cut:)),
            (COMMAND, "c", sel!(copy:)),
            (COMMAND, "v", sel!(paste:)),
            (COMMAND, "a", sel!(selectAll:)),
            (COMMAND, "z", sel!(undo:)),
            (COMMAND.union(SHIFT), "z", sel!(redo:)),
        ] {
            assert_eq!(turn(flags, LETTER, text), Turn::Command(action));
        }
    }

    #[test]
    fn a_key_the_terminal_would_take_is_the_pages() {
        for text in ["a", "c", "d", "e", "k", "u", "w"] {
            assert_eq!(turn(CONTROL, LETTER, text), Turn::Page);
        }
        assert_eq!(turn(COMMAND, BACKSPACE, "\u{7f}"), Turn::Page);
        assert_eq!(turn(COMMAND, RETURN, "\r"), Turn::Page);
    }

    #[test]
    fn the_app_keeps_its_shortcuts() {
        for (flags, key, text) in [
            (COMMAND, LETTER, "t"),
            (COMMAND, LETTER, "j"),
            (COMMAND, LETTER, "]"),
            (COMMAND, LETTER, "2"),
            (COMMAND.union(SHIFT), LETTER, "v"),
            (COMMAND.union(SHIFT), RETURN, "\r"),
            (COMMAND.union(CONTROL), LETTER, "2"),
            (COMMAND.union(OPTION), LETTER, "a"),
            (CONTROL, TAB, "\t"),
        ] {
            assert_eq!(turn(flags, key, text), Turn::App);
        }
    }

    #[test]
    fn a_letter_goes_its_usual_way() {
        for flags in [NONE, SHIFT, OPTION] {
            assert_eq!(turn(flags, LETTER, "a"), Turn::App);
        }
    }
}
