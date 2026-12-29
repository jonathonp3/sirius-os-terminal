# Terminal theme sources

Capella embeds every palette directly in `src/themes.rs` as `#rrggbb` strings.
Nothing is read from YAML or another palette file at runtime. This document
records where each palette came from.

## Theme names

The requested GNOME Terminal-style spellings map to the canonical names used by
Capella:

| Requested spelling | Capella theme |
| --- | --- |
| cali | Cai |
| catppiccin fra | Catppuccin Frappe |
| catppiccin Ma | Catppuccin Macchiato |
| catppiccin Mo | Catppuccin Mocha |
| Cobolt 2 | Cobalt 2 |
| Cobalt neon | Cobalt Neon |
| Dark pastel | Dark Pastel |
| elio | Elio |
| Horizon | Horizon |
| llbm | IBM 5153 CGA |
| Morada | Morada |
| RXVT | RXVT |
| Xerm | Xterm |

`System` is an additional, default choice and is not a palette in
`src/themes.rs`.

The Grass theme was removed from Capella on 2026-12-29.

## Named themes

Except for RXVT, the palettes come from the
[Gogh theme collection](https://github.com/Gogh-Co/Gogh) at commit
`b612b319f7effbc08aac3a3edfac2d136375f7e9` (2026-12-25). The source YAML files
use `color_01` through `color_16`, which map to ANSI palette indices 0 through
15 in that order, plus `background`, `foreground`, and `cursor`.

| Capella theme | Gogh source file |
| --- | --- |
| Cai | `themes/Cai.yml` |
| Catppuccin Frappe | `themes/Catppuccin Frappe.yml` |
| Catppuccin Macchiato | `themes/Catppuccin Macchiato.yml` |
| Catppuccin Mocha | `themes/Catppuccin Mocha.yml` |
| Cobalt 2 | `themes/Cobalt2.yml` |
| Cobalt Neon | `themes/Cobalt Neon.yml` |
| Dark Pastel | `themes/Dark Pastel.yml` |
| Elio | `themes/Elio.yml` |
| Horizon | `themes/Horizon.yml` |
| IBM 5153 CGA | `themes/IBM 5153 CGA.yml` |
| Morada | `themes/Morada.yml` |
| Xterm | `themes/Xterm.yml` |

Gogh's `cursor` value is used as Capella's cursor background color. Gogh does
not provide a separate cursor text color, so `cursor_foreground` is `None` and
VTE's default reversed-text cursor behavior is kept.

## RXVT

RXVT is the legacy built-in Rxvt palette from GNOME Terminal. The values were
taken verbatim from the `RXVT palette` table (`TERMINAL_PALETTE_RXVT`) in
GNOME Terminal's
[`src/terminal-profile-editor.cc`](https://github.com/GNOME/gnome-terminal/blob/18605d5d69940fc6bf46e563bf193efadd4f7f41/src/terminal-profile-editor.cc)
at commit `18605d5d69940fc6bf46e563bf193efadd4f7f41` (2026-11-30):

```text
#000000 #CD0000 #00CD00 #CDCD00 #0000CD #CD00CD #00CDCD #FAEBD7
#404040 #FF0000 #00FF00 #FFFF00 #0000FF #FF00FF #00FFFF #FFFFFF
```

GNOME Terminal keeps this palette separate from its color schemes. Capella
pairs it with the terminal's white-on-black defaults (`foreground #FFFFFF`,
`background #000000`). GNOME Terminal does not define a cursor color for this
palette, so Capella applies no cursor override and lets VTE choose its default
cursor.

## System and reset behavior

`System` is the default theme. It applies no palette, which preserves VTE's own
foreground, background, and 16-color palette. When switching from a named theme
back to `System`, Capella calls VTE with no foreground, background, or palette
(`set_colors(None, None, &[])`) and clears the cursor overrides, returning the
terminal to those same VTE defaults.
