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

/// Needs a build that shows pages, which the panel's page is.
#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn an_open_panel_rests_until_the_window_is_notified(cx: &mut gpui::TestAppContext) {
    let base = url::Url::parse("http://jarvis.example:8787").unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        view.config.theme = "Nord".into();
        view.config.jarvis = vec![base.clone()];
        view.jarvis.hold(crate::jarvis::List {
            base: Some(base.clone()),
            ..Default::default()
        });
        view.jarvis.panel.ask(base);
        view.jarvis_loaded("http://jarvis.example:8787/panel/", cx);
        view
    });
    let told = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.poll_jarvis_panel(window, cx);
                let told = view.jarvis.panel.told.as_ref();
                told.map(|known| known.theme.name.clone())
            })
        })
    };
    assert_eq!(told(cx).as_deref(), Some("Nord"));
    view.update(cx, |view, _| view.config.theme = "Dracula".into());
    assert_eq!(told(cx).as_deref(), Some("Nord"));
    view.update(cx, |_, cx| cx.notify());
    assert_eq!(told(cx).as_deref(), Some("Dracula"));
    cx.update(|window, cx| view.update(cx, |view, cx| view.open_jarvis("busy", window, cx)));
    told(cx);
    view.read_with(cx, |view, _| assert_eq!(view.jarvis.panel.open, None));
}
