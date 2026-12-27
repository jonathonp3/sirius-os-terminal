# Sirius OS Terminal — Capella

**Capella** is the native terminal emulator for Sirius OS. It is a Rust GTK4
application built with libadwaita and VTE, matching the native stack used by
Altair, Vega, Sagitta, and the other Sirius OS apps.

Capella is the brightest star in Auriga. The name keeps the terminal in the
same astronomical family while staying distinct from the existing Orion app
names.

**Download:** [Capella 0.1.0 AppImage](https://github.com/jonathonp3/sirius-os-terminal/releases/download/latest/Capella-0.1.0.AppImage) · [Latest release](https://github.com/jonathonp3/sirius-os-terminal/releases/tag/latest)

## Screenshot

![Capella main window](screenshots/capella.png)

## Status

The initial release provides:

- A native GTK4/libadwaita window
- GNOME-style tabs with independent real shell sessions
- A shell selected from `$SHELL`, opened in `$HOME`
- New Tab and Close Tab actions with tab-bar close controls
- Copy, Paste, Select All, Reset, and Clear Scrollback actions
- A native main menu with keyboard shortcuts
- Persistent Preferences for font size, cursor blinking, and the audible bell
- A native About window
- AppImage packaging and a GitHub release workflow through Gearlever

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+Shift+T | New tab |
| Ctrl+Shift+W | Close tab |
| Ctrl+Shift+C | Copy selection |
| Ctrl+Shift+V | Paste |
| Ctrl+Shift+A | Select all |
| Ctrl+Comma | Open Preferences |
| Ctrl+Shift+Q | Quit Capella |

Terminal input stays inside VTE; the application shortcuts use the
Ctrl+Shift combinations above so they do not clash with shell control keys.

## Requirements

- GTK4 4.14 or newer with libadwaita 1.4 or newer
- The host `libvte-2.91-gtk4` runtime (VTE 0.65 or newer)

The AppImage uses the host GTK4, libadwaita, and VTE libraries. It does not
bundle a separate VTE build because the terminal library follows the host
graphics and text stack. Fedora Silverblue provides the VTE runtime; verify it
with:

```bash
ldconfig -p | grep libvte-2.91-gtk4
```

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

Gearlever is the supported way to install and update Capella. See
[docs/gearlever-releases.md](docs/gearlever-releases.md) for the release
contract and update procedure.

For manual testing, download the latest AppImage from:

https://github.com/jonathonp3/sirius-os-terminal/releases/tag/latest

Verify the checksum, make it executable, and run it:

```bash
sha256sum -c Capella-0.1.0.AppImage.sha256
chmod +x Capella-0.1.0.AppImage
./Capella-0.1.0.AppImage
```

The AppImage does not replace Gearlever's managed copy; install and update
through Gearlever for normal use.

## Preferences

Preferences are stored in `$XDG_CONFIG_HOME/sirius-os/capella.json`, or
`~/.config/sirius-os/capella.json` when `XDG_CONFIG_HOME` is unset. Changes
apply immediately to every open terminal tab.

## Tests

```bash
cargo test --locked
```

The test suite covers settings defaults, invalid config handling, font-size
clamping, and settings round-trips. Terminal, tab, menu, and preferences
behavior is smoke-tested against a real VTE shell.

## Project status

Version **0.1.0** is the initial packaged release. GitHub Actions builds and
publishes its AppImage.

App ID: `org.siriusos.Capella`  
Desktop name: **Capella**  
Generic name: **Terminal**  
License: MIT
