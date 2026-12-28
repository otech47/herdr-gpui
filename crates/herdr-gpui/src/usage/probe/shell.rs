//! The remote side of a probe: one `/bin/sh` per host over SSH, holding
//! secrets as shell variables and running requests with `curl` there.
use super::{Held, Method, Output, Part, Request, Response, STEP_TIMEOUT, Secret, quote};
use crate::{Error, Result};
use herdr_client::{Error as ClientError, HostShell};
#[cfg(unix)]
use std::process::Command;
use std::time::Duration;

/// Helpers defined once per remote session. `herdr_field` prints the string
/// or number at a JSON path from stdin, preferring a real parser and falling
/// back to matching the last key when the host has neither.
const PRELUDE: &str = r#"PATH="$HOME/.local/bin:$HOME/.cargo/bin:$HOME/.bun/bin:$HOME/.npm-global/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export PATH
herdr_field() {
    if command -v python3 >/dev/null 2>&1; then
        python3 -c 'import json,sys
v=json.load(sys.stdin)
for k in sys.argv[1:]:
    v=v[int(k)] if isinstance(v,list) else v[k]
if isinstance(v,bool): v=str(v).lower()
if v is None or isinstance(v,(dict,list)): sys.exit(1)
sys.stdout.write(str(v))' "$@" 2>/dev/null
    elif command -v jq >/dev/null 2>&1; then
        herdr_path=
        for herdr_key in "$@"; do
            case "$herdr_key" in *[!0-9]*) herdr_path="$herdr_path[\"$herdr_key\"]";; *) herdr_path="$herdr_path[$herdr_key]";; esac
        done
        jq -j "$herdr_path // empty" 2>/dev/null
    else
        for herdr_last in "$@"; do :; done
        sed -n "s/.*\"$herdr_last\"[[:space:]]*:[[:space:]]*\"\{0,1\}\([^\",}]*\)\"\{0,1\}.*/\1/p" | head -n 1 | tr -d '\n'
    fi
}
herdr_xml() {
    printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'
}
herdr_desktop_security() {
    herdr_tool=$(command -v security) || return 1
    herdr_desktop 10 "$herdr_tool" "$@"
}
herdr_desktop() {
    herdr_seconds=$1
    shift
    herdr_uid=$(id -u)
    launchctl print "gui/$herdr_uid" >/dev/null 2>&1 || return 1
    herdr_dir=$(mktemp -d "${TMPDIR:-/tmp}/herdr-desktop.XXXXXX") || return 1
    herdr_label="dev.herdr.desktop.${herdr_dir##*.}"
    if ! mkfifo -m 600 "$herdr_dir/out"; then
        rm -rf "$herdr_dir"
        return 1
    fi
    {
        printf '%s' '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>'
        printf '<key>Label</key><string>%s</string><key>ProgramArguments</key><array>' "$herdr_label"
        for herdr_arg in "$@"; do printf '<string>%s</string>' "$(herdr_xml "$herdr_arg")"; done
        printf '</array><key>StandardOutPath</key><string>%s</string>' "$(herdr_xml "$herdr_dir/out")"
        printf '%s\n' '<key>StandardErrorPath</key><string>/dev/null</string><key>RunAtLoad</key><true/></dict></plist>'
    } >"$herdr_dir/job.plist"
    cat "$herdr_dir/out" &
    herdr_reader=$!
    ( sleep "$herdr_seconds"; kill "$herdr_reader" ) >/dev/null 2>&1 &
    herdr_timer=$!
    if launchctl bootstrap "gui/$herdr_uid" "$herdr_dir/job.plist" >/dev/null 2>&1; then
        wait "$herdr_reader"
        herdr_status=$?
    else
        kill "$herdr_reader" 2>/dev/null
        herdr_status=1
    fi
    kill "$herdr_timer" 2>/dev/null
    launchctl bootout "gui/$herdr_uid/$herdr_label" >/dev/null 2>&1
    rm -rf "$herdr_dir"
    return "$herdr_status"
}
"#;

/// A [`HostShell`] with the helpers above, and the variables that hold what
/// must stay on its host.
pub(crate) struct Shell {
    host: HostShell,
    variables: usize,
    macos: Option<bool>,
}

impl Shell {
    pub fn connect(target: &str) -> Result<Self> {
        Self::prepare(HostShell::connect(target).map_err(failed)?)
    }

    /// Any `sh` reading steps from stdin; SSH in production, a local shell
    /// in tests.
    #[cfg(unix)]
    pub fn start(command: Command) -> Result<Self> {
        Self::prepare(HostShell::start(command).map_err(failed)?)
    }

    fn prepare(host: HostShell) -> Result<Self> {
        let mut shell = Self {
            host,
            variables: 0,
            macos: None,
        };
        if shell.run(PRELUDE, STEP_TIMEOUT)?.success {
            Ok(shell)
        } else {
            Err(Error::UsageUnreachable)
        }
    }

    pub(super) fn macos(&mut self) -> bool {
        if self.macos.is_none() {
            self.macos = Some(
                self.run("uname -s", STEP_TIMEOUT)
                    .is_ok_and(|output| output.stdout.trim() == "Darwin"),
            );
        }
        self.macos.unwrap_or(false)
    }

    pub fn run(&mut self, step: &str, timeout: Duration) -> Result<Output> {
        self.host.run(step, timeout).map_err(failed)
    }

    /// Assigns what `producer` prints to a new variable and hands back a
    /// reference to it; None when it printed nothing or failed.
    pub(super) fn capture(&mut self, producer: &str) -> Option<Secret> {
        self.variables += 1;
        let variable = format!("herdr_s{}", self.variables);
        let output = self
            .run(
                &format!("{variable}=$({producer} 2>/dev/null) && [ -n \"${variable}\" ]"),
                STEP_TIMEOUT,
            )
            .ok()?;
        output.success.then(|| Secret(Held::There(variable)))
    }

    /// `curl -K` reads the request from a here-document, so secrets expand
    /// inside the host's shell and never appear in an argument list. `flags`
    /// go before the config and `pipe` after it on the same line, as a
    /// here-document requires.
    fn curl(request: &Request, flags: &str, pipe: &str) -> Option<String> {
        if request.url.contains(['\n', '"']) {
            return None;
        }
        let mut config = format!("url = \"{}\"\n", escape(&request.url));
        if request.method == Method::Post {
            config.push_str("request = \"POST\"\n");
        }
        for (name, parts) in &request.headers {
            config.push_str(&format!(
                "header = \"{}: {}\"\n",
                escape(name),
                splice(parts)?
            ));
        }
        if let Some(body) = &request.body {
            config.push_str(&format!("data-raw = \"{}\"\n", splice(body)?));
        }
        let limit = request.timeout.as_secs().max(1);
        Some(format!(
            "curl -sS --max-time {limit} {flags} -K /dev/fd/3 3<<@@herdr-curl {pipe}\n{config}@@herdr-curl\n"
        ))
    }

    pub(super) fn http(&mut self, request: &Request) -> Result<Response> {
        let curl = Self::curl(request, "-w '\\n@@herdr-status %{http_code}'", "")
            .ok_or(Error::UsageMixedSecrets)?;
        let output = self.run(
            &format!("command -v curl >/dev/null 2>&1 || exit 127\n{curl}"),
            request.timeout + Duration::from_secs(5),
        )?;
        let Some((body, status)) = output.stdout.rsplit_once("\n@@herdr-status ") else {
            return Err(if output.stdout.is_empty() && !output.success {
                Error::UsageMissingCurl
            } else {
                Error::UsageConnect
            });
        };
        Ok(Response {
            status: status.trim().parse().unwrap_or(0),
            body: body.to_owned(),
        })
    }

    pub(super) fn exchange(&mut self, request: &Request, path: &[&str]) -> Result<Secret> {
        let keys = path
            .iter()
            .map(|key| quote(key))
            .collect::<Vec<_>>()
            .join(" ");
        let curl = Self::curl(request, "-f", &format!("| herdr_field {keys}"))
            .ok_or(Error::UsageMixedSecrets)?;
        self.variables += 1;
        let variable = format!("herdr_s{}", self.variables);
        let output = self.run(
            &format!("{variable}=$({curl}) && [ -n \"${variable}\" ]"),
            request.timeout + Duration::from_secs(5),
        )?;
        if output.success {
            Ok(Secret(Held::There(variable)))
        } else {
            Err(Error::UsageRejected)
        }
    }
}

/// The shell's failure in the words of the usage panel.
fn failed(error: ClientError) -> Error {
    match error {
        ClientError::ScriptSpawn(source) => Error::UsageProcess {
            operation: "start the remote usage shell",
            source,
        },
        ClientError::ScriptOutputLimit => Error::UsageSize,
        ClientError::ShellTimeout => Error::UsageTimeout,
        ClientError::ShellClosed => Error::UsageUnreachable,
        ClientError::ScriptUnsupported => Error::UsageUnsupported,
        error => error.into(),
    }
}

/// Text for a double-quoted curl config value, inside an unquoted
/// here-document: curl's escapes first, then the shell's.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\\\\\")
        .replace('"', "\\\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('\n', "\\\\n")
}

fn splice(parts: &[Part]) -> Option<String> {
    let mut text = String::new();
    for part in parts {
        match part {
            Part::Text(value) => text.push_str(&escape(value)),
            Part::Secret(Secret(Held::There(variable))) => {
                text.push_str(&format!("${{{variable}}}"));
            }
            // This machine's secrets never go to the host.
            Part::Secret(Secret(Held::Here(_))) => return None,
        }
    }
    Some(text)
}
