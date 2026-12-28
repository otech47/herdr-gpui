// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::hint;

#[test]
fn the_hint_names_the_action_and_the_reason() {
    assert_eq!(hint("Close tab", None).as_ref(), "Close tab");
    assert_eq!(
        hint("Close tab", Some("tests pass")).as_ref(),
        "Close tab\ntests pass"
    );
}

#[cfg(unix)]
#[test]
fn a_tab_is_kept_only_against_the_suggestion_that_was_answered() {
    use super::{keep_line, stands};
    use crate::sidebar::device_answer::{tests::FakeDevice, while_offered};
    use serde_json::json;
    for (seq, tokens, kept) in [
        (7, json!({"close_ready": "7 merged"}), true),
        (7, json!({"close_ready": "7"}), true),
        // The agent's next turn, which leaves the old token behind.
        (8, json!({"close_ready": "7 merged"}), false),
        (8, json!({"close_ready": "8 merged"}), false),
        (77, json!({"close_ready": "77 merged"}), false),
        (7, json!({"close_kept": "7"}), false),
        (7, json!({}), false),
    ] {
        let device = FakeDevice::new(seq, tokens.clone());
        let script = while_offered("p0", &stands("7"), &keep_line("p0", "7"));
        assert!(device.run(&script).is_some());
        let written = "pane report-metadata p0 --source close-ready \
                       --token close_kept=7 --clear-token close_ready\n";
        let expected = kept.then_some(written);
        assert_eq!(device.reported().as_deref(), expected, "{seq} {tokens}");
    }
}
