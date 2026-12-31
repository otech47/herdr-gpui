//! The Jarvis panel, beside the terminal: the page the Jarvis server serves,
//! in the window's colors. The window tells the page which tab is in front, so
//! the page can show the conversation behind it, and the page asks the window
//! to go to a tab.

use super::{Group, List};
use crate::{
    HerdrWindow, NavigationTarget,
    browser::{EMBEDDED, TabId},
    config::{JARVIS_MINT, Theme, ThemeName},
    contrast::{Contrast, ink_on_chrome},
    panel_resize::PanelDrag,
    sidebar::Indicators,
    window::Flash,
};
use gpui::{prelude::*, *};
use herdr_client::{ConnectTarget, protocol::AgentStatus};
use serde::Serialize;
use std::{path::Path, time::Instant};
use url::Url;

/// A page that has not loaded after this long is asked for again.
#[cfg(any(target_os = "macos", windows))]
const LOAD_RETRY: std::time::Duration = std::time::Duration::from_secs(10);
const PATH: &str = "/panel/";

/// What the page is asked to show.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Open {
    /// A request, by its id.
    Request(String),
    /// A project, by its name.
    Project(String),
}

/// One window's panel.
#[derive(Default)]
pub(crate) struct Panel {
    /// The server whose page it shows, and when that page was asked for.
    asked: Option<(Url, Instant)>,
    /// The page's own script ran, so it can be shown and told things.
    loaded: bool,
    /// The page that is loading spoke, which a server's error page never does.
    spoke: bool,
    /// Unsent text for the next page. None lets the page look for what the
    /// last run left.
    kept: Option<String>,
    /// What the page last heard about the window.
    told: Option<Known>,
    /// The window was notified since `told` was read.
    pub(crate) stale: bool,
    /// What the page shows next. Of two presses before it hears, the last counts.
    open: Option<Open>,
    /// The keyboard moves into the page once it can take it.
    focus: bool,
}

/// What the page knows about the window it sits in. It is read again only
/// after the window is notified, so whatever changes it must notify.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Known {
    theme: Colors,
    /// The devices whose tabs this window can go to, as Jarvis names them.
    hosts: Vec<String>,
    tab: Option<Front>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Colors {
    name: String,
    dark: bool,
    background: String,
    /// The panel's own fill, which the page lies on.
    surface: String,
    active: String,
    foreground: String,
    muted: String,
    /// Reads as text on the panel's fill, as the page writes links in it.
    accent: String,
    blocked: String,
    done: String,
    working: String,
}

/// The tab in front.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Front {
    /// The device as Jarvis names it. None when Jarvis does not know it.
    host: Option<String>,
    workspace_id: String,
    tab_id: String,
    /// The agent with the focus, which in a split tab is one of several.
    pane_id: Option<String>,
    title: String,
    space: String,
    device: String,
}

/// What the page asks of the window.
#[cfg(any(target_os = "macos", windows))]
#[derive(Debug, serde::Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Asked {
    Go {
        host: String,
        workspace: String,
        tab: String,
        pane: Option<String>,
    },
    /// The page's script runs. It says so once for each load.
    Loaded,
    Keep {
        state: String,
    },
    /// The keyboard goes back to the terminal.
    Leave,
    Close,
}

impl Panel {
    /// A window that opens beside others starts empty, since what a page left
    /// behind may be in use in one of them.
    pub(super) fn new(beside: bool) -> Self {
        Self {
            kept: beside.then(String::new),
            ..Default::default()
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
impl Panel {
    /// What the page hears next. The first message to a page brings along what
    /// the one before it kept.
    fn message(&mut self, known: Known) -> serde_json::Value {
        let (request, project) = match self.open.take() {
            Some(Open::Request(id)) => (Some(id), None),
            Some(Open::Project(name)) => (None, Some(name)),
            None => (None, None),
        };
        let mut message = serde_json::json!({
            "theme": known.theme, "hosts": known.hosts, "tab": known.tab,
            "open": request, "project": project, "focus": std::mem::take(&mut self.focus),
        });
        if self.told.is_none() {
            message["kept"] = self.kept.clone().into();
        }
        self.told = Some(known);
        message
    }
}

#[cfg(test)]
impl Panel {
    pub(crate) fn ask(&mut self, base: Url) {
        self.asked = Some((base, Instant::now()));
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn opens(&self) -> Option<&Open> {
        self.open.as_ref()
    }
}

/// The theme `setting` shows. A theme file goes by its name alone, since the
/// page has no use for where the user keeps it.
fn theme_name(setting: &str, light: bool) -> String {
    let name = ThemeName::side(setting, light);
    Path::new(name)
        .file_name()
        .map_or_else(|| name.into(), |file| file.to_string_lossy().into_owned())
}

impl Colors {
    fn new(name: String, theme: &Theme, indicators: Indicators) -> Self {
        let hex = |color: u32| format!("#{:06x}", color & 0xff_ffff);
        let brightness = |color: u32| (color >> 16 & 255) + (color >> 8 & 255) + (color & 255);
        let surface = theme.sidebar_background();
        let state = |status: AgentStatus| hex(indicators.color(status));
        let accent = ink_on_chrome(
            theme.accent.unwrap_or(JARVIS_MINT),
            [surface, theme.surface, theme.active],
            Contrast::High.mark_ratio(),
        );
        Self {
            name,
            dark: brightness(surface) < brightness(theme.foreground),
            background: hex(theme.background),
            surface: hex(surface),
            active: hex(theme.active),
            foreground: hex(theme.foreground),
            muted: hex(theme.muted),
            accent: hex(accent),
            blocked: state(AgentStatus::Blocked),
            done: state(AgentStatus::Done),
            working: state(AgentStatus::Working),
        }
    }
}

fn is_machine(list: &List, name: &str) -> bool {
    list.machine
        .as_deref()
        .is_some_and(|machine| machine.eq_ignore_ascii_case(name))
}

impl HerdrWindow {
    /// Whether the panel can be on: `[jarvis]` says where to read, and this
    /// build shows pages.
    pub(crate) fn jarvis_available(&self) -> bool {
        EMBEDDED && !self.config.jarvis.is_empty()
    }

    /// Whether the panel is on: the user turned it on, and it can be.
    pub(crate) fn jarvis_shown(&self) -> bool {
        self.jarvis.shown() && self.jarvis_available()
    }

    /// Shows or hides the panel, in every window.
    pub(crate) fn toggle_jarvis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_jarvis(!self.jarvis.shown(), window, cx);
    }

    /// The keyboard's way in and out: opens the panel, moves into the open one,
    /// and hides the one it is already in.
    pub(crate) fn enter_jarvis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.jarvis.is_empty() {
            let flash = Flash::warning("Set the [jarvis] urls to use the Jarvis panel");
            self.show_flash(flash, cx);
            return;
        }
        #[cfg(any(target_os = "macos", windows))]
        let inside = self.browser.pages.has_keyboard(TabId::JARVIS, cx);
        #[cfg(not(any(target_os = "macos", windows)))]
        let inside = false;
        // A page that cannot answer has nothing to type in.
        if self.jarvis_shown() && (inside || !self.jarvis.panel.loaded) {
            self.set_jarvis(false, window, cx);
            return;
        }
        self.set_jarvis(true, window, cx);
        self.jarvis.panel.focus = true;
    }

    /// Shows one request or one project in the panel. The keyboard stays where
    /// it is.
    pub(crate) fn open_jarvis(&mut self, open: Open, window: &mut Window, cx: &mut Context<Self>) {
        self.jarvis.panel.open = Some(open);
        self.set_jarvis(true, window, cx);
    }

    fn set_jarvis(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !EMBEDDED {
            // This build shows no pages, so the system browser does.
            let page = self
                .config
                .jarvis
                .first()
                .and_then(|url| url.join(PATH).ok());
            if let Some(page) = page {
                cx.open_url(page.as_str());
            }
            return;
        }
        if self.jarvis.shown() != shown {
            self.jarvis.show(shown);
            self.save_chrome();
        }
        if !shown {
            self.leave_jarvis(window, cx);
        }
        cx.notify();
    }

    /// Hands the keyboard from the page back to the window.
    fn leave_jarvis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.jarvis.panel.focus = false;
        #[cfg(any(target_os = "macos", windows))]
        self.browser.pages.blur(TabId::JARVIS, cx);
        window.focus(&self.focus, cx);
    }

    /// What calls for the user while the panel is hidden, for its button.
    pub(crate) fn jarvis_calls(&self) -> Option<AgentStatus> {
        if self.jarvis_shown() {
            return None;
        }
        match self.jarvis.list()?.calls(std::time::SystemTime::now())? {
            Group::NeedsYou => Some(AgentStatus::Blocked),
            _ => Some(AgentStatus::Done),
        }
    }

    /// The name Jarvis has for one of this window's devices.
    fn jarvis_host<'a>(&self, list: &'a List, endpoint: usize) -> Option<&'a super::Device> {
        let endpoint = &self.endpoints[endpoint];
        list.devices.iter().find(|device| {
            if endpoint.id == crate::endpoint::LOCAL {
                return is_machine(list, &device.machine);
            }
            device.name == endpoint.label
                || matches!(&endpoint.connection.target,
                    ConnectTarget::Ssh { target, .. } if *target == device.id)
        })
    }

    /// The request the tab on `endpoint` works on, while the panel is on.
    pub(crate) fn jarvis_request_of(&self, endpoint: usize, tab: &str) -> Option<&super::Request> {
        let list = self.jarvis_shown().then(|| self.jarvis.list()).flatten()?;
        list.of_tab(&self.jarvis_host(list, endpoint)?.id, tab)
    }

    /// The project and task of the tab on `endpoint` whose row stands for the
    /// agent in `pane`.
    pub(crate) fn jarvis_filed(
        &self,
        endpoint: usize,
        tab: &str,
        pane: Option<&str>,
    ) -> Option<&super::Filed> {
        let list = self.jarvis.list()?;
        list.filed(&self.jarvis_host(list, endpoint)?.id, tab, pane)
    }

    /// Whether `agent`'s plan on `endpoint` is used up, by the numbers Jarvis
    /// has for that device.
    pub(crate) fn jarvis_used_up(&self, endpoint: usize, agent: &str) -> Option<bool> {
        let list = self.jarvis.list()?;
        list.used_up(&self.jarvis_host(list, endpoint)?.id, agent)
    }

    fn jarvis_live(&self, endpoint: usize) -> &crate::state::LiveState {
        if endpoint == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[endpoint].live
        }
    }

    fn jarvis_known(&self, list: &List, cx: &App) -> Known {
        let hosts = (0..self.endpoints.len())
            .filter(|index| {
                self.jarvis_live(*index).status == crate::state::ConnectionStatus::Connected
            })
            .filter_map(|index| Some(self.jarvis_host(list, index)?.id.clone()))
            .collect();
        let tab = self.live.snapshot.as_deref().and_then(|snapshot| {
            let id = self.focused_herdr_tab()?;
            let tab = snapshot.tabs.iter().find(|tab| tab.tab_id == id)?;
            let device = self.jarvis_host(list, self.selected_endpoint);
            Some(Front {
                host: device.map(|device| device.id.clone()),
                workspace_id: tab.workspace_id.clone(),
                tab_id: tab.tab_id.clone(),
                pane_id: snapshot
                    .agents
                    .iter()
                    .find(|agent| {
                        agent.tab_id == id
                            && Some(&agent.pane_id) == snapshot.focused_pane_id.as_ref()
                    })
                    .map(|agent| agent.pane_id.clone()),
                title: herdr_board::tab_title(tab, snapshot),
                space: herdr_board::workspace_label_by_id(snapshot, &tab.workspace_id)
                    .unwrap_or_default()
                    .to_owned(),
                device: device.map_or_else(
                    || self.endpoints[self.selected_endpoint].label.clone(),
                    |device| device.name.clone(),
                ),
            })
        });
        let name = theme_name(&self.config.theme, crate::app::light_appearance(cx));
        Known {
            theme: Colors::new(name, &self.theme, self.state_indicators(cx)),
            hosts,
            tab,
        }
    }

    /// The state colors the sidebar's tabs use.
    pub(crate) fn state_indicators(&self, cx: &App) -> Indicators {
        let light = matches!(
            cx.window_appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        Indicators::new(self.settings.shared.as_ref(), light, &self.theme)
    }

    /// Whether the page is there to be shown.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn jarvis_ready(&self) -> bool {
        self.jarvis_shown() && self.jarvis.panel.loaded
    }

    /// Loads the page from the server that answers, and tells it what changed
    /// about the window. Runs on every window tick.
    pub(crate) fn poll_jarvis_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "macos", windows))]
        if self.jarvis_shown() {
            self.load_jarvis(window, cx);
            self.tell_jarvis(cx);
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = (window, cx);
    }

    #[cfg(any(target_os = "macos", windows))]
    fn load_jarvis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::browser::{Location, Tab, WebUrl};
        let id = TabId::JARVIS;
        let Some(base) = self.jarvis.list().and_then(|list| list.base.as_ref()) else {
            return;
        };
        let panel = &self.jarvis.panel;
        let current = panel.asked.as_ref().is_some_and(|(asked, at)| {
            asked == base && (panel.loaded || at.elapsed() < LOAD_RETRY)
        });
        let made = self.browser.pages.contains(id);
        // A window behind others starts no page of its own.
        if current || !made && !window.is_window_active() {
            return;
        }
        let page = base.join(PATH).ok();
        let Some(url) = page.and_then(|page| WebUrl::try_from(page.as_str()).ok()) else {
            return;
        };
        self.jarvis.panel.asked = Some((base.clone(), Instant::now()));
        self.jarvis.panel.loaded = false;
        self.jarvis.panel.spoke = false;
        let location = Location::Web { url };
        if made {
            self.browser.pages.load(id, &location, cx);
            return;
        }
        let tab = Tab {
            id,
            scope: crate::browser::scope(&self.endpoints[self.selected_endpoint]),
            workspace_id: String::new(),
            location: Some(location),
            title: String::new(),
            origin: None,
            session: None,
        };
        match self.browser.pages.ensure(&tab, window, cx) {
            Ok(()) => self.browser.failed.remove(&id),
            Err(error) => {
                tracing::warn!(category = "jarvis", %error, "could not create the Jarvis panel");
                self.browser.failed.insert(id, error.to_string().into())
            }
        };
        cx.notify();
    }

    #[cfg(any(target_os = "macos", windows))]
    fn tell_jarvis(&mut self, cx: &mut Context<Self>) {
        let panel = &self.jarvis.panel;
        let Some(list) = self.jarvis.list().filter(|_| panel.loaded && panel.stale) else {
            return;
        };
        let known = self.jarvis_known(list, cx);
        let panel = &mut self.jarvis.panel;
        panel.stale = false;
        if panel.told.as_ref() == Some(&known) && panel.open.is_none() && !panel.focus {
            return;
        }
        let focus = panel.focus;
        let message = panel.message(known);
        if focus {
            self.browser.pages.focus(TabId::JARVIS, cx);
        }
        self.browser.pages.script(
            TabId::JARVIS,
            &format!("window.jarvisPanel?.({message})"),
            cx,
        );
    }

    /// The page loaded. It counts only at the server's own address, and once
    /// its script ran.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn jarvis_loaded(&mut self, address: &str, cx: &mut Context<Self>) {
        let at = Url::parse(address).ok().map(|url| url.origin());
        let panel = &mut self.jarvis.panel;
        let home = panel
            .asked
            .as_ref()
            .is_some_and(|(base, _)| Some(base.origin()) == at);
        panel.loaded = std::mem::take(&mut panel.spoke) && home;
        panel.told = None;
        cx.notify();
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn jarvis_posted(
        &mut self,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = serde_json::from_str(body);
        if matches!(asked, Ok(Asked::Loaded)) {
            self.jarvis.panel.spoke = true;
            return;
        }
        if !self.jarvis.panel.loaded {
            return;
        }
        match asked {
            Ok(Asked::Go {
                host,
                workspace,
                tab,
                pane,
            }) => self.go_to_jarvis_tab(&host, workspace, tab, pane, cx),
            Ok(Asked::Loaded) => {}
            Ok(Asked::Keep { state }) => self.jarvis.panel.kept = Some(state),
            Ok(Asked::Leave) => self.leave_jarvis(window, cx),
            Ok(Asked::Close) => self.set_jarvis(false, window, cx),
            Err(error) => tracing::debug!(%error, "Ignored a message from the Jarvis panel"),
        }
    }

    /// A link in the page. A report opens as a page beside the terminal, as
    /// one an agent prints does, and anything else in the system browser.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn jarvis_link(
        &mut self,
        url: crate::browser::WebUrl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.browser_key().filter(|_| url.report_title().is_some()) {
            Some((_, workspace)) => {
                let device = self.endpoints[self.selected_endpoint].id.clone();
                self.open_workspace_page(&device, &workspace, url, window, cx);
            }
            None => self.open_outside(&url, cx),
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    fn go_to_jarvis_tab(
        &mut self,
        host: &str,
        workspace: String,
        tab: String,
        pane: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self.jarvis.list().and_then(|list| {
            (0..self.endpoints.len()).find(|index| {
                self.jarvis_host(list, *index)
                    .is_some_and(|device| device.id == host)
            })
        });
        let open = endpoint.filter(|index| {
            self.jarvis_live(*index)
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| {
                    snapshot
                        .tabs
                        .iter()
                        .any(|open| open.tab_id == tab && open.workspace_id == workspace)
                })
        });
        match open {
            Some(index) => {
                let device = self.endpoints[index].id.clone();
                match pane.filter(|pane| self.shares_tab(index, &tab, pane)) {
                    Some(pane) => {
                        self.navigate_endpoint(&device, NavigationTarget::Pane(&pane), cx);
                    }
                    None => self.show_waiting(device, workspace, tab, cx),
                }
            }
            None => self.show_flash(Flash::warning("That tab is no longer open"), cx),
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    fn shares_tab(&self, endpoint: usize, tab: &str, pane: &str) -> bool {
        let Some(snapshot) = self.jarvis_live(endpoint).snapshot.as_ref() else {
            return false;
        };
        let agents = || snapshot.agents.iter().filter(|agent| agent.tab_id == tab);
        agents().count() > 1 && agents().any(|agent| agent.pane_id == pane)
    }

    /// The room the panel takes at the window's right edge.
    pub(crate) fn jarvis_width(&self) -> f32 {
        if self.jarvis_shown() {
            self.jarvis_width.width(self.viewport_width)
        } else {
            0.
        }
    }

    pub(crate) fn render_jarvis_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.jarvis_shown().then_some(())?;
        let theme = &self.theme;
        let note = match (
            self.browser.failed.get(&TabId::JARVIS),
            self.jarvis.reading().is_some_and(|reading| reading.failed),
        ) {
            (Some(message), _) => format!("Could not show this page: {message}").into(),
            (None, true) => SharedString::from("Jarvis is not answering"),
            (None, false) => "Connecting to Jarvis".into(),
        };
        #[cfg(any(target_os = "macos", windows))]
        let (page, ready) = (self.page_area(TabId::JARVIS), self.jarvis_ready());
        #[cfg(not(any(target_os = "macos", windows)))]
        let (page, ready): (Option<Div>, bool) = (None, false);
        let panel = div()
            .id("jarvis-panel")
            .debug_selector(|| "jarvis-panel".into())
            .capture_any_mouse_down(crate::activity::region("jarvis panel"))
            .flex()
            .flex_none()
            .h_full()
            // The page covers whatever is drawn under it, so the edge to drag
            // keeps a strip of its own.
            .pl(px(crate::panel_resize::HANDLE))
            .bg(rgb(theme.sidebar_background()))
            .border_l_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .when(!ready, |body| {
                        body.child(
                            div()
                                .debug_selector(|| "jarvis-note".into())
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .px_4()
                                .text_center()
                                .text_color(rgb(theme.muted))
                                .child(note),
                        )
                    })
                    .children(page),
            );
        Some(
            self.resizable_panel(panel, "jarvis-resize", PanelDrag::Jarvis, None, cx)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
