use super::*;
use crate::ssh::shell_command;

const SOON: Duration = Duration::from_secs(10);

#[test]
fn steps_share_one_shell_and_report_how_they_ended() {
    let mut shell = HostShell::local().unwrap();
    let output = shell.run("kept=here; printf 'a\\nb'; false", SOON).unwrap();
    assert_eq!((output.success, output.stdout.as_str()), (false, "a\nb"));
    // A step reads nothing, so it cannot take the next one for its input.
    let output = shell.run("cat; printf '%s' \"$kept\"", SOON).unwrap();
    assert_eq!((output.success, output.stdout.as_str()), (true, "here"));
}

#[test]
fn a_step_that_overruns_exits_or_floods_ends_the_shell() {
    type Expected = fn(&Error) -> bool;
    let steps: [(&str, Duration, Expected); 3] = [
        ("sleep 5", Duration::from_millis(200), |error| {
            matches!(error, Error::ShellTimeout)
        }),
        ("exit 0", SOON, |error| matches!(error, Error::ShellClosed)),
        ("head -c 2000000 /dev/zero", SOON, |error| {
            matches!(error, Error::ScriptOutputLimit)
        }),
    ];
    for (step, timeout, expected) in steps {
        let mut shell = HostShell::local().unwrap();
        let error = shell.run(step, timeout).unwrap_err();
        assert!(expected(&error), "{step}: {error}");
        assert!(matches!(shell.run(":", SOON), Err(Error::ShellClosed)));
    }
}

#[test]
fn a_host_is_reached_directly_or_through_a_gateway() {
    // Stands in for `ssh` on both machines: runs what the host would.
    let root = std::env::temp_dir().join(format!("herdr-client-{}-shell", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let ssh = "#!/bin/sh\nfor arg; do :; done\nexec /bin/sh -c \"$arg\"\n";
    crate::test_executable::write(root.join("ssh"), ssh, 0o700).unwrap();
    for gateway in [None, Some("me@gateway")] {
        let mut command = shell_command(gateway, "me@box").unwrap();
        command.env("PATH", format!("{}:/usr/bin:/bin", root.display()));
        let mut shell = HostShell::start(command).unwrap();
        let output = shell.run("printf ready", SOON).unwrap();
        assert_eq!(output.stdout, "ready", "{gateway:?}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_target_that_reads_as_an_option_is_refused() {
    let bad = "-oProxyCommand=bad";
    for refused in [
        HostShell::connect(bad),
        HostShell::connect_through(bad, "host"),
        HostShell::connect_through("host", bad),
    ] {
        assert!(matches!(refused, Err(Error::InvalidSshTarget)));
    }
}

#[test]
fn a_command_that_never_answers_as_a_shell_is_closed() {
    assert!(matches!(
        HostShell::start(Command::new("/usr/bin/true")),
        Err(Error::ShellClosed)
    ));
}
