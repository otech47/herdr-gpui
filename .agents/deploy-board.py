#!/usr/bin/env python3
"""Build herdr-board-server from this checkout and run it on the Macs that serve Jarvis, which read the board.

usage: python3 .agents/deploy-board.py [--check] [--force] [--owner SESSION]

Each Mac records the commit its board server was built from. Nothing is built or copied for a Mac when
no board code changed since that commit. --check only reports which Macs are behind.
Exit 0 when every Mac runs this checkout's board code, 1 when a step failed, 4 when --check finds
one behind.
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
# the Macs that serve Jarvis: the name each gives itself, and its ssh target
MACS = {"Mini": ("oz-mac-mini", "oz-mini"), "Studio": ("oz-ms", "oz-studio")}
LABEL = "dev.oscar.herdr.board"
PORT = 7480
INSTALLED = ".local/bin/herdr-board-server"
DEPLOYED = "Library/Application Support/jarvis/board-server.commit"
BOARD_CODE = ("crates/herdr-board", "crates/herdr-board-server", "crates/herdr-client", "crates/herdr-protocol", "Cargo.lock")
# cargo on the Studio's PATH ignores rust-toolchain.toml
TOOLCHAIN = Path.home() / ".rustup/toolchains/1.96.1-aarch64-apple-darwin/bin"
BINARY = REPO / "target/release/herdr-board-server"


def run(*args, timeout=60):
    return subprocess.run(args, capture_output=True, text=True, check=False, timeout=timeout)


def here():
    return run("scutil", "--get", "LocalHostName").stdout.strip()


def on(mac, command, timeout=30, **options):
    """A shell command in the account's home folder on `mac`, over ssh unless this is that Mac."""
    name, target = MACS[mac]
    if name == here():
        # a login shell finds the launchctl and ssh that work while macOS refuses its services to new programs
        argv = ["/bin/bash", "-lc", command]
    else:
        argv = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", target, command]
    return subprocess.run(argv, capture_output=True, check=False, timeout=timeout, cwd=Path.home(), **options)


def text(done):
    return done.stdout.decode(errors="replace")


def git(*args):
    return run("git", "-C", str(REPO), *args)


def deployed(mac):
    """The commit the board server of `mac` was built from, "" when none is recorded, None when the Mac is unreachable."""
    out = on(mac, f'cat "$HOME/{DEPLOYED}" 2>/dev/null; true')
    return None if out.returncode != 0 else text(out).strip()


def behind(commit, head):
    if not commit or git("cat-file", "-e", commit + "^{commit}").returncode != 0:
        return True
    return git("diff", "--quiet", commit, head, "--", *BOARD_CODE).returncode != 0


def board(mac):
    out = on(mac, f"curl -s -m 5 http://127.0.0.1:{PORT}/board", timeout=20)
    try:
        value = json.loads(text(out))
    except ValueError:
        return None
    return value if isinstance(value, dict) and value.get("version") == 1 else None


def statuses(value):
    return {device.get("label"): device.get("status") for device in (value or {}).get("devices") or []}


def build(owner):
    path = os.environ.get("PATH", "")
    env = dict(os.environ, PATH=f"{TOOLCHAIN}:{path}" if TOOLCHAIN.is_dir() else path)
    command = ["build-storage", "run", "--owner", owner, "--", "cargo", "build", "--locked", "--release",
               "--target-dir", "target", "-p", "herdr-board-server"]
    return subprocess.run(command, cwd=REPO, env=env, check=False).returncode == 0


def install(mac, head):
    """Swaps in the built binary and restarts the job. True when every device connected before is connected again."""
    digest = hashlib.sha256(BINARY.read_bytes()).hexdigest()
    before = statuses(board(mac))
    swap = on(mac, f"cat > {INSTALLED}.new && chmod 755 {INSTALLED}.new && mv -f {INSTALLED}.new {INSTALLED} && "
                   f"launchctl kickstart -k gui/$(id -u)/{LABEL} && shasum -a 256 {INSTALLED}",
              timeout=120, input=BINARY.read_bytes())
    if swap.returncode != 0 or digest not in text(swap):
        print(f"board server: the swap on the {mac} failed: {swap.stderr.decode(errors='replace').strip()}", file=sys.stderr)
        return False
    deadline = time.monotonic() + 90
    after = {}
    while time.monotonic() < deadline:
        after = statuses(board(mac))
        if after and all(after.get(label) == "connected" for label, status in before.items() if status == "connected"):
            break
        time.sleep(2)
    on(mac, f'printf %s {head} > "$HOME/{DEPLOYED}"')
    lost = [label for label, status in before.items() if status == "connected" and after.get(label) != "connected"]
    print(f"board server: the {mac} runs {head[:8]}, sha256 {digest[:16]}. devices: {after or 'the board does not answer'}")
    if lost:
        print(f"board server: not connected again on the {mac}: {', '.join(lost)}")
    return bool(after) and not lost


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--owner", default=os.environ.get("CLAUDE_CODE_SESSION_ID") or os.environ.get("CODEX_THREAD_ID"))
    args = parser.parse_args()
    head = git("rev-parse", "HEAD").stdout.strip()
    commits = {mac: deployed(mac) for mac in MACS}
    silent = [mac for mac, commit in commits.items() if commit is None]
    for mac in silent:
        print(f"board server: the {mac} did not answer", file=sys.stderr)
    late = [mac for mac, commit in commits.items() if commit is not None and (args.force or behind(commit, head))]
    for mac in commits.keys() - set(silent) - set(late):
        print(f"board server: the {mac} runs this checkout's board code, built from {commits[mac][:8]}")
    if not late:
        return 1 if silent else 0
    if args.check:
        for mac in late:
            print(f"board server: the {mac} runs {commits[mac][:8] or 'an unrecorded build'}, behind {head[:8]}. "
                  "Run python3 .agents/deploy-board.py")
        return 4
    if git("status", "--porcelain", "--", *BOARD_CODE).stdout.strip():
        print("board server: the board code has uncommitted changes, commit them first", file=sys.stderr)
        return 1
    if not args.owner:
        print("board server: pass --owner with this session's id for build-storage", file=sys.stderr)
        return 1
    if not build(args.owner):
        print("board server: the build failed", file=sys.stderr)
        return 1
    done = [install(mac, head) for mac in late]
    return 0 if all(done) and not silent else 1


if __name__ == "__main__":
    sys.exit(main())
