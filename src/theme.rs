//! Application color themes for RunePOE2 (GUI dashboard, charts, and Ctrl+D Price Check overlay).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    ExileOracle = 0,
    Obsidian = 1,
    Sakura = 2,
    Ember = 3,
    CyberNeon = 4,
    BentoMesh = 5,
}

impl ThemeId {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "obsidian" | "obsidiana" | "clasico" | "classic" => Self::Obsidian,
            "sakura" | "sakura_kawaii" | "kawaii" => Self::Sakura,
            "ember" | "naranja" | "orange" => Self::Ember,
            "cyber" | "cyberneon" | "neon" => Self::CyberNeon,
            "bento" | "bentomesh" | "bento_glass" | "glass" | "mesh" => Self::BentoMesh,
            _ => Self::ExileOracle,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExileOracle => "exileoracle",
            Self::Obsidian => "obsidian",
            Self::Sakura => "sakura",
            Self::Ember => "ember",
            Self::CyberNeon => "cyberneon",
            Self::BentoMesh => "bentomesh",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ExileOracle => "ExileOracle",
            Self::Obsidian => "Obsidiana",
            Self::Sakura => "Sakura Kawaii",
            Self::Ember => "Naranja Oscuro",
            Self::CyberNeon => "Cyber Neón",
            Self::BentoMesh => "Bento Glass",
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

/// ExileOracle Vaal Relic: deep obsidian stone + antique gold + Vaal crimson ruby.
pub const PALETTE_EXILE_ORACLE: ThemePalette = ThemePalette {
    bg: (11, 10, 14),
    sidebar: (16, 14, 19),
    card: (21, 18, 24),
    row_alt: (27, 22, 29),
    row_hov: (38, 28, 35),
    input: (14, 12, 17),
    border: (122, 94, 52),
    border_subtle: (64, 48, 36),
    gold: (214, 170, 86),
    gold_bright: (246, 220, 146),
    gold_fill: (48, 36, 20),
    cyan: (198, 52, 72),          // Vaal crimson ruby
    cyan_bright: (242, 114, 128),  // Soft crimson highlight
    cyan_fill: (58, 20, 28),
    jade: (118, 198, 140),
    jade_bright: (170, 232, 192),
    jade_fill: (20, 44, 31),
    text: (238, 231, 216),
    text_soft: (196, 186, 168),
    text_muted: (148, 138, 124),
    text_faint: (106, 98, 88),
    green: (120, 210, 146),
    red: (232, 92, 96),
};

/// Classic Obsidian flat theme (original RunePOE2 look).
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

/// Naranja Oscuro (Ember): deep carbon black + vibrant ember orange.
pub const PALETTE_EMBER: ThemePalette = ThemePalette {
    bg: (11, 10, 9),
    sidebar: (17, 15, 13),
    card: (22, 19, 16),
    row_alt: (29, 24, 19),
    row_hov: (40, 31, 22),
    input: (14, 12, 11),
    border: (94, 52, 24),
    border_subtle: (54, 34, 19),
    gold: (249, 115, 22),         // Vivid orange (#F97316)
    gold_bright: (253, 186, 116), // Warm amber orange (#FDBA74)
    gold_fill: (60, 30, 12),
    cyan: (251, 146, 60),         // Soft tangerine (#FB923C)
    cyan_bright: (254, 215, 170),
    cyan_fill: (52, 27, 12),
    jade: (234, 88, 12),          // Burnt orange (#EA580C)
    jade_bright: (253, 186, 116),
    jade_fill: (48, 22, 10),
    text: (245, 238, 230),
    text_soft: (212, 195, 180),
    text_muted: (162, 142, 126),
    text_faint: (114, 98, 86),
    green: (132, 216, 140),
    red: (248, 113, 113),
};

/// Cyber Neón: deep midnight black + neon lime + neon pink + neon blue.
pub const PALETTE_CYBER_NEON: ThemePalette = ThemePalette {
    bg: (8, 10, 16),
    sidebar: (12, 15, 24),
    card: (16, 20, 32),
    row_alt: (22, 28, 44),
    row_hov: (30, 38, 60),
    input: (10, 13, 20),
    border: (46, 78, 122),
    border_subtle: (28, 44, 72),
    gold: (163, 230, 53),         // Neon lime (#A3E635)
    gold_bright: (217, 249, 157), // Electric lime (#D9F99D)
    gold_fill: (28, 46, 16),
    cyan: (0, 229, 255),          // Neon blue/cyan (#00E5FF)
    cyan_bright: (165, 243, 252),
    cyan_fill: (12, 42, 58),
    jade: (255, 64, 175),         // Neon pink (#FF40AF)
    jade_bright: (251, 182, 226),
    jade_fill: (58, 16, 46),
    text: (238, 246, 255),
    text_soft: (196, 216, 240),
    text_muted: (134, 162, 198),
    text_faint: (86, 108, 140),
    green: (163, 230, 53),
    red: (255, 64, 175),
};

/// Bento Glass: orange/magenta/purple gradient mesh + glassmorphic cards + neumorphic buttons.
pub const PALETTE_BENTO_MESH: ThemePalette = ThemePalette {
    bg: (16, 10, 26),
    sidebar: (20, 13, 32),
    card: (28, 19, 42),
    row_alt: (36, 24, 52),
    row_hov: (48, 32, 68),
    input: (24, 16, 38),
    border: (168, 85, 247),         // Vibrant purple (#A855F7)
    border_subtle: (92, 54, 130),
    gold: (249, 115, 22),           // Vivid orange (#F97316)
    gold_bright: (253, 186, 116),   // Soft warm apricot (#FDBA74)
    gold_fill: (62, 28, 24),
    cyan: (236, 72, 153),           // Vibrant magenta (#EC4899)
    cyan_bright: (249, 168, 212),   // Soft rose magenta (#F9A8D4)
    cyan_fill: (62, 22, 50),
    jade: (192, 132, 252),          // Electric purple (#C084FC)
    jade_bright: (233, 213, 255),
    jade_fill: (48, 24, 74),
    text: (250, 245, 255),
    text_soft: (226, 212, 240),
    text_muted: (176, 152, 202),
    text_faint: (126, 104, 154),
    green: (110, 231, 183),
    red: (251, 113, 133),
};

pub const FONT_FAMILIES: [&str; 5] = [
    "Segoe UI",
    "Bahnschrift",
    "Consolas",
    "Georgia",
    "Enigmatic Unicode",
];

pub fn font_display_name(family: &str) -> &str {
    if family.eq_ignore_ascii_case("Enigmatic Unicode") {
        "Enigmatic"
    } else {
        family
    }
}

pub fn register_bundled_fonts() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        const ENIGMATIC_TTF: &[u8] = include_bytes!("../assets/EnigmaU_2.TTF");
        let mut count: u32 = 0;
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::AddFontMemResourceEx(
                ENIGMATIC_TTF.as_ptr() as *const std::ffi::c_void,
                ENIGMATIC_TTF.len() as u32,
                None,
                &mut count,
            );
        }
    });
}

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(0);
static ACTIVE_FONT_IDX: AtomicU8 = AtomicU8::new(0);
static ACTIVE_FONT_BOLD: AtomicBool = AtomicBool::new(false);
static ACTIVE_FONT_DELTA: AtomicI32 = AtomicI32::new(0); // -2..=+4 px
static ACTIVE_CURRENCY_FMT: AtomicU8 = AtomicU8::new(0); // 0=short(div/ex/cha), 1=full(Divine/Exalted/Chaos), 2=letter(D/E/C)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrencyDisplayFormat {
    Short = 0,
    Full = 1,
    Letter = 2,
}

impl CurrencyDisplayFormat {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "divine" | "completo" => Self::Full,
            "letter" | "d" | "letra" => Self::Letter,
            _ => Self::Short,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Full => "full",
            Self::Letter => "letter",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Short => Self::Full,
            Self::Full => Self::Letter,
            Self::Letter => Self::Short,
        }
    }

    pub fn ui_label(self) -> &'static str {
        match self {
            Self::Short => "Div / Ex / Cha",
            Self::Full => "Divine / Exalted / Chaos",
            Self::Letter => "D / E / C",
        }
    }

    pub fn labels(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Short => ("div", "ex", "cha"),
            Self::Full => ("Divine", "Exalted", "Chaos"),
            Self::Letter => ("D", "E", "C"),
        }
    }
}

pub fn set_currency_format(fmt: CurrencyDisplayFormat) {
    ACTIVE_CURRENCY_FMT.store(fmt as u8, Ordering::Relaxed);
}

pub fn set_currency_format_by_name(name: &str) {
    set_currency_format(CurrencyDisplayFormat::from_str(name));
}

pub fn active_currency_format() -> CurrencyDisplayFormat {
    match ACTIVE_CURRENCY_FMT.load(Ordering::Relaxed) {
        1 => CurrencyDisplayFormat::Full,
        2 => CurrencyDisplayFormat::Letter,
        _ => CurrencyDisplayFormat::Short,
    }
}

pub fn fmt_cur_unit(unit: &str) -> String {
    let (d, e, c) = active_currency_format().labels();
    match unit.trim().to_ascii_lowercase().as_str() {
        "div" | "divine" | "d" => d.to_string(),
        "ex" | "exalted" | "e" => e.to_string(),
        "cha" | "chaos" | "c" => c.to_string(),
        other => other.to_string(),
    }
}

pub fn set_active_theme(id: ThemeId) {
    ACTIVE_THEME.store(id as u8, Ordering::Relaxed);
}

pub fn set_active_theme_by_name(name: &str) {
    set_active_theme(ThemeId::from_name(name));
}

pub fn set_font_settings(family: &str, bold: bool, size_delta: i32) {
    let norm = if family.trim().eq_ignore_ascii_case("Enigmatic") {
        "Enigmatic Unicode"
    } else {
        family.trim()
    };
    let idx = FONT_FAMILIES
        .iter()
        .position(|f| f.eq_ignore_ascii_case(norm))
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
        1 => ThemeId::Obsidian,
        2 => ThemeId::Sakura,
        3 => ThemeId::Ember,
        4 => ThemeId::CyberNeon,
        5 => ThemeId::BentoMesh,
        _ => ThemeId::ExileOracle,
    }
}

pub fn is_exile_oracle_style() -> bool {
    active_theme_id() == ThemeId::ExileOracle
}

pub fn is_bento_mesh_style() -> bool {
    active_theme_id() == ThemeId::BentoMesh
}

pub fn palette() -> ThemePalette {
    match active_theme_id() {
        ThemeId::ExileOracle => PALETTE_EXILE_ORACLE,
        ThemeId::Obsidian => PALETTE_OBSIDIAN,
        ThemeId::Sakura => PALETTE_SAKURA,
        ThemeId::Ember => PALETTE_EMBER,
        ThemeId::CyberNeon => PALETTE_CYBER_NEON,
        ThemeId::BentoMesh => PALETTE_BENTO_MESH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_roundtrip_and_palettes() {
        assert_eq!(ThemeId::from_name("exileoracle"), ThemeId::ExileOracle);
        assert_eq!(ThemeId::from_name("sakura"), ThemeId::Sakura);
        assert_eq!(ThemeId::from_name("SAKURA_KAWAII"), ThemeId::Sakura);
        assert_eq!(ThemeId::from_name("obsidian"), ThemeId::Obsidian);
        assert_eq!(ThemeId::from_name("bentomesh"), ThemeId::BentoMesh);
        assert_eq!(ThemeId::from_name("bento"), ThemeId::BentoMesh);
        assert_eq!(ThemeId::from_name("unknown"), ThemeId::ExileOracle);
        assert_eq!(ThemeId::ExileOracle.as_str(), "exileoracle");
        assert_eq!(ThemeId::Sakura.as_str(), "sakura");
        assert_eq!(ThemeId::Obsidian.as_str(), "obsidian");
        assert_eq!(ThemeId::BentoMesh.as_str(), "bentomesh");
        // Verify Sakura has pink/lilac accents and dark background
        assert!(PALETTE_SAKURA.bg.0 < 25 && PALETTE_SAKURA.bg.2 < 25);
        assert!(PALETTE_SAKURA.gold.0 > 220 && PALETTE_SAKURA.gold.2 > 150);
        assert!(PALETTE_SAKURA.cyan.2 > 220);

        assert_eq!(CurrencyDisplayFormat::from_str("full").labels(), ("Divine", "Exalted", "Chaos"));
        assert_eq!(CurrencyDisplayFormat::from_str("short").labels(), ("div", "ex", "cha"));
        assert_eq!(CurrencyDisplayFormat::from_str("letter").labels(), ("D", "E", "C"));
    }
}
