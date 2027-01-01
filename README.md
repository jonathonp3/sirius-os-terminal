# Sirius OS Terminal — Capella

**Capella** is the native terminal emulator for Sirius OS. It is a Rust GTK4
application built with libadwaita and VTE, matching the native stack used by
Altair, Vega, Sagitta, and the other Sirius OS apps.

Capella is the brightest star in Auriga. The name keeps the terminal in the
same astronomical family while staying distinct from the existing Orion app
names.

## Screenshot

![Capella main window](screenshots/capella.png)

## Status

Capella provides:

- A native GTK4/libadwaita window
- Automatic Sweet and Space-dark libadwaita overlays for the window chrome; the terminal palette remains independent
- GNOME-style tabs with independent real shell sessions
- Restores all open tabs, their working directories, and the selected tab on launch
- A shell selected from `$SHELL`, opened in `$HOME`
- New Tab and Close Tab actions with tab-bar close controls
- Copy/paste and terminal context-menu actions restore keyboard focus to the VTE terminal
- Copy, Paste, Select All, Select None, Search, Reset, and Reset and Clear actions
- A native main menu and right-click context menu with keyboard shortcuts
- A search bar backed by VTE search (`Ctrl+Shift+F`)
- Persistent Preferences for font size, cursor blinking, audible bell, and color theme
- 13 selectable terminal color themes plus `System` (the default)
- A native About window
- Command execution after `--` for `xdg-terminal-exec` integration
- Live agent support through an MCP stdio server (`capella --mcp`) and a
  per-instance local Unix socket; agents can list, read, focus, and create
  terminal tabs and feed terminal input
- COPR RPM packaging with vendored Cargo dependencies

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+Shift+T | New tab |
| Ctrl+Shift+W | Close tab |
| Ctrl+Shift+C | Copy selection |
| Ctrl+Shift+V | Paste |
| Ctrl+Shift+A | Select all |
| Ctrl+Shift+F | Search terminal |
| Ctrl+Comma | Open Preferences |
| Ctrl+Shift+Q | Quit Capella |

Terminal input stays inside VTE; the application shortcuts use the
Ctrl+Shift combinations above so they do not clash with shell control keys.

## Terminal color themes

Preferences offers these themes, in alphabetical order after `System`:

- Cai
- Catppuccin Frappe
- Catppuccin Macchiato
- Catppuccin Mocha
- Cobalt 2
- Cobalt Neon
- Dark Pastel
- Elio
- Horizon
- IBM 5153 CGA
- Morada
- RXVT
- Xterm

`System` is the default and leaves VTE's own foreground, background, and
palette in place, preserving Capella's original look. Choosing any other theme
applies its 16 ANSI colors plus foreground and background immediately to every
open tab and persists the choice. The palette data is embedded in
`src/themes.rs`; there is no runtime YAML dependency. The exact source
palettes, including the RXVT derivation, are recorded in
[docs/theme-sources.md](docs/theme-sources.md).

## Window theme integration

Capella follows GNOME's GTK theme and light/dark color scheme and includes
bundled libadwaita overlays for the Sweet family and Space-dark. Automatic
matching applies to window chrome; the terminal palette remains controlled by
**Preferences → Terminal color themes**. Selecting a supported theme with the
Quick Theme Switcher extension—or changing `gtk-theme` or `color-scheme`
another way—updates the open window without a restart. There is no per-app
switch to enable.

Themes without a bundled overlay use their own libadwaita CSS when present,
otherwise libadwaita's default colors. Per-user overrides live at
`~/.local/share/themes/<gtk-theme>/libadwaita/{light,dark}.css`.

See [App theme integration](https://github.com/jonathonp3/sirius-os-themes/blob/main/docs/app-theme-integration.md)
for the switch flow, bundled variants, and resolution order.

## Command line

With no arguments, Capella opens `$SHELL` in the first tab. To run a specific
command instead, put it after `--`:

```bash
capella -- htop
capella -- bash -lc 'echo hello; exec "$SHELL"'
```

Everything after `--` is passed to VTE as the command and its arguments,
unchanged. `-e` is accepted as a legacy alias for `--`. A bare command
(`capella htop`) also works. `capella --version` prints the version and
`capella --help` prints usage. `capella --mcp` runs the stdio MCP bridge
instead of opening a window. Unknown options before the command are rejected
with exit status 2 and a usage message.

The desktop entry declares `X-TerminalArgExec=--` (and the legacy
`X-ExecArg=--`), so `xdg-terminal-exec` invokes Capella with the requested
command after `--`. When a command exits, its tab closes; this also closes the
window when it was the last tab. Command invocations use a separate application
instance, so a command still runs when another Capella window is already open;
it opens in the first tab of a new window.

## Agent support

Capella can expose its live terminal windows to agents over a per-instance local
Unix socket and through a stdio MCP server:

```bash
capella --mcp
```

The MCP process lists tools even when Capella is closed, but tool calls need at
least one running Capella window. The bridge never launches Capella. Agents can
list terminals, read scrollback and selections, inspect working directories,
focus tabs, open a new shell tab, and feed literal terminal input. `send_input`
is the write primitive: with `submit` true, or when the text itself contains
newlines, it can execute commands, so agents should use it deliberately. The
first release does not expose a close-terminal tool, reset, preference changes,
or arbitrary process management. Normal terminal input can still type Ctrl-C,
Ctrl-D, or `exit`, which may end a foreground program or shell.

### Windows and sockets

Normal launches are single-instance, preserving Capella's existing behavior: a
second normal launch activates the existing window instead of starting another
process. Command invocations (`capella -- COMMAND`) are deliberately
non-unique so a command still runs while another window is open, and each such
invocation is its own process and window. Several Capella windows can therefore
be active at once.

Each process listens on:

```text
$XDG_RUNTIME_DIR/sirius-capella-<pid>.sock
```

created with mode `0600`. On startup and whenever a window becomes active,
Capella records its pid in `$XDG_RUNTIME_DIR/sirius-capella.active`. On shutdown
it removes its socket and removes the active file only if the file still names
its own pid.

The MCP bridge chooses a socket in this order:

1. `SIRIUS_AGENT_SOCKET`, if set. Use the same value for the Capella instance
   and MCP process to target one specific window.
2. The pid in `sirius-capella.active`, resolved to that instance's socket.
3. Otherwise the single `sirius-capella-*.sock` in the runtime directory.
4. Otherwise it reports that no window is running, or that multiple windows are
   running and the target is ambiguous.

Focus the target window so it updates the active file, or set
`SIRIUS_AGENT_SOCKET`. The bridge retries socket resolution and connection for
about two seconds so a freshly started window has time to accept calls. Unix
socket paths have a limit of roughly 108 bytes; a normal `/run/user/<uid>`
runtime directory is well within it, but if `XDG_RUNTIME_DIR` is unusually long
use a short `SIRIUS_AGENT_SOCKET` path for both the app and the bridge. The
bridge uses the classic MCP handshake and answers the newer `server/discover`
probe with JSON-RPC error `-32601`, so hosts such as DeepSeek Harness fall back
cleanly. Unknown tool names return `-32602`.

The MCP server name is `capella`; tools therefore appear as
`mcp__capella__<tool>` in hosts that use that convention. Configure it as a
stdio MCP server using the Capella executable and the `--mcp` argument. For an
AppImage installation, the same command is:

```bash
/path/to/Capella-<version>.AppImage --mcp
```

### Tools

| Tool | Purpose |
| --- | --- |
| `list_terminals` | List tabs with stable ids, current index, title, working directory, active state, and tab count. |
| `get_cwd` | Return a terminal's working directory, defaulting to the active tab. |
| `read_terminal` | Read VTE scrollback (the last 200 lines by default, or a 1-based line range), with a 64 KiB output cap. |
| `get_selection` | Return the selected text in a terminal without changing the selection. |
| `send_input` | Feed literal text to a terminal; an optional `submit` flag sends Enter. |
| `activate_terminal` | Focus a tab and raise its Capella window. |
| `new_terminal` | Open a new shell tab, optionally in an existing directory. |

Tab ids are assigned when a tab is created and stay stable for the lifetime of
the Capella process; closing other tabs never renumbers them. Tool results are
MCP text content containing JSON, and failures set `isError` to `true` with a
readable message. See [docs/AGENT.md](docs/AGENT.md) for line-range and
truncation semantics, the input contract, multi-window selection, and the
direct socket protocol.

## Requirements

- GTK4 4.14 or newer with libadwaita 1.4 or newer
- VTE 0.76 or newer (`libvte-2.91-gtk4`)

The RPM carries the runtime library dependency; Fedora and Sirius OS provide
the GTK4, libadwaita, and VTE stacks.

## Build

Fedora:

```bash
sudo dnf install gtk4-devel libadwaita-devel vte291-gtk4-devel \
  pkgconf-pkg-config rust cargo
```

Ubuntu:

```bash
sudo apt-get install libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev \
  pkg-config build-essential
```

Run from source:

```bash
cargo run
```

Checks:

```bash
cargo test --locked
cargo build --locked
```

## Install

The RPM package is named `sirius-os-terminal`; the executable remains
`capella`. The COPR workflow builds an SRPM from this repository and submits it
to the `jonathonp3/sirius-os` COPR project.

Enable the COPR repository and install with:

```bash
sudo dnf copr enable jonathonp3/sirius-os
sudo dnf install sirius-os-terminal
```

On immutable Sirius OS images, layer the package instead:

```bash
sudo rpm-ostree install sirius-os-terminal
```

### Build the source RPM

`packaging/sirius-os-terminal.spec` is the canonical spec and
`scripts/build-srpm.sh` builds an offline-buildable SRPM with a vendored Cargo
tree:

```bash
sudo dnf install rpm-build rpmdevtools cargo
./scripts/build-srpm.sh
```

The SRPM is written to `dist/`. The script reads the version from
`Cargo.toml`, so bump `Cargo.toml`, `Cargo.lock`, and the AppStream metadata
together.

## Preferences

Preferences are stored in `$XDG_CONFIG_HOME/sirius-os/capella.json`, or
`~/.config/sirius-os/capella.json` when `XDG_CONFIG_HOME` is unset. Changes
apply immediately to every open terminal tab. Older configuration files without
a `theme` key load with `System`; an unknown theme name also falls back to
`System`.

Each tab's working directory, the tab order, and the selected tab are saved
when the normal window closes and restored on the next normal launch. Command
launches after `--` keep their own single tab and do not overwrite the saved
session.

## Tests

```bash
cargo test --locked
```

The test suite covers settings defaults, invalid config handling, font-size
clamping, settings round-trips, tab-session round-trips, theme-name coverage,
embedded palette parsing, known palette values, theme fallback behavior, and
command-line parsing. Agent tests cover tab-id allocation and resolution,
terminal input payloads, scrollback line windows and UTF-8 clipping, MCP
initialize/probe/tools-list behavior, and socket and active-pid resolution.
Terminal, tab, menu, and Preferences behavior require a graphical session and
are not covered by these headless unit tests.

## Project status

Version **0.2.4** adds live agent support with per-window sockets and an MCP stdio server.
GitHub Actions runs the test workflow and builds/submits the source RPM
through the COPR workflow.

App ID: `org.siriusos.Capella`  
Desktop name: **Capella**  
Generic name: **Terminal**  
License: MIT
