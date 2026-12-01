use super::*;
use crate::usage::probe::Shell;

/// A signed-out `agy` whose input is the null device waits for a browser
/// sign-in, which the fake stands in for by failing.
const AGY: &str = r#"#!/bin/sh
case "$1" in --version) echo 1.5.21; exit 0 ;; esac
[ -c /dev/stdin ] && exit 1
printf '%s' '{"conversation_id":"","status":"SUCCESS","response":"","duration_seconds":0,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0,"total_tokens":0},"command":{"name":"usage","data":{"description":"","groups":[{"name":"Gemini Models","description":"","buckets":[{"id":"g","name":"Five Hour Limit Remaining","description":"","window":"5h","remaining_fraction":0.5,"reset_time":"2026-09-13T03:48:04Z"}]}]}}}'
"#;

#[test]
fn agy_reports_usage_without_the_null_device_as_input() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(home.join(".gemini/antigravity-cli")).unwrap();
    crate::test_executable::write(bin.join("agy"), AGY, 0o755).unwrap();
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-s")
        .env_clear()
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut exec = Exec::Remote(Shell::start(command).unwrap());
    let mut jar = CookieJar::default();
    let antigravity = provider("antigravity");
    let mut probe = Probe::new(&mut exec, antigravity, None, &mut jar, Consent::Quiet);
    let report = antigravity.service().fetch(&mut probe).unwrap().unwrap();
    assert_eq!(report.windows.len(), 1);
}
