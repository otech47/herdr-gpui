//! Each agent's icon and color, by the identity the daemon reports.

use crate::Color;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Declares each agent mark once: its variant, Herdr's canonical
/// `agent_label` identity, and the embedded asset named after that identity.
macro_rules! agent_icons {
    ($($variant:ident => $label:literal,)+) => {
        /// Canonical daemon identities, independent of editable display names.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum AgentIcon {
            $($variant,)+
            Generic,
        }

        impl AgentIcon {
            pub const ALL: &[Self] = &[$(Self::$variant,)+ Self::Generic];

            pub fn from_identity(identity: Option<&str>) -> Self {
                match identity {
                    $(Some($label) => Self::$variant,)+
                    _ => Self::Generic,
                }
            }

            /// `None` for an agent without an icon of its own.
            pub fn identity(self) -> Option<&'static str> {
                match self {
                    $(Self::$variant => Some($label),)+
                    Self::Generic => None,
                }
            }

            /// The file's place in the repository's `assets` folder.
            pub fn path(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("icons/agent-", $label, ".svg"),)+
                    Self::Generic => "icons/agent-generic.svg",
                }
            }

            /// The file itself. It is drawn in `currentColor`.
            pub fn svg(self) -> &'static str {
                match self {
                    $(Self::$variant => include_str!(concat!(
                        "../../../assets/icons/agent-", $label, ".svg"
                    )),)+
                    Self::Generic => include_str!("../../../assets/icons/agent-generic.svg"),
                }
            }
        }
    };
}

// Keyed on Herdr's `src/detect/mod.rs` `agent_label`, in its declaration order.
agent_icons! {
    Pi => "pi",
    Claude => "claude",
    Codex => "codex",
    Gemini => "gemini",
    Cursor => "cursor",
    Devin => "devin",
    Antigravity => "agy",
    Cline => "cline",
    Omp => "omp",
    Mastracode => "mastracode",
    OpenCode => "opencode",
    Copilot => "copilot",
    Kimi => "kimi",
    Kiro => "kiro",
    Droid => "droid",
    Amp => "amp",
    Grok => "grok",
    Hermes => "hermes",
    Kilo => "kilo",
    Qodercli => "qodercli",
    Qwen => "qwen",
    Letta => "letta",
    Maki => "maki",
    Muse => "muse",
}

impl AgentIcon {
    /// The agent's own color, or `None` for one drawn in the color of the
    /// text beside it.
    pub fn hue(self) -> Option<u32> {
        match self {
            Self::Claude => Some(0xd97757),
            Self::Codex => Some(0x10a37f),
            Self::Kimi => Some(0x4c8dff),
            Self::Cursor => Some(0x9d8cff),
            _ => None,
        }
    }

    pub fn style(self) -> AgentStyle {
        AgentStyle {
            color: self.hue().map(Color),
            svg: Cow::Borrowed(self.svg()),
        }
    }
}

/// How an agent's icon is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStyle {
    /// `None` is the color of the text beside the icon.
    pub color: Option<Color>,
    /// The SVG file, drawn in `currentColor`.
    pub svg: Cow<'static, str>,
}
