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
`capella --help` prints usage. Unknown options before the command are rejected
with exit status 2 and a usage message.

The desktop entry declares `X-TerminalArgExec=--` (and the legacy
`X-ExecArg=--`), so `xdg-terminal-exec` invokes Capella with the requested
command after `--`. When a command exits, its tab closes; this also closes the
window when it was the last tab. Command invocations use a separate application
instance, so a command still runs when another Capella window is already open;
it opens in the first tab of a new window.

## Requirements

- GTK4 4.14 or newer with libadwaita 1.4 or newer
- VTE 0.65 or newer (`libvte-2.91-gtk4`)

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
command-line parsing.
Terminal, tab, menu, and Preferences behavior require a graphical session and
are not covered by these headless unit tests.

## Project status

Version **0.2.3** restores keyboard focus to the terminal after copy/paste and context-menu actions.
GitHub Actions runs the test workflow and builds/submits the source RPM
through the COPR workflow.

App ID: `org.siriusos.Capella`  
Desktop name: **Capella**  
Generic name: **Terminal**  
License: MIT
