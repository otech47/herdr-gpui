//! The sidebar: spaces and agents, the rows that show them, and the hover
//! menu a resting pointer opens.

mod agents;
mod cell;
mod close_ready;
mod control;
mod device_answer;
mod host_row;
mod hover;
mod jarvis;
mod layout;
mod layouts;
mod metrics;
mod order;
mod ports;
pub(crate) mod preview;
mod rail;
mod render;
mod reorder;
mod resize_edge;
mod row;
mod row_answer;
mod sections;
mod tab_reorder;
mod tabs;
mod title_request;
mod tokens;
mod trailing;
mod view;
mod workspaces;

#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "integration-test"))]
pub(crate) mod layout_tests;

#[cfg(all(feature = "integration-test", target_os = "macos"))]
pub(crate) mod native_tests;

pub(crate) use {
    agents::{Indicators, Mark, agent_name, state_label, status_indicator},
    hover::{HoverMenu, HoverRest},
    metrics::{ARROW_RESERVE, HOST_ARROW_WIDTH, HOST_GAP, ICON_RESERVE, LABEL_GAP, STATUS_WIDTH},
    ports::PortsMenu,
    rail::SidebarMode,
    reorder::WorkspaceDrag,
    resize_edge::REACH as RESIZE_REACH,
    row::{compact, github_mark, label_text},
    tab_reorder::TabRowDrag,
    title_request::Answer as TitleAnswer,
    view::SidebarView,
    workspaces::workspace_label,
};

pub(crate) use order::step as sidebar_step;
pub(crate) use tabs::attention::AttentionLedger;
#[cfg(unix)]
pub(crate) use tabs::workspace_label_by_id;

#[cfg(any(test, feature = "integration-test"))]
pub(crate) use metrics::LABEL_WIDTH;

pub(crate) use view::cached as cached_view;

use agents::{agents_sort, sorted_agents};
use metrics::*;
use row::RowBadge;
use workspaces::visible_workspace_entries;

pub(crate) const DEVICE_FOOTER_HEIGHT: f32 = 40.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SidebarDrag {
    Width {
        start: f32,
        width: f32,
    },
    /// The boundary between the two growing lists: spaces and agents, or
    /// tabs and agents when a tabs list is shown.
    Split,
    /// The spaces list's own height, above a tabs list.
    Spaces,
}
