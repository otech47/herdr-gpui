// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::{hint, keep_line};
use herdr_board::CLOSE_READY;

#[test]
fn the_hint_names_the_action_and_the_reason() {
    assert_eq!(hint("Close tab", None).as_ref(), "Close tab");
    assert_eq!(
        hint("Close tab", Some("tests pass")).as_ref(),
        "Close tab\ntests pass"
    );
}

#[test]
fn keeping_writes_the_answer_and_clears_the_suggestion() {
    let line = keep_line("w2:p6", "close_kept=7");
    assert!(line.contains("report-metadata") && line.contains("w2:p6"));
    assert!(line.contains("--source") && line.contains("close-ready"));
    assert!(line.contains("close_kept=7"));
    let clear = line.split("--clear-token").nth(1).unwrap();
    assert!(clear.contains(CLOSE_READY));
}
