"""The model and reasoning effort each agent of one Herdr daemon runs on, by pane,
and the report pages the agents in the `reports` panes linked.

The caller passes back the `known` map it was given last time, so an
unchanged transcript is only stat'ed and a growing one is read from where it ended.
"""
from datetime import datetime
import glob
import html
import json
import os
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

TAIL = 256 * 1024
WIDE = 4 * 1024 * 1024
AGENT_LIMIT = 128
SESSION = re.compile(r"[A-Za-z0-9_-]{8,80}")
AGENTS = ("claude", "codex", "kimi", "agy")
REPORT_LIMIT = 32
LINK_LIMIT = 400
TITLE_LIMIT = 120
TITLE_BYTES = 64 * 1024
LINK = re.compile(r"https?://[^\s()<>\"'`\[\]\\]+")
TITLE = re.compile(rb"<title[^>]*>(.*?)</title>", re.I | re.S)
ANSI = re.compile(r"\x1b\[[0-9;]*m")
SET_MODEL = re.compile(r"<local-command-stdout>Set model to `?([^`\n<]+?)`?(?: and saved| for this session|</)")
SET_EFFORT = re.compile(r"<local-command-stdout>Set effort level to ([a-z]+)\b")
# Claude runs at its saved default effort after a model switch, until a reply or an /effort names one.
SAVED = "<saved>"
# The files the app shows as a page of the session that linked them.
PAGES = ("html", "htm", "pdf", "png", "jpg", "jpeg", "webp", "svg", "txt", "md", "markdown")


def transcript(agent, session, home, env):
    """The newest transcript file of `session`, or None before the agent writes one."""
    if agent == "claude":
        base = env.get("CLAUDE_CONFIG_DIR") or os.path.join(home, ".claude")
        parts = ("projects", "*", session + ".jsonl")
    elif agent == "codex":
        base = env.get("CODEX_HOME") or os.path.join(home, ".codex")
        parts = ("sessions", "*", "*", "*", "rollout-*-" + session + ".jsonl")
    elif agent == "agy":
        base = os.path.join(home, ".gemini", "antigravity-cli", "brain")
        parts = (session, ".system_generated", "logs", "transcript.jsonl")
    else:
        base = os.path.join(home, ".kimi-code")
        parts = ("sessions", "*", session, "agents", "main", "wire.jsonl")
    found = glob.glob(os.path.join(glob.escape(base), *parts))
    return max(found, key=os.path.getmtime) if found else None


def switched(row):
    """The model or the effort a Claude `/model` or `/effort` command set, as
    (model, effort) with None for the one it left alone, or None."""
    message = row.get("message") if row.get("type") == "user" else None
    text = message.get("content") if isinstance(message, dict) else None
    if not isinstance(text, str) or not text.startswith("<local-command-stdout>"):
        return None
    text = ANSI.sub("", text)
    match = SET_MODEL.match(text)
    if match:
        return match[1].replace(" (default)", "").replace(" (1M context)", " 1M"), SAVED
    match = SET_EFFORT.match(text)
    return (None, match[1]) if match else None


def named(agent, row):
    """The model and effort a transcript record names, or None. Either is None
    in a record that changed only the other."""
    if agent == "claude" and row.get("type") == "user":
        return switched(row)
    if agent == "claude" and row.get("type") == "assistant":
        message = row.get("message") if isinstance(row.get("message"), dict) else {}
        model = row.get("requestedModel") or message.get("model")
        effort = row.get("perTurnEffort") or row.get("effort")
    elif agent == "codex" and row.get("type") == "turn_context":
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        model, effort = payload.get("model"), payload.get("effort")
    elif agent == "codex" and row.get("type") == "event_msg":
        payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
        settings = payload.get("thread_settings") if payload.get("type") == "thread_settings_applied" else None
        if not isinstance(settings, dict) or not isinstance(settings.get("model"), str):
            return None
        effort = settings.get("reasoning_effort")
        return settings["model"], effort if isinstance(effort, str) else None
    elif agent == "kimi" and row.get("type") in ("config.update", "profile.bind"):
        model, effort = row.get("modelAlias"), row.get("thinkingEffort")
        model = model if isinstance(model, str) and model else None
        effort = effort if isinstance(effort, str) and effort else None
        return (model, effort) if model or effort else None
    elif agent == "agy" and row.get("type") == "PLANNER_RESPONSE" and row.get("source") == "MODEL":
        model = row.get("model")
        if not isinstance(model, str):
            return None
        match = re.fullmatch(r"(.+)-(low|medium|high|xhigh|max)", model)
        if match:
            return match.groups()
        effort = row.get("effort")
    elif agent == "kimi" and row.get("type") == "llm.request":
        model = row.get("modelAlias") or row.get("model")
        effort = row.get("thinkingEffort")
    else:
        return None
    if not isinstance(model, str) or not model or model.startswith("<"):
        return None
    return model, effort if isinstance(effort, str) else ""


def newest(agent, path, start, end):
    """The newest model and the newest effort recorded in bytes `start` to
    `end` of `path`, each None when no record there names it."""
    with open(path, "rb") as source:
        source.seek(start)
        data = source.read(end - start)
    model = effort = None
    for line in reversed(data.splitlines()):
        if b"odel" not in line and b"ffort" not in line:
            continue
        try:
            row = json.loads(line)
        except ValueError:
            continue
        found = named(agent, row) if isinstance(row, dict) else None
        if found:
            model = model or found[0]
            effort = found[1] if effort is None else effort
            if model and effort is not None:
                break
    return model, effort


def read(agent, path, known):
    """`known` brought up to date with `path`: its size, its modification
    time, and the newest model and effort it records."""
    status = os.stat(path)
    size, mtime = status.st_size, status.st_mtime_ns
    if known and known.get("path") == path and known.get("size") == size and known.get("mtime") == mtime:
        return known
    grew = bool(known and known.get("path") == path and known.get("model") and known.get("size", size + 1) <= size)
    start = max(known["size"] if grew else size - TAIL, size - WIDE, 0)
    model, effort = newest(agent, path, start, size)
    if grew:
        model, effort = model or known["model"], known.get("effort", "") if effort is None else effort
    elif (not model or effort is None) and start > max(size - WIDE, 0):
        model, effort = newest(agent, path, max(size - WIDE, 0), size)
    return {"path": path, "size": size, "mtime": mtime, "model": model or "", "effort": effort or ""}


def said(agent, row):
    """The text the agent wrote to its user in one transcript record."""
    if agent == "agy":
        if row.get("type") == "PLANNER_RESPONSE" and row.get("source") == "MODEL":
            return text if isinstance(text := row.get("content"), str) else ""
        return ""
    if agent == "claude":
        message = row.get("message") if row.get("type") == "assistant" and not row.get("isSidechain") else None
        parts = message.get("content") if isinstance(message, dict) else None
    elif agent == "codex":
        payload = row.get("payload") if row.get("type") == "response_item" else None
        written = isinstance(payload, dict) and payload.get("type") == "message" and payload.get("role") == "assistant"
        parts = payload.get("content") if written else None
    else:
        event, message = row.get("event"), row.get("message")
        if isinstance(event, dict) and event.get("type") == "content.part":
            parts = [event.get("part")]
        else:
            parts = message.get("content") if isinstance(message, dict) and message.get("role") == "assistant" else None
    if isinstance(parts, str):
        return parts
    texts = []
    for part in parts or []:
        if not isinstance(part, dict):
            continue
        if part.get("type") in ("text", "output_text") and isinstance(part.get("text"), str):
            texts.append(part["text"])
        elif part.get("type") == "tool_use" and part.get("name") == "AskUserQuestion":
            # A question put to the user is read like a reply.
            texts.append(json.dumps(part.get("input")))
    return "\n".join(texts)


def moment(row):
    """When a transcript record was written, in Unix seconds; 0 when it does not say."""
    stamp = row.get("timestamp") or row.get("created_at")
    if isinstance(stamp, str):
        try:
            return int(datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp())
        except ValueError:
            return 0
    stamp = row.get("time")
    return int(stamp // 1000) if isinstance(stamp, (int, float)) and not isinstance(stamp, bool) else 0


def page(link):
    """`link` without trailing punctuation when it names a viewable file on a
    private file server, else None."""
    link = link.rstrip(".,;")
    try:
        url = urlsplit(link)
        host, port = url.hostname or "", url.port
    except ValueError:
        return None
    if port != 8788 or not (host.endswith(".ts.net") or host in ("localhost", "127.0.0.1", "::1")):
        return None
    name = unquote(url.path.rsplit("/", 1)[-1])
    return link if name.rsplit(".", 1)[-1].lower() in PAGES and len(link) <= LINK_LIMIT else None


def title(link, home):
    """The title of the HTML file `link` serves when this host holds it, else empty."""
    root = os.path.realpath(home)
    path = os.path.realpath(os.path.join(root, unquote(urlsplit(link).path).lstrip("/")))
    if not path.startswith(root + os.sep) or not path.lower().endswith((".html", ".htm")):
        return ""
    try:
        with open(path, "rb") as source:
            found = TITLE.search(source.read(TITLE_BYTES))
    except OSError:
        return ""
    return " ".join(html.unescape(found[1].decode("utf-8", "replace")).split())[:TITLE_LIMIT] if found else ""


def linked(agent, path, known, home):
    """The report pages the agent linked in `path`, oldest first, and how far
    the transcript was read for them. `known` continues where it ended."""
    size = os.path.getsize(path)
    scanned = known.get("scanned") if known and known.get("path") == path else None
    fresh = not isinstance(scanned, int) or isinstance(scanned, bool) or not 0 <= scanned <= size
    start = 0 if fresh else scanned
    found = {}
    for report in [] if fresh else known.get("reports") or []:
        if isinstance(report, dict) and isinstance(report.get("url"), str):
            found[report["url"]] = report
    with open(path, "rb") as source:
        source.seek(start)
        for line in source:
            # The agent is still writing its last record.
            if not line.endswith(b"\n"):
                break
            start += len(line)
            if b":8788/" not in line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            for link in LINK.findall(said(agent, row) if isinstance(row, dict) else ""):
                link = page(link)
                if link:
                    found.pop(link, None)
                    found[link] = {"url": link, "title": title(link, home), "at": moment(row)}
    return {"scanned": start, "reports": list(found.values())[-REPORT_LIMIT:]}


def display(model):
    """`claude-opus-5-5` is Opus 5.5, `gpt-6-astra` GPT-6 Astra and
    `kimi-code/k3` Kimi K3. An unknown shape stays as it is."""
    model = model.rsplit("/", 1)[-1]
    if model.startswith("gemini-"):
        return model.replace("-", " ").title()
    match = re.fullmatch(r"claude-(opus|sonnet|haiku|fable)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?(\[1m\])?", model)
    if match:
        version = match[2] + ("." + match[3] if match[3] else "")
        return match[1].title() + " " + version + (" 1M" if match[4] else "")
    match = re.fullmatch(r"gpt-(\d+(?:\.\d+)?)(?:-(.+))?", model)
    if match:
        return "GPT-" + match[1] + (" " + match[2].replace("-", " ").title() if match[2] else "")
    match = re.fullmatch(r"k(\d+(?:\.\d+)?)(?:-(.+))?", model)
    if match:
        return "Kimi K" + match[1] + (" " + match[2].replace("-", " ").title() if match[2] else "")
    return model


def saved_effort(home, env):
    """The effort level saved in Claude's settings, or an empty string."""
    base = env.get("CLAUDE_CONFIG_DIR") or os.path.join(home, ".claude")
    try:
        with open(os.path.join(base, "settings.json")) as source:
            level = json.load(source).get("effortLevel")
    except (OSError, ValueError, AttributeError):
        return ""
    return level if isinstance(level, str) else ""


def agents(cli):
    result = subprocess.run(cli + ["agent", "list"], capture_output=True, text=True, timeout=10)
    if result.returncode:
        raise RuntimeError("herdr agent list failed")
    return json.loads(result.stdout)["result"]["agents"]


def handle(request, home=None, listed=None):
    env = os.environ if home is None else {}
    home = home or os.path.expanduser("~")
    known = request.get("known") if isinstance(request.get("known"), dict) else {}
    wanted = request.get("reports") if isinstance(request.get("reports"), list) else []
    panes, reports, kept = {}, {}, {}
    for agent in (listed if listed is not None else agents(request["herdr"]))[:AGENT_LIMIT]:
        session = agent.get("agent_session") or {}
        kind, value = session.get("agent") or agent.get("agent"), session.get("value") or ""
        if session.get("kind") != "id" or kind not in AGENTS or not SESSION.fullmatch(value):
            continue
        key = kind + ":" + value
        entry = known.get(key) if isinstance(known.get(key), dict) else None
        # A resumed Codex session continues in a new rollout file.
        cached = entry and kind != "codex" and os.path.isfile(entry.get("path") or "")
        path = entry["path"] if cached else transcript(kind, value, home, env)
        if not path:
            continue
        try:
            before, entry = entry, read(kind, path, entry)
            entry = {name: value for name, value in entry.items() if name not in ("scanned", "reports")}
            if agent["pane_id"] in wanted:
                entry.update(linked(kind, path, before, home))
                reports[agent["pane_id"]] = entry["reports"][::-1]
        except OSError:
            continue
        kept[key] = entry
        if entry["model"]:
            effort = saved_effort(home, env) if entry["effort"] == SAVED else entry["effort"]
            panes[agent["pane_id"]] = {"model": display(entry["model"]), "effort": effort}
    return {"panes": panes, "reports": reports, "known": kept}


if __name__ == "__main__":
    try:
        print(json.dumps(handle(json.loads(sys.argv[1]))))
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError) as error:
        print(json.dumps({"error": type(error).__name__}))
        sys.exit(1)
