use super::*;
use crate::usage::{Host, Message, Usage, providers::claude};
use std::time::Instant;

#[test]
fn a_sign_in_that_stops_working_drops_its_numbers() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    for error in [
        Error::UsageRejected,
        Error::UsageNotSignedIn,
        Error::UsageNoPlan,
    ] {
        begin(&mut usage, &Host::Local, now);
        usage.apply(
            Message::Reading(Host::Local, claude, Ok(report(claude, 60.))),
            now,
        );
        usage.apply(Message::Done(Host::Local, Ok(())), now);

        begin(&mut usage, &Host::Local, now);
        let text = error.to_string();
        usage.apply(Message::Reading(Host::Local, claude, Err(error)), now);
        usage.apply(Message::Done(Host::Local, Ok(())), now);
        let reading = &usage.current().unwrap().readings[0];
        assert_eq!(reading.report, None, "{text}");
        assert_eq!(reading.error.as_deref(), Some(text.as_str()));
    }
}

#[test]
fn claude_names_the_account_its_token_belongs_to() {
    let body = r#"{
        "account": {"uuid": "a1", "email": "second@example.com", "full_name": "Second"},
        "organization": {"uuid": "o1", "name": "second@example.com's Organization"}
    }"#;
    assert_eq!(
        claude::profile_email(body).as_deref(),
        Some("second@example.com")
    );
    assert_eq!(
        claude::profile_email(r#"{"account": {"email": " "}}"#),
        None
    );
    assert_eq!(claude::profile_email(r#"{"organization": {}}"#), None);
    assert_eq!(claude::profile_email("not json"), None);
}
