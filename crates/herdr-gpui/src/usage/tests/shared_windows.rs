use super::*;
use crate::usage::{Host, Message, Usage};
use std::{collections::HashSet, time::Instant};

fn window(of: &Usage) -> Usage {
    Usage {
        hub: of.hub.clone(),
        ..Usage::default()
    }
}

#[test]
fn windows_on_one_host_share_its_reads() {
    let now = Instant::now();
    let claude = provider("claude");
    let config = UsageConfig::default();
    let mut first = Usage::default();
    let mut second = window(&first);
    let remote = Host::Ssh("me@box".into());
    second.poll(
        Some(remote.clone()),
        &config,
        &HashSet::new(),
        0,
        false,
        now,
    );
    assert!(second.current().is_none());

    begin(&mut first, &remote, now);
    assert!(
        second.busy(),
        "a read one window started shows in the other"
    );
    first.apply(
        Message::Reading(remote.clone(), claude, Ok(report(claude, 30.))),
        now,
    );
    first.apply(Message::Done(remote.clone(), Ok(())), now);

    assert!(second.poll(
        Some(remote.clone()),
        &config,
        &HashSet::new(),
        0,
        false,
        now
    ));
    let entry = second.current().unwrap();
    assert_eq!(entry.readings[0].report, Some(report(claude, 30.)));
    assert_eq!(
        entry.due,
        Some(now + super::super::REFRESH),
        "the other window does not read the host again"
    );
    assert!(!second.busy());
    assert!(
        !second.poll(Some(remote), &config, &HashSet::new(), 0, false, now),
        "nothing moved since the last copy"
    );
}

#[test]
fn a_config_reload_in_one_window_does_not_reread_on_every_tick() {
    let now = Instant::now();
    let config = UsageConfig::default();
    let mut first = Usage::default();
    let mut second = window(&first);
    begin(&mut first, &Host::Local, now);
    first.apply(Message::Done(Host::Local, Ok(())), now);
    let due = Some(now + super::super::REFRESH);
    // Windows count config loads separately.
    first.poll(Some(Host::Local), &config, &HashSet::new(), 3, false, now);
    second.poll(Some(Host::Local), &config, &HashSet::new(), 7, false, now);
    for _ in 0..2 {
        first.poll(Some(Host::Local), &config, &HashSet::new(), 3, false, now);
        second.poll(Some(Host::Local), &config, &HashSet::new(), 7, false, now);
    }
    assert_eq!(second.current().unwrap().due, due);
}
