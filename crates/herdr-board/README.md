# Session board

The session board is the list of agent sessions a Herdr client draws: every device, its spaces, one row per tab, the order the rows want attention in, and the tabs waiting on an answer. This crate computes it from daemon snapshots and has no GUI dependency. The desktop sidebar calls its functions directly. `herdr-board-server` publishes the same board as JSON for a client in another process, such as a phone app.

## Computing a board

1. Describe each device as a `Source`: its id, label, and latest `ClientShellSnapshot` if it has one.
2. Call `settle` with an `AttentionLedger` you keep between calls. The ledger remembers when each tab entered its place, which is what orders rows of equal urgency.
3. Call `build` to get a `Board`. Set `Board::revision` yourself before you publish it.

Both calls take a `mark` function. It turns a tab's daemon status into the `Mark` to show, so a caller that knows more than the daemon can say so. `Mark::of` decides it from what the caller has seen of the agent: that its session stopped on a usage limit, that its plan is used up, or that it left a shell running. The desktop app and `herdr-board-server` both call it, so one reading gives one mark. A caller that has seen nothing returns `Mark::Status(status)`.

The functions `build` is made of are public too: `listed_tabs`, `sort_by_attention`, `waiting_elsewhere`, `tab_title`, `workspace_entries` and the rest. A client that draws its own list uses those and skips `Board`.

## Serving a board

```text
herdr-board-server --port 7480 [--label NAME] [--ssh LABEL=TARGET]...
herdr-board-server --sample
```

With `--sample` it prints one board and exits. The board has invented tabs with a row of every kind: a tab in each state, one with no agent, each kind of offer, and a tab for each agent that has an icon. Check a client's drawing against it.

The server follows the Herdr daemon of the machine it runs on and of each `--ssh` target. It also follows every device saved in the Herdr app on this machine and on each `--ssh` target. A device added in the app is on the board within a minute, with no change to how the server starts. A saved device that is this machine, or a daemon already followed, is not followed twice.

The server keeps the saved devices it last read in `herdr/board-server/saved-devices.json` under `$XDG_STATE_HOME`, or under `~/.local/state`. It follows those while the machine that saved them cannot be asked.

A device saved on another machine is named by that machine's SSH configuration. The server connects to it directly when its own configuration takes the same target to the same user, host and port. Otherwise it connects through the machine that saved it. The `route` of the device says which.

It attaches to a daemon the way the app does, as a client whose surface is inactive. It receives snapshots, never takes part in sizing a terminal, and cannot send input. It reconnects on its own, waiting at most 30 seconds between attempts.

A daemon does not know that an agent left a shell running, or that a Claude session stopped on a usage limit. The server reads both from the processes of the device's machine, which it lists through a shell there, over SSH for a remote device. It lists them when an agent begins to wait, 5 seconds later, and then after pauses that double up to a minute. It lists nothing while every agent is busy. A shell that ends without waking its agent, or a limit that resets, can therefore keep its mark for up to a minute.

The server cannot read how much of an agent's plan is left, because that takes the agent's own sign-in. A client that can read it sends it with `PUT /usage`. Until one does, no agent other than Claude is `limited` on the board.

It listens on `127.0.0.1` only and authenticates nobody. A request whose `Host` header names anything but `127.0.0.1` or `localhost` gets `403`. Put a proxy that authenticates callers in front of it to reach it from another machine, and have the proxy send a loopback `Host`.

| Request | Answer |
| --- | --- |
| `GET /board` | `200` with the current board. |
| `GET /board?after=N&wait=S` | `200` with the board once its revision is greater than `N`. `204` with no body when `S` seconds pass first. `S` defaults to 25 and is capped at 60. |
| `GET /events` | A `text/event-stream`. It sends the current board at once and every later board as it is published. |
| `PUT /usage` | Takes plan usage, described under "Sending plan usage". `204` once the board has it, `400` when the body is not plan usage, `413` when it is longer than 64 KiB. |

Each event on the stream has the name `board`, the revision as its id, and the board's JSON on one `data` line. A comment line arrives every 15 seconds while nothing changes.

```text
event: board
id: 1794300000123
data: {"version":1,"revision":1794300000123,"devices":[...],...}
```

Every answer closes its connection. Long polls and streams are limited to 64 at a time. A request past that gets `503`.

## The JSON contract

```json
{
  "version": 1,
  "revision": 1794300000123,
  "marks": {
    "blocked": { "color": "#f38ba8", "filled": true, "small": false },
    "...": "..."
  },
  "agents": {
    "claude": { "color": "#d97757", "svg": "<svg ...>...</svg>" },
    "": { "color": null, "svg": "<svg ...>...</svg>" }
  },
  "devices": [
    {
      "id": "local",
      "label": "Mini",
      "status": "connected",
      "detail": null,
      "state": "blocked",
      "spaces": [
        {
          "id": "w1",
          "label": "herdr",
          "number": 1,
          "child": false,
          "state": "blocked",
          "focused": true,
          "tabs": [
            {
              "id": "w1:t2",
              "device_id": "local",
              "space_id": "w1",
              "pane_id": "w1:p3",
              "terminal_id": "w1:p3",
              "number": 2,
              "title": "Fix the sidebar width",
              "agent": { "id": "claude", "name": "Claude Code" },
              "state": "blocked",
              "state_text": "needs approval",
              "symbol": "×",
              "attention_rank": 0,
              "focused": false,
              "lines": [
                [
                  { "part": "dot", "mark": "blocked" },
                  { "part": "icon", "agent": "claude" },
                  { "part": "text", "role": "title", "text": "Fix the sidebar width" }
                ]
              ]
            }
          ]
        }
      ]
    }
  ],
  "attention": [{ "device_id": "local", "tab_id": "w1:t2" }],
  "waiting": [{ "row": { "id": "w1:t2", "...": "..." }, "place": "herdr" }],
  "usage": []
}
```

### Board

| Field | Meaning |
| --- | --- |
| `version` | The contract's version, `1`. Refuse a version you do not know. |
| `revision` | A number that grows each time anything else in the board changes. It never falls, also across a server restart. It does not start at 1 and its steps are not always 1. It fits a double exactly. |
| `marks` | How to draw the dot of each state, by the state's word. |
| `agents` | The icon of each agent kind the board names, and under the empty name the icon of a tab with no agent. |
| `devices` | Every device, in a fixed order. The server's own machine is first. |
| `attention` | A reference to every tab row on every device, the row that most wants attention first. Draw this order for a list sorted by attention. |
| `waiting` | The rows whose agent is blocked on an answer, the latest to start waiting first. Each has the full row and a `place` tag. |
| `usage` | Plan usage per agent and device, as the last `PUT /usage` gave it. Empty until then. |

### Device

| Field | Meaning |
| --- | --- |
| `id` | `local`, or `ssh:<id>` for an ssh device. Stable across restarts. |
| `label` | The name to show. |
| `route` | The SSH targets from the server's machine to the device, in order. Each is resolved by the machine before it. Empty for the server's own machine. |
| `status` | `connected`, `connecting`, `disconnected` or `disabled`. |
| `detail` | Why the device is not connected, when the connection said. Otherwise `null`. |
| `state` | The most urgent state among its tabs. |
| `spaces` | Its spaces in sidebar order. Empty while the device has sent no snapshot. The server drops a device's snapshot when its connection ends. |

### Space

| Field | Meaning |
| --- | --- |
| `id` | The daemon's workspace id, unique within its device. |
| `label` | The name to show. A worktree shows its branch. |
| `number` | The space's number on its device, from one. |
| `child` | `true` for a linked worktree. Draw it indented under the row before it that is not a child. |
| `state` | The daemon's state for the space. |
| `focused` | The space in front on its device. |
| `tabs` | Its tab rows in tab order. |

### Tab row

| Field | Meaning |
| --- | --- |
| `id` | The daemon's tab id, unique within its device. `device_id` and `id` together name a row. |
| `device_id`, `space_id` | Where the row belongs. |
| `pane_id` | The pane the row stands for: its agent's pane, else the tab's focused pane. `null` when the tab reports no pane. |
| `terminal_id` | What `herdr terminal session control` and `observe` take to open the row's terminal on its device. `null` when `pane_id` is. |
| `number` | The daemon's number for the tab, the one its terminal client shows. |
| `title` | The row's text: its agent's terminal title unless that is only the agent's name, else the tab's own name when the user gave one, else the agent's name, else the name of the shell's directory, else the tab's label. |
| `agent` | `null` for a tab with no agent. `id` is the agent's kind, such as `claude` or `codex`, and names its icon. It can be `null`. `name` is the agent's display name. |
| `state` | `blocked`, `limited`, `working`, `done`, `monitoring`, `idle` or `unknown`. |
| `state_text` | The words to show for the state. The agent's own words when it gave any, else the same as `state`. |
| `symbol` | The one-character mark the terminal client shows for the state. |
| `attention_rank` | The row's urgency, lowest first: `0` blocked, `1` limited, `2` working, `3` done, `4` monitoring, `5` idle, `6` unknown. |
| `focused` | The tab in front within its space. |
| `lines` | The row as the desktop sidebar draws it, described under "The lines of a row". |

`title`, `label`, `detail`, `state_text`, `place`, `name` and the texts in `lines` are terminal text. Control characters are removed and each is cut to 200 characters. Treat them as plain text, never as markup.

### The lines of a row

`lines` is a list of lines, each a list of parts in drawing order. A client that draws them shows the same row as the desktop sidebar. The first line is the tab. Each further line is something its agent offers and ends in the buttons that answer it.

| `part` | Other fields | What to draw |
| --- | --- | --- |
| `dot` | `mark` | The state's dot, as `marks` describes it. |
| `icon` | `agent` | The icon in `agents` under this kind, or under the empty name when it is `null`. |
| `text` | `role`, `text` | The text, cut when the line has no room for it. |
| `tag` | `role`, `text` | A short text that stays whole. |
| `button` | `action`, `label`, `pane_id`, `offer` | A button at the end of the line. `label` says what it does. |

`role` is `title`, `close` for a suggestion to close the tab, or `rename` for a title the agent asks for. When you do not know a part, show its `text` if it has one.

What only one client knows is not in the lines. The sidebar adds the number that cmd-1 to cmd-9 count the row by, a close button, a page count and the device's name.

A mark in `marks` has a `color`, is `filled` as a disc or drawn as a ring, and is `small` when it is less than half as wide as the others. An icon in `agents` has the `svg` file, drawn in `currentColor`, and a `color`. A `null` color is that of the text beside it. The colors are those of Herdr's own palette. Adjust one that is hard to read on your background.

### Answering an offer

The server answers nothing itself. A client carries out a button on the row's device, through the daemon's API or the `herdr` command of the same name.

| `action` | What to do |
| --- | --- |
| `close_accept` | Ask the user, then `tab.close` the row's `id`. |
| `close_dismiss` | `pane.report_metadata` on the button's `pane_id` with the source `close-ready`. Set the token `close_kept` to the button's `offer` and clear `close_ready`. |
| `title_accept`, `title_dismiss` | `pane.report_metadata` on the button's `pane_id` with the source `session-title`. Set the token `title_answer` to `accept` or `reject`. |

The board a user looks at can be older than the tab. Before you carry out a button, read the agent in `pane_id` again and refuse when it no longer makes the same `offer`. For a close, `offer` is the agent's `state_change_seq`, which its `close_ready` token starts with. For a title it is the value of the `title_request` token. It is there to compare, not to show.

### Waiting row

| Field | Meaning |
| --- | --- |
| `row` | The tab row, the same object as under its space. |
| `place` | A short tag for the row: its space, then ` · ` and its device when the device is not the first. Each name is cut to 16 characters. |

### Usage row

| Field | Meaning |
| --- | --- |
| `device_id` | The device the reading was taken on. |
| `agent` | The agent kind the limits belong to, as in a tab row's `agent.id`. |
| `name` | The name to show. |
| `limited` | `true` while a window has nothing left and has not reset. |
| `gauges` | One per window to show. `label` is short (`5h`, `wk`), `title` is long, `percent` is the share used from 0 to 100, `severity` is `normal`, `warning` or `critical`, and `resets_at` is in Unix seconds or `null`. |

### Sending plan usage

`PUT /usage` takes what a client has read of the agents' plans:

```json
{
  "usage": [
    {
      "device_id": "ssh:box",
      "agent": "codex",
      "name": "Codex",
      "windows": [
        { "kind": "session", "label": "Session", "used": 100, "resets_at": 1794310000 },
        { "kind": "week", "label": "Week", "used": 61.5, "resets_at": null }
      ]
    }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `device_id` | The device the agent is signed in on, by its `id` on the board. A row for any other device is skipped. |
| `agent` | The agent kind, as in a tab row's `agent.id`. |
| `name` | The name to show. |
| `windows` | The plan's limits. `kind` is `session`, `week`, or any other word for a limit that the service names itself, in `label`. `used` is the percent used. `resets_at` is in Unix seconds or `null`. |

Each request replaces the one before. The server keeps nothing for its next start, so send it again at least once a minute.

An agent that waits is `limited` while one of its windows has nothing left and has not reset. A Claude session is not, because another model can carry it past one model's limit. It is `limited` once the session itself has stopped.

## Following the board

1. `GET /board` and draw it. Keep its `revision`.
2. `GET /board?after=<revision>`. On `200`, draw the new board and keep its revision. On `204`, ask again.
3. If a request fails, wait and go to step 1.

A board is always complete. A client never merges two of them.
