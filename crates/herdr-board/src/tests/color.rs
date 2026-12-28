use super::*;
use crate::Error;

#[test]
fn a_color_is_written_as_six_digits_and_read_back() {
    for (color, text) in [(0xf38ba8, "\"#f38ba8\""), (0x0000ff, "\"#0000ff\"")] {
        assert_eq!(serde_json::to_string(&Color(color)).unwrap(), text);
        assert_eq!(serde_json::from_str::<Color>(text).unwrap(), Color(color));
    }
}

#[test]
fn text_that_is_no_color_is_refused() {
    for text in [
        "", "#", "f38ba8", "#f38ba", "#f38ba80", "#+38ba8", "#rrggbb",
    ] {
        assert!(
            matches!(Color::try_from(text.to_owned()), Err(Error::Color(read)) if read == text),
            "{text:?}"
        );
    }
}
