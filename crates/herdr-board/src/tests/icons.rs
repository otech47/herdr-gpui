use super::*;

/// Herdr's `agent_label` values, copied from `src/detect/mod.rs` at
/// herdrdev/herdr 65e35a38. Update this list when Herdr adds an agent.
const HERDR_AGENT_LABELS: [&str; 24] = [
    "pi",
    "claude",
    "codex",
    "gemini",
    "cursor",
    "devin",
    "agy",
    "cline",
    "omp",
    "mastracode",
    "opencode",
    "copilot",
    "kimi",
    "kiro",
    "droid",
    "amp",
    "grok",
    "hermes",
    "kilo",
    "qodercli",
    "qwen",
    "letta",
    "maki",
    "muse",
];

#[test]
fn every_herdr_agent_label_has_its_own_icon() {
    let mut seen = Vec::new();
    for label in HERDR_AGENT_LABELS {
        let icon = AgentIcon::from_identity(Some(label));
        assert_ne!(icon, AgentIcon::Generic, "{label}");
        assert_eq!(icon.identity(), Some(label));
        assert_eq!(icon.path(), format!("icons/agent-{label}.svg"));
        assert!(!seen.contains(&icon), "{label}");
        seen.push(icon);
    }
    // No icons for labels Herdr does not emit, beyond the fallback.
    assert_eq!(AgentIcon::ALL.len(), HERDR_AGENT_LABELS.len() + 1);
}

#[test]
fn unknown_or_display_identities_use_the_generic_icon() {
    for identity in [
        Some("future-agent"),
        Some("Claude Code"),
        Some("kiro-cli"),
        Some("antigravity"),
        Some(""),
        None,
    ] {
        assert_eq!(AgentIcon::from_identity(identity), AgentIcon::Generic);
    }
}

#[test]
fn every_icon_is_one_svg_a_client_can_color() {
    for icon in AgentIcon::ALL {
        let svg = icon.svg();
        assert!(
            svg.starts_with("<svg ") && svg.trim_end().ends_with("</svg>"),
            "{icon:?}"
        );
        assert!(svg.contains("currentColor"), "{icon:?}");
    }
}
