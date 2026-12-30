// Not a glob: the parent's `gpui::*` would bring `gpui::test` in over `#[test]`.
#[cfg(any(target_os = "macos", windows))]
use super::Open;
use super::{Colors, theme_name};
#[cfg(any(target_os = "macos", windows))]
use crate::{HerdrWindow, sidebar::layout_tests};
use crate::{config::Theme, contrast::ratio, sidebar::Indicators};
#[cfg(any(target_os = "macos", windows))]
use gpui::Entity;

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

#[cfg(any(target_os = "macos", windows))]
const PAGE: &str = "http://jarvis.example:8787/panel/";

/// A window whose panel asked for its page. Needs a build that shows pages.
#[cfg(any(target_os = "macos", windows))]
fn asked(cx: &mut gpui::TestAppContext) -> (Entity<HerdrWindow>, &mut gpui::VisualTestContext) {
    let base = url::Url::parse("http://jarvis.example:8787").unwrap();
    cx.add_window_view(|window, cx| {
        let mut view = layout_tests::fixture_window(window, cx);
        view.config.theme = "Nord".into();
        view.config.jarvis = vec![base.clone()];
        view.jarvis.hold(crate::jarvis::List {
            base: Some(base.clone()),
            ..Default::default()
        });
        view.jarvis.panel.ask(base);
        view
    })
}

#[cfg(any(target_os = "macos", windows))]
fn posts(view: &Entity<HerdrWindow>, body: &str, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |view, cx| view.jarvis_posted(body, window, cx)));
}

#[cfg(any(target_os = "macos", windows))]
fn opens(view: &Entity<HerdrWindow>, open: Open, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |view, cx| view.open_jarvis(open, window, cx)));
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn a_page_counts_once_its_script_ran_at_the_servers_address(cx: &mut gpui::TestAppContext) {
    let (view, cx) = asked(cx);
    let loads = |address: &str, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.jarvis_loaded(address, cx);
            view.jarvis.panel.loaded
        })
    };
    assert!(!loads(PAGE, cx), "an error page has no script of ours");
    posts(&view, r#"{"kind":"jarvis","action":"loaded"}"#, cx);
    assert!(!loads("http://elsewhere.example/panel/", cx));
    posts(&view, r#"{"kind":"jarvis","action":"loaded"}"#, cx);
    assert!(loads(PAGE, cx));
    assert!(!loads(PAGE, cx), "every load has to say it again");
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn the_next_page_gets_what_the_last_one_kept(cx: &mut gpui::TestAppContext) {
    let (view, cx) = asked(cx);
    posts(&view, r#"{"action":"loaded"}"#, cx);
    let hears = |cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            let known = view.jarvis_known(view.jarvis.list().unwrap(), cx);
            view.jarvis.panel.message(known)
        })
    };
    view.update(cx, |view, cx| view.jarvis_loaded(PAGE, cx));
    let first = hears(cx);
    assert!(first["kept"].is_null() && first.get("kept").is_some());
    posts(&view, r#"{"action":"keep","state":"half a thought"}"#, cx);
    assert!(hears(cx).get("kept").is_none());
    posts(&view, r#"{"action":"loaded"}"#, cx);
    view.update(cx, |view, cx| view.jarvis_loaded(PAGE, cx));
    assert_eq!(hears(cx)["kept"], "half a thought");
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn only_the_first_window_brings_back_what_the_last_run_left(cx: &mut gpui::TestAppContext) {
    let kept = |cx: &mut gpui::TestAppContext| {
        let (view, cx) = asked(cx);
        view.update(cx, |view, cx| {
            view.jarvis.panel = std::mem::take(&mut crate::jarvis::Jarvis::shared(cx).panel);
            let known = view.jarvis_known(view.jarvis.list().unwrap(), cx);
            view.jarvis.panel.message(known)["kept"].clone()
        })
    };
    assert!(kept(cx).is_null());
    assert_eq!(kept(cx), "");
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn an_open_panel_rests_until_the_window_is_notified(cx: &mut gpui::TestAppContext) {
    let (view, cx) = asked(cx);
    posts(&view, r#"{"action":"loaded"}"#, cx);
    view.update(cx, |view, cx| view.jarvis_loaded(PAGE, cx));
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
    opens(&view, Open::Request("busy".into()), cx);
    told(cx);
    view.read_with(cx, |view, _| assert_eq!(view.jarvis.panel.open, None));
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn the_page_hears_once_which_request_or_project_to_show(cx: &mut gpui::TestAppContext) {
    let (view, cx) = asked(cx);
    let hears = |cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            let known = view.jarvis_known(view.jarvis.list().unwrap(), cx);
            view.jarvis.panel.message(known)
        })
    };
    // A press while the page still loads reaches it with the first message.
    let name = r#"Orchard "north""#;
    opens(&view, Open::Project(name.into()), cx);
    posts(&view, r#"{"action":"loaded"}"#, cx);
    view.update(cx, |view, cx| view.jarvis_loaded(PAGE, cx));
    let first = hears(cx);
    assert_eq!(first["project"], name);
    assert!(
        first
            .to_string()
            .contains(r#""project":"Orchard \"north\"""#)
    );
    assert!(first["open"].is_null() && first.get("kept").is_some());
    assert_eq!(first["theme"]["name"], "Nord");
    assert!(hears(cx)["project"].is_null());

    opens(&view, Open::Request("busy".into()), cx);
    let request = hears(cx);
    assert_eq!(request["open"], "busy");
    assert!(request["project"].is_null());
    assert_eq!(request["focus"], false);

    // Of two presses before the page hears, the last counts.
    opens(&view, Open::Request("busy".into()), cx);
    opens(&view, Open::Project("Harbor".into()), cx);
    let last = hears(cx);
    assert!(last["open"].is_null());
    assert_eq!(last["project"], "Harbor");
}

#[cfg(any(target_os = "macos", windows))]
#[gpui::test]
fn a_split_tab_names_the_agent_with_the_focus(cx: &mut gpui::TestAppContext) {
    let (view, cx) = asked(cx);
    let front = |focused: &str, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            let mut snapshot = layout_tests::snapshot(2);
            for agent in &mut snapshot.agents {
                (agent.tab_id, agent.workspace_id) = ("t0".into(), "w0".into());
            }
            snapshot.focused_workspace_id = Some("w0".into());
            snapshot.focused_tab_id = Some("t0".into());
            snapshot.focused_pane_id = Some(focused.into());
            view.live.snapshot = Some(std::sync::Arc::new(snapshot));
            let known = view.jarvis_known(view.jarvis.list().unwrap(), cx);
            known.tab.unwrap().pane_id
        })
    };
    assert_eq!(front("p1", cx).as_deref(), Some("p1"));
    assert_eq!(front("p0", cx).as_deref(), Some("p0"));
    assert_eq!(front("a shell", cx), None);
    view.read_with(cx, |view, _| {
        assert!(view.shares_tab(0, "t0", "p1"));
        assert!(!view.shares_tab(0, "t0", "gone") && !view.shares_tab(0, "t1", "p1"));
    });
}
