//! The Jarvis section: what the user asked Jarvis for, in the groups the
//! phone app shows. A request and the tab working on it are two sides of one
//! thing, so a press on a request goes to its tab, and the Jarvis icon on
//! either one opens the conversation beside that tab's terminal.

use super::{
    agents::Mark,
    cell::{AgentRow, Cell, RowContext, RowData, RowLayout},
    control, label_text,
    layout::ROW_GROUP,
    tokens::{ResolvedToken, TextRole, TokenKind},
    trailing::Trailing,
};
use crate::{
    HerdrWindow, NavigationTarget,
    browser::{EMBEDDED, PageSource, Pick, WebUrl},
    config::TokenStyle,
    jarvis::{Group, List, Request},
    preferences::Section,
};
use gpui::{prelude::*, *};
use herdr_client::{ConnectTarget, protocol::AgentStatus};

/// How long the pointer rests on a request before its last message shows.
const PREVIEW_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
/// The most of the window's height the list takes before it scrolls.
const MAX_SHARE: f32 = 0.4;

/// A request's tab in one of this window's devices.
struct Spot {
    endpoint: usize,
    workspace: String,
    tab: String,
}

/// When the button that opens a conversation shows.
pub(super) enum Shown {
    Always,
    /// Over the end of the row's label while the pointer is on the row, in
    /// the row's fills at rest and hovered.
    OnHover(u32, u32),
}

fn mark(group: Group) -> Mark {
    Mark::Status(match group {
        Group::NeedsYou => AgentStatus::Blocked,
        Group::Unread => AgentStatus::Done,
        Group::Running => AgentStatus::Working,
        Group::Done => AgentStatus::Idle,
    })
}

/// Where a request's work runs, as the waiting tabs name a place: the device
/// only when it is not this one.
fn place(list: &List, request: &Request) -> Option<String> {
    let place = request.place.as_ref()?;
    if place.space == "background" {
        return Some(place.space.clone());
    }
    let here = list
        .devices
        .iter()
        .any(|device| device.id == place.host && is_machine(list, &device.machine));
    Some(match (place.space.is_empty(), here) {
        (true, _) => place.host_name.clone(),
        (false, here) => {
            herdr_board::waiting_place(&place.space, (!here).then_some(place.host_name.as_str()))
        }
    })
}

fn is_machine(list: &List, name: &str) -> bool {
    list.machine
        .as_deref()
        .is_some_and(|machine| machine.eq_ignore_ascii_case(name))
}

fn lines(request: &Request, place: Option<String>) -> Vec<Vec<ResolvedToken>> {
    let plain = |kind| ResolvedToken {
        kind,
        style: TokenStyle::default(),
    };
    let mut first = vec![
        plain(TokenKind::StateIcon),
        ResolvedToken {
            kind: TokenKind::Text(request.title.clone().into(), TextRole::Workspace),
            style: TokenStyle {
                bold: Some(false),
                ..TokenStyle::default()
            },
        },
    ];
    first.extend(place.map(|place| plain(TokenKind::Tag(place.into(), TextRole::Muted))));
    let mut lines = vec![first];
    // Only what the user has yet to read or answer takes a second line. Some
    // titles are the message's own first words.
    let said = request
        .line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let said = said
        .strip_prefix(request.title.as_str())
        .unwrap_or(&said)
        .trim_start();
    if matches!(request.group, Group::NeedsYou | Group::Unread) && !said.is_empty() {
        lines.push(vec![plain(TokenKind::Text(
            said.to_owned().into(),
            TextRole::Muted,
        ))]);
    }
    lines
}

impl HerdrWindow {
    /// Whether the section is on: the user turned it on, and `[jarvis]` says
    /// where to read.
    pub(crate) fn jarvis_shown(&self) -> bool {
        self.jarvis.shown && !self.config.jarvis.is_empty()
    }

    pub(crate) fn toggle_jarvis(&mut self, cx: &mut Context<Self>) {
        self.jarvis.shown = !self.jarvis.shown;
        self.sidebar_sections_modified = true;
        self.save_chrome();
        cx.notify();
    }

    /// The name Jarvis has for one of this window's devices.
    fn jarvis_host<'a>(&self, list: &'a List, endpoint: usize) -> Option<&'a str> {
        let endpoint = &self.endpoints[endpoint];
        list.devices
            .iter()
            .find(|device| {
                if endpoint.id == crate::endpoint::LOCAL {
                    return is_machine(list, &device.machine);
                }
                device.name == endpoint.label
                    || matches!(&endpoint.connection.target,
                        ConnectTarget::Ssh { target, .. } if *target == device.id)
            })
            .map(|device| device.id.as_str())
    }

    /// The request the tab on `endpoint` works on, while the section is on.
    pub(super) fn jarvis_request_of(&self, endpoint: usize, tab: &str) -> Option<&Request> {
        let list = self.jarvis_shown().then(|| self.jarvis.list()).flatten()?;
        list.of_tab(self.jarvis_host(list, endpoint)?, tab)
    }

    /// The tab to show for a request: one that is open on a connected device.
    fn jarvis_spot(&self, list: &List, request: &Request) -> Option<Spot> {
        request.tabs().find_map(|tab| {
            let endpoint = (0..self.endpoints.len())
                .find(|index| self.jarvis_host(list, *index) == Some(tab.host.as_str()))?;
            let live = if endpoint == self.selected_endpoint {
                &self.live
            } else {
                &self.endpoints[endpoint].live
            };
            (live.status == crate::state::ConnectionStatus::Connected).then_some(())?;
            live.snapshot
                .as_ref()?
                .tabs
                .iter()
                .find(|open| open.tab_id == tab.tab_id && open.workspace_id == tab.workspace_id)
                .map(|open| Spot {
                    endpoint,
                    workspace: open.workspace_id.clone(),
                    tab: open.tab_id.clone(),
                })
        })
    }

    /// Goes to the request's tab, or to its conversation when no tab of this
    /// window's devices carries it.
    fn open_jarvis_request(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.jarvis.list().and_then(|list| list.request(id)) else {
            return;
        };
        let unread = request.unread;
        let spot = self
            .jarvis
            .list()
            .and_then(|list| self.jarvis_spot(list, request));
        let Some(spot) = spot else {
            self.open_jarvis_conversation(id, window, cx);
            return;
        };
        if unread {
            self.jarvis.see(id);
        }
        let device = self.endpoints[spot.endpoint].id.clone();
        self.show_waiting(device, spot.workspace, spot.tab, cx);
        cx.notify();
    }

    /// Opens the request's page: beside its tab's terminal when it has one
    /// here, else in the space on screen. The page itself marks it read.
    pub(super) fn open_jarvis_conversation(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.jarvis.list() else {
            return;
        };
        let url = list
            .page(Some(id))
            .and_then(|url| WebUrl::try_from(url.as_str()).ok());
        let spot = list
            .request(id)
            .and_then(|request| self.jarvis_spot(list, request))
            .filter(|_| EMBEDDED);
        let (Some(url), Some(spot)) = (url.clone(), spot) else {
            self.open_jarvis_page(url, window, cx);
            return;
        };
        let endpoint = &self.endpoints[spot.endpoint];
        let device = endpoint.id.clone();
        let source = PageSource {
            scope: crate::browser::scope(endpoint),
            workspace: spot.workspace,
            session: Pick::Herdr(spot.tab.clone()),
            pane: None,
        };
        if self.navigate_endpoint(&device, NavigationTarget::Tab(&spot.tab), cx) {
            self.open_session_link(&source, url, window, cx);
        }
    }

    /// Opens a page of Jarvis's in the space on screen, once.
    fn open_jarvis_page(
        &mut self,
        url: Option<WebUrl>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(url) = url else { return };
        let device = self.endpoints[self.selected_endpoint].id.clone();
        match self.browser_key() {
            Some((_, workspace)) => {
                self.open_workspace_page(&device, &workspace, url, window, cx);
            }
            None => self.open_browser_tab(Some(url), window, cx),
        }
    }

    /// The button that opens the conversation, on a request's row and on the
    /// row of a tab that carries one.
    pub(super) fn jarvis_button(
        &self,
        key: &str,
        id: &str,
        shown: Shown,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        let selector = format!("jarvis-open-{key}");
        let id = id.to_owned();
        control::icon_control(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone()),
            &self.theme,
        )
        .group("jarvis-open")
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .map(|button| match shown {
            Shown::Always => button,
            Shown::OnHover(rest, hovered) => button
                .bg(rgb(rest))
                .opacity(0.)
                .group_hover(ROW_GROUP, move |button| button.bg(rgb(hovered)).opacity(1.)),
        })
        .child(control::icon(
            "icons/jarvis.svg",
            12.,
            "jarvis-open",
            &self.theme,
        ))
        .tooltip(move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: "Open the conversation".into(),
                foreground,
                surface,
            })
            .into()
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_jarvis_conversation(&id, window, cx);
        }))
    }

    /// The section, between the spaces and the tabs.
    pub(super) fn jarvis_section(
        &self,
        rows: &'static dyn RowLayout,
        row_cx: &RowContext<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.jarvis_shown().then_some(())?;
        let open = self.section_open(Section::Jarvis);
        let max = f32::from(window.viewport_size().height) * MAX_SHARE;
        let look = row_cx.look;
        Some(
            div()
                .debug_selector(|| "jarvis-section".into())
                .flex()
                .flex_col()
                .flex_none()
                .overflow_hidden()
                .child(self.section_header(
                    Section::Jarvis,
                    self.jarvis_ask(cx),
                    row_cx.font,
                    row_cx.theme,
                    look,
                    cx,
                ))
                .when(open, |section| {
                    section.child(
                        div()
                            .id("jarvis-scroll")
                            .debug_selector(|| "jarvis-scroll".into())
                            .flex()
                            .flex_col()
                            .flex_none()
                            .max_h(px(max))
                            .overflow_y_scroll()
                            .children(self.jarvis_rows(rows, row_cx, cx)),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .h(px(super::sections::HANDLE_HEIGHT))
                        .border_t_1()
                        .border_color(rgb(row_cx.theme.active)),
                ),
        )
    }

    /// A new request, once an address answered.
    fn jarvis_ask(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.jarvis.list()?;
        Some(
            control::text_control(
                div()
                    .id("jarvis-ask")
                    .debug_selector(|| "jarvis-ask".into()),
                &self.theme,
            )
            .child(label_text("ask"))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                let url = this
                    .jarvis
                    .list()
                    .and_then(|list| list.page(None))
                    .and_then(|url| WebUrl::try_from(url.as_str()).ok());
                this.open_jarvis_page(url, window, cx);
            }))
            .into_any_element(),
        )
    }

    fn jarvis_rows(
        &self,
        rows: &'static dyn RowLayout,
        row_cx: &RowContext<'_>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let heading = |selector: String, child: AnyElement| {
            div()
                .debug_selector(move || selector.clone())
                .flex_none()
                .px(px(row_cx.look.content_x()))
                .pt(px(row_cx.look.density.gap()))
                .text_color(rgb(row_cx.theme.muted))
                .flex()
                .child(child)
                .into_any_element()
        };
        let mut elements = Vec::new();
        let reading = self.jarvis.reading();
        if reading.is_some_and(|reading| reading.failed) {
            elements.push(heading(
                "jarvis-silent".into(),
                label_text("Jarvis is not answering").into_any_element(),
            ));
        }
        let Some(list) = reading.and_then(|reading| reading.list.as_ref()) else {
            return elements;
        };
        let current = self
            .live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.tabs.iter().find(|tab| tab.focused))
            .and_then(|tab| self.jarvis_request_of(self.selected_endpoint, &tab.tab_id))
            .map(|request| request.id.as_str());
        for group in Group::ALL {
            let count = list.in_group(group).count();
            if count == 0 {
                continue;
            }
            let name = group.name();
            let selector = format!("jarvis-group-{}", name.replace(' ', "-"));
            if group == Group::Done {
                let open = self.jarvis.done_open;
                let arrow = if open { "\u{25be}" } else { "\u{25b8}" };
                elements.push(heading(
                    selector,
                    control::text_control(
                        div()
                            .id("jarvis-done")
                            .debug_selector(|| "jarvis-done".into()),
                        row_cx.theme,
                    )
                    .child(label_text(&format!("{name} {count} {arrow}")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.jarvis.done_open = !this.jarvis.done_open;
                        cx.notify();
                    }))
                    .into_any_element(),
                ));
                if !open {
                    continue;
                }
            } else {
                elements.push(heading(selector, label_text(name).into_any_element()));
            }
            for request in list.in_group(group) {
                let selected = current == Some(request.id.as_str());
                elements.push(self.jarvis_row(rows, row_cx, list, request, selected, cx));
            }
        }
        elements
    }

    fn jarvis_row(
        &self,
        rows: &'static dyn RowLayout,
        row_cx: &RowContext<'_>,
        list: &List,
        request: &Request,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("jarvis-{}", request.id);
        let id = request.id.clone();
        // Without a tab here the row itself opens the conversation.
        let button = self.jarvis_spot(list, request).map(|_| {
            let slot = Trailing::new(row_cx);
            let fill = |hovered| row_cx.look.row_fill(selected, hovered, row_cx.theme);
            slot.place(self.jarvis_button(
                &key,
                &id,
                Shown::OnHover(fill(false), fill(true)),
                slot.size,
                cx,
            ))
        });
        let (foreground, muted, surface) =
            (self.theme.foreground, self.theme.muted, self.theme.surface);
        let (title, line) = (
            SharedString::from(request.title.clone()),
            SharedString::from(request.line.clone()),
        );
        Cell::new(
            rows,
            RowData::Agent(AgentRow {
                key: key.clone(),
                name: &request.title,
                icon: crate::icons::AgentIcon::Generic,
                status: mark(request.group),
                place: None,
                status_text: None,
                lines: lines(request, place(list, request)),
                icon_line: None,
            }),
            row_cx,
        )
        .selected(selected)
        .row()
        .when_some(button, |row, button| row.child(button))
        .id(SharedString::from(key))
        .tooltip(move |_, cx| {
            cx.new(|_| Preview {
                title: title.clone(),
                line: line.clone(),
                foreground,
                muted,
                surface,
            })
            .into()
        })
        .tooltip_show_delay(PREVIEW_DELAY)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_jarvis_request(&id, window, cx);
        }))
        .into_any_element()
    }
}

/// A request's whole title and last message, which its row cuts short.
struct Preview {
    title: SharedString,
    line: SharedString,
    foreground: u32,
    muted: u32,
    surface: u32,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(crate::config::corners::CONTROL))
            .shadow_md()
            .text_size(px(12.))
            .text_color(rgb(self.foreground))
            .bg(rgb(self.surface))
            .child(self.title.clone())
            .when(!self.line.is_empty(), |card| {
                card.child(
                    div()
                        .pt(px(4.))
                        .text_color(rgb(self.muted))
                        .child(self.line.clone()),
                )
            })
    }
}
