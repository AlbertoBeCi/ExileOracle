//! Application color themes for RunePOE2 (GUI dashboard, charts, and Ctrl+D Price Check overlay).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    Obsidian = 0,
    Sakura = 1,
}

impl ThemeId {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "sakura" | "sakura_kawaii" | "kawaii" => Self::Sakura,
            _ => Self::Obsidian,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Obsidian => "obsidian",
            Self::Sakura => "sakura",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidiana",
            Self::Sakura => "Sakura Kawaii",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg: (u8, u8, u8),
    pub sidebar: (u8, u8, u8),
    pub card: (u8, u8, u8),
    pub row_alt: (u8, u8, u8),
    pub row_hov: (u8, u8, u8),
    pub input: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub border_subtle: (u8, u8, u8),
    pub gold: (u8, u8, u8),
    pub gold_bright: (u8, u8, u8),
    pub gold_fill: (u8, u8, u8),
    pub cyan: (u8, u8, u8),
    pub cyan_bright: (u8, u8, u8),
    pub cyan_fill: (u8, u8, u8),
    pub jade: (u8, u8, u8),
    pub jade_bright: (u8, u8, u8),
    pub jade_fill: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub text_soft: (u8, u8, u8),
    pub text_muted: (u8, u8, u8),
    pub text_faint: (u8, u8, u8),
    pub green: (u8, u8, u8),
    pub red: (u8, u8, u8),
}

pub const PALETTE_OBSIDIAN: ThemePalette = ThemePalette {
    bg: (13, 13, 12),
    sidebar: (19, 18, 16),
    card: (22, 21, 19),
    row_alt: (27, 25, 22),
    row_hov: (34, 31, 26),
    input: (15, 14, 13),
    border: (54, 48, 39),
    border_subtle: (38, 35, 30),
    gold: (212, 174, 96),
    gold_bright: (246, 222, 152),
    gold_fill: (44, 37, 22),
    cyan: (90, 196, 228),
    cyan_bright: (160, 232, 252),
    cyan_fill: (18, 42, 52),
    jade: (112, 198, 144),
    jade_bright: (166, 230, 190),
    jade_fill: (20, 44, 31),
    text: (232, 228, 218),
    text_soft: (188, 182, 170),
    text_muted: (142, 136, 126),
    text_faint: (104, 100, 92),
    green: (116, 206, 142),
    red: (228, 108, 104),
};

/// Sakura Kawaii Dark: deep obsidian-plum black + vibrant sakura pink + dreamy lilac.
pub const PALETTE_SAKURA: ThemePalette = ThemePalette {
    bg: (14, 10, 18),
    sidebar: (21, 15, 28),
    card: (26, 19, 35),
    row_alt: (34, 24, 46),
    row_hov: (46, 31, 62),
    input: (18, 13, 24),
    border: (92, 56, 114),
    border_subtle: (56, 36, 72),
    gold: (244, 114, 182),        // Sakura pink (#F472B6)
    gold_bright: (251, 207, 232), // Blossom pink (#FBCFE8)
    gold_fill: (66, 24, 52),
    cyan: (192, 132, 252),        // Dreamy lilac (#C084FC)
    cyan_bright: (233, 213, 255), // Soft lavender (#E9D5FF)
    cyan_fill: (48, 26, 74),
    jade: (232, 121, 249),        // Orchid pink-lilac (#E879F9)
    jade_bright: (245, 208, 254), // Pastel orchid (#F5D0FE)
    jade_fill: (56, 22, 66),
    text: (253, 242, 248),        // Crisp blush white (#FDF2F8)
    text_soft: (233, 213, 255),
    text_muted: (186, 152, 214),
    text_faint: (130, 98, 156),
    green: (134, 239, 172),       // Pastel mint (#86EFAC)
    red: (251, 113, 133),         // Coral rose (#FB7185)
};

pub const FONT_FAMILIES: [&str; 4] = ["Segoe UI", "Bahnschrift", "Consolas", "Georgia"];

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(0);
static ACTIVE_FONT_IDX: AtomicU8 = AtomicU8::new(0);
static ACTIVE_FONT_BOLD: AtomicBool = AtomicBool::new(false);
static ACTIVE_FONT_DELTA: AtomicI32 = AtomicI32::new(0); // -2..=+4 px

pub fn set_active_theme(id: ThemeId) {
    ACTIVE_THEME.store(id as u8, Ordering::Relaxed);
}

pub fn set_active_theme_by_name(name: &str) {
    set_active_theme(ThemeId::from_name(name));
}

pub fn set_font_settings(family: &str, bold: bool, size_delta: i32) {
    let idx = FONT_FAMILIES
        .iter()
        .position(|f| f.eq_ignore_ascii_case(family.trim()))
        .unwrap_or(0) as u8;
    ACTIVE_FONT_IDX.store(idx, Ordering::Relaxed);
    ACTIVE_FONT_BOLD.store(bold, Ordering::Relaxed);
    ACTIVE_FONT_DELTA.store(size_delta.clamp(-2, 4), Ordering::Relaxed);
}

pub fn active_font_family() -> &'static str {
    let idx = ACTIVE_FONT_IDX.load(Ordering::Relaxed) as usize;
    FONT_FAMILIES.get(idx).copied().unwrap_or("Segoe UI")
}

pub fn active_font_bold() -> bool {
    ACTIVE_FONT_BOLD.load(Ordering::Relaxed)
}

pub fn active_font_delta() -> i32 {
    ACTIVE_FONT_DELTA.load(Ordering::Relaxed).clamp(-2, 4)
}

/// Scales a Win32 font height (positive or negative) by the user's size delta.
pub fn scale_font_height(base: i32) -> i32 {
    let d = active_font_delta();
    if base < 0 {
        (base - d).min(-8)
    } else {
        (base + d).max(8)
    }
}

/// Applies the user's global bold toggle to a Win32 font weight (400..=700).
pub fn apply_font_weight(base_weight: i32) -> i32 {
    if active_font_bold() {
        (base_weight + 200).min(700)
    } else {
        base_weight
    }
}

pub fn active_theme_id() -> ThemeId {
    match ACTIVE_THEME.load(Ordering::Relaxed) {
        1 => ThemeId::Sakura,
        _ => ThemeId::Obsidian,
    }
}

pub fn palette() -> ThemePalette {
    match active_theme_id() {
        ThemeId::Obsidian => PALETTE_OBSIDIAN,
        ThemeId::Sakura => PALETTE_SAKURA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_roundtrip_and_palettes() {
        assert_eq!(ThemeId::from_name("sakura"), ThemeId::Sakura);
        assert_eq!(ThemeId::from_name("SAKURA_KAWAII"), ThemeId::Sakura);
        assert_eq!(ThemeId::from_name("obsidian"), ThemeId::Obsidian);
        assert_eq!(ThemeId::from_name("unknown"), ThemeId::Obsidian);
        assert_eq!(ThemeId::Sakura.as_str(), "sakura");
        assert_eq!(ThemeId::Obsidian.as_str(), "obsidian");
        // Verify Sakura has pink/lilac accents and dark background
        assert!(PALETTE_SAKURA.bg.0 < 25 && PALETTE_SAKURA.bg.2 < 25);
        assert!(PALETTE_SAKURA.gold.0 > 220 && PALETTE_SAKURA.gold.2 > 150);
        assert!(PALETTE_SAKURA.cyan.2 > 220);
    }
}
