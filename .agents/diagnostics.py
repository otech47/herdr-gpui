#!/usr/bin/env python3
"""Read what the person at each Mac did in Herdr.app, from the record the app keeps in its state folder.

usage: python3 .agents/diagnostics.py COMMAND [ID] [--limit N] [--since MS] [--mac NAME [--after CURSOR]]
commands: activity, recent, failures, session ID, request ID, action ID, trace ID, job ID, health, doctor

`app-diagnostics activity --app herdr-gpui --since 2d` runs this and prints one line per event. It asks this Mac and
the others over ssh, puts their events in one order, and names in `note` each Mac whose record is not in the answer.
For a Mac that does not answer, the Studio reads the copy that studio-hub took while that Mac was last awake.
It only reads: on another Mac it runs this same file from standard input and leaves nothing there.
"""
import argparse
import json
import os
import shlex
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import datetime
from pathlib import Path

# the name each Mac gives itself, and its ssh target from the others
MACS = {"oz-mbp": "oz-mbp", "oz-ms": "oz-studio", "oz-mac-mini": "oz-mini"}
COLUMNS = {"session": "session", "request": "request", "action": "action", "trace": "trace",
           "job": "json_extract(data,'$.jobId')"}
COMMANDS = ("activity", "recent", "failures", *COLUMNS, "health", "doctor")
SSH = ("ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlPath=none")
MONTH = {"activityDays": 30, "maxActivity": 100000}


def record():
    state = os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state"
    return Path(state) / "herdr/gpui/activity.sqlite"


def read(path, asked):
    """The answer of one record, or None when the app has not written one."""
    if not path.exists():
        return None
    with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True, timeout=5)) as db:
        if asked.command in ("health", "doctor"):
            events, activity, latest = db.execute(
                "SELECT count(*), coalesce(sum(person),0), max(CASE WHEN person=1 THEN received END) FROM diagnostics_events").fetchone()
            state = db.execute("SELECT data FROM diagnostics_runtime WHERE id=1").fetchone()
            return {"events": events, "activity": activity, "latestActivity": latest, **MONTH,
                    **(json.loads(state[0]) if state else {})}
        where, values = ["cursor > ?", "received >= ?"], [asked.after, asked.since]
        if asked.command == "activity":
            where.append("person = 1")
        elif asked.command == "failures":
            where.append("failed = 1")
        elif asked.command in COLUMNS:
            where.append(f"{COLUMNS[asked.command]} = ?")
            values.append(asked.identifier)
        order = "ASC" if asked.after else "DESC"
        rows = db.execute(f"SELECT cursor, received, actor, data FROM diagnostics_events WHERE {' AND '.join(where)} "
                          f"ORDER BY cursor {order} LIMIT ?", (*values, min(500, max(1, asked.limit)))).fetchall()
        return {"events": [{**json.loads(data), "cursor": cursor, "receivedAt": received, "actor": actor}
                           for cursor, received, actor, data in rows]}


def ask(mac, target, source, given):
    """One Mac's answer, and why there is none."""
    try:
        done = subprocess.run([*SSH, target, shlex.join(["python3", "-", "--here", *given])], input=source, capture_output=True, text=True,
                              check=False, timeout=20)
    except subprocess.TimeoutExpired:
        return None, f"{mac} did not answer in time"
    if done.returncode:
        reason = (done.stderr.strip().splitlines() or ["no reason given"])[-1]
        return None, f"{mac} could not be reached: {reason}"
    return json.loads(done.stdout), None


def copied(mac, asked):
    """The answer of the copy that the Studio keeps of a Mac's record, and when that copy was taken."""
    kept = Path.home() / ".agent-archive" / mac / "services/herdr/activity.sqlite"
    if not kept.exists():
        return None, None
    with tempfile.TemporaryDirectory() as folder:
        # SQLite writes beside a file it opens with its log, and the copy stays as it is
        for name in (kept.name, kept.name + "-wal"):
            if (kept.parent / name).exists():
                shutil.copy2(kept.parent / name, folder)
        taken = max(file.stat().st_mtime for file in Path(folder).iterdir())
        try:
            return read(Path(folder) / kept.name, asked), datetime.fromtimestamp(taken).strftime("%Y-%m-%d %H:%M")
        except sqlite3.DatabaseError:
            return None, None


def gather(asked, given):
    here = subprocess.run(["scutil", "--get", "LocalHostName"], capture_output=True, text=True, check=False).stdout.strip()
    source = Path(__file__).read_text()
    macs = {mac: target for mac, target in MACS.items() if asked.mac in (None, mac)}

    def one(item):
        mac, target = item
        if mac == here:
            return read(record(), asked), None
        answer, why = ask(mac, target, source, given)
        if not why:
            return answer, None
        answer, taken = copied(mac, asked)
        return answer, f"{why}, so its events end at {taken}" if taken else why

    with ThreadPoolExecutor(len(macs)) as pool:
        answers = dict(zip(macs, pool.map(one, macs.items())))
    missing = [why or f"{mac} has no record yet"
               for mac, (answer, why) in answers.items() if why or answer is None]
    found = {mac: answer for mac, (answer, _) in answers.items() if answer is not None}
    if asked.command in ("health", "doctor"):
        latest = max((answer["latestActivity"] or 0 for answer in found.values()), default=0)
        result = {"app": "herdr-gpui", "latestActivity": latest or None, "macs": found}
    else:
        events = sorted(({**event, "mac": mac, "actor": f"{event['actor']} on {mac}"}
                         for mac, answer in found.items() for event in answer["events"]),
                        key=lambda event: (event["at"], event["seq"]))
        events = events[:asked.limit] if asked.after else events[-asked.limit:]
        result = {"events": events, "cursor": max((event["cursor"] for event in events), default=asked.after)}
    return {**result, **({"note": "; ".join(missing)} if missing else {})}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=COMMANDS)
    parser.add_argument("identifier", nargs="?")
    parser.add_argument("--limit", type=int, default=100)
    parser.add_argument("--since", type=int, default=0, help="milliseconds since 1970")
    parser.add_argument("--after", type=int, default=0, help="a cursor of one Mac's record, so it needs --mac")
    parser.add_argument("--mac", choices=MACS)
    parser.add_argument("--here", action="store_true", help=argparse.SUPPRESS)
    asked = parser.parse_args()
    if asked.command in COLUMNS and not asked.identifier:
        parser.error(f"{asked.command} needs an ID")
    if asked.here:
        print(json.dumps(read(record(), asked)))
        return
    if asked.after and not asked.mac:
        parser.error("--after needs --mac, because each Mac counts its own events")
    given = [asked.command, *([asked.identifier] if asked.identifier else []),
             "--limit", str(asked.limit), "--since", str(asked.since), "--after", str(asked.after)]
    print(json.dumps(gather(asked, given)))


if __name__ == "__main__":
    sys.exit(main())
