// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
use super::{Colors, theme_name};
use crate::{config::Theme, contrast::ratio, sidebar::Indicators};

fn colors(name: &str) -> (Theme, Colors) {
    let theme = Theme::builtin(name).unwrap();
    let indicators = Indicators::new(None, false, &theme);
    let colors = Colors::new(name.into(), &theme, indicators);
    (theme, colors)
}

#[test]
fn the_page_is_handed_every_color_of_the_theme() {
    let (_, colors) = colors("Jarvis");
    assert_eq!(
        serde_json::to_value(colors).unwrap(),
        serde_json::json!({
            "name": "Jarvis", "dark": true, "background": "#0b1217", "surface": "#111c24",
            "active": "#182833", "foreground": "#d4e2e9", "muted": "#8ca1ac",
            "accent": "#9df5cb", "blocked": "#f38ba8", "done": "#94e2d5", "working": "#f9e2af",
        })
    );
}

#[test]
fn the_accent_is_mint_and_reads_as_text_on_every_theme() {
    for name in Theme::BUILTIN_NAMES {
        let (theme, colors) = colors(name);
        let accent = u32::from_str_radix(&colors.accent[1..], 16).unwrap();
        for fill in [theme.sidebar_background(), theme.active] {
            assert!(ratio(accent, fill) >= 4.5, "{name}: {accent:06x}");
        }
        // Mint fades on a light panel, so it darkens there.
        assert_eq!(accent == 0x9df5cb, colors.dark, "{name}: {accent:06x}");
    }
}

#[test]
fn a_theme_file_goes_by_its_name() {
    let pair = "light:Catppuccin Latte,dark:~/themes/Evening";
    assert_eq!(theme_name(pair, true), "Catppuccin Latte");
    assert_eq!(theme_name(pair, false), "Evening");
}
