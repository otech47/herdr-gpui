use super::*;
use crate::usage::{probe::Shell, providers::claude};

/// A Mac reached over SSH, where Claude Code says `active` is signed in. The
/// login keychain is locked, and a job in the desktop session, when someone
/// is logged in at the screen, reads `keychain_owner`'s item. The
/// credentials file holds `file_owner`'s sign-in.
struct Mac {
    root: tempfile::TempDir,
}

impl Mac {
    fn new(keychain_owner: Option<&str>, active: &str, file_owner: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(root.path().join("tmp")).unwrap();
        let script = |name: &str, body: String| {
            crate::test_executable::write(bin.join(name), format!("#!/bin/sh\n{body}"), 0o755)
                .unwrap();
        };
        script("uname", "echo Darwin\n".into());
        script(
            "security",
            format!(
                "[ -n \"$HERDR_DESKTOP\" ] || exit 36\nprintf '%s' '{{\"claudeAiOauth\":{{\"accessToken\":\"t\",\"accountUuid\":\"{}\"}}}}'\n",
                keychain_owner.unwrap_or_default()
            ),
        );
        script(
            "launchctl",
            format!(
                concat!(
                    "case \"$1\" in\n",
                    "  print) {} ;;\n",
                    "  bootstrap) out=$(sed -n 's/.*<key>StandardOutPath<\\/key><string>\\([^<]*\\)<.*/\\1/p' \"$3\")\n",
                    "    HERDR_DESKTOP=1 \"$HOME/.local/bin/security\" >\"$out\" & ;;\n",
                    "esac\n",
                ),
                if keychain_owner.is_some() {
                    "exit 0"
                } else {
                    "exit 1"
                }
            ),
        );
        std::fs::write(
            home.join(".claude.json"),
            format!(r#"{{"oauthAccount": {{"accountUuid": "{active}"}}}}"#),
        )
        .unwrap();
        std::fs::write(
            home.join(".claude/.credentials.json"),
            format!(
                r#"{{"claudeAiOauth": {{"accessToken": "f", "accountUuid": "{file_owner}"}}}}"#
            ),
        )
        .unwrap();
        Self { root }
    }

    fn shell(&self) -> Shell {
        let mut command = std::process::Command::new("/bin/sh");
        command
            .arg("-s")
            .env_clear()
            .env("HOME", self.root.path().join("home"))
            .env("TMPDIR", self.root.path().join("tmp"))
            .env("USER", "alice")
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        Shell::start(command).unwrap()
    }

    /// Makes the credentials file's sign-in one that expired long ago.
    fn expire_file(&self) {
        std::fs::write(
            self.root.path().join("home/.claude/.credentials.json"),
            r#"{"claudeAiOauth": {"accessToken": "f", "accountUuid": "active", "expiresAt": 1000}}"#,
        )
        .unwrap();
    }

    /// The account whose sign-in the usage read would use.
    fn signed_in(&self) -> Result<Option<String>, Error> {
        self.sign_in_field("accountUuid")
    }

    fn sign_in_field(&self, field: &str) -> Result<Option<String>, Error> {
        let mut jar = CookieJar::default();
        let mut exec = Exec::Remote(self.shell());
        let mut probe = Probe::new(
            &mut exec,
            provider("claude"),
            None,
            &mut jar,
            Consent::Quiet,
        );
        let credentials = claude::sign_in(&mut probe).unwrap()?;
        Ok(probe.text(&credentials, &["claudeAiOauth", field]))
    }
}

#[test]
fn a_locked_keychain_is_read_in_the_desktop_session() {
    let mac = Mac::new(Some("active"), "active", "other");
    assert_eq!(mac.signed_in().unwrap().as_deref(), Some("active"));
    assert_eq!(
        std::fs::read_dir(mac.root.path().join("tmp"))
            .unwrap()
            .count(),
        0,
        "the job's directory and pipe are removed"
    );
}

#[test]
fn a_keychain_item_of_an_older_account_is_passed_over() {
    let mac = Mac::new(Some("older"), "active", "active");
    assert_eq!(mac.signed_in().unwrap().as_deref(), Some("active"));
}

#[test]
fn no_sign_in_of_the_signed_in_account_is_an_error() {
    let mac = Mac::new(Some("older"), "active", "other");
    assert!(matches!(mac.signed_in(), Err(Error::UsageKeychainLocked)));
    let mac = Mac::new(None, "active", "other");
    assert!(matches!(mac.signed_in(), Err(Error::UsageKeychainLocked)));
}

#[test]
fn a_credentials_file_of_the_signed_in_account_is_read() {
    let mac = Mac::new(None, "active", "active");
    assert_eq!(mac.signed_in().unwrap().as_deref(), Some("active"));
}

#[test]
fn an_expired_sign_in_gives_way_to_a_current_one() {
    let mac = Mac::new(Some("active"), "active", "active");
    mac.expire_file();
    assert_eq!(
        mac.sign_in_field("accessToken").unwrap().as_deref(),
        Some("t")
    );
    let mac = Mac::new(None, "active", "active");
    mac.expire_file();
    assert_eq!(
        mac.sign_in_field("accessToken").unwrap().as_deref(),
        Some("f"),
        "an expired sign-in is still used when it is the only one"
    );
}
