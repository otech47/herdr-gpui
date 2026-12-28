//! A host SSH cannot reach, read through Jarvis.

use super::super::{CookieJar, Host, UsageConfig, read};
use super::*;
use crate::jarvis::tests::serve;
use std::collections::HashSet;

fn account(provider: &str, host: &str, stale: bool) -> serde_json::Value {
    serde_json::json!({
        "provider": provider, "name": "x", "email": "a@example.com", "plan": "Max", "stale": stale,
        "windows": [
            {"kind": "model", "label": "Fable week", "used": 12.8, "resets_at": 1798592400.0},
            {"kind": "week", "label": "Week", "used": 16.4, "resets_at": null},
        ],
        "hosts": [{"id": host, "name": "Host"}],
    })
}

/// What a read of a host nothing answers at reports, and how it ends.
fn read_through(
    accounts: Vec<serde_json::Value>,
    hide: &[&str],
) -> (Vec<(Provider, Report)>, crate::Result<()>) {
    let body = serde_json::json!({ "accounts": accounts }).to_string();
    let (url, _served) = serve(vec![(200, body)]);
    let config = UsageConfig {
        hide_providers: hide.iter().map(|id| (*id).to_owned()).collect(),
        jarvis: vec![url],
        ..UsageConfig::default()
    };
    let mut reports = Vec::new();
    let done = read(
        // SSH refuses a name that starts like an option, so nothing is dialed.
        &Host::Ssh("-unreachable".into()),
        &config,
        &HashSet::new(),
        &mut CookieJar::default(),
        |provider, report| {
            reports.push((provider, report.unwrap()));
            true
        },
    );
    (reports, done)
}

#[test]
fn a_host_ssh_cannot_reach_shows_the_limits_jarvis_read_there() {
    let (reports, done) = read_through(
        vec![
            account("claude", "elsewhere", false),
            account("claude", "-unreachable", false),
            account("codex", "-unreachable", false),
            account("someday", "-unreachable", false),
        ],
        &["codex"],
    );
    done.unwrap();
    let [(claude, report)] = &reports[..] else {
        panic!("{reports:?}");
    };
    assert_eq!(claude.id(), "claude");
    assert_eq!(report.account.plan.as_deref(), Some("Max"));
    let windows: Vec<_> = report
        .windows
        .iter()
        .map(|window| (window.kind.clone(), window.percent()))
        .collect();
    assert_eq!(
        windows,
        [(Kind::Weekly, 16), (Kind::Named("Fable week".into()), 13)]
    );
    assert_eq!(report.windows[1].resets_at, Some(at(1_798_592_400)));
}

#[test]
fn a_host_jarvis_has_no_fresh_numbers_for_stays_unreachable() {
    let (reports, done) = read_through(vec![account("claude", "-unreachable", true)], &[]);
    assert!(reports.is_empty());
    assert!(done.is_err());
}
