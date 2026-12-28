use crate::teleport::Host;
#[cfg(unix)]
pub(in crate::sidebar) use fake::FakeDevice;
use gpui::{App, Global};
use herdr_client::ConnectTarget;

/// The host a test's answers go to, whatever their target.
pub(in crate::sidebar) struct TestHost(pub(in crate::sidebar) Host);
impl Global for TestHost {}

pub(super) fn host(_: &ConnectTarget, cx: &App) -> Option<Result<Host, String>> {
    Some(Ok(cx.try_global::<TestHost>()?.0.clone()))
}

#[cfg(unix)]
mod fake {
    use super::super::{WRITTEN, shows, while_offered};
    use crate::teleport::Host;
    use herdr_client::ConnectTarget;
    use serde_json::{Value, json};
    use std::sync::atomic::AtomicBool;

    /// Prints one agent, and keeps what is reported on it.
    const HERDR: &str = r#"#!/bin/sh
case "$1 $2" in
"agent get") exec cat "$HOME/$3.json" ;;
"pane report-metadata") printf '%s\n' "$*" >>"$HOME/reported" ;;
*) exit 2 ;;
esac
"#;

    /// A home whose `herdr` command knows the agent of pane `p0`, if any.
    pub(in crate::sidebar) struct FakeDevice(tempfile::TempDir);

    impl FakeDevice {
        pub(in crate::sidebar) fn without_agent() -> Self {
            let home = tempfile::tempdir().unwrap();
            let bin = home.path().join(".local/bin");
            std::fs::create_dir_all(&bin).unwrap();
            crate::test_executable::write(bin.join("herdr"), HERDR, 0o755).unwrap();
            Self(home)
        }

        /// The agent in the form of `herdr agent get`.
        pub(in crate::sidebar) fn new(seq: u64, tokens: Value) -> Self {
            let device = Self::without_agent();
            let agent = json!({
                "agent": "claude",
                "agent_status": "done",
                "pane_id": "p0",
                "state_change_seq": seq,
                "tab_id": "t0",
                "tokens": tokens,
                "workspace_id": "w0",
            });
            let answer = json!({
                "id": "cli:agent:get",
                "result": {"agent": agent, "type": "agent_info"},
            });
            std::fs::write(device.0.path().join("p0.json"), answer.to_string()).unwrap();
            device
        }

        pub(in crate::sidebar) fn host(&self) -> Host {
            let mut host = Host::new(&ConnectTarget::Local).unwrap();
            host.env = vec![("HOME".into(), self.0.path().display().to_string())];
            host
        }

        pub(in crate::sidebar) fn reported(&self) -> Option<String> {
            std::fs::read_to_string(self.0.path().join("reported")).ok()
        }

        /// What `script` printed here, or `None` when it failed.
        pub(in crate::sidebar) fn run(&self, script: &str) -> Option<String> {
            let printed = self.host().capture(script, &AtomicBool::new(false));
            Some(String::from_utf8(printed.ok()?).unwrap())
        }
    }

    #[test]
    fn a_script_writes_only_while_its_condition_holds() {
        let device = FakeDevice::new(7, json!({}));
        let write = Host::herdr_line(&["pane", "report-metadata", "p0", "--token", "a=b"]);
        let script = |seq| {
            let stands = shows(&format!("\"state_change_seq\":{seq},"));
            while_offered("p0", &stands, &write)
        };
        assert_eq!(device.run(&script(70)).as_deref(), Some(""));
        assert_eq!(FakeDevice::without_agent().run(&script(7)), None);
        assert_eq!(device.reported(), None);
        assert_eq!(device.run(&script(7)).as_deref(), Some(WRITTEN));
        let line = "pane report-metadata p0 --token a=b\n";
        assert_eq!(device.reported().as_deref(), Some(line));
    }
}
