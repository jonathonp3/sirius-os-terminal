# Agent support

Capella can expose its live terminal windows to agents over a local Unix socket
and through a stdio MCP server. Agents can inspect the tabs that are actually
open, read each terminal's real VTE scrollback and selection, focus tabs, open a
new shell tab, and feed literal input to the running terminal.

This first release is read-oriented plus terminal input. It does not expose
settings, reset, tab-closing, or arbitrary process-management tools. It does
not add persistent preference changes. Normal terminal input can still type
`exit`, Ctrl-C, or Ctrl-D, so an agent should send input deliberately.

## Requirements

- A Capella window must be open for tool calls. The MCP server lists tools even
  when Capella is closed, but calls return an error until a window is running.
  The MCP bridge never launches Capella itself.
- The agent and Capella run as the same user.
- Capella configures VTE with 10,000 lines of scrollback. `read_terminal` can
  read that history plus the visible screen; older lines are not available.
- Building Capella now uses VTE 0.76 or newer because agent reads use
  `vte_terminal_get_text_range_format`.

## Multiple windows and socket selection

Normal launches are single-instance, matching Capella's existing behavior. A
second normal launch activates the existing window instead of creating a new
process or window. Command invocations (`capella -- COMMAND`) are deliberately
non-unique so a command still runs while another window is open; each such
invocation is its own process and window. Several Capella windows can therefore
be active at once.

Each running process listens on its own socket:

```text
$XDG_RUNTIME_DIR/sirius-capella-<pid>.sock
```

The socket is created with mode `0600`. On startup and whenever a window
becomes active, Capella atomically writes its pid to:

```text
$XDG_RUNTIME_DIR/sirius-capella.active
```

On shutdown it removes its socket and removes the active file only if the file
still names its own pid. This does not change Capella's unique/non-unique or
multi-window behavior.

The MCP bridge chooses a socket in this order:

1. `SIRIUS_AGENT_SOCKET`, if set. Set it to a custom path for both the Capella
   instance and the MCP process to target one specific window. Each instance
   needs a distinct value.
2. The pid in `sirius-capella.active`, resolved to that instance's socket.
3. Otherwise the single `sirius-capella-*.sock` in the runtime directory.
4. Otherwise it returns a clear error: no window is running, or multiple
   windows are running and the target is ambiguous.

When multiple windows are open, make the target window active so the active
file names it, or use `SIRIUS_AGENT_SOCKET`. The bridge retries socket
resolution and connection for about two seconds so a freshly started window has
time to accept calls.

`XDG_RUNTIME_DIR` must be short enough for a Unix socket path: the whole path
is limited to roughly 108 bytes. `/run/user/<uid>` normally leaves plenty of
room. If the runtime directory is unusually long, give both the app and the
bridge a short `SIRIUS_AGENT_SOCKET` path instead. A process killed without
running its shutdown handler can leave a stale socket or active file; remove the
stale `sirius-capella-*.sock` and `sirius-capella.active` files (or use a fresh
`SIRIUS_AGENT_SOCKET`) after such a crash.

## MCP server

Run Capella in MCP mode instead of opening a window:

```bash
capella --mcp
```

The process speaks newline-delimited JSON-RPC over standard input/output using
the Model Context Protocol stdio transport. Configure it as a stdio MCP server
using the Capella executable and the `--mcp` argument. For an AppImage
installation, the same command is:

```bash
/path/to/Capella-<version>.AppImage --mcp
```

The MCP server name is `capella`; tools therefore appear as
`mcp__capella__<tool>` in hosts that use that convention.

The bridge implements the classic MCP handshake: `initialize` echoes the
requested `protocolVersion`, advertises the `tools` capability, `tools/list`
returns `{ "tools": [...] }`, and `tools/call` returns MCP text content with
`isError: true` on failures. It answers the newer `server/discover` probe
immediately with JSON-RPC error `-32601`, so clients such as DeepSeek Harness
fall back to the classic handshake. Unknown tool names are rejected with
`-32602`; tool-level failures (including a closed Capella window) are returned as
`isError: true` text. Tool definitions do not include `outputSchema` and
`listChanged` is `false`.

`tools/list` works with Capella closed. A `tools/call` for a known tool waits
about two seconds for a window to appear and then returns a readable
"Capella is not running" error. The bridge never starts Capella.

## Tools

| Tool | Purpose |
| --- | --- |
| `list_terminals` | List tabs with stable ids, current index, title, working directory, active state, and tab count. |
| `get_cwd` | Return a terminal's working directory, defaulting to the active tab. |
| `read_terminal` | Read VTE scrollback (the last 200 lines by default, or a 1-based line range), with a 64 KiB output cap. |
| `get_selection` | Return the selected text in a terminal without changing the selection. |
| `send_input` | Feed literal text to a terminal; an optional `submit` flag sends Enter. |
| `activate_terminal` | Focus a tab and raise its Capella window. |
| `new_terminal` | Open a new shell tab, optionally in an existing directory. |

Tools that operate on an existing terminal accept an optional `id` and default
to the active terminal.

### Terminal identity and tabs

Each tab gets a positive integer id when it is created. Ids are assigned from a
single per-process counter, start at 1 in each Capella process, and are never
reused while that process lives. Closing a tab removes its id; closing another
tab never renumbers the tabs that remain. A new tab always gets the next id.

`list_terminals` returns:

```json
{
  "tabs": [
    {
      "id": 1,
      "index": 0,
      "title": "user@host:~",
      "cwd": "/home/user",
      "active": true
    }
  ],
  "tab_count": 1,
  "active_terminal_id": 1
}
```

- `id` is the stable identity used by the other tools.
- `index` is the current 0-based position in the tab bar and can change as tabs
  are created or closed.
- `title` is the visible tab title. Capella updates it from the terminal's
  window title using its normal UI behavior.
- `cwd` is the terminal's working directory, or `null` when it cannot be
  determined.
- `active` is true for the selected tab.

### Working directory

`get_cwd` returns the working directory of the active terminal, or of the
terminal selected by `id`:

```json
{
  "terminal": { "...": "terminal snapshot" },
  "cwd": "/home/user/project"
}
```

Capella prefers VTE's current-directory URI (normally set by the shell's OSC 7
report) and falls back to `/proc/<child-pid>/cwd`. If neither yields a
directory, the tool returns an error rather than guessing.

### Reading terminals

`read_terminal` reads the terminal's real VTE buffer, including scrollback,
using VTE's text-range API. It does not read a log file or reconstruct shell
history.

Arguments:

- `id`: optional terminal id; defaults to the active terminal.
- `max_lines`: return at most this many lines from the end of the buffer.
  The default is 200 and the allowed range is 1-2000.
- `start_line` / `end_line`: a 1-based inclusive line range of the full captured
  buffer. `end_line` defaults to the last line; `start_line` defaults to 1.

Provide either `max_lines` or `start_line`/`end_line`, not both. Out-of-range
bounds, a start after the end, and non-positive values are errors. Line numbers
refer to the buffer after edge trimming described below.

Empty rows at the very start and end of the captured buffer are omitted; these
are usually empty screen rows below the cursor or neighbouring ring rows from
the range read. Empty rows in the middle are preserved. `total_lines`,
`start_line`, `end_line`, and `returned_lines` all describe that trimmed
content.

The result is bounded in two ways:

- by lines: the default tail of 200, the requested `max_lines`, or the requested
  line range;
- by bytes: the returned text is capped at 64 KiB. If the selected text is
  larger, the newest bytes are kept (the tail) and the first line may be
  partial.

```json
{
  "terminal": { "...": "terminal snapshot" },
  "text": "...",
  "total_lines": 320,
  "start_line": 121,
  "end_line": 320,
  "returned_lines": 200,
  "truncated": true,
  "truncated_by_lines": true,
  "truncated_by_bytes": false,
  "max_bytes": 65536
}
```

- `truncated_by_lines` is true when the 200-line default or `max_lines` omitted
  older lines. A range you explicitly request is not counted as truncation.
- `truncated_by_bytes` is true when the 64 KiB cap shortened the selected text.
- `truncated` is true if either limit applied.
- `returned_lines` counts the lines in the selected range before the byte cap.

Terminals on the alternate screen have no scrollback by design. While a
full-screen program is running, `read_terminal` can read the available buffer,
but VTE cannot recover content that the program redrew in place and never placed
in linear scrollback.

### Selection

`get_selection` returns the terminal's current VTE selection without changing
it or moving focus. It accepts an optional `id`.

```json
{
  "terminal": { "...": "terminal snapshot" },
  "has_selection": true,
  "text": "selected text",
  "truncated": false,
  "max_bytes": 65536
}
```

When nothing is selected, `has_selection` is false and `text` is `null`. A
selection can span scrollback when the user selected the whole terminal. If the
selected text is larger than 64 KiB, the first 64 KiB is returned and
`truncated` is true.

### Sending input

`send_input` is the agent's write primitive. It feeds literal text directly into
the terminal's PTY through VTE (`feed_child`). No shell wrapper is added, no
command is parsed, and the text is not altered.

Arguments:

- `id`: optional terminal id; defaults to the active terminal.
- `text`: required string, sent as literal UTF-8 bytes.
- `submit`: optional boolean, default `false`. When true, one carriage return
  (`\r`, the Enter key) is appended after the text.

A successful call returns the terminal snapshot and byte counts:

```json
{
  "sent": true,
  "terminal": { "...": "terminal snapshot" },
  "text_bytes": 28,
  "bytes_sent": 29,
  "submitted": true
}
```

Important consequences:

- With `submit: true`, the shell or foreground program can execute the text as a
  command. This is the intended read/write terminal primitive, but it means the
  agent should read the terminal first and send input deliberately.
- Even with `submit: false`, newline characters already present in `text` can
  execute commands through the terminal's line discipline. Literal text is not
  filtered.
- Control characters are literal too. For example, sending `\u0003` (Ctrl-C),
  `\u0004` (Ctrl-D), or the text `exit` can interrupt or end a foreground
  program or shell. Those are normal terminal inputs, not special Capella
  actions, and there is no separate process-kill tool.
- `send_input` does not require or change keyboard focus. It writes to the PTY
  of the selected terminal even if another tab or another window is focused.
- The tool does not close tabs. `close_terminal` is intentionally not part of
  this first release.

### Activating terminals and opening tabs

`activate_terminal` selects a terminal tab (by `id`, or the active one by
default), raises its Capella window, and gives the terminal keyboard focus. It
operates within the window that owns the agent socket. If several Capella
windows are open, target the desired one with the socket-selection rules above.

`new_terminal` opens a normal shell tab using Capella's existing new-tab path.
It accepts an optional `cwd`; if supplied, the path must already be a directory
or the tool returns an error without opening a tab. The new tab becomes active
and focused, and its result contains its new stable id. There is no command
argument, so the tool cannot inject a command into a new tab. It opens shell
tabs only. Capella's normal spawn-error dialog remains the only dialog this
path can show.

## Direct control protocol

Each instance socket accepts newline-delimited JSON-RPC 2.0 with these methods:

| Method | Purpose |
| --- | --- |
| `system.hello` | Return app name, version, protocol number, and capabilities. |
| `agent.describe` | Return the server identity and the MCP tool definitions. |
| `agent.call` | Invoke a tool with `{ "name": "...", "arguments": { ... } }` and return an MCP `CallToolResult`. |

This direct protocol is intended for local tooling and tests. The MCP server is
the normal agent-facing interface. Agent operations run on the GTK main thread,
so tab state, VTE buffers, selections, and focus changes stay consistent.

## Safety and scope

- The socket is local to the user, is created with mode `0600`, and is not
  reachable over the network.
- Agent operations run on the GTK main thread.
- `read_terminal` and `get_selection` are bounded at 64 KiB; errors are returned
  as readable MCP `isError` results.
- The tools do not change settings, reset terminals, clear scrollback, close
  tabs, or kill processes. There is no `close_terminal` tool and no arbitrary
  process-management action.
- `send_input` is literal terminal input. It can execute commands and can send
  shell control characters; an agent should use it deliberately and verify
  state with `read_terminal` or `list_terminals` when needed.
- The bridge does not launch Capella. A running window is required for tool
  calls.
