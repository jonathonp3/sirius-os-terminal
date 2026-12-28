//! Embedded terminal color themes.
//!
//! Palettes are stored directly as `#rrggbb` strings so Capella does not read
//! YAML or any other palette file at runtime. The display names and source
//! files for every theme are recorded in `docs/theme-sources.md`.
//!
//! `System` is not a palette: it tells Capella to leave VTE's own defaults in
//! place.

use gtk4::gdk::RGBA;

/// Display name for VTE's unmodified default colors.
pub const SYSTEM_THEME_NAME: &str = "System";

/// One selectable terminal color theme as embedded palette data.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Name shown in Preferences and stored in `capella.json`.
    pub name: &'static str,
    pub foreground: &'static str,
    pub background: &'static str,
    /// Cursor text color; `None` keeps VTE's reversed default.
    pub cursor_foreground: Option<&'static str>,
    /// Cursor background color; `None` keeps VTE's default cursor.
    pub cursor_background: Option<&'static str>,
    /// ANSI colors 0-7 followed by 8-15.
    pub palette: [&'static str; 16],
}

/// A theme after its embedded colors have been parsed for VTE.
#[derive(Clone, Debug)]
pub struct ResolvedTheme {
    pub foreground: RGBA,
    pub background: RGBA,
    pub cursor_foreground: Option<RGBA>,
    pub cursor_background: Option<RGBA>,
    pub palette: [RGBA; 16],
}

impl Theme {
    /// Parse this theme's colors. Returns `None` if any embedded value is
    /// malformed, so callers can fall back to VTE's defaults.
    pub fn resolve(&self) -> Option<ResolvedTheme> {
        let palette = self
            .palette
            .iter()
            .map(|value| parse_color(value))
            .collect::<Option<Vec<_>>>()?
            .try_into()
            .ok()?;
        Some(ResolvedTheme {
            foreground: parse_color(self.foreground)?,
            background: parse_color(self.background)?,
            cursor_foreground: match self.cursor_foreground {
                Some(value) => Some(parse_color(value)?),
                None => None,
            },
            cursor_background: match self.cursor_background {
                Some(value) => Some(parse_color(value)?),
                None => None,
            },
            palette,
        })
    }
}

/// All named themes in display order (alphabetical, excluding `System`).
pub const THEMES: [Theme; 14] = [
    // Gogh: themes/Cai.yml
    Theme {
        name: "Cai",
        foreground: "#D9E6F2",
        background: "#09111A",
        cursor_foreground: None,
        cursor_background: Some("#D9E6F2"),
        palette: [
            "#000000", "#CA274D", "#4DCA27", "#CAA427", "#274DCA", "#A427CA", "#27CAA4", "#808080",
            "#808080", "#E98DA3", "#A3E98D", "#E9D48D", "#8DA3E9", "#D48DE9", "#8DE9D4", "#FFFFFF",
        ],
    },
    // Gogh: themes/Catppuccin Frappe.yml
    Theme {
        name: "Catppuccin Frappe",
        foreground: "#C6D0F5",
        background: "#303446",
        cursor_foreground: None,
        cursor_background: Some("#F2D5CF"),
        palette: [
            "#51576D", "#E78284", "#A6D189", "#E5C890", "#8CAAEE", "#F4B8E4", "#81C8BE", "#A5ADCE",
            "#626880", "#E67172", "#8EC772", "#D9BA73", "#7B9EF0", "#F2A4DB", "#5ABFB5", "#B5BFE2",
        ],
    },
    // Gogh: themes/Catppuccin Macchiato.yml
    Theme {
        name: "Catppuccin Macchiato",
        foreground: "#CAD3F5",
        background: "#24273A",
        cursor_foreground: None,
        cursor_background: Some("#F4DBD6"),
        palette: [
            "#494D64", "#ED8796", "#A6DA95", "#EED49F", "#8AADF4", "#F5BDE6", "#8BD5CA", "#A5ADCB",
            "#5B6078", "#EC7486", "#8CCF7F", "#E1C682", "#78A1F6", "#F2A9DD", "#63CBC0", "#B8C0E0",
        ],
    },
    // Gogh: themes/Catppuccin Mocha.yml
    Theme {
        name: "Catppuccin Mocha",
        foreground: "#CDD6F4",
        background: "#1E1E2E",
        cursor_foreground: None,
        cursor_background: Some("#F5E0DC"),
        palette: [
            "#45475A", "#F38BA8", "#A6E3A1", "#F9E2AF", "#89B4FA", "#F5C2E7", "#94E2D5", "#A6ADC8",
            "#585B70", "#F37799", "#89D88B", "#EBD391", "#74A8FC", "#F2AEDE", "#6BD7CA", "#BAC2DE",
        ],
    },
    // Gogh: themes/Cobalt2.yml
    Theme {
        name: "Cobalt 2",
        foreground: "#FFFFFF",
        background: "#132738",
        cursor_foreground: None,
        cursor_background: Some("#F0CC09"),
        palette: [
            "#000000", "#FF0000", "#38DE21", "#FFE50A", "#1460D2", "#FF005D", "#00BBBB", "#BBBBBB",
            "#555555", "#F40E17", "#3BD01D", "#EDC809", "#5555FF", "#FF55FF", "#6AE3FA", "#FFFFFF",
        ],
    },
    // Gogh: themes/Cobalt Neon.yml
    Theme {
        name: "Cobalt Neon",
        foreground: "#8FF586",
        background: "#142838",
        cursor_foreground: None,
        cursor_background: Some("#C4206F"),
        palette: [
            "#142631", "#FF2320", "#3BA5FF", "#E9E75C", "#8FF586", "#781AA0", "#8FF586", "#BA46B2",
            "#FFF688", "#D4312E", "#8FF586", "#E9F06D", "#3C7DD2", "#8230A7", "#6CBC67", "#8FF586",
        ],
    },
    // Gogh: themes/Dark Pastel.yml
    Theme {
        name: "Dark Pastel",
        foreground: "#FFFFFF",
        background: "#000000",
        cursor_foreground: None,
        cursor_background: Some("#BBBBBB"),
        palette: [
            "#000000", "#FF5555", "#55FF55", "#FFFF55", "#5555FF", "#FF55FF", "#55FFFF", "#BBBBBB",
            "#555555", "#FF5555", "#55FF55", "#FFFF55", "#5555FF", "#FF55FF", "#55FFFF", "#FFFFFF",
        ],
    },
    // Gogh: themes/Elio.yml
    Theme {
        name: "Elio",
        foreground: "#F2F2F2",
        background: "#041A3B",
        cursor_foreground: None,
        cursor_background: Some("#F2F2F2"),
        palette: [
            "#303030", "#E1321A", "#6AB017", "#FFC005", "#729FCF", "#EC0048", "#2AA7E7", "#F2F2F2",
            "#5D5D5D", "#FF361E", "#7BC91F", "#FFD00A", "#0071FF", "#FF1D62", "#4BB8FD", "#A020F0",
        ],
    },
    // Gogh: themes/Grass.yml
    Theme {
        name: "Grass",
        foreground: "#FFF0A5",
        background: "#13773D",
        cursor_foreground: None,
        cursor_background: Some("#8C2800"),
        palette: [
            "#000000", "#BB0000", "#00BB00", "#E7B000", "#0000A3", "#950062", "#00BBBB", "#BBBBBB",
            "#555555", "#BB0000", "#00BB00", "#E7B000", "#0000BB", "#FF55FF", "#55FFFF", "#FFFFFF",
        ],
    },
    // Gogh: themes/Horizon.yml
    Theme {
        name: "Horizon",
        foreground: "#D5D8DA",
        background: "#1C1E26",
        cursor_foreground: None,
        cursor_background: Some("#6C6F93"),
        palette: [
            "#000000", "#E95678", "#29D398", "#FAB795", "#26BBD9", "#EE64AC", "#59E1E3", "#E5E5E5",
            "#666666", "#EC6A88", "#3FDAA4", "#FBC3A7", "#3FC4DE", "#F075B5", "#6BE4E6", "#E5E5E5",
        ],
    },
    // Gogh: themes/IBM 5153 CGA.yml
    Theme {
        name: "IBM 5153 CGA",
        foreground: "#CECECE",
        background: "#141414",
        cursor_foreground: None,
        cursor_background: Some("#CECECE"),
        palette: [
            "#141414", "#D03333", "#1BD01B", "#D08C1B", "#1B1BD0", "#D01BD0", "#1BD0D0", "#CECECE",
            "#4E4E4E", "#DC4E4E", "#4EDC4E", "#F3F34E", "#4E4EDC", "#F34EF3", "#4EF3F3", "#FFFFFF",
        ],
    },
    // Gogh: themes/Morada.yml
    Theme {
        name: "Morada",
        foreground: "#FFFFFF",
        background: "#211F46",
        cursor_foreground: None,
        cursor_background: Some("#FFFFFF"),
        palette: [
            "#040404", "#0F49C4", "#48B117", "#E87324", "#BC0116", "#665B93", "#70A699", "#F5DCBE",
            "#4F7CBF", "#1C96C7", "#3BFF6F", "#EFC31C", "#FB605B", "#975B5A", "#1EFF8E", "#F6F5FB",
        ],
    },
    // GNOME Terminal: src/terminal-profile-editor.cc (RXVT palette)
    Theme {
        name: "RXVT",
        foreground: "#FFFFFF",
        background: "#000000",
        cursor_foreground: None,
        cursor_background: None,
        palette: [
            "#000000", "#CD0000", "#00CD00", "#CDCD00", "#0000CD", "#CD00CD", "#00CDCD", "#FAEBD7",
            "#404040", "#FF0000", "#00FF00", "#FFFF00", "#0000FF", "#FF00FF", "#00FFFF", "#FFFFFF",
        ],
    },
    // Gogh: themes/Xterm.yml
    Theme {
        name: "Xterm",
        foreground: "#FFFFFF",
        background: "#000000",
        cursor_foreground: None,
        cursor_background: Some("#FFFFFF"),
        palette: [
            "#000000", "#CD0000", "#00CD00", "#CDCD00", "#0000EE", "#CD00CD", "#00CDCD", "#E5E5E5",
            "#7F7F7F", "#FF0000", "#00FF00", "#FFFF00", "#5C5CFF", "#FF00FF", "#00FFFF", "#FFFFFF",
        ],
    },
];

/// Parse a `#rrggbb` color (or any format `gdk::RGBA::parse` accepts).
pub fn parse_color(value: &str) -> Option<RGBA> {
    RGBA::parse(value).ok()
}

/// Find a named theme by its display name. `System` is not in `THEMES`.
pub fn find(name: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|theme| theme.name == name)
}

/// Return a known theme name, or `System` for missing/unknown values.
pub fn normalize_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed == SYSTEM_THEME_NAME || find(trimmed).is_some() {
        trimmed.to_owned()
    } else {
        SYSTEM_THEME_NAME.to_owned()
    }
}

/// `System` followed by every named theme, for the Preferences chooser.
pub fn names() -> impl Iterator<Item = &'static str> {
    std::iter::once(SYSTEM_THEME_NAME).chain(THEMES.iter().map(|theme| theme.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_THEME_NAMES: [&str; 14] = [
        "Cai",
        "Catppuccin Frappe",
        "Catppuccin Macchiato",
        "Catppuccin Mocha",
        "Cobalt 2",
        "Cobalt Neon",
        "Dark Pastel",
        "Elio",
        "Grass",
        "Horizon",
        "IBM 5153 CGA",
        "Morada",
        "RXVT",
        "Xterm",
    ];

    #[test]
    fn names_cover_every_expected_theme() {
        let theme_names = THEMES.iter().map(|theme| theme.name).collect::<Vec<_>>();
        assert_eq!(theme_names, EXPECTED_THEME_NAMES);
        let chooser = names().collect::<Vec<_>>();
        assert_eq!(chooser.first().copied(), Some(SYSTEM_THEME_NAME));
        assert_eq!(chooser.len(), EXPECTED_THEME_NAMES.len() + 1);
        let mut unique = chooser.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), chooser.len());
        for name in EXPECTED_THEME_NAMES {
            assert!(find(name).is_some(), "missing theme {name}");
        }
        assert!(find(SYSTEM_THEME_NAME).is_none());
    }

    #[test]
    fn every_embedded_palette_parses() {
        for theme in &THEMES {
            assert_eq!(theme.palette.len(), 16, "{}", theme.name);
            for value in theme.palette {
                assert!(parse_color(value).is_some(), "{}: {value}", theme.name);
            }
            assert!(parse_color(theme.foreground).is_some(), "{}", theme.name);
            assert!(parse_color(theme.background).is_some(), "{}", theme.name);
            if let Some(value) = theme.cursor_foreground {
                assert!(parse_color(value).is_some(), "{}", theme.name);
            }
            if let Some(value) = theme.cursor_background {
                assert!(parse_color(value).is_some(), "{}", theme.name);
            }
            assert!(theme.resolve().is_some(), "{}", theme.name);
        }
    }

    #[test]
    fn known_palette_values_are_preserved() {
        let cobalt = find("Cobalt 2").expect("Cobalt 2 theme");
        assert_eq!(cobalt.background, "#132738");
        assert_eq!(cobalt.foreground, "#FFFFFF");
        assert_eq!(cobalt.palette[0], "#000000");
        assert_eq!(cobalt.palette[12], "#5555FF");
        assert_eq!(cobalt.cursor_background, Some("#F0CC09"));

        let frappe = find("Catppuccin Frappe").expect("Catppuccin Frappe theme");
        assert_eq!(frappe.background, "#303446");
        assert_eq!(frappe.foreground, "#C6D0F5");
        assert_eq!(frappe.palette[1], "#E78284");

        let rxvt = find("RXVT").expect("RXVT theme");
        assert_eq!(rxvt.background, "#000000");
        assert_eq!(rxvt.foreground, "#FFFFFF");
        assert_eq!(rxvt.palette[7], "#FAEBD7");
        assert_eq!(rxvt.palette[8], "#404040");
        assert_eq!(rxvt.cursor_background, None);
    }

    #[test]
    fn parse_color_handles_hex_and_rejects_invalid_values() {
        let color = parse_color("#FF8000").expect("valid color");
        assert!((color.red() - 1.0).abs() < f32::EPSILON);
        assert!((color.green() - 128.0 / 255.0).abs() < 0.0001);
        assert!((color.blue() - 0.0).abs() < f32::EPSILON);
        assert!((color.alpha() - 1.0).abs() < f32::EPSILON);

        assert!(parse_color("not-a-color").is_none());
        assert!(parse_color("#12345").is_none());
        assert!(parse_color("").is_none());
    }

    #[test]
    fn unknown_names_and_broken_themes_fall_back() {
        assert_eq!(normalize_name("Not a theme"), SYSTEM_THEME_NAME);
        assert_eq!(normalize_name(""), SYSTEM_THEME_NAME);
        assert_eq!(normalize_name("  cai  "), SYSTEM_THEME_NAME);
        assert_eq!(normalize_name("  Cobalt 2  "), "Cobalt 2");
        assert_eq!(normalize_name(SYSTEM_THEME_NAME), SYSTEM_THEME_NAME);

        let broken = Theme {
            name: "Broken",
            foreground: "#FFFFFF",
            background: "#000000",
            cursor_foreground: None,
            cursor_background: None,
            palette: ["not-a-color"; 16],
        };
        assert!(broken.resolve().is_none());
    }
}
