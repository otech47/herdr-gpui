//! The tabs list's rows, one line each: a tab's state, the number cmd-1 to
//! cmd-9 count it by, then its title, with a close button at the end on the
//! selected device's own tabs. The header's options menu chooses the devices
//! to list and the order of their tabs.

use super::{
    cell::{AgentRow, Cell, RowContext, RowData, RowLayout},
    close_ready, control, label_text,
    layout::{Compact, SidebarLook},
    row::first_agent_line_fits,
    row_answer,
    tab_reorder::row_key,
    title_request,
    tokens::{ResolvedToken, TextRole, TokenKind},
    trailing::Trailing,
};
use crate::{
    HerdrWindow, NavigationTarget, config::TokenStyle, preferences::TabsView, reorder::preview,
};
use gpui::{prelude::*, *};
use herdr_board::{CloseReady, TitleRequest};
use std::{ops::Range, time::Instant};

pub(super) mod attention;
mod elsewhere;
pub(in crate::sidebar) mod switches;
mod views;
pub(super) use herdr_board::tab_title;
pub(crate) use views::ListedTab;
#[cfg(unix)]
pub(crate) use views::workspace_label_by_id;

/// Each listed row as its own drop unit, its child index and painted shift.
pub(super) type DropRows = Vec<(usize, usize, Pixels)>;

/// The tabs list's rows, and what a drag among them needs from this frame.
pub(super) struct TabRows {
    pub(super) rows: Vec<AnyElement>,
    /// While a drag previews, the rows, the carried row's index and the
    /// positions of the rows it may land among.
    pub(super) drop: Option<(DropRows, usize, Range<usize>)>,
    /// Whether a row is still sliding, so the next frame is drawn.
    pub(super) sliding: bool,
}

impl HerdrWindow {
    pub(super) fn tab_rows(
        &self,
        rows: &'static dyn RowLayout,
        row_cx: &RowContext<'_>,
        content_x: f32,
        listed: &[ListedTab<'_>],
        members: &switches::Members<'_>,
        cx: &mut Context<Self>,
    ) -> TabRows {
        let names: Vec<String> = listed
            .iter()
            .map(|row| {
                herdr_board::tab_agent(row.snapshot, &row.tab.tab_id)
                    .and_then(|agent| self.title_accepted_here(row.endpoint, agent))
                    .map_or_else(|| tab_title(row.tab, row.snapshot), str::to_owned)
            })
            .collect();
        let mut elements = self.waiting_rows(rows, row_cx, content_x, listed, cx);
        let lead = elements.len();
        if listed.is_empty() {
            elements.push(
                div()
                    .px(px(content_x))
                    .text_color(rgb(row_cx.theme.muted))
                    .child(label_text("no tabs"))
                    .into_any_element(),
            );
            return TabRows {
                rows: elements,
                drop: None,
                sliding: false,
            };
        }
        let multi = self.endpoints.len() > 1;
        let view = self.sidebar_tabs_view;
        let grouped = view == TabsView::ByDevice && multi;
        let scroll = &self.sidebar_scroll[2];
        let keys: Vec<String> = listed
            .iter()
            .map(|row| row_key(&self.endpoints[row.endpoint].id, &row.tab.tab_id))
            .collect();
        let endpoints: Vec<usize> = listed.iter().map(|row| row.endpoint).collect();
        // Each row's child index in the list, past the waiting rows and the
        // device lines above it.
        let children: Vec<usize> = {
            let (mut group, mut next) = (None, lead);
            endpoints
                .iter()
                .map(|&endpoint| {
                    if grouped && group != Some(endpoint) {
                        group = Some(endpoint);
                        next += 1;
                    }
                    next += 1;
                    next - 1
                })
                .collect()
        };
        let drag = self.tab_row_drag.as_ref().and_then(|drag| {
            let dragged = keys.iter().position(|key| *key == drag.key)?;
            let among = self.drag_rows(listed, dragged);
            drag.previewing(keys[among.clone()].iter().map(String::as_str))
                .then_some((drag, dragged, among))
        });
        let floating = drag.as_ref().is_some_and(|(drag, ..)| drag.floating());
        // Each row's shift for the drop in preview, from the heights the last
        // frame laid out: shifting moves rows, never resizes them.
        let shifts = drag.as_ref().map_or_else(Vec::new, |(drag, dragged, _)| {
            let heights: Vec<f32> = children
                .iter()
                .map(|&child| {
                    scroll
                        .bounds_for_item(child)
                        .map_or(0., |bounds| f32::from(bounds.size.height))
                })
                .collect();
            preview(&heights, *dragged, drag.target.unwrap_or(*dragged))
        });
        let now = Instant::now();
        let mut sliding = false;
        let mut drop = Vec::new();
        elements.reserve(listed.len());
        let mut group = None;
        for (position, (row, name)) in listed.iter().zip(&names).enumerate() {
            let endpoint = &self.endpoints[row.endpoint];
            let own = row.endpoint == self.selected_endpoint;
            if grouped && group != Some(row.endpoint) {
                group = Some(row.endpoint);
                elements.push(tab_group_line(
                    &endpoint.id,
                    &endpoint.label,
                    self.config.device_screen(&endpoint.id).cloned(),
                    content_x,
                    row_cx,
                ));
            }
            let device = (view == TabsView::All && multi).then_some(endpoint.label.as_str());
            let agent = row
                .snapshot
                .agents
                .iter()
                .find(|agent| agent.tab_id == row.tab.tab_id);
            let model = agent
                .and_then(|agent| {
                    self.agent_models
                        .get(&endpoint.connection.target, &agent.pane_id)
                })
                .map(|model| crate::agent_models::tooltip(None, model, &self.theme));
            let id = row.tab.tab_id.clone();
            let endpoint_id = endpoint.id.clone();
            let context_id = id.clone();
            let close_id = id.clone();
            let press_id = id.clone();
            let press_endpoint = row.endpoint;
            let navigate_endpoint = endpoint_id.clone();
            let carried = floating
                && drag
                    .as_ref()
                    .is_some_and(|(_, dragged, _)| *dragged == position);
            let shift = match &drag {
                Some((drag, ..)) if carried => {
                    drag.pin(&keys[position], f32::from(drag.offset()), now);
                    drag.offset()
                }
                Some((drag, ..)) => {
                    let (at, moving) = drag.slide(&keys[position], shifts[position], now);
                    sliding |= moving;
                    px(at)
                }
                None => px(0.),
            };
            if drag.is_some() {
                drop.push((position, children[position], shift));
            }
            let session = crate::browser::Pick::Herdr(id.clone());
            let pages = self.session_page_count(
                &crate::browser::scope(endpoint),
                &row.tab.workspace_id,
                &session,
                cx,
            );
            let member = members
                .get(&(row.endpoint, row.tab.tab_id.as_str()))
                .copied();
            let gutter = row_cx.look.density.gap();
            let context = RowContext {
                width: row_cx.width - member.map_or(0., |_| gutter + 1.),
                look: member.map_or(row_cx.look, |_| SidebarLook {
                    density: &Compact,
                    ..row_cx.look
                }),
                ..*row_cx
            };
            // A close suggestion shows on every listed row. Only the selected
            // device's rows answer it, as only its tabs close from the list.
            let ready = CloseReady::in_tab(&row.snapshot.agents, &row.tab.tab_id)
                .filter(|ready| !self.close_kept_here(row.endpoint, *ready));
            let trailing = Trailing::new(&context);
            let request = TitleRequest::in_tab(&row.snapshot.agents, &row.tab.tab_id)
                .filter(|request| own && !self.title_answered(row.endpoint, *request));
            // Either offered line ends in a check and a cross.
            let answered = request.is_some() || own && ready.is_some();
            let answer = answered.then(|| row_answer::trailing(&context));
            // A tab working on a request to Jarvis shows it in the panel.
            let request_id = member
                .is_none_or(|member| member.first)
                .then(|| self.jarvis_request_of(row.endpoint, &row.tab.tab_id))
                .flatten()
                .map(|request| request.id.clone());
            let asked = request_id.map(|id| (trailing.beside(&context), id));
            let last = asked.as_ref().map_or(&trailing, |(slot, _)| slot);
            let tab_cx = answer
                .as_ref()
                .map_or(last, |answer| last.wider(answer))
                .context(&context);
            let mut line = tab_line(
                member.map_or(name.as_str(), |m| m.provider),
                position + 1,
                device.filter(|_| member.is_none()),
            );
            let detail_start = line.len();
            if let Some(member) = member {
                line.push(ResolvedToken {
                    kind: TokenKind::Tag(member.state.into(), TextRole::Secondary),
                    style: TokenStyle::default(),
                });
            }
            if pages > 0 {
                line.push(ResolvedToken {
                    kind: TokenKind::Tag(
                        format!("{pages} {}", if pages == 1 { "page" } else { "pages" }).into(),
                        TextRole::Secondary,
                    ),
                    style: TokenStyle::default(),
                });
            }
            let mut lines = if let Some(member) = member
                && !first_agent_line_fits(&line, &tab_cx)
            {
                let mut detail = line.split_off(detail_start);
                if let Some(status) = detail.first_mut() {
                    status.kind = TokenKind::Text(member.state.into(), TextRole::Secondary);
                }
                vec![line, detail]
            } else {
                vec![line]
            };
            // The close suggestion comes first: a tab about to close needs
            // no new name.
            let close = ready.and_then(|ready| {
                let slot =
                    own.then(|| row_answer::trailing(&context).on_line(lines.len(), &tab_cx));
                lines.push(close_ready::line(ready, &self.theme));
                let key = format!("tab-{id}");
                slot.map(|slot| {
                    slot.place(self.close_ready_controls(
                        &key,
                        row.endpoint,
                        &close_id,
                        ready,
                        slot.size,
                        cx,
                    ))
                })
            });
            let answer = request.map(|request| {
                let slot = row_answer::trailing(&context).on_line(lines.len(), &tab_cx);
                lines.push(title_request::line(request));
                let key = format!("tab-{id}");
                slot.place(self.title_request_controls(&key, row.endpoint, request, slot.size, cx))
            });
            let selected = own
                && self
                    .active_page_session(cx)
                    .as_ref()
                    .map_or(row.tab.focused, |active| active == &session);
            let refresh = agent
                .filter(|agent| {
                    own && request.is_none() && !carried && agent.agent.as_deref() == Some("claude")
                })
                .map(|agent| {
                    let (look, theme) = (tab_cx.look, &self.theme);
                    let fill = (
                        look.row_fill(selected, false, theme),
                        look.row_fill(selected, true, theme),
                    );
                    let pending = self.title_refresh_pending(row.endpoint, agent);
                    let slot = last.left_of(&context);
                    slot.place(self.title_refresh_button(
                        &format!("tab-{id}"),
                        row.endpoint,
                        &agent.pane_id,
                        pending,
                        fill,
                        slot.size,
                        cx,
                    ))
                });
            let conversation = asked.as_ref().map(|(slot, request)| {
                let key = format!("tab-{endpoint_id}-{id}");
                slot.place(self.jarvis_button(&key, request, slot.size, cx))
            });
            let element = Cell::new(
                rows,
                RowData::Agent(AgentRow {
                    key: if own {
                        format!("tab-{id}")
                    } else {
                        format!("tab-{endpoint_id}-{id}")
                    },
                    name: name.as_str(),
                    icon: match agent {
                        Some(agent) => {
                            crate::icons::AgentIcon::from_identity(agent.agent.as_deref())
                        }
                        None => crate::icons::AgentIcon::Generic,
                    },
                    status: self.mark(row.endpoint, agent, row.tab.agent_status),
                    place: None,
                    status_text: None,
                    lines,
                    icon_line: Some(0),
                }),
                &tab_cx,
            )
            .selected(selected)
            .row()
            .when(own, |row| {
                row.child(trailing.place(self.tab_close_button(&close_id, cx)))
            })
            .when_some(close, |row, close| row.child(close))
            .when_some(answer, |row, answer| row.child(answer))
            .when_some(refresh, |row, refresh| row.child(refresh))
            .when_some(conversation, |row, button| row.child(button))
            .id(SharedString::from(format!("tab-{endpoint_id}-{id}")))
            .when_some(model, |row, model| {
                row.tooltip(model)
                    .tooltip_show_delay(crate::agent_models::SHOW_DELAY)
            })
            .when(own, |row| {
                row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_tab_menu(&context_id, None, event.position, window, cx);
                        this.menu.opening_right_click =
                            this.menu.page == Some(crate::menu::Page::Tab);
                    }),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.navigate_endpoint(&navigate_endpoint, NavigationTarget::Tab(&id), cx);
                window.focus(&this.focus, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 1 {
                        this.press_tab_row(press_endpoint, &press_id, event.position, cx);
                    }
                }),
            )
            .when(carried, |row| row.cursor_grabbing())
            .when(shift != px(0.), |row| row.top(shift))
            .into_any_element();
            let element = if let Some(member) = member {
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .when(member.first, |section| {
                        section.child(
                            div()
                                .px(px(content_x))
                                .flex()
                                .items_center()
                                .gap(px(tab_cx.look.density.gap()))
                                .text_color(rgb(row_cx.theme.foreground))
                                .child(div().flex_1().min_w_0().truncate().child(label_text(name)))
                                .when_some(device, |header, device| {
                                    header.child(
                                        div()
                                            .max_w(relative(0.45))
                                            .truncate()
                                            .text_color(rgb(row_cx.theme.muted))
                                            .child(label_text(device)),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .ml(px(gutter))
                            .border_l_1()
                            .border_color(rgb(row_cx.theme.muted))
                            .child(element),
                    )
                    .into_any_element()
            } else {
                element
            };
            if carried {
                // Painted last so it floats over the rows it passes, while
                // its layout slot keeps the others' positions stable.
                elements.push(deferred(element).with_priority(1).into_any_element());
            } else {
                elements.push(element);
            }
        }
        TabRows {
            rows: elements,
            drop: drag.map(|(_, dragged, among)| (drop, dragged, among)),
            sliding,
        }
    }

    pub(super) fn tabs_header_controls(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (foreground, muted, surface) =
            (self.theme.foreground, self.theme.muted, self.theme.surface);
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(control::GAP))
                .text_color(rgb(muted))
                .child(
                    control::text_control(
                        div()
                            .id("sidebar-new-tab")
                            .debug_selector(|| "sidebar-new-tab".into()),
                        &self.theme,
                    )
                    .child(label_text("new tab"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.command(crate::Command::Tab, window, cx);
                    })),
                )
                .child(
                    control::text_control(
                        div()
                            .id("open-agent-session")
                            .debug_selector(|| "open-agent-session".into()),
                        &self.theme,
                    )
                    .flex()
                    .items_center()
                    .child(label_text("sessions"))
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::usage::Hint {
                            text: "Open an agent session".into(),
                            foreground,
                            surface,
                        })
                        .into()
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_agent_sessions(window, cx);
                    })),
                )
                .child(
                    control::icon_control(
                        div()
                            .id("tabs-options")
                            .debug_selector(|| "tabs-options".into()),
                        &self.theme,
                    )
                    .group("tabs-options")
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(control::icon(
                        "icons/sliders.svg",
                        12.,
                        "tabs-options",
                        &self.theme,
                    ))
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::usage::Hint {
                            text: "Tab order and device grouping".into(),
                            foreground,
                            surface,
                        })
                        .into()
                    })
                    .on_click(cx.listener(
                        |this, event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_tabs_options(event.position(), window, cx);
                        },
                    )),
                )
                .into_any_element(),
        )
    }

    /// The x at the end of a tab's row. It closes the tab the way the row's
    /// menu does, and a press on it stays here rather than focusing the tab.
    fn tab_close_button(&self, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let (muted, foreground) = (self.theme.muted, self.theme.foreground);
        let selector = format!("tab-close-{id}");
        let close_id = id.to_owned();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::config::corners::SMALL))
            .hover(move |button| button.bg(rgba((foreground << 8) | 0x24)))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(10.))
                    .text_color(rgb(muted)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_tab_close(&close_id, window, cx);
            }))
    }
}

fn tab_group_line(
    endpoint_id: &str,
    label: &str,
    screen: Option<url::Url>,
    content_x: f32,
    row_cx: &RowContext<'_>,
) -> AnyElement {
    let selector = format!("tabs-group-{endpoint_id}");
    // The same size as the icon on the device row.
    let icon = (row_cx.font.size * 0.85).round();
    div()
        .debug_selector(move || selector.clone())
        .flex_none()
        .flex()
        .items_center()
        .gap(px(super::HOST_GAP))
        .px(px(content_x))
        .pt(px(row_cx.look.density.gap()))
        .text_color(rgb(row_cx.theme.muted))
        .child(label_text(label))
        .when_some(screen, |line, url| {
            line.child(super::host_row::screen_link(
                format!("tabs-screen-{endpoint_id}"),
                url,
                icon,
                row_cx.theme,
            ))
        })
        .into_any_element()
}

/// A tab's one sidebar line: the position cmd-`number` counts, in the agent
/// role beside the agent's icon, then the title in the name color without an
/// agent row's bold. Listing every device's tabs together, the device's name
/// takes the number's place, small at the line's end so the titles line up.
pub(super) fn tab_line(
    title: &str,
    number: impl ToString,
    device: Option<&str>,
) -> Vec<ResolvedToken> {
    let plain = |kind| ResolvedToken {
        kind,
        style: TokenStyle::default(),
    };
    let title = ResolvedToken {
        kind: TokenKind::Text(SharedString::from(title.to_owned()), TextRole::Workspace),
        style: TokenStyle {
            bold: Some(false),
            ..TokenStyle::default()
        },
    };
    match device {
        Some(device) => vec![
            plain(TokenKind::StateIcon),
            title,
            plain(TokenKind::Tag(
                SharedString::from(device.to_owned()),
                TextRole::Muted,
            )),
        ],
        None => vec![
            plain(TokenKind::StateIcon),
            plain(TokenKind::Text(
                SharedString::from(number.to_string()),
                TextRole::Agent,
            )),
            title,
        ],
    }
}
