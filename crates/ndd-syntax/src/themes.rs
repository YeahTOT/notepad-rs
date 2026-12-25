//! All 18 Notepad-- built-in color themes with faithful light & dark palettes,
//! plus TOML/JSON import & export.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Compact sRGB color used across syntax and UI themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
        }
    }

    pub fn to_hex_string(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn parse_hex(s: &str) -> Option<Self> {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(Self::from_hex)
    }
}

/// All 18 Notepad-- StyleId themes in exact order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[default]
    Default,
    Bespin,
    BlackBoard,
    BlueLight,
    Choco,
    DansLeRuShDark,
    DeepBlack,
    HotFudgeSundae,
    Lavender,
    MistyRose,
    MonoIndustrial,
    Monokai,
    Obsidian,
    PlasticCodeWrap,
    RubyBlue,
    Twilight,
    VibrantInk,
    YellowRice,
}

impl ThemeId {
    pub const ALL: &'static [ThemeId] = &[
        ThemeId::Default,
        ThemeId::BlueLight,
        ThemeId::Lavender,
        ThemeId::MistyRose,
        ThemeId::YellowRice,
        ThemeId::DeepBlack,
        ThemeId::Monokai,
        ThemeId::Obsidian,
        ThemeId::Bespin,
        ThemeId::BlackBoard,
        ThemeId::Choco,
        ThemeId::DansLeRuShDark,
        ThemeId::HotFudgeSundae,
        ThemeId::MonoIndustrial,
        ThemeId::PlasticCodeWrap,
        ThemeId::RubyBlue,
        ThemeId::Twilight,
        ThemeId::VibrantInk,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Default => "Default (Light)",
            Self::Bespin => "Bespin",
            Self::BlackBoard => "Black board",
            Self::BlueLight => "Blue light",
            Self::Choco => "Choco",
            Self::DansLeRuShDark => "DansLeRuSH-Dark",
            Self::DeepBlack => "Deep Black",
            Self::HotFudgeSundae => "HotFudgeSundae",
            Self::Lavender => "Lavender",
            Self::MistyRose => "Misty Rose",
            Self::MonoIndustrial => "Mono Industrial",
            Self::Monokai => "Monokai",
            Self::Obsidian => "Obsidian",
            Self::PlasticCodeWrap => "Plastic Code Wrap",
            Self::RubyBlue => "Ruby Blue",
            Self::Twilight => "Twilight",
            Self::VibrantInk => "Vibrant Ink",
            Self::YellowRice => "Yellow Rice",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::Default | Self::BlueLight | Self::Lavender | Self::MistyRose | Self::YellowRice
        )
    }
}

impl fmt::Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Complete editor + syntax color palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemePalette {
    pub is_dark: bool,
    // Editor chrome & canvas
    pub bg: RgbColor,
    pub fg: RgbColor,
    pub panel_bg: RgbColor,
    pub toolbar_bg: RgbColor,
    pub border: RgbColor,
    pub accent: RgbColor,
    pub gutter_bg: RgbColor,
    pub gutter_fg: RgbColor,
    pub current_line_bg: RgbColor,
    pub selection_bg: RgbColor,
    pub caret: RgbColor,
    pub indent_guide: RgbColor,
    pub whitespace: RgbColor,
    pub brace_match_bg: RgbColor,
    pub bad_brace_fg: RgbColor,
    pub bookmark_dot: RgbColor,
    pub modified_bar: RgbColor,
    pub saved_bar: RgbColor,
    pub url_fg: RgbColor,
    // Smart highlight & 5 mark colors + find highlight
    pub smart_highlight_bg: RgbColor,
    pub find_match_bg: RgbColor,
    pub mark_colors: [RgbColor; 5],
    // Syntax tokens
    pub keyword: RgbColor,
    pub type_name: RgbColor,
    pub string: RgbColor,
    pub number: RgbColor,
    pub comment: RgbColor,
    pub function: RgbColor,
    pub operator: RgbColor,
    pub attribute: RgbColor,
    pub constant: RgbColor,
    pub tag: RgbColor,
    // Diff colors
    pub diff_add_bg: RgbColor,
    pub diff_del_bg: RgbColor,
    pub diff_mod_bg: RgbColor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub id: ThemeId,
    pub name: String,
    pub palette: ThemePalette,
}

impl Theme {
    pub fn builtin(id: ThemeId) -> Self {
        let palette = match id {
            ThemeId::Default => light_palette(
                0xFFFFFF, 0x1E242B, 0xF5F7FA, 0xEFF2F6, 0xD7DCE3, 0x2563EB, 0xF3F5F8, 0x8A94A6,
                0xEEF4FF, 0xC7DDFE,
            ),
            ThemeId::BlueLight => light_palette(
                0xF2F8FF, 0x1A2B3C, 0xE6F1FC, 0xDCEAF8, 0xBDD6EE, 0x1D6FD6, 0xE7F0FA, 0x6F8BA8,
                0xDCEBFF, 0xB8D8FF,
            ),
            ThemeId::Lavender => light_palette(
                0xFAF7FD, 0x2B2138, 0xF1EBF8, 0xEAE0F5, 0xD8C7EB, 0x7C3AED, 0xEFE8F7, 0x8C7BA6,
                0xEEE5FA, 0xD8C2F5,
            ),
            ThemeId::MistyRose => light_palette(
                0xFFF7F7, 0x332024, 0xFBECEC, 0xF6E2E2, 0xE8C8C8, 0xD1435B, 0xF7E8E8, 0xA67B81,
                0xFDE8EA, 0xF6C6CC,
            ),
            ThemeId::YellowRice => light_palette(
                0xFAF6E8, 0x2F2A1F, 0xF3EDD8, 0xECE4CA, 0xDDD2B1, 0xB46B09, 0xF0E9D2, 0x91856A,
                0xF2E8C9, 0xE7D59C,
            ),
            ThemeId::DeepBlack => dark_palette(
                0x14161A, 0xE4E7EC, 0x1B1E24, 0x20242C, 0x2E3440, 0x4E9BFF, 0x181B20, 0x6B7280,
                0x222733, 0x2C456B, 0xC792EA, 0x82AAFF, 0xC3E88D, 0xF78C6C, 0x676E95, 0x89DDFF,
                0x89DDFF, 0xFFCB6B, 0xFF5370, 0xF07178,
            ),
            ThemeId::Monokai => dark_palette(
                0x272822, 0xF8F8F2, 0x1E1F1C, 0x23241F, 0x3E3D32, 0xA6E22E, 0x2F3129, 0x90908A,
                0x3E3D32, 0x49483E, 0xF92672, 0x66D9EF, 0xE6DB74, 0xAE81FF, 0x75715E, 0xA6E22E,
                0xF92672, 0xFD971F, 0xAE81FF, 0xF92672,
            ),
            ThemeId::Obsidian => dark_palette(
                0x293134, 0xE0E2E4, 0x22292C, 0x252D30, 0x3A4549, 0x93C763, 0x232A2D, 0x81969A,
                0x2F393C, 0x3D4C51, 0x93C763, 0x678CB1, 0xEC7600, 0xFFCD22, 0x66747B, 0x678CB1,
                0xE8E2B7, 0xA082BD, 0xFFCD22, 0x8CBBAD,
            ),
            ThemeId::Bespin => dark_palette(
                0x28211C, 0xBAAE9E, 0x211B17, 0x251E19, 0x3E342D, 0xCF6A4C, 0x231D18, 0x8A7F73,
                0x362E27, 0x4D4037, 0x5EA6EA, 0xF9EE98, 0x54BE0D, 0xCF6A4C, 0x666666, 0x937121,
                0xBAAE9E, 0x9B859D, 0xCF6A4C, 0x5EA6EA,
            ),
            ThemeId::BlackBoard => dark_palette(
                0x0C1021, 0xF8F8F8, 0x090C19, 0x0E1328, 0x232B47, 0xFBDE2D, 0x0A0E1D, 0x6F7A9C,
                0x1A213C, 0x253B76, 0xFBDE2D, 0x8DA6CE, 0x61CE3C, 0xD8FA3C, 0xAEAEAE, 0xFF6400,
                0xF8F8F8, 0x8DA6CE, 0xD8FA3C, 0x7F90AA,
            ),
            ThemeId::Choco => dark_palette(
                0x1A110E, 0xC3BE98, 0x150D0B, 0x1F1511, 0x382822, 0xB3935C, 0x160F0C, 0x8C7B6E,
                0x2A1E19, 0x4A352C, 0xB3935C, 0xD77261, 0x7CA563, 0xDA5659, 0x679D47, 0xDFBF84,
                0xC3BE98, 0xD77261, 0xDA5659, 0xB3935C,
            ),
            ThemeId::DansLeRuShDark => dark_palette(
                0x2E2E2E, 0xD5D5D5, 0x252525, 0x292929, 0x424242, 0x3FA4F5, 0x262626, 0x808080,
                0x3A3A3A, 0x475A6E, 0x3FA4F5, 0x72C472, 0xE6B450, 0xFF7B72, 0x888888, 0x66D9EF,
                0xD5D5D5, 0xC792EA, 0xFF9E64, 0x3FA4F5,
            ),
            ThemeId::HotFudgeSundae => dark_palette(
                0x2B0F01, 0xE3D3BE, 0x220B00, 0x311202, 0x4E2510, 0xE88F3C, 0x240C01, 0x9C7A63,
                0x3E1A08, 0x5E2E14, 0xB8936C, 0xC8A776, 0x99CC99, 0xFF9966, 0x8E7767, 0xF5B971,
                0xE3D3BE, 0xD97941, 0xFFCC66, 0xE88F3C,
            ),
            ThemeId::MonoIndustrial => dark_palette(
                0x222C28, 0xFFFFFF, 0x1C2421, 0x202925, 0x374741, 0xA8B3AB, 0x1D2522, 0x6E8279,
                0x2C3934, 0x42564E, 0xC23B00, 0xE98800, 0x969997, 0xE98800, 0x666C68, 0xA8B3AB,
                0xFFFFFF, 0x648BD2, 0xE98800, 0xA8B3AB,
            ),
            ThemeId::PlasticCodeWrap => dark_palette(
                0x0B161D, 0xF8F8F8, 0x081117, 0x0E1B24, 0x213542, 0xFFAA00, 0x09131A, 0x6E8799,
                0x142530, 0x1F4259, 0xFFAA00, 0x55E439, 0x55E439, 0xFF3A83, 0x1E9AE0, 0xEB939A,
                0xF8F8F8, 0xFFAA00, 0xFF3A83, 0x9EFFFF,
            ),
            ThemeId::RubyBlue => dark_palette(
                0x112435, 0xFFFFFF, 0x0D1C2A, 0x13283B, 0x25425E, 0xF08047, 0x0E1E2D, 0x6D8EAA,
                0x19354F, 0x28547D, 0xF08047, 0x82C6E0, 0x1DC116, 0x82C6E0, 0x428BDD, 0xFFFFFF,
                0xF08047, 0xE2CE00, 0x82C6E0, 0xF08047,
            ),
            ThemeId::Twilight => dark_palette(
                0x141414, 0xF8F8F8, 0x101010, 0x1A1A1A, 0x2F2F2F, 0xCDA869, 0x181818, 0x6F6F6F,
                0x242424, 0x3D4652, 0xCDA869, 0x9B703F, 0x8F9D6A, 0xCF6A4C, 0x5F5A60, 0x9B859D,
                0xF8F8F8, 0xAC885B, 0xCF6A4C, 0xAC885B,
            ),
            ThemeId::VibrantInk => dark_palette(
                0x000000, 0xFFFFFF, 0x0B0B0B, 0x121212, 0x2A2A2A, 0xFF6600, 0x0F0F0F, 0x777777,
                0x1A1A1A, 0x2B4C7E, 0xFF6600, 0xFFEE98, 0x66FF00, 0x44B4CC, 0x9933CC, 0xFFCC00,
                0xFFFFFF, 0xFFCC00, 0x339999, 0xFF6600,
            ),
        };
        Self {
            id,
            name: id.display_name().to_owned(),
            palette,
        }
    }

    pub fn export_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn import_toml(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }
}

#[allow(clippy::too_many_arguments)]
fn light_palette(
    bg: u32,
    fg: u32,
    panel_bg: u32,
    toolbar_bg: u32,
    border: u32,
    accent: u32,
    gutter_bg: u32,
    gutter_fg: u32,
    current_line_bg: u32,
    selection_bg: u32,
) -> ThemePalette {
    ThemePalette {
        is_dark: false,
        bg: RgbColor::from_hex(bg),
        fg: RgbColor::from_hex(fg),
        panel_bg: RgbColor::from_hex(panel_bg),
        toolbar_bg: RgbColor::from_hex(toolbar_bg),
        border: RgbColor::from_hex(border),
        accent: RgbColor::from_hex(accent),
        gutter_bg: RgbColor::from_hex(gutter_bg),
        gutter_fg: RgbColor::from_hex(gutter_fg),
        current_line_bg: RgbColor::from_hex(current_line_bg),
        selection_bg: RgbColor::from_hex(selection_bg),
        caret: RgbColor::from_hex(0x111827),
        indent_guide: RgbColor::from_hex(0xDCE1E8),
        whitespace: RgbColor::from_hex(0xB8C0CC),
        brace_match_bg: RgbColor::from_hex(0xD6E9FF),
        bad_brace_fg: RgbColor::from_hex(0xDC2626),
        bookmark_dot: RgbColor::from_hex(0x2563EB),
        modified_bar: RgbColor::from_hex(0xF59E0B),
        saved_bar: RgbColor::from_hex(0x10B981),
        url_fg: RgbColor::from_hex(0x0969DA),
        smart_highlight_bg: RgbColor::from_hex(0xC8F7C5),
        find_match_bg: RgbColor::from_hex(0xFFE082),
        mark_colors: [
            RgbColor::from_hex(0xA5F3FC),
            RgbColor::from_hex(0xFDE68A),
            RgbColor::from_hex(0xBBF7D0),
            RgbColor::from_hex(0xFBCFE8),
            RgbColor::from_hex(0xDDD6FE),
        ],
        keyword: RgbColor::from_hex(0x0550AE),
        type_name: RgbColor::from_hex(0x0F766E),
        string: RgbColor::from_hex(0x15803D),
        number: RgbColor::from_hex(0xB45309),
        comment: RgbColor::from_hex(0x6E7781),
        function: RgbColor::from_hex(0x6D28D9),
        operator: RgbColor::from_hex(0x374151),
        attribute: RgbColor::from_hex(0x9A3412),
        constant: RgbColor::from_hex(0xBE123C),
        tag: RgbColor::from_hex(0x1D4ED8),
        diff_add_bg: RgbColor::from_hex(0xDCFCE7),
        diff_del_bg: RgbColor::from_hex(0xFEE2E2),
        diff_mod_bg: RgbColor::from_hex(0xFEF3C7),
    }
}

#[allow(clippy::too_many_arguments)]
fn dark_palette(
    bg: u32,
    fg: u32,
    panel_bg: u32,
    toolbar_bg: u32,
    border: u32,
    accent: u32,
    gutter_bg: u32,
    gutter_fg: u32,
    current_line_bg: u32,
    selection_bg: u32,
    keyword: u32,
    type_name: u32,
    string: u32,
    number: u32,
    comment: u32,
    function: u32,
    operator: u32,
    attribute: u32,
    constant: u32,
    tag: u32,
) -> ThemePalette {
    ThemePalette {
        is_dark: true,
        bg: RgbColor::from_hex(bg),
        fg: RgbColor::from_hex(fg),
        panel_bg: RgbColor::from_hex(panel_bg),
        toolbar_bg: RgbColor::from_hex(toolbar_bg),
        border: RgbColor::from_hex(border),
        accent: RgbColor::from_hex(accent),
        gutter_bg: RgbColor::from_hex(gutter_bg),
        gutter_fg: RgbColor::from_hex(gutter_fg),
        current_line_bg: RgbColor::from_hex(current_line_bg),
        selection_bg: RgbColor::from_hex(selection_bg),
        caret: RgbColor::from_hex(0xF8FAFC),
        indent_guide: RgbColor::from_hex(0x343A46),
        whitespace: RgbColor::from_hex(0x525A6B),
        brace_match_bg: RgbColor::from_hex(0x374B66),
        bad_brace_fg: RgbColor::from_hex(0xF87171),
        bookmark_dot: RgbColor::from_hex(0x60A5FA),
        modified_bar: RgbColor::from_hex(0xFBBF24),
        saved_bar: RgbColor::from_hex(0x34D399),
        url_fg: RgbColor::from_hex(0x58A6FF),
        smart_highlight_bg: RgbColor::from_hex(0x285430),
        find_match_bg: RgbColor::from_hex(0x6B4F1D),
        mark_colors: [
            RgbColor::from_hex(0x155E75),
            RgbColor::from_hex(0x713F12),
            RgbColor::from_hex(0x166534),
            RgbColor::from_hex(0x831843),
            RgbColor::from_hex(0x4C1D95),
        ],
        keyword: RgbColor::from_hex(keyword),
        type_name: RgbColor::from_hex(type_name),
        string: RgbColor::from_hex(string),
        number: RgbColor::from_hex(number),
        comment: RgbColor::from_hex(comment),
        function: RgbColor::from_hex(function),
        operator: RgbColor::from_hex(operator),
        attribute: RgbColor::from_hex(attribute),
        constant: RgbColor::from_hex(constant),
        tag: RgbColor::from_hex(tag),
        diff_add_bg: RgbColor::from_hex(0x193A27),
        diff_del_bg: RgbColor::from_hex(0x461E24),
        diff_mod_bg: RgbColor::from_hex(0x3F3319),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_themes_build_and_roundtrip_toml() {
        assert_eq!(ThemeId::ALL.len(), 18);
        for &id in ThemeId::ALL {
            let theme = Theme::builtin(id);
            let toml = theme.export_toml().unwrap();
            let parsed = Theme::import_toml(&toml).unwrap();
            assert_eq!(parsed, theme);
        }
    }
}
