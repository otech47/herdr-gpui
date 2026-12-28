use super::*;
use crate::ConnectTarget;

fn tab(id: &str) -> Tab {
    Tab {
        id: id.into(),
        socket: String::new(),
    }
}

fn under(name: &str) -> Watched {
    Watched {
        under: vec![name.into()],
        disowned: false,
        stopped: false,
    }
}

fn here() -> PaneOwner {
    PaneOwner::from(&ConnectTarget::Local)
}

#[test]
fn a_shell_under_the_agent_keeps_its_tab_watched() {
    // Neither the pane's login shell nor the agent's background shell shows
    // an environment; the agent and its servers do. MCP servers and the
    // caffeinate helper are not shells.
    let watchers = parse(
        "P 1 0 launchd\n\
         P 100 1 herdr\n\
         P 200 100 bash\n\
         P 300 200 claude\n\
         P 301 300 npm\n\
         P 302 301 node\n\
         P 303 300 bash\n\
         P 304 303 cargo\n\
         P 305 300 caffeinate\n\
         P 400 100 bash\n\
         P 500 400 codex\n\
         P 501 500 node\n\
         P 600 100 bash\n\
         P 700 600 kimi\n\
         P 701 700 sh\n\
         E 300 w1:t1\n\
         E 301 w1:t1\n\
         E 302 w1:t1\n\
         E 305 w1:t1\n\
         E 500 w1:t2\n\
         E 501 w1:t2\n\
         E 700 w1:t3\n\
         E 701 w1:t3\n",
    )
    .unwrap();
    assert_eq!(watchers.0.get(&tab("w1:t1")), Some(&under("claude")));
    assert_eq!(watchers.0.get(&tab("w1:t3")), Some(&under("kimi")));
    assert_eq!(watchers.0.len(), 2);
    let here = here();
    assert!(watchers.watching(&here, "w1:t1", "claude"));
    assert!(!watchers.watching(&here, "w1:t1", "codex"));
    assert!(!watchers.watching(&here, "w1:t2", "codex"));
}

#[test]
fn a_shell_above_the_agent_is_not_its_work() {
    // nix develop puts a wrapper shell between the pane and the agent, and
    // a tab's shells are placed by their ancestors, never by a descendant.
    let watchers = parse(
        "P 1 0 launchd\n\
         P 200 1 bash\n\
         P 210 200 nix\n\
         P 220 210 bash\n\
         P 230 220 claude\n\
         P 231 230 node\n\
         P 240 1 bash\n\
         P 250 240 codex\n\
         E 210 w1:t1\n\
         E 230 w1:t1\n\
         E 231 w1:t1\n\
         E 250 w1:t2\n",
    )
    .unwrap();
    assert_eq!(watchers.0.get(&tab("w1:t1")), Some(&under("nix")));
    assert_eq!(watchers.0.len(), 1);
    assert!(!watchers.watching(&here(), "w1:t1", "claude"));
}

#[test]
fn a_disowned_timer_keeps_its_tab_watched_but_a_server_does_not() {
    let watchers = parse(
        "P 1 0 launchd\n\
         P 300 1 Python\n\
         P 400 1 node\n\
         P 500 1 bash\n\
         E 300 w1:t1\n\
         E 400 w1:t2\n\
         E 500 w1:t3\n",
    )
    .unwrap();
    assert!(watchers.0[&tab("w1:t1")].disowned);
    assert_eq!(watchers.0.get(&tab("w1:t2")), None);
    assert!(watchers.0[&tab("w1:t3")].disowned);
    let here = here();
    assert!(watchers.watching(&here, "w1:t1", "claude"));
    assert!(!watchers.watching(&here, "w1:t2", "claude"));
    assert!(watchers.watching(&here, "w1:t3", "codex"));
}

#[test]
fn a_claude_session_stopped_on_a_limit_marks_its_tab_but_does_not_watch_it() {
    // The stopped pid is named before its environment; one outside any
    // tab is ignored.
    let watchers = parse(
        "P 1 0 launchd\n\
         L 10\n\
         L 20\n\
         L x\n\
         P 10 1 claude\n\
         P 20 1 claude\n\
         E 10 w1:t1\n",
    )
    .unwrap();
    assert!(watchers.0[&tab("w1:t1")].stopped);
    assert_eq!(watchers.0.len(), 1);
    let here = here();
    assert!(watchers.stopped(&here, "w1:t1"));
    assert!(!watchers.stopped(&here, "w1:t2"));
    assert!(!watchers.watching(&here, "w1:t1", "claude"));
}

#[test]
fn another_daemon_s_tabs_are_not_claimed() {
    let watchers = parse(
        "P 1 0 launchd\n\
         P 10 1 claude\n\
         P 11 10 bash\n\
         E 10 w1:t1 /home/u/.config/herdr/sessions/other/herdr.sock\n\
         E 11 w1:t1 /home/u/.config/herdr/sessions/other/herdr.sock\n",
    )
    .unwrap();
    let remote = |session: &str| {
        PaneOwner::from(&ConnectTarget::Ssh {
            target: "devbox".into(),
            session: session.into(),
        })
    };
    assert!(watchers.watching(&remote("other"), "w1:t1", "claude"));
    assert!(!watchers.watching(&remote("default"), "w1:t1", "claude"));
    assert!(!watchers.watching(&remote("other"), "w1:t2", "claude"));
}

#[test]
fn the_agent_is_matched_by_the_daemon_s_label() {
    assert!(runs("claude", "claude"));
    assert!(runs("claude", "claude-code"));
    assert!(runs("cursor", "agent"));
    assert!(runs("cursor", "cursor-agent"));
    assert!(runs("codex", "codex.exe"));
    assert!(runs("kimi", "kimi"));
    assert!(!runs("claude", "claudette"));
    assert!(!runs("claude", "nix"));
    assert!(!runs("codex", "claude"));
    assert!(!runs("claude", "agent"));
}

#[test]
fn unusable_lines_are_skipped_and_a_bare_host_is_an_error() {
    assert!(matches!(parse("N\n"), Err(Error::NoProcessList)));
    let watchers = parse(
        "P x 1 bash\n\
         P 2\n\
         E 2\n\
         P 3 1 bash\n\
         E 3 w1:t1\n\
         P 4 1 bash\n\
         E 4 w1:t1=bad\n\
         P 5 1 bash\n\
         E 5 \u{7f}w1\n\
         rubbish\n",
    )
    .unwrap();
    assert_eq!(watchers.0.len(), 1);
    assert!(watchers.0[&tab("w1:t1")].disowned);
}

#[test]
fn a_process_tree_with_a_loop_still_parses() {
    let watchers = parse(
        "P 10 11 claude\n\
         P 11 10 bash\n\
         E 10 w1:t1\n",
    )
    .unwrap();
    assert_eq!(watchers.0.get(&tab("w1:t1")), Some(&under("claude")));
}

#[test]
fn a_shell_of_another_tab_s_pane_stays_with_its_own_tab() {
    let watchers = parse(
        "P 1 0 launchd\n\
         P 10 1 claude\n\
         P 11 10 bash\n\
         P 20 11 codex\n\
         P 21 20 bash\n\
         E 10 w1:t1\n\
         E 20 w1:t2\n",
    )
    .unwrap();
    assert_eq!(watchers.0.get(&tab("w1:t1")), Some(&under("claude")));
    assert_eq!(watchers.0.get(&tab("w1:t2")), Some(&under("codex")));
}

#[cfg(unix)]
#[test]
fn a_claude_session_is_stopped_from_its_limit_until_the_reset() {
    use crate::HostShell;
    use std::fs;

    const PAST: &str = r#""quotaLimits":{"status":"rejected","resetsAt":1000000000}"#;
    const AHEAD: &str = r#""quotaLimits":{"status":"rejected","resetsAt":4102444800}"#;
    let limit = |reset: &str| {
        format!(r#"{{"type":"assistant","error":"rate_limit",{reset},"isApiErrorMessage":true}}"#)
    };
    let prompt = r#"{"type":"user","message":{"role":"user","content":"go on"}}"#.to_owned();
    let title = r#"{"type":"ai-title","aiTitle":"Fix the build"}"#.to_owned();
    let sessions = [
        // Entries of other types follow the last exchange.
        (11, "idle", vec![prompt.clone(), limit(AHEAD), title]),
        (12, "idle", vec![limit(PAST)]),
        (13, "idle", vec![limit(AHEAD), prompt.clone()]),
        (14, "busy", vec![limit(AHEAD)]),
        (15, "idle", vec![limit(r#""apiErrorStatus":429"#)]),
        (16, "idle", vec![prompt]),
    ];

    let root = std::env::temp_dir().join(format!("herdr-client-{}-limits", std::process::id()));
    let (bin, claude) = (root.join("bin"), root.join(".claude"));
    for folder in [
        &bin,
        &claude.join("sessions"),
        &claude.join("projects/work"),
    ] {
        fs::create_dir_all(folder).unwrap();
    }
    // The processes of the machine that runs the test are not listed.
    crate::test_executable::write(bin.join("ps"), "#!/bin/sh\n", 0o700).unwrap();
    for (pid, status, entries) in sessions {
        let id = format!("00000000-0000-4000-8000-0000000000{pid}");
        fs::write(
            claude.join(format!("sessions/{pid}.json")),
            format!(r#"{{"pid":{pid},"sessionId":"{id}","status":"{status}"}}"#),
        )
        .unwrap();
        fs::write(
            claude.join(format!("projects/work/{id}.jsonl")),
            entries.join("\n") + "\n",
        )
        .unwrap();
    }

    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-s")
        .env("HOME", &root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()));
    let output = HostShell::start(command)
        .unwrap()
        .run(COMMAND, TIMEOUT)
        .unwrap();
    let stopped: Vec<&str> = output
        .stdout
        .lines()
        .filter(|line| line.starts_with('L'))
        .collect();
    assert_eq!(stopped, ["L 11"]);
    fs::remove_dir_all(root).unwrap();
}
