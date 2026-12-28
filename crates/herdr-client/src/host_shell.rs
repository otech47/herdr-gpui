//! A `/bin/sh` on this machine or an SSH host that stays open and runs one
//! step at a time, for work repeated too often to connect for each run. A
//! script that runs once goes through [`crate::run_script`].
use crate::{Error, Result};
#[cfg(unix)]
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io::Read,
    process::{Command, Stdio},
    thread,
};
use std::{
    io::{self, Write},
    process::{Child, ChildStdin},
    sync::mpsc,
    time::{Duration, Instant},
};

#[cfg(unix)]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// A step that prints more than this is refused rather than cut short.
const OUTPUT_LIMIT: usize = 1024 * 1024;

/// What a step printed, and whether it succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOutput {
    pub success: bool,
    pub stdout: String,
}

/// Variables and functions a step defines are there for the next one. Every
/// call blocks: use it from a background thread only.
pub struct HostShell {
    child: Child,
    stdin: ChildStdin,
    output: mpsc::Receiver<io::Result<Vec<u8>>>,
    buffer: Vec<u8>,
    marker: String,
    broken: bool,
}

impl Drop for HostShell {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(unix)]
impl HostShell {
    pub fn local() -> Result<Self> {
        let mut command = Command::new("/bin/sh");
        command.arg("-s");
        Self::start(command)
    }

    /// A shell on an SSH host, under the bridge's connection policy.
    pub fn connect(target: &str) -> Result<Self> {
        Self::start(crate::ssh::shell_command(None, target)?)
    }

    /// A shell on a host that only `gateway` can reach.
    pub fn connect_through(gateway: &str, target: &str) -> Result<Self> {
        Self::start(crate::ssh::shell_command(Some(gateway), target)?)
    }

    /// Starts `command`, a shell that reads what to run from its stdin, and
    /// waits until it answers.
    pub fn start(mut command: Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Banners and errors from SSH can carry secrets.
            .stderr(Stdio::null())
            .spawn()
            .map_err(Error::ScriptSpawn)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::ScriptSpawn(io::Error::other("no pipes")));
        };
        let (sender, output) = mpsc::sync_channel(64);
        let mut shell = Self {
            child,
            stdin,
            output,
            buffer: Vec::new(),
            // Random, so nothing a step prints can pass for its end.
            marker: format!(
                "@@herdr-{:016x}",
                RandomState::new().build_hasher().finish()
            ),
            broken: false,
        };
        thread::Builder::new()
            .name("herdr-shell".into())
            .spawn(move || forward(stdout, &sender))
            .map_err(Error::ScriptSpawn)?;
        if shell.run(":", CONNECT_TIMEOUT)?.success {
            Ok(shell)
        } else {
            Err(Error::ShellClosed)
        }
    }
}

/// Sends what the shell prints until its end or until nobody listens.
#[cfg(unix)]
fn forward(mut stdout: impl Read, output: &mpsc::SyncSender<io::Result<Vec<u8>>>) {
    let mut chunk = [0; 8192];
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                if output.send(Ok(chunk[..n].to_vec())).is_err() {
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                let _ = output.send(Err(error));
                return;
            }
        }
    }
}

#[cfg(windows)]
impl HostShell {
    pub fn local() -> Result<Self> {
        Err(Error::ScriptUnsupported)
    }

    pub fn connect(_target: &str) -> Result<Self> {
        Err(Error::ScriptUnsupported)
    }

    pub fn connect_through(_gateway: &str, _target: &str) -> Result<Self> {
        Err(Error::ScriptUnsupported)
    }
}

impl HostShell {
    /// Runs `step` and returns what it printed. A step that exits ends the
    /// shell, and so does one that overruns, since its output could still
    /// arrive during the next one.
    pub fn run(&mut self, step: &str, timeout: Duration) -> Result<StepOutput> {
        if self.broken {
            return Err(Error::ShellClosed);
        }
        // Set until the step has ended, so every early return leaves it set.
        self.broken = true;
        let output = self.finish(step, timeout)?;
        self.broken = false;
        Ok(output)
    }

    fn finish(&mut self, step: &str, timeout: Duration) -> Result<StepOutput> {
        // Each step ends with a line that carries its exit status.
        let step = format!(
            "{{ {step}\n}} </dev/null; printf '\\n{} %s\\n' \"$?\"\n",
            self.marker
        );
        self.stdin
            .write_all(step.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|_| Error::ShellClosed)?;
        let deadline = Instant::now() + timeout;
        let end = format!("\n{} ", self.marker);
        loop {
            if let Some(start) = find(&self.buffer, end.as_bytes()) {
                let tail = start + end.len();
                if let Some(newline) = self.buffer[tail..].iter().position(|b| *b == b'\n') {
                    let status = String::from_utf8_lossy(&self.buffer[tail..tail + newline])
                        .trim()
                        .parse::<i32>()
                        .unwrap_or(1);
                    let stdout = String::from_utf8_lossy(&self.buffer[..start]).into_owned();
                    self.buffer.drain(..tail + newline + 1);
                    return Ok(StepOutput {
                        success: status == 0,
                        stdout,
                    });
                }
            }
            if self.buffer.len() > OUTPUT_LIMIT {
                return Err(Error::ScriptOutputLimit);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(Ok(chunk)) => self.buffer.extend_from_slice(&chunk),
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(Error::ShellClosed);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(Error::ShellTimeout),
            }
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
