use super::*;
use AgentStatus::{Blocked, Done, Idle, Unknown, Working};

/// The mark of an agent of `kind` that a client saw as `seen`.
fn mark(kind: &str, status: AgentStatus, seen: Seen) -> Mark {
    let mut agent = snapshot(1).agents[0].clone();
    agent.agent = Some(kind.into());
    Mark::of(Some(&agent), status, |known, by| {
        assert_eq!((known, by), (&agent, kind));
        seen
    })
}

#[test]
fn a_claude_session_is_limited_by_its_own_stop_and_any_other_agent_by_its_plan() {
    let used_up = Seen {
        used_up: true,
        ..Seen::default()
    };
    let stopped = Seen {
        stopped: true,
        ..Seen::default()
    };
    for status in [Idle, Done, Unknown] {
        assert_eq!(mark("claude", status, stopped), Mark::Limited);
        assert_eq!(mark("claude", status, used_up), Mark::Status(status));
        assert_eq!(mark("codex", status, used_up), Mark::Limited);
        assert_eq!(mark("codex", status, stopped), Mark::Status(status));
    }
}

#[test]
fn a_shell_left_running_marks_an_idle_agent_that_is_not_limited() {
    let watching = Seen {
        watching: true,
        ..Seen::default()
    };
    let limited = Seen {
        used_up: true,
        stopped: true,
        ..watching
    };
    for kind in ["claude", "codex"] {
        assert_eq!(mark(kind, Idle, watching), Mark::Monitoring);
        assert_eq!(mark(kind, Idle, limited), Mark::Limited);
        assert_eq!(mark(kind, Done, watching), Mark::Status(Done));
        assert_eq!(mark(kind, Unknown, watching), Mark::Status(Unknown));
    }
}

#[test]
fn a_busy_agent_and_a_tab_without_one_show_the_status_alone() {
    let unasked = |_: &ClientShellAgent, _: &str| unreachable!();
    let mut agent = snapshot(1).agents[0].clone();
    for status in [Working, Blocked] {
        assert_eq!(
            Mark::of(Some(&agent), status, unasked),
            Mark::Status(status)
        );
    }
    agent.agent = None;
    assert_eq!(Mark::of(Some(&agent), Idle, unasked), Mark::Status(Idle));
    assert_eq!(Mark::of(None, Idle, unasked), Mark::Status(Idle));
}
