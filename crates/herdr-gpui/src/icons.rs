use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

pub(crate) use herdr_board::AgentIcon;

pub(super) struct Icons;

/// The icon's own hue made readable on the theme, or `text` for an icon
/// without one.
pub(crate) fn agent_color(icon: AgentIcon, text: u32, theme: &crate::config::Theme) -> u32 {
    icon.hue().map_or(text, |hue| theme.ink(hue))
}

/// Shared working-tree marker, distinct from the daemon's activity dots.
pub(super) fn uncommitted(theme: &crate::config::Theme, size: f32) -> gpui::Div {
    use gpui::{div, prelude::*, px, rgb, rgba, svg};
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::config::corners::SMALL))
        .bg(rgba((theme.palette[3] << 8) | 0x30))
        .border_1()
        .border_color(rgba((theme.palette[3] << 8) | 0x90))
        .child(
            svg()
                .path("icons/pencil.svg")
                .size(px(size - 4.))
                .text_color(rgb(theme.ink(theme.palette[3]))),
        )
}

/// A checkout whose work was teleported to another host.
pub(super) fn teleported(theme: &crate::config::Theme, size: f32) -> gpui::Div {
    use gpui::{Rgba, div, prelude::*, px, svg};
    let color = crate::menu::teleported(theme);
    let faded = |a: f32| Rgba { a, ..color };
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::config::corners::SMALL))
        .bg(faded(0.22))
        .border_1()
        .border_color(faded(0.7))
        .child(
            svg()
                .path("icons/teleport.svg")
                .size(px(size - 4.))
                .text_color(color),
        )
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = AgentIcon::ALL.iter().find(|icon| icon.path() == path) {
            return Ok(Some(Cow::Borrowed(icon.svg().as_bytes())));
        }
        let bytes: &'static [u8] = match path {
            "icons/devices.svg" => include_bytes!("../../../assets/icons/devices.svg"),
            "icons/sessions.svg" => include_bytes!("../../../assets/icons/sessions.svg"),
            "icons/settings.svg" => include_bytes!("../../../assets/icons/settings.svg"),
            "icons/bell.svg" => include_bytes!("../../../assets/icons/bell.svg"),
            "icons/plus.svg" => include_bytes!("../../../assets/icons/plus.svg"),
            "icons/close.svg" => include_bytes!("../../../assets/icons/close.svg"),
            "icons/check.svg" => include_bytes!("../../../assets/icons/check.svg"),
            "icons/sliders.svg" => include_bytes!("../../../assets/icons/sliders.svg"),
            "icons/user.svg" => include_bytes!("../../../assets/icons/user.svg"),
            "icons/x.svg" => include_bytes!("../../../assets/icons/x.svg"),
            "icons/pencil.svg" => include_bytes!("../../../assets/icons/pencil.svg"),
            "icons/trash.svg" => include_bytes!("../../../assets/icons/trash.svg"),
            "icons/chevron-up.svg" => include_bytes!("../../../assets/icons/chevron-up.svg"),
            "icons/chevron-down.svg" => include_bytes!("../../../assets/icons/chevron-down.svg"),
            "icons/git-branch.svg" => include_bytes!("../../../assets/icons/git-branch.svg"),
            "icons/github.svg" => include_bytes!("../../../assets/icons/github.svg"),
            "icons/theme.svg" => include_bytes!("../../../assets/icons/theme.svg"),
            "icons/keyboard.svg" => include_bytes!("../../../assets/icons/keyboard.svg"),
            "icons/coffee.svg" => include_bytes!("../../../assets/icons/coffee.svg"),
            "icons/coffee-full.svg" => include_bytes!("../../../assets/icons/coffee-full.svg"),
            "icons/teleport.svg" => include_bytes!("../../../assets/icons/teleport.svg"),
            "icons/teleport-back.svg" => {
                include_bytes!("../../../assets/icons/teleport-back.svg")
            }
            "icons/refresh.svg" => include_bytes!("../../../assets/icons/refresh.svg"),
            "icons/chart.svg" => include_bytes!("../../../assets/icons/chart.svg"),
            "icons/pulse.svg" => include_bytes!("../../../assets/icons/pulse.svg"),
            "icons/jarvis.svg" => include_bytes!("../../../assets/icons/jarvis.svg"),
            "icons/cpu.svg" => include_bytes!("../../../assets/icons/cpu.svg"),
            "icons/memory.svg" => include_bytes!("../../../assets/icons/memory.svg"),
            "icons/lock.svg" => include_bytes!("../../../assets/icons/lock.svg"),
            "icons/globe.svg" => include_bytes!("../../../assets/icons/globe.svg"),
            "icons/screen.svg" => include_bytes!("../../../assets/icons/screen.svg"),
            "icons/arrow-left.svg" => include_bytes!("../../../assets/icons/arrow-left.svg"),
            "icons/arrow-right.svg" => include_bytes!("../../../assets/icons/arrow-right.svg"),
            "icons/external.svg" => include_bytes!("../../../assets/icons/external.svg"),
            "icons/split.svg" => include_bytes!("../../../assets/icons/split.svg"),
            "icons/fan-out.svg" => include_bytes!("../../../assets/icons/fan-out.svg"),
            "icons/more.svg" => include_bytes!("../../../assets/icons/more.svg"),
            "icons/zoom.svg" => include_bytes!("../../../assets/icons/zoom.svg"),
            "icons/diff-unified.svg" => include_bytes!("../../../assets/icons/diff-unified.svg"),
            "icons/diff-split.svg" => include_bytes!("../../../assets/icons/diff-split.svg"),
            "icons/panel-left.svg" => include_bytes!("../../../assets/icons/panel-left.svg"),
            "icons/panel-right.svg" => include_bytes!("../../../assets/icons/panel-right.svg"),
            "icons/window-minimize.svg" => {
                include_bytes!("../../../assets/icons/window-minimize.svg")
            }
            "icons/window-maximize.svg" => {
                include_bytes!("../../../assets/icons/window-maximize.svg")
            }
            "icons/window-restore.svg" => {
                include_bytes!("../../../assets/icons/window-restore.svg")
            }
            _ => match crate::usage::icon(path) {
                Some(bytes) => bytes,
                None => return Ok(None),
            },
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok([
            "icons/devices.svg",
            "icons/sessions.svg",
            "icons/settings.svg",
            "icons/bell.svg",
            "icons/plus.svg",
            "icons/close.svg",
            "icons/user.svg",
            "icons/x.svg",
            "icons/pencil.svg",
            "icons/trash.svg",
            "icons/chevron-up.svg",
            "icons/chevron-down.svg",
            "icons/git-branch.svg",
            "icons/github.svg",
            "icons/theme.svg",
            "icons/keyboard.svg",
            "icons/coffee.svg",
            "icons/coffee-full.svg",
            "icons/teleport.svg",
            "icons/teleport-back.svg",
            "icons/refresh.svg",
            "icons/chart.svg",
            "icons/pulse.svg",
            "icons/jarvis.svg",
            "icons/cpu.svg",
            "icons/memory.svg",
            "icons/lock.svg",
            "icons/globe.svg",
            "icons/screen.svg",
            "icons/arrow-left.svg",
            "icons/arrow-right.svg",
            "icons/external.svg",
            "icons/split.svg",
            "icons/fan-out.svg",
            "icons/more.svg",
            "icons/zoom.svg",
            "icons/diff-unified.svg",
            "icons/diff-split.svg",
            "icons/panel-left.svg",
            "icons/panel-right.svg",
            "icons/window-minimize.svg",
            "icons/window-maximize.svg",
            "icons/window-restore.svg",
        ]
        .into_iter()
        .chain(AgentIcon::ALL.iter().map(|icon| icon.path()))
        .chain(crate::usage::icon_paths())
        .filter(|name| name.starts_with(path))
        .map(Into::into)
        .collect())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use gpui::{DevicePixels, Image, ImageFormat, TestAppContext};

    #[gpui::test]
    fn embedded_icons_render_nonempty_masks(cx: &mut TestAppContext) {
        let renderer = cx.update(|cx| cx.svg_renderer());
        for path in Icons.list("icons/").unwrap() {
            let bytes = Icons.load(&path).unwrap().unwrap();
            // Decode through GPUI's SVG renderer; production uses svg() for tinting.
            let image = Image::from_bytes(ImageFormat::Svg, bytes.into_owned())
                .to_image_data(renderer.clone())
                .unwrap();
            // Square at its own scale: the tab and menu glyphs are drawn on a
            // 24px grid, GitHub's mark on its own 16px one.
            let rendered = image.size(0);
            assert_eq!(rendered.width, rendered.height, "{path}");
            assert!(rendered.width >= DevicePixels(16), "{path}");
            let pixels = image.as_bytes(0).unwrap();
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] == 0));
        }
        assert!(Icons.load("unknown.svg").unwrap().is_none());
        assert_eq!(
            Icons.list("icons/").unwrap().len(),
            43 + AgentIcon::ALL.len() + crate::usage::icon_paths().count()
        );
    }

    #[test]
    fn every_agent_icon_is_an_embedded_asset() {
        let listed = Icons.list("icons/agent-").unwrap();
        assert_eq!(listed.len(), AgentIcon::ALL.len());
        for icon in AgentIcon::ALL {
            assert!(listed.iter().any(|path| path == icon.path()), "{icon:?}");
            assert_eq!(
                Icons.load(icon.path()).unwrap().as_deref(),
                Some(icon.svg().as_bytes())
            );
        }
    }

    #[test]
    fn colored_marks_stay_distinct_and_readable_on_every_builtin_theme() {
        use crate::{config::Theme, contrast::Contrast};
        let hued: Vec<AgentIcon> = AgentIcon::ALL
            .iter()
            .copied()
            .filter(|icon| icon.hue().is_some())
            .collect();
        assert!(hued.len() >= 3);
        for name in Theme::BUILTIN_NAMES {
            for contrast in [Contrast::Standard, Contrast::High] {
                let theme = Theme::builtin(name).unwrap().with_contrast(contrast);
                let colors: Vec<u32> = hued
                    .iter()
                    .map(|icon| agent_color(*icon, theme.muted, &theme))
                    .collect();
                for (index, color) in colors.iter().enumerate() {
                    // high contrast can push several hues to the same pole on
                    // mid-gray chrome
                    assert!(
                        contrast == Contrast::High || !colors[..index].contains(color),
                        "{name} {:?}",
                        hued[index]
                    );
                    for chrome in [theme.background, theme.surface, theme.active] {
                        assert!(
                            crate::contrast::ratio(*color, chrome) >= contrast.mark_ratio() - 0.01,
                            "{name} {contrast:?} {:?} on {chrome:06x}",
                            hued[index]
                        );
                    }
                }
                assert_eq!(
                    agent_color(AgentIcon::Generic, theme.muted, &theme),
                    theme.muted
                );
                assert_eq!(agent_color(AgentIcon::Gemini, 0x123456, &theme), 0x123456);
            }
        }
    }
}
