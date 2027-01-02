//! Single-item Price Check (`Ctrl+D`) for Path of Exile 2 (Exiled Exchange 2 / PoE Overlay II style).
//!
//! - Phase 1 (instant, 0 ms): local `poe.ninja` lookup (`PriceDb`) for Currency, Essences,
//!   Runes, Fragments, Uniques, Omens, Catalysts, etc.
//! - Phase 2 (live Trade 2): parses both normal (`Ctrl+C`) and Advanced Mod Descriptions
//!   (`Ctrl+Alt+C` with `{ Prefix Modifier ... (Tier: N) }` and `(200-224)` roll ranges),
//!   computes pseudo-stats (total Life, total Elemental Resistance), supports property filters
//!   (iLvL, Rune Sockets, Quality, Armour/EV/ES/DPS, Corrupted), 3 presets (Precio rápido,
//!   Coincidencia exacta, Amplio -10%), 3 Trade 2 dropdowns (Currency, Buy Mode, Indexed Time),
//!   and calculates an estimated market value (median + P25-P75 range).

use crate::config::app_dir;
use crate::prices::{url_encode, CurrencyRates, PriceDb};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TRADE_UA: &str = "ExileOracle/1.4.4 (contact: github.com/AlbertoBeCi/ExileOracle)";
const STATS_CACHE_TTL_SECS: u64 = 7 * 24 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
    Other,
}

impl ItemRarity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Magic => "Mágico",
            Self::Rare => "Raro",
            Self::Unique => "Único",
            Self::Currency => "Divisa",
            Self::Gem => "Gema",
            Self::Other => "Objeto",
        }
    }

    pub fn api_option(self) -> Option<&'static str> {
        match self {
            Self::Normal => Some("normal"),
            Self::Magic => Some("magic"),
            Self::Rare => Some("rare"),
            Self::Unique => Some("unique"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKind {
    Pseudo,
    Skill,
    Enchant,
    Implicit,
    Fractured,
    Explicit,
    Rune,
    Crafted,
    Desecrated,
}

impl ModKind {
    pub fn group_key(self) -> &'static str {
        match self {
            Self::Pseudo => "pseudo",
            Self::Skill => "skill",
            Self::Enchant => "enchant",
            Self::Implicit => "implicit",
            Self::Fractured => "fractured",
            Self::Explicit => "explicit",
            Self::Rune => "rune",
            Self::Crafted => "crafted",
            Self::Desecrated => "desecrated",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Pseudo => "TOT",
            Self::Skill => "SKL",
            Self::Enchant => "ENC",
            Self::Implicit => "IMP",
            Self::Fractured => "FRC",
            Self::Explicit => "EXP",
            Self::Rune => "RUN",
            Self::Crafted => "CRF",
            Self::Desecrated => "DES",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorruptedFilter {
    Any,
    Yes,
    No,
}

impl CorruptedFilter {
    pub fn next(self) -> Self {
        match self {
            Self::Any => Self::Yes,
            Self::Yes => Self::No,
            Self::No => Self::Any,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Corrupto: Cualq.",
            Self::Yes => "Corrupto: Sí",
            Self::No => "Corrupto: No",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifiedFilter {
    Any,
    Unidentified,
    Identified,
}

impl IdentifiedFilter {
    pub fn next(self) -> Self {
        match self {
            Self::Unidentified => Self::Identified,
            Self::Identified => Self::Any,
            Self::Any => Self::Unidentified,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unidentified => "Sin identificar",
            Self::Identified => "Identificado",
            Self::Any => "Id.: Cualq.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RarityFilter {
    Any,
    Normal,
    Magic,
    Rare,
    NonUnique,
    Unique,
}

impl RarityFilter {
    pub fn from_item_rarity(r: ItemRarity) -> Self {
        match r {
            ItemRarity::Normal => Self::Normal,
            ItemRarity::Magic => Self::Magic,
            ItemRarity::Rare => Self::Rare,
            ItemRarity::Unique => Self::Unique,
            _ => Self::Any,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Magic,
            Self::Magic => Self::Rare,
            Self::Rare => Self::NonUnique,
            Self::NonUnique => Self::Any,
            Self::Any => Self::Normal,
            Self::Unique => Self::Any,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Rareza: Cualq.",
            Self::Normal => "Rareza: Normal",
            Self::Magic => "Rareza: Mágico",
            Self::Rare => "Rareza: Raro",
            Self::NonUnique => "Rareza: No único",
            Self::Unique => "Rareza: Único",
        }
    }

    pub fn api_option(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Normal => Some("normal"),
            Self::Magic => Some("magic"),
            Self::Rare => Some("rare"),
            Self::NonUnique => Some("nonunique"),
            Self::Unique => Some("unique"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPreset {
    QuickPrice,
    ExactMatch,
    Broad10,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrencyFilter {
    ExaltedEquiv,
    ExaltedOrDivine,
    Exalted,
    Chaos,
    Annul,
    Divine,
}

impl CurrencyFilter {
    pub const ALL: [CurrencyFilter; 6] = [
        Self::ExaltedEquiv,
        Self::ExaltedOrDivine,
        Self::Exalted,
        Self::Chaos,
        Self::Annul,
        Self::Divine,
    ];

    pub fn api_option(self) -> Option<&'static str> {
        match self {
            Self::ExaltedEquiv => None,
            Self::ExaltedOrDivine => Some("exalted_divine"),
            Self::Exalted => Some("exalted"),
            Self::Chaos => Some("chaos"),
            Self::Annul => Some("annul"),
            Self::Divine => Some("divine"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ExaltedEquiv => "Exalted Orb Equivalent",
            Self::ExaltedOrDivine => "Exalted or Divine Orbs",
            Self::Exalted => "Exalted Orb",
            Self::Chaos => "Chaos Orb",
            Self::Annul => "Orb of Annulment",
            Self::Divine => "Divine Orb",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::ExaltedEquiv => "Exalted Equiv.",
            Self::ExaltedOrDivine => "Ex / Div",
            Self::Exalted => "Exalted Orb",
            Self::Chaos => "Chaos Orb",
            Self::Annul => "Annulment",
            Self::Divine => "Divine Orb",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Securable, // Instant Buyout Only (Ange) — DEFAULT
    Available, // Instant Buyout and In Person Trade
    Online,    // In Person Trade Only
    Any,       // Any
}

impl SearchMode {
    pub const ALL: [SearchMode; 4] = [
        Self::Available,
        Self::Securable,
        Self::Online,
        Self::Any,
    ];

    pub fn api_status(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Securable => "securable",
            Self::Online => "online",
            Self::Any => "any",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Instant Buyout and In Person",
            Self::Securable => "Instant Buyout Only",
            Self::Online => "In Person Trade Only",
            Self::Any => "Any",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Available => "Instant + Online",
            Self::Securable => "Instant Buyout",
            Self::Online => "In Person",
            Self::Any => "Any",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexedFilter {
    AnyTime,
    Hours3,
    Hours12,
    Day1,
    Days3,
    Week1,
    Month1,
}

impl IndexedFilter {
    pub const ALL: [IndexedFilter; 7] = [
        Self::AnyTime,
        Self::Hours3,
        Self::Hours12,
        Self::Day1,
        Self::Days3,
        Self::Week1,
        Self::Month1,
    ];

    pub fn api_option(self) -> Option<&'static str> {
        match self {
            Self::AnyTime => None,
            Self::Hours3 => Some("3hours"),
            Self::Hours12 => Some("12hours"),
            Self::Day1 => Some("1day"),
            Self::Days3 => Some("3days"),
            Self::Week1 => Some("1week"),
            Self::Month1 => Some("1month"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AnyTime => "Any Time",
            Self::Hours3 => "Up to 3 Hours Ago",
            Self::Hours12 => "Up to 12 Hours Ago",
            Self::Day1 => "Up to a Day Ago",
            Self::Days3 => "Up to 3 Days Ago",
            Self::Week1 => "Up to a Week Ago",
            Self::Month1 => "Up to 1 Month Ago",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::AnyTime => "Any Time",
            Self::Hours3 => "3 Horas",
            Self::Hours12 => "12 Horas",
            Self::Day1 => "1 Día",
            Self::Days3 => "3 Días",
            Self::Week1 => "1 Semana",
            Self::Month1 => "1 Mes",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
    pub currency: CurrencyFilter,
    pub mode: SearchMode,
    pub indexed: IndexedFilter,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            currency: CurrencyFilter::ExaltedEquiv,
            mode: SearchMode::Securable, // Instant Buyout Only by default
            indexed: IndexedFilter::AnyTime,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedMod {
    pub raw_text: String,
    pub clean_text: String,
    pub template: String,
    pub kind: ModKind,
    pub tier_label: Option<String>, // e.g. "P2", "S3"
    pub value: Option<f64>,
    pub min_filter: Option<f64>,
    pub stat_id: Option<String>,
    pub enabled: bool,
    pub is_primary: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedItem {
    pub item_class: String,
    pub rarity: ItemRarity,
    pub name: String,
    pub base_type: String,
    pub ilvl: Option<u32>,
    pub req_level: Option<u32>,
    pub quality: Option<u32>,
    pub rune_sockets: Option<u32>,
    pub stack_size: u32,
    pub unidentified: bool,
    pub corrupted: bool,
    pub mutated: bool,
    pub exceptional: bool,
    pub phys_dps: Option<f64>,
    pub ele_dps: Option<f64>,
    pub total_dps: Option<f64>,
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    // Toggleable property filters
    pub filter_base: bool,
    pub filter_ilvl: bool,
    pub filter_sockets: bool,
    pub filter_quality: bool,
    pub filter_dps: bool,
    pub filter_armour: bool,
    pub filter_evasion: bool,
    pub filter_es: bool,
    pub filter_corrupted: CorruptedFilter,
    pub filter_identified: IdentifiedFilter,
    pub filter_rarity: RarityFilter,
    pub filter_mutated: bool,
    pub open_prefixes: Option<u32>,
    pub open_suffixes: Option<u32>,
    pub filter_empty_prefixes: Option<u32>,
    pub filter_empty_suffixes: Option<u32>,
    pub min_armour: Option<u32>,
    pub min_evasion: Option<u32>,
    pub min_es: Option<u32>,
    pub min_dps: Option<f64>,
    pub selected_unique_name: Option<String>,
    pub selected_unique_icon_key: Option<String>,
    pub mods: Vec<ParsedMod>,
}

pub fn max_affix_slots_for_class(item_class: &str) -> u32 {
    let low = item_class.to_ascii_lowercase();
    if low.contains("jewel") {
        2
    } else if low.contains("flask") || low.contains("charm") {
        1
    } else {
        3
    }
}

impl ParsedItem {
    pub fn display_title(&self) -> String {
        if self.unidentified {
            if let Some(ref uname) = self.selected_unique_name {
                return format!("{uname} — {}", self.base_type);
            }
        }
        if !self.name.is_empty() && self.name != self.base_type {
            format!("{} — {}", self.name, self.base_type)
        } else if !self.name.is_empty() {
            self.name.clone()
        } else {
            self.base_type.clone()
        }
    }

    pub fn apply_preset(&mut self, preset: SearchPreset) {
        let factor = match preset {
            SearchPreset::ExactMatch => 1.0,
            SearchPreset::Broad10 => 0.90,
            SearchPreset::QuickPrice => {
                if self.rarity == ItemRarity::Unique {
                    1.0
                } else {
                    0.90
                }
            }
        };
        for m in &mut self.mods {
            let is_exact_waystone_prop = matches!(
                m.template.as_str(),
                "monster level: #" | "waystone tier: #" | "revives available: #"
            );
            let mod_factor = if is_exact_waystone_prop { 1.0 } else { factor };
            if let Some(v) = m.value {
                m.min_filter = Some(if v > 0.0 {
                    (v * mod_factor).floor().max(1.0)
                } else {
                    v
                });
            }
            if preset == SearchPreset::QuickPrice {
                m.enabled = m.stat_id.is_some() && m.is_primary;
            }
        }
        if let Some(ar) = self.armour {
            self.min_armour = Some(((ar as f64) * factor).floor().max(1.0) as u32);
        }
        if let Some(ev) = self.evasion {
            self.min_evasion = Some(((ev as f64) * factor).floor().max(1.0) as u32);
        }
        if let Some(es) = self.energy_shield {
            self.min_es = Some(((es as f64) * factor).floor().max(1.0) as u32);
        }
        if let Some(dps) = self.total_dps {
            self.min_dps = Some((dps * factor).floor().max(1.0));
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct LocalPriceMatch {
    pub name: String,
    pub div: f64,
    pub ex: f64,
    pub cha: f64,
    pub is_ange_exchange: bool,
}

#[derive(Debug, Clone)]
pub struct PreviewModLine {
    pub tier: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct MarketListing {
    pub price_amount: f64,
    pub price_currency: String,
    pub indexed_ago: String,
    pub is_ange: bool,
    pub ilvl: Option<u32>,
    pub quality: Option<u32>,
    pub account: String,
    // Full item details for the eye-icon side preview
    pub item_title: String,
    pub item_base: String,
    pub rarity: String,
    pub corrupted: bool,
    pub rune_sockets: usize,
    pub properties: Vec<String>,
    pub rune_mods: Vec<PreviewModLine>,
    pub implicit_mods: Vec<PreviewModLine>,
    pub explicit_mods: Vec<PreviewModLine>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PriceEstimate {
    pub headline: String,
    pub recommended_text: String,
    pub quick_sell_text: String,
    pub cluster_text: String,
    pub comparables: usize,
    pub min_div: f64,
    pub max_div: f64,
    pub floor_div: f64,
    pub confidence: &'static str,
    pub copy_price_text: String,
    pub why_not_more: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeSearchResult {
    pub total: usize,
    pub query_id: String,
    pub trade_url: String,
    pub listings: Vec<MarketListing>,
    pub estimate: Option<PriceEstimate>,
}

/// Strips PoE 2 Advanced Mod Description roll ranges like `(200-224)` or `(3-5)` or `(12-18)-(24-36)`.
pub fn strip_roll_ranges(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '(' {
            // Find matching ')'
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let inner_trim = inner.trim();
                let is_range = inner_trim.is_empty()
                    || (inner_trim.chars().any(|c| c.is_ascii_digit())
                        && inner_trim.chars().all(|c| {
                            c.is_ascii_digit() || matches!(c, '-' | '.' | '+' | '%' | ' ' | '–')
                        }));
                if is_range {
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses `{ Prefix Modifier "Rapturous" (Tier: 2) — Life }`,
/// `{ Corruption Enhancement — Damage, Elemental, Fire }`,
/// `{ Vaal Unique Modifier — Damage, Physical, Attack, Ailment }`, etc.
fn parse_advanced_mod_header(line: &str) -> Option<(ModKind, Option<String>)> {
    let t = line.trim();
    if !(t.starts_with('{') && t.ends_with('}')) {
        return None;
    }
    let low = t.to_ascii_lowercase();
    let tier_num = low.find("tier:").and_then(|pos| parse_first_u32(&low[pos + 5..]));
    if low.contains("corruption enhancement") || low.contains("enchant") {
        return Some((ModKind::Enchant, Some("ENC".to_string())));
    }
    if low.contains("vaal unique modifier") || low.contains("mutated modifier") {
        return Some((ModKind::Explicit, Some("VAL".to_string())));
    }
    if low.contains("implicit modifier") {
        return Some((ModKind::Implicit, Some("IMP".to_string())));
    }
    if low.contains("rune modifier") || low.contains("augment modifier") {
        return Some((ModKind::Rune, Some("RUN".to_string())));
    }
    if low.contains("fractured") {
        let lbl = tier_num.map(|n| format!("F{n}"));
        return Some((ModKind::Fractured, lbl));
    }
    if low.contains("desecrated") {
        let lbl = tier_num.map(|n| format!("D{n}"));
        return Some((ModKind::Desecrated, lbl));
    }
    if low.contains("prefix modifier") {
        let lbl = tier_num.map(|n| format!("P{n}"));
        return Some((ModKind::Explicit, lbl));
    }
    if low.contains("suffix modifier") {
        let lbl = tier_num.map(|n| format!("S{n}"));
        return Some((ModKind::Explicit, lbl));
    }
    if low.contains("crafted") {
        return Some((ModKind::Crafted, Some("CRF".to_string())));
    }
    if low.contains("unique modifier") {
        return Some((ModKind::Explicit, None));
    }
    Some((ModKind::Explicit, tier_num.map(|n| format!("T{n}"))))
}

/// Normalizes a PoE 2 mod string into a GGG Trade 2 stat template key:
/// `"+210(200-224) to maximum Life"` -> `"# to maximum life"`
/// `"Adds 12 to 24 Fire Damage"` -> `"adds # to # fire damage"`
pub fn normalize_mod_template(raw: &str) -> String {
    let mut s = strip_roll_ranges(raw);
    for tag in [
        "(implicit)",
        "(fractured)",
        "(enchant)",
        "(rune)",
        "(crafted)",
        "(desecrated)",
        "(augmented)",
        "(mutated)",
        "— unscalable value",
        "- unscalable value",
    ] {
        if let Some(pos) = s.to_ascii_lowercase().rfind(tag) {
            s.truncate(pos);
            s = s.trim_end().to_string();
        }
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let is_signed_num = (b == b'+' || b == b'-')
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit();
        if b.is_ascii_digit() || is_signed_num {
            if b == b'-' {
                out.push('-');
            }
            if is_signed_num {
                i += 1;
            }
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            out.push('#');
        } else {
            let ch = s[i..].chars().next().unwrap();
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            i += ch.len_utf8();
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extracts all numeric values from a cleaned mod line and returns their average (or single value).
pub fn extract_mod_value(raw: &str) -> Option<f64> {
    let cleaned = strip_roll_ranges(raw);
    let mut nums = Vec::new();
    let bytes = cleaned.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let is_neg = b == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit();
        if b.is_ascii_digit() || is_neg {
            let start = i;
            if is_neg {
                i += 1;
            }
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            if let Ok(v) = cleaned[start..i].parse::<f64>() {
                nums.push(v);
            }
        } else {
            i += 1;
        }
    }
    if nums.is_empty() {
        None
    } else if nums.len() == 2 {
        let low = cleaned.to_ascii_lowercase();
        if low.contains(" to ") && (low.starts_with("adds ") || low.contains("damage")) {
            Some((nums[0] + nums[1]) * 0.5)
        } else {
            Some(nums[0])
        }
    } else {
        Some(nums[0])
    }
}

fn parse_first_u32(s: &str) -> Option<u32> {
    let mut digits = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse().ok()
}

fn parse_first_f64(s: &str) -> Option<f64> {
    let mut buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || (ch == '.' && !buf.is_empty()) {
            buf.push(ch);
        } else if !buf.is_empty() {
            break;
        }
    }
    buf.parse().ok()
}

fn parse_damage_ranges_avg(val_part: &str) -> f64 {
    let mut total = 0.0;
    for chunk in val_part.split(',') {
        let mut nums = Vec::new();
        let bytes = chunk.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if let Ok(v) = chunk[start..i].parse::<f64>() {
                    nums.push(v);
                }
            } else {
                i += 1;
            }
        }
        if nums.len() >= 2 {
            total += (nums[0] + nums[1]) * 0.5;
        }
    }
    total
}

fn is_high_value_template(t: &str) -> bool {
    t.contains("maximum life")
        || t.contains("maximum energy shield")
        || t.contains("spirit")
        || t.contains("movement speed")
        || t.contains("resistance")
        || t.contains("level of all")
        || t.contains("attack speed")
        || t.contains("cast speed")
        || t.contains("critical")
        || t.contains("rarity of items found")
        || t.contains("armour also applies")
        || t.contains("increased physical damage")
        || t.contains("adds # to #")
        || t.contains("charm slot")
        || t.contains("use remaining")
        || t.contains("uses remaining")
        || t.contains("empowers the map boss")
}

fn clean_superior(s: &str) -> String {
    let mut t = s.trim();
    loop {
        if let Some(rest) = t.strip_prefix("Superior ") {
            t = rest.trim_start();
        } else if let Some(rest) = t.strip_prefix("Exceptional ") {
            t = rest.trim_start();
        } else {
            break;
        }
    }
    t.to_string()
}

fn count_rune_sockets(rest: &str) -> u32 {
    rest.chars().filter(|&c| c == 'S' || c == 'R' || c == 'G' || c == 'B' || c == 'W').count() as u32
}

/// Computes PoE 2 pseudo-stats (total Life, total Elemental Resistance, individual res totals)
/// from the parsed mods and prepends the most useful ones.
fn compute_pseudo_mods(mods: &[ParsedMod], rarity: ItemRarity) -> Vec<ParsedMod> {
    let mut total_life = 0.0f64;
    let mut life_parts = 0usize;
    let mut fire_res = 0.0f64;
    let mut cold_res = 0.0f64;
    let mut light_res = 0.0f64;
    let mut chaos_res = 0.0f64;
    let mut ele_parts = 0usize;

    for m in mods {
        if m.kind == ModKind::Pseudo {
            continue;
        }
        let Some(v) = m.value else { continue };
        let t = m.template.as_str();
        if t == "# to maximum life" {
            total_life += v;
            life_parts += 1;
        } else if t == "#% to fire resistance" {
            fire_res += v;
            ele_parts += 1;
        } else if t == "#% to cold resistance" {
            cold_res += v;
            ele_parts += 1;
        } else if t == "#% to lightning resistance" {
            light_res += v;
            ele_parts += 1;
        } else if t == "#% to all elemental resistances" {
            fire_res += v;
            cold_res += v;
            light_res += v;
            ele_parts += 1;
        } else if t == "#% to fire and cold resistances" {
            fire_res += v;
            cold_res += v;
            ele_parts += 1;
        } else if t == "#% to fire and lightning resistances" {
            fire_res += v;
            light_res += v;
            ele_parts += 1;
        } else if t == "#% to cold and lightning resistances" {
            cold_res += v;
            light_res += v;
            ele_parts += 1;
        } else if t == "#% to chaos resistance" {
            chaos_res += v;
        }
    }

    let mut out = Vec::new();
    let total_ele = fire_res + cold_res + light_res;

    if total_life > 0.0 && life_parts >= 1 {
        let min_v = (total_life * 0.90).floor().max(1.0);
        out.push(ParsedMod {
            raw_text: format!("{total_life:.0} total maximum Life"),
            clean_text: format!("{total_life:.0} total maximum Life"),
            template: "# total maximum life".to_string(),
            kind: ModKind::Pseudo,
            tier_label: Some("TOT".to_string()),
            value: Some(total_life),
            min_filter: Some(min_v),
            stat_id: Some("pseudo.pseudo_total_life".to_string()),
            enabled: rarity == ItemRarity::Rare,
            is_primary: true,
        });
    }
    if total_ele > 0.0 && ele_parts >= 1 {
        let min_v = (total_ele * 0.90).floor().max(1.0);
        out.push(ParsedMod {
            raw_text: format!("{total_ele:.0}% total Elemental Resistance"),
            clean_text: format!("{total_ele:.0}% total Elemental Resistance"),
            template: "#% total elemental resistance".to_string(),
            kind: ModKind::Pseudo,
            tier_label: Some("TOT".to_string()),
            value: Some(total_ele),
            min_filter: Some(min_v),
            stat_id: Some("pseudo.pseudo_total_elemental_resistance".to_string()),
            enabled: rarity == ItemRarity::Rare,
            is_primary: true,
        });
    }
    if chaos_res > 0.0 {
        let min_v = (chaos_res * 0.90).floor().max(1.0);
        out.push(ParsedMod {
            raw_text: format!("{chaos_res:.0}% total to Chaos Resistance"),
            clean_text: format!("{chaos_res:.0}% total to Chaos Resistance"),
            template: "#% total to chaos resistance".to_string(),
            kind: ModKind::Pseudo,
            tier_label: Some("TOT".to_string()),
            value: Some(chaos_res),
            min_filter: Some(min_v),
            stat_id: Some("pseudo.pseudo_total_chaos_resistance".to_string()),
            enabled: false,
            is_primary: false,
        });
    }
    out
}

/// Parses a Path of Exile 2 `Ctrl+C` or `Ctrl+Alt+C` item description into structured data.
pub fn parse_poe2_clipboard(raw: &str) -> Option<ParsedItem> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    if !normalized.contains("Rarity:") && !normalized.contains("Item Class:") {
        return None;
    }

    let sections: Vec<Vec<&str>> = normalized
        .split("--------")
        .map(|sec| {
            sec.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .collect();

    if sections.is_empty() {
        return None;
    }

    let mut item_class = String::new();
    let mut rarity = ItemRarity::Other;
    let mut header_names: Vec<String> = Vec::new();
    let mut exceptional = false;
    for &line in &sections[0] {
        if let Some(rest) = line.strip_prefix("Item Class:") {
            item_class = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("Rarity:") {
            rarity = match rest.trim().to_ascii_lowercase().as_str() {
                "normal" => ItemRarity::Normal,
                "magic" => ItemRarity::Magic,
                "rare" => ItemRarity::Rare,
                "unique" => ItemRarity::Unique,
                "currency" => ItemRarity::Currency,
                "gem" => ItemRarity::Gem,
                _ => ItemRarity::Other,
            };
        } else {
            if line.trim().starts_with("Exceptional ") {
                exceptional = true;
            }
            header_names.push(clean_superior(line));
        }
    }

    if header_names.is_empty() {
        return None;
    }
    let (name, base_type) = if header_names.len() >= 2
        && matches!(rarity, ItemRarity::Rare | ItemRarity::Unique)
    {
        (header_names[0].clone(), header_names[1].clone())
    } else {
        (header_names[0].clone(), header_names[0].clone())
    };

    let mut ilvl: Option<u32> = None;
    let mut req_level: Option<u32> = None;
    let mut quality: Option<u32> = None;
    let mut rune_sockets: Option<u32> = None;
    let mut stack_size: u32 = 1;
    let mut unidentified = false;
    let mut corrupted = false;
    let mut mutated = item_class.to_ascii_lowercase().starts_with("vaal ");
    let mut phys_avg = 0.0f64;
    let mut ele_avg = 0.0f64;
    let mut aps = 0.0f64;
    let mut armour: Option<u32> = None;
    let mut evasion: Option<u32> = None;
    let mut energy_shield: Option<u32> = None;
    let mut mods: Vec<ParsedMod> = Vec::new();
    let mut saw_ilvl = false;
    let mut prefix_headers: u32 = 0;
    let mut suffix_headers: u32 = 0;

    let mut mod_sections_seen = 0usize;
    for sec in sections.iter().skip(1) {
        if sec.len() == 1 && sec[0].eq_ignore_ascii_case("Corrupted") {
            corrupted = true;
            continue;
        }
        if sec.len() == 1 && sec[0].eq_ignore_ascii_case("Unidentified") {
            unidentified = true;
            continue;
        }
        if sec.len() == 1
            && (sec[0].to_ascii_lowercase().contains("cultivated")
                || sec[0].eq_ignore_ascii_case("Vaal Unique"))
        {
            mutated = true;
            continue;
        }
        // Detect "Vaal Gloves: Item Level 73" or "Vaal ..." header lines in Cultivated Vaal Uniques
        if sec.iter().any(|l| {
            let ll = l.to_ascii_lowercase();
            ll.starts_with("vaal ") && ll.contains("item level")
        }) {
            mutated = true;
        }
        if sec[0].starts_with("Note:") || sec[0].starts_with("Place into") {
            continue;
        }
        if sec[0].starts_with("Requirements:") || sec[0].starts_with("Requires:") {
            for &l in sec {
                if let Some(pos) = l.find("Level") {
                    req_level = parse_first_u32(&l[pos + 5..]);
                }
            }
            continue;
        }
        if sec[0].starts_with("Sockets:") {
            let cnt = count_rune_sockets(sec[0].trim_start_matches("Sockets:"));
            if cnt > 0 {
                rune_sockets = Some(cnt);
            }
            continue;
        }

        let mut is_prop_sec = false;
        for &line in sec {
            if let Some(pos) = line.find("Item Level:") {
                ilvl = parse_first_u32(&line[pos + 11..]);
                saw_ilvl = true;
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Quality:") {
                quality = parse_first_u32(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Sockets:") {
                let cnt = count_rune_sockets(rest);
                if cnt > 0 {
                    rune_sockets = Some(cnt);
                }
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Requires:") {
                if let Some(pos) = rest.find("Level") {
                    req_level = parse_first_u32(&rest[pos + 5..]);
                }
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Stack Size:") {
                if let Some(n) = parse_first_u32(rest) {
                    stack_size = n.max(1);
                }
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Physical Damage:") {
                phys_avg = parse_damage_ranges_avg(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Elemental Damage:") {
                ele_avg += parse_damage_ranges_avg(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Chaos Damage:") {
                ele_avg += parse_damage_ranges_avg(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Attacks per Second:") {
                aps = parse_first_f64(rest).unwrap_or(0.0);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Armour:") {
                armour = parse_first_u32(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Evasion Rating:") {
                evasion = parse_first_u32(rest);
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Energy Shield:") {
                energy_shield = parse_first_u32(rest);
                is_prop_sec = true;
            } else if line.starts_with("Critical Hit Chance:")
                || line.starts_with("Weapon Range:")
                || line.starts_with("Block chance:")
                || line.starts_with("Spirit:")
                || line.starts_with("Charm Slots:")
                || line.starts_with("Waystone Tier:")
                || line.starts_with("Level:")
            {
                is_prop_sec = true;
            }
        }
        if is_prop_sec {
            continue;
        }

        // Skip Unique flavor text
        if rarity == ItemRarity::Unique
            && !mods.is_empty()
            && sec
                .iter()
                .all(|l| extract_mod_value(l).is_none() && !l.contains('(') && !l.starts_with('{'))
        {
            continue;
        }
        if !saw_ilvl && matches!(rarity, ItemRarity::Currency | ItemRarity::Gem) {
            continue;
        }

        let sec_is_small_pre_mod = mod_sections_seen == 0 && sec.len() <= 2 && rarity == ItemRarity::Unique;
        let mut added_in_sec = false;
        let mut pending_header: Option<(ModKind, Option<String>)> = None;
        for &line in sec {
            let low = line.to_ascii_lowercase();
            let line_is_mutated = low.contains("(mutated)")
                || low.contains("mutated modifier")
                || low.contains("vaal unique modifier")
                || low.contains("cultivated");
            if line_is_mutated {
                mutated = true;
            }
            if let Some(hdr) = parse_advanced_mod_header(line) {
                if low.contains("prefix") {
                    prefix_headers += 1;
                }
                if low.contains("suffix") {
                    suffix_headers += 1;
                }
                pending_header = Some(hdr);
                continue;
            }
            if low.starts_with("requires:")
                || low.starts_with("right click")
                || low.starts_with("shift click")
                || low.starts_with("can be")
                || low.starts_with("mirrored")
                || (low.starts_with('(') && low.ends_with(')'))
            {
                continue;
            }
            if low == "corrupted" {
                corrupted = true;
                continue;
            }
            if low == "unidentified" {
                unidentified = true;
                continue;
            }

            let (kind, tier_label) = if low.starts_with("grants skill:") {
                (ModKind::Skill, Some("SKL".to_string()))
            } else if let Some((hk, ht)) = pending_header.clone() {
                (hk, ht)
            } else if low.ends_with("(implicit)") {
                (ModKind::Implicit, Some("IMP".to_string()))
            } else if low.ends_with("(fractured)") {
                (ModKind::Fractured, Some("FRC".to_string()))
            } else if low.ends_with("(enchant)") {
                (ModKind::Enchant, Some("ENC".to_string()))
            } else if low.ends_with("(rune)") {
                (ModKind::Rune, Some("RUN".to_string()))
            } else if low.ends_with("(crafted)") {
                (ModKind::Crafted, Some("CRF".to_string()))
            } else if low.ends_with("(desecrated)") {
                (ModKind::Desecrated, Some("DES".to_string()))
            } else if sec_is_small_pre_mod {
                // On corrupted/Vaal Uniques, a 1-2 line section before explicit mods is the Enchant/Implicit
                (ModKind::Enchant, Some("ENC".to_string()))
            } else {
                (ModKind::Explicit, None)
            };

            let clean_text = strip_roll_ranges(line);
            let template = normalize_mod_template(&clean_text);
            if template.len() < 4 {
                continue;
            }
            let val = extract_mod_value(&clean_text);
            let is_exact_waystone_prop = matches!(
                template.as_str(),
                "monster level: #" | "waystone tier: #" | "revives available: #"
            );
            let default_factor = if rarity == ItemRarity::Unique || is_exact_waystone_prop {
                1.0
            } else {
                0.90
            };
            let min_filter = val.map(|v| {
                if v > 0.0 {
                    (v * default_factor).floor().max(1.0)
                } else {
                    v
                }
            });
            let is_vaal_mod = tier_label.as_deref() == Some("VAL");
            let is_t1 = matches!(tier_label.as_deref(), Some("P1") | Some("S1"));
            let is_unique_special = rarity == ItemRarity::Unique
                && (kind == ModKind::Enchant
                    || (mutated && kind == ModKind::Skill)
                    || line_is_mutated
                    || is_vaal_mod);
            let is_primary = is_unique_special
                || (matches!(rarity, ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare)
                    && (is_t1 || is_high_value_template(&template))
                    && kind != ModKind::Rune);
            mods.push(ParsedMod {
                raw_text: line.to_string(),
                clean_text,
                template,
                kind,
                tier_label,
                value: val,
                min_filter,
                stat_id: None,
                enabled: (is_unique_special
                    || (is_t1
                        && matches!(
                            rarity,
                            ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare
                        )))
                    && kind != ModKind::Rune,
                is_primary,
            });
            added_in_sec = true;
        }
        if added_in_sec {
            mod_sections_seen += 1;
        }
    }

    // On Cultivated Vaal Uniques, also auto-enable any Grants Skill mod (which may appear
    // before the Vaal Unique Modifier section) and the last explicit mod if no tag was present.
    if rarity == ItemRarity::Unique && mutated {
        for m in &mut mods {
            if m.kind == ModKind::Skill {
                m.enabled = true;
                m.is_primary = true;
            }
        }
        let has_explicit_enabled = mods
            .iter()
            .any(|m| m.kind == ModKind::Explicit && m.enabled);
        if !has_explicit_enabled {
            if let Some(last_exp) = mods.iter_mut().rev().find(|m| m.kind == ModKind::Explicit) {
                last_exp.enabled = true;
                last_exp.is_primary = true;
                if last_exp.tier_label.is_none() {
                    last_exp.tier_label = Some("VAL".to_string());
                }
            }
        }
    }

    // Prepend pseudo-stats (for Rares, pseudos go first; for Uniques, special Enchant/Skill/Vaal mods go first!)
    let pseudos = compute_pseudo_mods(&mods, rarity);
    let has_pseudo_life = pseudos
        .iter()
        .any(|p| p.enabled && p.stat_id.as_deref() == Some("pseudo.pseudo_total_life"));
    let has_pseudo_ele = pseudos
        .iter()
        .any(|p| p.enabled && p.stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance"));

    let mut extra_enabled = 0usize;
    for m in &mut mods {
        let covered_by_pseudo = (has_pseudo_life && m.template == "# to maximum life")
            || (has_pseudo_ele
                && (m.template == "#% to fire resistance"
                    || m.template == "#% to cold resistance"
                    || m.template == "#% to lightning resistance"
                    || m.template == "#% to all elemental resistances"
                    || m.template == "#% to fire and cold resistances"
                    || m.template == "#% to fire and lightning resistances"
                    || m.template == "#% to cold and lightning resistances"));
        if covered_by_pseudo {
            m.enabled = false;
            m.is_primary = false;
            continue;
        }
        if matches!(rarity, ItemRarity::Normal | ItemRarity::Rare) && m.is_primary {
            if !m.enabled && extra_enabled < 2 {
                m.enabled = true;
                extra_enabled += 1;
            } else if m.enabled {
                extra_enabled += 1;
            }
        }
    }

    // On Unique items, mark all intrinsic mods (Implicit, Enchant, Explicit, etc.) as enabled
    // by default with exact values, leaving Runes (RUN) and Pseudo totals (TOT) unchecked.
    if rarity == ItemRarity::Unique {
        for m in &mut mods {
            let is_skill_ok = mutated || m.kind != ModKind::Skill;
            if !matches!(m.kind, ModKind::Rune | ModKind::Pseudo) && is_skill_ok {
                m.enabled = true;
                m.is_primary = true;
            }
        }
    }

    let mut all_mods = if rarity == ItemRarity::Unique {
        // Put enabled Vaal/Enchant/variable mods right at the top; push socketed Runes to the bottom
        let mut special: Vec<ParsedMod> = Vec::new();
        let mut rest: Vec<ParsedMod> = Vec::new();
        let mut runes: Vec<ParsedMod> = Vec::new();
        for m in mods {
            if m.kind == ModKind::Rune {
                runes.push(m);
            } else if m.enabled || m.kind == ModKind::Enchant || (mutated && m.kind == ModKind::Skill) {
                special.push(m);
            } else {
                rest.push(m);
            }
        }
        special.extend(rest);
        special.extend(runes);
        special.extend(pseudos);
        special
    } else {
        let mut combined = pseudos;
        combined.extend(mods);
        combined
    };
    let _ = &mut all_mods;

    let phys_dps = if phys_avg > 0.0 && aps > 0.0 {
        Some((phys_avg * aps * 10.0).round() / 10.0)
    } else {
        None
    };
    let ele_dps = if ele_avg > 0.0 && aps > 0.0 {
        Some((ele_avg * aps * 10.0).round() / 10.0)
    } else {
        None
    };
    let total_dps = if (phys_avg + ele_avg) > 0.0 && aps > 0.0 {
        Some(((phys_avg + ele_avg) * aps * 10.0).round() / 10.0)
    } else {
        None
    };

    let def_factor = if rarity == ItemRarity::Unique { 1.0 } else { 0.90 };
    let min_armour = armour.map(|v| ((v as f64) * def_factor).floor().max(1.0) as u32);
    let min_evasion = evasion.map(|v| ((v as f64) * def_factor).floor().max(1.0) as u32);
    let min_es = energy_shield.map(|v| ((v as f64) * def_factor).floor().max(1.0) as u32);
    let min_dps = total_dps.map(|v| (v * def_factor).floor().max(1.0));

    let (open_prefixes, open_suffixes) = if !unidentified
        && matches!(rarity, ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare)
    {
        let max_slots = max_affix_slots_for_class(&item_class);
        if rarity == ItemRarity::Normal {
            (Some(max_slots), Some(max_slots))
        } else if prefix_headers > 0 || suffix_headers > 0 {
            (
                Some(max_slots.saturating_sub(prefix_headers)),
                Some(max_slots.saturating_sub(suffix_headers)),
            )
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    Some(ParsedItem {
        item_class,
        rarity,
        name,
        base_type,
        ilvl,
        req_level,
        quality,
        rune_sockets,
        stack_size,
        unidentified,
        corrupted,
        mutated,
        exceptional,
        phys_dps,
        ele_dps,
        total_dps,
        armour,
        evasion,
        energy_shield,
        filter_base: rarity == ItemRarity::Unique || unidentified || exceptional,
        filter_ilvl: false,
        filter_sockets: exceptional && rune_sockets.map_or(false, |s| s >= 2),
        filter_quality: exceptional && quality.map_or(false, |q| q > 20),
        filter_dps: total_dps.is_some() && rarity == ItemRarity::Rare,
        filter_armour: armour.map_or(false, |v| v >= 400) && rarity == ItemRarity::Rare,
        filter_evasion: evasion.map_or(false, |v| v >= 400) && rarity == ItemRarity::Rare,
        filter_es: energy_shield.map_or(false, |v| v >= 150) && rarity == ItemRarity::Rare,
        filter_corrupted: if mutated {
            CorruptedFilter::Yes
        } else {
            CorruptedFilter::Any
        },
        filter_identified: if unidentified {
            IdentifiedFilter::Unidentified
        } else {
            IdentifiedFilter::Any
        },
        filter_rarity: RarityFilter::from_item_rarity(rarity),
        filter_mutated: mutated,
        open_prefixes,
        open_suffixes,
        filter_empty_prefixes: None,
        filter_empty_suffixes: None,
        min_armour,
        min_evasion,
        min_es,
        min_dps,
        selected_unique_name: None,
        selected_unique_icon_key: None,
        mods: all_mods,
    })
}

/// Phase 1: Instant 0ms local lookup against `poe.ninja` `PriceDb`.
pub fn lookup_local_price(item: &ParsedItem, db: &PriceDb) -> Option<LocalPriceMatch> {
    if item.rarity == ItemRarity::Rare {
        return None;
    }
    let is_tablet = item.item_class.to_ascii_lowercase().contains("tablet")
        || item.base_type.to_ascii_lowercase().contains("tablet");
    let candidates = [item.name.as_str(), item.base_type.as_str()];
    for c in candidates {
        if c.trim().is_empty() {
            continue;
        }
        if let Some(p) = db.find_stash_item(c) {
            let is_ange = !is_tablet
                && !p.category.starts_with("Unique:")
                && !p.category.starts_with("Tablet:")
                && item.rarity != ItemRarity::Unique;
            return Some(LocalPriceMatch {
                name: p.name.clone(),
                div: p.divine_value,
                ex: p.exalted_value,
                cha: p.chaos_value,
                is_ange_exchange: is_ange,
            });
        }
        if let Some(p) = db.find_item(c) {
            let is_ange = !is_tablet
                && !p.category.starts_with("Unique:")
                && !p.category.starts_with("Tablet:")
                && item.rarity != ItemRarity::Unique;
            return Some(LocalPriceMatch {
                name: p.name.clone(),
                div: p.divine_value,
                ex: p.exalted_value,
                cha: p.chaos_value,
                is_ange_exchange: is_ange,
            });
        }
    }
    None
}

// ---------- Trade 2 Stats Catalog Cache ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StatsCacheFile {
    updated_at_unix: u64,
    #[serde(default)]
    cache_version: u32,
    by_group_template: HashMap<String, String>,
    #[serde(default)]
    no_value_stats: std::collections::HashSet<String>,
}

#[derive(Debug, Default)]
pub struct Trade2StatsDb {
    by_group_template: HashMap<String, String>,
    no_value_stats: std::collections::HashSet<String>,
}

fn stats_cache_path() -> PathBuf {
    app_dir().join("trade2_stats_cache.json")
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn is_local_equipment_class(item_class: &str) -> bool {
    let low = item_class.trim().to_ascii_lowercase();
    low.contains("body armour")
        || low.contains("helmet")
        || low.contains("glove")
        || low.contains("boot")
        || low.contains("shield")
        || low.contains("buckler")
        || low.contains("focus")
        || low.contains("foci")
        || low.contains("bow")
        || low.contains("quarterstaff")
        || low.contains("quarterstaves")
        || low.contains("staff")
        || low.contains("staves")
        || low.contains("wand")
        || low.contains("sceptre")
        || low.contains("mace")
        || low.contains("spear")
        || low.contains("sword")
        || low.contains("axe")
        || low.contains("dagger")
        || low.contains("claw")
        || low.contains("flail")
}

impl Trade2StatsDb {
    pub fn load_or_fetch() -> Self {
        let path = stats_cache_path();
        if path.exists() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(file) = serde_json::from_str::<StatsCacheFile>(&raw) {
                    if file.cache_version >= 2
                        && now_unix().saturating_sub(file.updated_at_unix) < STATS_CACHE_TTL_SECS
                        && !file.by_group_template.is_empty()
                    {
                        return Self {
                            by_group_template: file.by_group_template,
                            no_value_stats: file.no_value_stats,
                        };
                    }
                }
            }
        }
        match Self::fetch_and_save() {
            Ok(db) => db,
            Err(_) => Self::default(),
        }
    }

    fn fetch_and_save() -> Result<Self, String> {
        let client = Client::builder()
            .user_agent(TRADE_UA)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("HTTP client: {e}"))?;
        let resp = client
            .get("https://www.pathofexile.com/api/trade2/data/stats")
            .header("Accept", "application/json")
            .send()
            .map_err(|e| format!("Trade 2 stats fetch: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Trade 2 stats HTTP {}", resp.status()));
        }
        let body: Value = resp.json().map_err(|e| format!("JSON stats: {e}"))?;
        let mut map = HashMap::new();
        let mut no_val = std::collections::HashSet::new();
        if let Some(groups) = body.get("result").and_then(|v| v.as_array()) {
            for g in groups {
                let gid = g.get("id").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(entries) = g.get("entries").and_then(|v| v.as_array()) {
                    for e in entries {
                        let Some(id) = e.get("id").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let Some(text) = e.get("text").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        if !text.contains('#') {
                            no_val.insert(id.to_string());
                        }
                        let norm = normalize_mod_template(text);
                        let key = format!("{gid}|{norm}");
                        map.entry(key).or_insert_with(|| id.to_string());
                        if text.contains('\n') {
                            if let Some(first_line) = text.lines().next() {
                                let first_norm = normalize_mod_template(first_line);
                                if !first_norm.is_empty() {
                                    map.entry(format!("{gid}|{first_norm}"))
                                        .or_insert_with(|| id.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        let cache = StatsCacheFile {
            updated_at_unix: now_unix(),
            cache_version: 2,
            by_group_template: map.clone(),
            no_value_stats: no_val.clone(),
        };
        if let Ok(json_str) = serde_json::to_string(&cache) {
            let _ = fs::write(stats_cache_path(), json_str);
        }
        Ok(Self {
            by_group_template: map,
            no_value_stats: no_val,
        })
    }

    pub fn resolve_mod(&self, kind: ModKind, template: &str, is_local_slot: bool) -> Option<String> {
        // Direct Tablet implicit / uses-remaining mappings (works even with older stats caches)
        if template == "# uses remaining" || template == "# use remaining" {
            return Some("pseudo.pseudo_number_of_uses_remaining".to_string());
        }
        match template {
            "empowers the map boss of a map" => return Some("implicit.stat_3376302538".to_string()),
            "adds irradiated to a map" => return Some("implicit.stat_4041853756".to_string()),
            "adds an otherworldy breach to a map" | "adds an otherworldly breach to a map" => {
                return Some("implicit.stat_2219129443".to_string());
            }
            "adds a kalguuran expedition to a map" => return Some("implicit.stat_1714888636".to_string()),
            "adds a mirror of delirium to a map" => return Some("implicit.stat_3879011313".to_string()),
            "adds ritual altars to a map" => return Some("implicit.stat_3166002380".to_string()),
            "adds vaal beacons to a map" => return Some("implicit.stat_3035440454".to_string()),
            "adds abysses to a map" => return Some("implicit.stat_2369421690".to_string()),
            _ => {}
        }
        let local_tpl = format!("{template} (local)");
        if is_local_slot {
            let primary_local = format!("{}|{local_tpl}", kind.group_key());
            if let Some(id) = self.by_group_template.get(&primary_local) {
                return Some(id.clone());
            }
            for grp in ["explicit", "fractured", "desecrated", "crafted", "implicit", "rune"] {
                let k = format!("{grp}|{local_tpl}");
                if let Some(id) = self.by_group_template.get(&k) {
                    return Some(id.clone());
                }
            }
        }
        let primary = format!("{}|{}", kind.group_key(), template);
        if let Some(id) = self.by_group_template.get(&primary) {
            return Some(id.clone());
        }
        for grp in [
            "explicit",
            "implicit",
            "fractured",
            "enchant",
            "rune",
            "desecrated",
            "crafted",
            "skill",
        ] {
            let k = format!("{grp}|{template}");
            if let Some(id) = self.by_group_template.get(&k) {
                return Some(id.clone());
            }
        }
        // Fallback for singular/plural mismatches in GGG stats (e.g. "has # charm slots" -> "has # charm slot")
        if let Some(singular) = template.strip_suffix('s') {
            let primary_s = format!("{}|{singular}", kind.group_key());
            if let Some(id) = self.by_group_template.get(&primary_s) {
                return Some(id.clone());
            }
            for grp in ["explicit", "implicit", "fractured", "enchant", "rune", "desecrated", "crafted", "skill"] {
                let k = format!("{grp}|{singular}");
                if let Some(id) = self.by_group_template.get(&k) {
                    return Some(id.clone());
                }
            }
        }
        None
    }

    pub fn bind_item_mods(&self, item: &mut ParsedItem) {
        let is_local = is_local_equipment_class(&item.item_class);
        let is_tablet = item.item_class.to_ascii_lowercase().contains("tablet")
            || item.base_type.to_ascii_lowercase().contains("tablet");
        let is_waystone = item.item_class.to_ascii_lowercase().contains("waystone")
            || item.base_type.to_ascii_lowercase().contains("waystone");
        for m in &mut item.mods {
            if m.stat_id.is_some() {
                continue; // Pseudo stats already have their official GGG ID
            }
            if is_waystone {
                let waystone_override = match m.template.as_str() {
                    "monster level: #" | "waystone tier: #" => Some("map.map_tier"),
                    "revives available: #" => Some("map.map_revives"),
                    "item rarity: #%" => Some("map.map_iir"),
                    "monster rarity: #%" => Some("map.map_rare_monsters"),
                    "monster effectiveness: #%" => Some("map.map_magic_monsters"),
                    "waystone drop chance: #%" => Some("map.map_bonus"),
                    "pack size: #%" | "monster pack size: #%" | "waystone packsize: #%" => {
                        Some("map.map_packsize")
                    }
                    _ => None,
                };
                if let Some(id) = waystone_override {
                    m.stat_id = Some(id.to_string());
                    if m.kind == ModKind::Explicit {
                        m.enabled = true;
                        m.is_primary = true;
                    }
                    continue;
                }
            }
            if is_tablet {
                let tablet_override = match m.template.as_str() {
                    "map contains # additional strongboxes"
                    | "map contains an additional strongbox" => Some("explicit.stat_3040603554"),
                    "map contains # additional shrines"
                    | "map contains an additional shrine" => Some("explicit.stat_3042527515"),
                    "map contains # additional essences"
                    | "map contains an additional essence" => Some("explicit.stat_2162684861"),
                    "map contains # additional azmeri spirits"
                    | "map contains # additional azmeri spirit"
                    | "map contains an additional azmeri spirit" => Some("explicit.stat_775597083"),
                    _ => None,
                };
                if let Some(id) = tablet_override {
                    m.stat_id = Some(id.to_string());
                    continue;
                }
            }
            m.stat_id = self.resolve_mod(m.kind, &m.template, is_local);
            if let Some(ref sid) = m.stat_id {
                if is_waystone {
                    m.enabled = false;
                    m.is_primary = false;
                }
                if self.no_value_stats.contains(sid)
                    || m.template
                        == "every # seconds, gain a random non-damaging shrine buff for # seconds"
                {
                    m.value = None;
                    m.min_filter = None;
                }
            } else {
                m.enabled = false;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ItemsCacheFile {
    updated_at_unix: u64,
    #[serde(default)]
    cache_version: u32,
    base_types_desc: Vec<String>,
}

/// Cached catalog of official PoE 2 base item types from `api/trade2/data/items`.
/// Used to extract the exact base type from Magic item names (e.g. "Devastating Warmonger Bow of Unmaking" -> "Warmonger Bow").
#[derive(Debug, Default)]
pub struct Trade2ItemsDb {
    pub base_types_desc: Vec<String>,
}

impl Trade2ItemsDb {
    pub fn load_or_fetch() -> Self {
        let path = app_dir().join("trade2_items_cache.json");
        if path.exists() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(file) = serde_json::from_str::<ItemsCacheFile>(&raw) {
                    if file.cache_version >= 1
                        && now_unix().saturating_sub(file.updated_at_unix) < STATS_CACHE_TTL_SECS
                        && !file.base_types_desc.is_empty()
                    {
                        return Self {
                            base_types_desc: file.base_types_desc,
                        };
                    }
                }
            }
        }
        Self::fetch_and_save().unwrap_or_default()
    }

    fn fetch_and_save() -> Result<Self, String> {
        let client = Client::builder()
            .user_agent(TRADE_UA)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("HTTP client: {e}"))?;
        let resp = client
            .get("https://www.pathofexile.com/api/trade2/data/items")
            .header("Accept", "application/json")
            .send()
            .map_err(|e| format!("Trade 2 items fetch: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Trade 2 items HTTP {}", resp.status()));
        }
        let body: Value = resp.json().map_err(|e| format!("JSON items: {e}"))?;
        let mut set = std::collections::HashSet::new();
        if let Some(groups) = body.get("result").and_then(|v| v.as_array()) {
            for g in groups {
                if let Some(entries) = g.get("entries").and_then(|v| v.as_array()) {
                    for e in entries {
                        if let Some(t) = e.get("type").and_then(|v| v.as_str()) {
                            let trimmed = t.trim();
                            if !trimmed.is_empty() {
                                set.insert(trimmed.to_string());
                            }
                        }
                    }
                }
            }
        }
        let mut list: Vec<String> = set.into_iter().collect();
        list.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        let cache = ItemsCacheFile {
            updated_at_unix: now_unix(),
            cache_version: 1,
            base_types_desc: list.clone(),
        };
        if let Ok(json_str) = serde_json::to_string(&cache) {
            let _ = fs::write(app_dir().join("trade2_items_cache.json"), json_str);
        }
        Ok(Self {
            base_types_desc: list,
        })
    }

    pub fn resolve_magic_base_type(&self, full_name: &str) -> Option<String> {
        let trimmed = full_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        for bt in &self.base_types_desc {
            if let Some(idx) = trimmed.find(bt.as_str()) {
                let left_ok = idx == 0 || trimmed.as_bytes()[idx - 1] == b' ';
                let right_idx = idx + bt.len();
                let right_ok =
                    right_idx == trimmed.len() || trimmed.as_bytes()[right_idx] == b' ';
                if left_ok && right_ok {
                    return Some(bt.clone());
                }
            }
        }
        None
    }

    pub fn resolve_magic_item(&self, item: &mut ParsedItem) {
        if item.rarity == ItemRarity::Magic && !item.unidentified {
            if let Some(bt) = self.resolve_magic_base_type(&item.base_type) {
                item.base_type = bt;
            }
        }
    }
}

/// Maps PoE 2 `Item Class` header to GGG Trade 2 `type_filters.filters.category.option`.
pub fn item_class_to_trade_category(item_class: &str) -> Option<&'static str> {
    let low = item_class.trim().to_ascii_lowercase();
    if low.contains("bow") && !low.contains("crossbow") {
        Some("weapon.bow")
    } else if low.contains("crossbow") {
        Some("weapon.crossbow")
    } else if low.contains("quarterstaff") || low.contains("quarterstaves") {
        Some("weapon.warstaff")
    } else if low.contains("staff") || low.contains("staves") {
        Some("weapon.staff")
    } else if low.contains("wand") {
        Some("weapon.wand")
    } else if low.contains("sceptre") {
        Some("weapon.sceptre")
    } else if low.contains("one hand mace") {
        Some("weapon.onemace")
    } else if low.contains("two hand mace") {
        Some("weapon.twomace")
    } else if low.contains("spear") {
        Some("weapon.spear")
    } else if low.contains("body armour") {
        Some("armour.chest")
    } else if low.contains("helmet") {
        Some("armour.helmet")
    } else if low.contains("glove") {
        Some("armour.gloves")
    } else if low.contains("boot") {
        Some("armour.boots")
    } else if low.contains("shield") || low.contains("buckler") {
        Some("armour.shield")
    } else if low.contains("focus") || low.contains("foci") {
        Some("armour.focus")
    } else if low.contains("quiver") {
        Some("armour.quiver")
    } else if low.contains("ring") {
        Some("accessory.ring")
    } else if low.contains("amulet") {
        Some("accessory.amulet")
    } else if low.contains("belt") {
        Some("accessory.belt")
    } else if low.contains("jewel") {
        Some("jewel")
    } else if low.contains("waystone") {
        Some("map.waystone")
    } else {
        None
    }
}

/// Builds the official Trade 2 JSON search payload for a single parsed item + 3 dropdown options.
pub fn build_item_search_payload(item: &ParsedItem, opts: SearchOptions) -> Value {
    let mut query = serde_json::Map::new();
    query.insert("status".into(), json!({ "option": opts.mode.api_status() }));

    if item.unidentified {
        // Unidentified items only have a base type in clipboard — never send `name == base_type`
        // (Trade 2 returns HTTP 400). When the user selected a specific unique candidate (e.g.
        // "Pale Sovereign's Demand"), Trade 2 DOES accept `name` + `type` + `identified: "false"`.
        if let Some(ref uname) = item.selected_unique_name {
            if !uname.is_empty() && uname != &item.base_type {
                query.insert("name".into(), json!(uname));
            }
        }
        if !item.base_type.is_empty() {
            query.insert("type".into(), json!(item.base_type));
        }
    } else {
        match item.rarity {
            ItemRarity::Unique => {
                if !item.name.is_empty() && item.name != item.base_type {
                    query.insert("name".into(), json!(item.name));
                }
                if !item.base_type.is_empty() {
                    query.insert("type".into(), json!(item.base_type));
                }
            }
            ItemRarity::Currency | ItemRarity::Gem => {
                if !item.base_type.is_empty() {
                    query.insert("type".into(), json!(item.base_type));
                }
            }
            _ => {
                if item.filter_base && !item.base_type.is_empty() {
                    query.insert("type".into(), json!(item.base_type));
                }
            }
        }
    }

    let mut filters = serde_json::Map::new();

    // Type / category / rarity / ilvl / quality
    let mut type_inner = serde_json::Map::new();
    if item.unidentified {
        if let Some(ropt) = item.rarity.api_option() {
            type_inner.insert("rarity".into(), json!({ "option": ropt }));
        }
    } else {
        if item.rarity != ItemRarity::Unique && !item.filter_base {
            if let Some(cat) = item_class_to_trade_category(&item.item_class) {
                type_inner.insert("category".into(), json!({ "option": cat }));
            }
        }
        if item.rarity != ItemRarity::Unique {
            if let Some(ropt) = item.filter_rarity.api_option() {
                type_inner.insert("rarity".into(), json!({ "option": ropt }));
            }
        }
    }
    if item.filter_ilvl {
        if let Some(ilvl) = item.ilvl {
            type_inner.insert("ilvl".into(), json!({ "min": ilvl }));
        }
    }
    if item.filter_quality {
        if let Some(q) = item.quality {
            type_inner.insert("quality".into(), json!({ "min": q }));
        }
    }
    if !type_inner.is_empty() {
        filters.insert("type_filters".into(), json!({ "filters": type_inner }));
    }

    // Equipment filters (DPS, Armour, Evasion, ES, Rune Sockets)
    let mut eq_inner = serde_json::Map::new();
    if item.filter_dps {
        if let Some(dps) = item.min_dps.or(item.total_dps) {
            eq_inner.insert("dps".into(), json!({ "min": dps }));
        }
    }
    if item.filter_armour {
        if let Some(ar) = item.min_armour.or(item.armour) {
            eq_inner.insert("ar".into(), json!({ "min": ar }));
        }
    }
    if item.filter_evasion {
        if let Some(ev) = item.min_evasion.or(item.evasion) {
            eq_inner.insert("ev".into(), json!({ "min": ev }));
        }
    }
    if item.filter_es {
        if let Some(es) = item.min_es.or(item.energy_shield) {
            eq_inner.insert("es".into(), json!({ "min": es }));
        }
    }
    if item.filter_sockets {
        if let Some(rs) = item.rune_sockets {
            eq_inner.insert("rune_sockets".into(), json!({ "min": rs }));
        }
    }
    if !eq_inner.is_empty() {
        filters.insert("equipment_filters".into(), json!({ "filters": eq_inner }));
    }

    // Misc filters (Identified, Corrupted, Cultivated Vaal Unique)
    let mut misc_inner = serde_json::Map::new();
    match item.filter_identified {
        IdentifiedFilter::Unidentified => {
            misc_inner.insert("identified".into(), json!({ "option": "false" }));
        }
        IdentifiedFilter::Identified => {
            misc_inner.insert("identified".into(), json!({ "option": "true" }));
        }
        IdentifiedFilter::Any => {}
    }
    match item.filter_corrupted {
        CorruptedFilter::Yes => {
            misc_inner.insert("corrupted".into(), json!({ "option": "true" }));
        }
        CorruptedFilter::No => {
            misc_inner.insert("corrupted".into(), json!({ "option": "false" }));
        }
        CorruptedFilter::Any => {}
    }
    if item.filter_mutated {
        misc_inner.insert("mutated".into(), json!({ "option": "true" }));
    }
    if !misc_inner.is_empty() {
        filters.insert("misc_filters".into(), json!({ "filters": misc_inner }));
    }

    // Trade filters (Currency + Indexed Time + Collapse listings by account like Exiled Exchange 2)
    let mut trade_inner = serde_json::Map::new();
    trade_inner.insert("collapse".into(), json!({ "option": "true" }));
    if let Some(cur_opt) = opts.currency.api_option() {
        trade_inner.insert("price".into(), json!({ "option": cur_opt }));
    }
    if let Some(idx_opt) = opts.indexed.api_option() {
        trade_inner.insert("indexed".into(), json!({ "option": idx_opt }));
    }
    if !trade_inner.is_empty() {
        filters.insert("trade_filters".into(), json!({ "filters": trade_inner }));
    }

    // Stat filters & Waystone map_filters
    let mut stat_filters = Vec::new();
    let mut map_inner = serde_json::Map::new();
    for m in &item.mods {
        if !m.enabled {
            continue;
        }
        let Some(ref sid) = m.stat_id else {
            continue;
        };
        if let Some(field) = sid.strip_prefix("map.") {
            if let Some(min_v) = m.min_filter {
                let v = if field == "map_tier"
                    && m.template.contains("monster level")
                    && min_v >= 65.0
                {
                    (min_v - 64.0).max(1.0)
                } else {
                    min_v
                };
                map_inner.insert(field.to_string(), json!({ "min": v }));
            }
            continue;
        }
        if let Some(min_v) = m.min_filter {
            stat_filters.push(json!({
                "id": sid,
                "value": { "min": min_v }
            }));
        } else {
            stat_filters.push(json!({ "id": sid }));
        }
    }
    if !map_inner.is_empty() {
        filters.insert("map_filters".into(), json!({ "filters": map_inner }));
    }
    if let Some(ep) = item.filter_empty_prefixes {
        if ep > 0 {
            stat_filters.push(json!({
                "id": "pseudo.pseudo_number_of_empty_prefix_mods",
                "value": { "min": ep }
            }));
        }
    }
    if let Some(es) = item.filter_empty_suffixes {
        if es > 0 {
            stat_filters.push(json!({
                "id": "pseudo.pseudo_number_of_empty_suffix_mods",
                "value": { "min": es }
            }));
        }
    }
    if !stat_filters.is_empty() {
        query.insert(
            "stats".into(),
            json!([{ "type": "and", "filters": stat_filters }]),
        );
    }

    if !filters.is_empty() {
        query.insert("filters".into(), Value::Object(filters));
    }

    json!({
        "query": Value::Object(query),
        "sort": { "price": "asc" }
    })
}

fn listing_to_div(lst: &MarketListing, rates: &CurrencyRates) -> Option<f64> {
    if lst.price_amount <= 0.0 {
        return None;
    }
    let ex_per_div = rates.exalted_per_divine.max(1.0);
    let cha_per_div = rates.chaos_per_divine.max(1.0);
    match lst.price_currency.as_str() {
        "div" => Some(lst.price_amount),
        "ex" => Some(lst.price_amount / ex_per_div),
        "cha" => Some(lst.price_amount / cha_per_div),
        _ => None,
    }
}

/// Generates a concise, deterministic Spanish explanation of why a Rare/Unique item
/// does not sell in the next higher price bracket, based on its actual PoE 2 stats.
pub fn explain_why_not_more(item: &ParsedItem, top_label: &str) -> String {
    let mut reasons: Vec<&'static str> = Vec::new();
    let cls = item.item_class.to_ascii_lowercase();

    let has_mod = |needle: &str| {
        item.mods
            .iter()
            .any(|m| m.kind != ModKind::Pseudo && m.template.contains(needle))
    };
    let res_count = item
        .mods
        .iter()
        .filter(|m| {
            m.kind != ModKind::Pseudo
                && (m.template.contains("fire resistance")
                    || m.template.contains("cold resistance")
                    || m.template.contains("lightning resistance")
                    || m.template.contains("all elemental resistance"))
        })
        .count();
    let has_chaos = has_mod("chaos resistance");
    let has_life = has_mod("maximum life");
    let has_es = has_mod("maximum energy shield");
    let has_ms = has_mod("movement speed");
    let ms_val = item
        .mods
        .iter()
        .find(|m| m.template.contains("movement speed"))
        .and_then(|m| m.value)
        .unwrap_or(0.0);
    let low_tiers = item
        .mods
        .iter()
        .filter(|m| {
            m.tier_label
                .as_deref()
                .and_then(|t| t[1..].parse::<u32>().ok())
                .map_or(false, |n| n >= 4)
        })
        .count();

    if item.corrupted {
        reasons.push("es corrupto (sin margen para crafteo ni sockets extra)");
    }
    if let Some(ilvl) = item.ilvl {
        if ilvl < 80 && item.rarity == ItemRarity::Rare {
            reasons.push("iLvL < 80 (limita los tiers T1)");
        }
    }

    if cls.contains("boot") {
        if !has_ms || ms_val < 25.0 {
            reasons.push("le falta ≥30% velocidad de movimiento");
        }
        if !has_chaos && res_count < 2 {
            reasons.push("le falta una resistencia extra o Caos");
        }
    } else if cls.contains("amulet") {
        if !has_mod("level of all") && !has_mod("spirit") {
            reasons.push("le falta +Nivel de habilidades o Espíritu");
        }
    } else if cls.contains("ring") || cls.contains("belt") {
        if !has_life && !has_es {
            reasons.push("le falta Vida máxima o Escudo de energía");
        }
        if !has_chaos && res_count < 2 {
            reasons.push("le falta Caos o doble resistencia alta");
        }
    } else if cls.contains("body armour")
        || cls.contains("helmet")
        || cls.contains("glove")
        || cls.contains("shield")
    {
        if !has_life && !has_es {
            reasons.push("le falta Vida o Escudo de energía alto");
        }
        if !has_chaos && res_count < 2 {
            reasons.push("le falta una 3.ª resistencia o Caos");
        }
    } else if item.total_dps.is_some() {
        if !has_mod("critical") && !has_mod("attack speed") && !has_mod("level of all") {
            reasons.push("le falta velocidad de ataque, crítico o +Nivel");
        }
    }

    if low_tiers >= 2 && reasons.len() < 3 {
        reasons.push("tiene varios afijos de tier medio/bajo (T4+)");
    }

    if reasons.is_empty() {
        format!(
            "Por qué no vale {top_label}: pieza sólida en su rango; para subir de tramo necesitaría tiers T1 y Chaos Res o afijo premium."
        )
    } else {
        let joined = reasons.into_iter().take(2).collect::<Vec<_>>().join(" y ");
        format!("Por qué no vale {top_label}: {joined}.")
    }
}

/// Parses `indexed_ago` strings like `"30m"`, `"4h"`, `"2d"`, `"45s"` into hours.
pub fn parse_indexed_hours(indexed_ago: &str) -> Option<f64> {
    let t = indexed_ago.trim().to_ascii_lowercase();
    if t.is_empty() || t == "-" {
        return None;
    }
    if let Some(s) = t.strip_suffix('s') {
        return s.trim().parse::<f64>().ok().map(|v| v / 3600.0);
    }
    if let Some(m) = t.strip_suffix('m') {
        return m.trim().parse::<f64>().ok().map(|v| v / 60.0);
    }
    if let Some(h) = t.strip_suffix('h') {
        return h.trim().parse::<f64>().ok();
    }
    if let Some(d) = t.strip_suffix('d') {
        return d.trim().parse::<f64>().ok().map(|v| v * 24.0);
    }
    None
}

/// Extracts total DPS (and physical DPS) from a `MarketListing`'s `properties` strings.
fn extract_listing_dps(props: &[String]) -> Option<f64> {
    let mut phys_avg = 0.0f64;
    let mut ele_avg = 0.0f64;
    let mut aps = 0.0f64;
    for p in props {
        let low = p.to_ascii_lowercase();
        if let Some(rest) = p.split_once(':').map(|(_, r)| r) {
            if low.starts_with("physical damage") {
                phys_avg = parse_damage_ranges_avg(rest);
            } else if low.starts_with("elemental damage")
                || low.starts_with("fire damage")
                || low.starts_with("cold damage")
                || low.starts_with("lightning damage")
                || low.starts_with("chaos damage")
            {
                ele_avg += parse_damage_ranges_avg(rest);
            } else if low.starts_with("attacks per second") {
                if let Some(v) = parse_first_f64(rest) {
                    aps = v;
                }
            }
        }
    }
    if (phys_avg + ele_avg) > 0.0 && aps > 0.0 {
        Some((phys_avg + ele_avg) * aps)
    } else {
        None
    }
}

fn format_div_short(v: f64) -> String {
    let rounded = (v * 10.0).round() / 10.0;
    if rounded >= 10.0 || rounded.fract().abs() < 0.05 {
        format!("{:.0}", rounded.round())
    } else {
        format!("{:.1}", rounded)
    }
}

fn weighted_median(pairs: &[(f64, f64)]) -> f64 {
    if pairs.is_empty() {
        return 0.0;
    }
    let total_w: f64 = pairs.iter().map(|(_, w)| *w).sum();
    if total_w <= 0.0 {
        return pairs[pairs.len() / 2].0;
    }
    let target = total_w * 0.5;
    let mut cum = 0.0;
    for &(price, w) in pairs {
        cum += w;
        if cum >= target {
            return price;
        }
    }
    pairs.last().unwrap().0
}

#[derive(Debug, Clone)]
struct ScoredComparable {
    price_div: f64,
    similarity: f64,
}

/// Computes the "Precio recomendado de venta" box using:
/// 1) Comparability filter (same base, ilvl ±5, quality ±5, key mods >= 90%, DPS ±10%, Instant Buyout & <= 48h)
/// 2) Outlier removal (discard > 3x lower-quartile median and > 72h dead listings)
/// 3) Similarity scoring (0.4 DPS + 0.3 key rolls + 0.2 freshness + 0.1 state)
/// 4) Similarity-weighted median of the 10 cheapest comparables (never arithmetic mean of all listings)
pub fn estimate_market_value(
    item: &ParsedItem,
    listings: &[MarketListing],
    rates: &CurrencyRates,
) -> Option<PriceEstimate> {
    let item_dps = item.total_dps.or(item.phys_dps);
    let item_fractured = item.mods.iter().any(|m| m.kind == ModKind::Fractured);
    let item_sockets = item.rune_sockets.unwrap_or(0) as usize;
    let key_mods: Vec<&ParsedMod> = item
        .mods
        .iter()
        .filter(|m| m.enabled && m.kind != ModKind::Pseudo)
        .collect();

    struct Candidate {
        price_div: f64,
        age_hours: f64,
        dps_sim: f64,
        roll_sim: f64,
        state_sim: f64,
    }

    let mut candidates = Vec::new();
    let mut stale_candidates: Vec<Candidate> = Vec::new();
    for l in listings {
        let Some(price_div) = listing_to_div(l, rates) else {
            continue;
        };
        if !l.is_ange {
            continue;
        }
        let age_hours = parse_indexed_hours(&l.indexed_ago).unwrap_or(24.0);
        // Same base
        if !item.base_type.is_empty()
            && !l.item_base.is_empty()
            && !l.item_base.eq_ignore_ascii_case(&item.base_type)
        {
            continue;
        }
        // ilvl ±5
        if let (Some(ii), Some(li)) = (item.ilvl, l.ilvl) {
            if li.abs_diff(ii) > 5 {
                continue;
            }
        }
        // Similar quality (±5)
        if let (Some(iq), Some(lq)) = (item.quality, l.quality) {
            if lq.abs_diff(iq) > 5 {
                continue;
            }
        }
        // DPS within ±10%
        let dps_sim = if let Some(idps) = item_dps.filter(|&d| d > 0.0) {
            if let Some(ldps) = extract_listing_dps(&l.properties) {
                if (ldps - idps).abs() > idps * 0.10 {
                    continue;
                }
                (1.0 - ((ldps - idps).abs() / (idps * 0.15))).clamp(0.0, 1.0)
            } else {
                0.7
            }
        } else {
            1.0
        };

        // Mandatory key mods with roll >= 90% of valued item
        let l_has_mods = !l.implicit_mods.is_empty() || !l.explicit_mods.is_empty();
        let mut roll_sum = 0.0;
        let mut roll_cnt = 0usize;
        let mut missing_key = false;
        if l_has_mods && !key_mods.is_empty() {
            for km in &key_mods {
                let matched = l
                    .implicit_mods
                    .iter()
                    .chain(l.explicit_mods.iter())
                    .find(|lm| {
                        let lt = normalize_mod_template(&lm.text);
                        lt == km.template
                            || lt.contains(&km.template)
                            || km.template.contains(&lt)
                    });
                let Some(lm) = matched else {
                    missing_key = true;
                    break;
                };
                if let Some(tv) = km.value.filter(|&v| v > 0.0) {
                    if let Some(lv) = extract_mod_value(&lm.text) {
                        if lv < tv * 0.90 {
                            missing_key = true;
                            break;
                        }
                        let diff_ratio = ((lv - tv).abs() / tv.max(1.0)).min(1.0);
                        roll_sum += (1.0 - diff_ratio).clamp(0.0, 1.0);
                        roll_cnt += 1;
                    }
                } else {
                    roll_sum += 1.0;
                    roll_cnt += 1;
                }
            }
        }
        if missing_key {
            continue;
        }
        let roll_sim = if roll_cnt > 0 {
            roll_sum / roll_cnt as f64
        } else {
            1.0
        };

        // Same state (fractured, corrupted, sockets)
        let l_fractured = l
            .explicit_mods
            .iter()
            .any(|m| m.tier.as_deref().map_or(false, |t| t.starts_with('F')));
        let mut state_pts = 0.0;
        if l.corrupted == item.corrupted {
            state_pts += 1.0;
        }
        if l_fractured == item_fractured {
            state_pts += 1.0;
        }
        if l.rune_sockets == item_sockets {
            state_pts += 1.0;
        }
        let state_sim = state_pts / 3.0;

        let cand = Candidate {
            price_div,
            age_hours,
            dps_sim,
            roll_sim,
            state_sim,
        };
        if age_hours <= 48.0 {
            candidates.push(cand);
        } else {
            stale_candidates.push(cand);
        }
    }

    // If no <=48h comparables exist, allow 48–72h comparables with low weight
    let used_stale_fallback = candidates.is_empty();
    if used_stale_fallback {
        candidates.extend(stale_candidates.iter().filter(|c| c.age_hours <= 72.0).map(|c| Candidate {
            price_div: c.price_div,
            age_hours: c.age_hours,
            dps_sim: c.dps_sim,
            roll_sim: c.roll_sim,
            state_sim: c.state_sim,
        }));
    }

    if candidates.is_empty() {
        return None;
    }

    // 2) Sort by price ascending & clean outliers (> 3x lower-quartile median, > 72h)
    candidates.sort_by(|a, b| a.price_div.total_cmp(&b.price_div));
    let q1_len = ((candidates.len() + 3) / 4).max(1);
    let q1_median = if q1_len % 2 == 0 {
        (candidates[q1_len / 2 - 1].price_div + candidates[q1_len / 2].price_div) * 0.5
    } else {
        candidates[q1_len / 2].price_div
    };
    let outlier_cap = q1_median * 3.0;

    let mut clean: Vec<ScoredComparable> = candidates
        .into_iter()
        .filter(|c| c.age_hours <= 72.0 && c.price_div <= outlier_cap)
        .map(|c| {
            let fresh_sim = ((48.0 - c.age_hours.clamp(0.0, 48.0)) / 48.0).clamp(0.0, 1.0);
            let sim = (0.4 * c.dps_sim + 0.3 * c.roll_sim + 0.2 * fresh_sim + 0.1 * c.state_sim)
                .clamp(0.01, 1.0);
            ScoredComparable {
                price_div: c.price_div,
                similarity: sim,
            }
        })
        .collect();

    if clean.is_empty() {
        return None;
    }

    // 3) Take up to 10 cheapest comparables
    clean.sort_by(|a, b| a.price_div.total_cmp(&b.price_div));
    let n = clean.len();
    let min_div = clean[0].price_div;
    let max_div = clean[n - 1].price_div;
    let top10 = &clean[..n.min(10)];
    let m = top10.len();

    let pairs: Vec<(f64, f64)> = top10.iter().map(|c| (c.price_div, c.similarity)).collect();
    let raw_market_div = weighted_median(&pairs);

    // 4) Factor in days unsold on competing listings (>= 48h at or below ~market price):
    // if multiple similar listings have been sitting unsold for 2+ days, discount to undercut them.
    let stale_unsold_count = stale_candidates
        .iter()
        .filter(|c| c.price_div <= raw_market_div * 1.15)
        .count();
    let stale_discount = if stale_unsold_count >= 2 {
        (1.0 - (stale_unsold_count as f64 * 0.04).min(0.20)).max(0.80)
    } else {
        1.0
    };
    let market_div = raw_market_div * stale_discount;
    let quick_div = market_div * 0.9;
    let p25_div = top10[m / 4].price_div;
    let patient_div = top10[(m * 3 / 4).min(m - 1)].price_div;

    let dispersion = if p25_div > 0.0 {
        patient_div / p25_div
    } else {
        99.0
    };
    let confidence = if used_stale_fallback || n < 5 {
        "baja"
    } else if n >= 10 && dispersion < 1.5 {
        "alta"
    } else {
        "media"
    };

    let stale_tag = if stale_unsold_count >= 2 {
        format!(" · {stale_unsold_count} comp. ≥2d")
    } else {
        String::new()
    };

    let (u_div, u_ex, _) = crate::theme::active_currency_format().labels();
    let ex_per_div = rates.exalted_per_divine.max(1.0);
    if market_div >= 0.45 {
        let m_str = format_div_short(market_div);
        let q_str = format_div_short(quick_div);
        let p_str = format_div_short(patient_div);
        let a_str = format_div_short(min_div);
        let b_str = format_div_short(max_div);

        let rec_text = if confidence == "baja" {
            format!("{a_str}–{b_str} {u_div}")
        } else {
            format!("{m_str} {u_div}")
        };
        let quick_text = if confidence == "baja" {
            format!("Venta rápida {q_str} {u_div} · Paciente {p_str} {u_div} (confianza baja){stale_tag}")
        } else {
            format!("Venta rápida {q_str} {u_div} · Paciente {p_str} {u_div}{stale_tag}")
        };
        let copy_num = if confidence == "baja" {
            format_div_short(market_div)
        } else {
            m_str.clone()
        };
        let top_lbl = format!("{b_str} {u_div}");

        Some(PriceEstimate {
            headline: format!("≈ {rec_text}"),
            recommended_text: rec_text,
            quick_sell_text: quick_text,
            cluster_text: format!(
                "Basado en {n} comp. entre {a_str} y {b_str} {u_div}; suelo {a_str} {u_div}"
            ),
            comparables: n,
            min_div,
            max_div,
            floor_div: min_div,
            confidence,
            copy_price_text: format!("~b/o {copy_num} divine"),
            why_not_more: explain_why_not_more(item, &top_lbl),
        })
    } else {
        let rec_ex = (market_div * ex_per_div).round().max(1.0);
        let quick_ex = (quick_div * ex_per_div).round().max(1.0);
        let patient_ex = (patient_div * ex_per_div).round().max(1.0);
        let min_ex = (min_div * ex_per_div).round().max(1.0);
        let max_ex = (max_div * ex_per_div).round().max(1.0);

        let rec_text = if confidence == "baja" {
            format!("{min_ex:.0}–{max_ex:.0} {u_ex}")
        } else {
            format!("{rec_ex:.0} {u_ex}")
        };
        let quick_text = if confidence == "baja" {
            format!("Venta rápida {quick_ex:.0} {u_ex} · Paciente {patient_ex:.0} {u_ex} (confianza baja){stale_tag}")
        } else {
            format!("Venta rápida {quick_ex:.0} {u_ex} · Paciente {patient_ex:.0} {u_ex}{stale_tag}")
        };
        let top_lbl = format!("{max_ex:.0} {u_ex}");

        Some(PriceEstimate {
            headline: format!("≈ {rec_text}"),
            recommended_text: rec_text,
            quick_sell_text: quick_text,
            cluster_text: format!(
                "Basado en {n} comp. entre {min_ex:.0} y {max_ex:.0} {u_ex}; suelo {min_ex:.0} {u_ex}"
            ),
            comparables: n,
            min_div,
            max_div,
            floor_div: min_div,
            confidence,
            copy_price_text: format!("~b/o {:.0} exalted", rec_ex),
            why_not_more: explain_why_not_more(item, &top_lbl),
        })
    }
}

/// Copies a UTF-16 string to the Windows clipboard (used by the "Copiar precio" button).
pub fn copy_text_to_clipboard(text: &str) -> bool {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        let ok = if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                SetClipboardData(13, windows::Win32::Foundation::HANDLE(hmem.0)).is_ok()
            } else {
                false
            }
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

fn format_indexed_ago(iso: &str) -> String {
    if iso.len() < 19 {
        return "-".to_string();
    }
    let y: i64 = iso[0..4].parse().unwrap_or(2026);
    let mo: i64 = iso[5..7].parse().unwrap_or(1);
    let d: i64 = iso[8..10].parse().unwrap_or(1);
    let hh: i64 = iso[11..13].parse().unwrap_or(0);
    let mm: i64 = iso[14..16].parse().unwrap_or(0);
    let ss: i64 = iso[17..19].parse().unwrap_or(0);
    let y_adj = if mo <= 2 { y - 1 } else { y };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let m_adj = if mo > 2 { mo - 3 } else { mo + 9 };
    let doy = (153 * m_adj + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let ts = (days * 86400 + hh * 3600 + mm * 60 + ss).max(0) as u64;
    let diff = now_unix().saturating_sub(ts);
    if diff < 60 {
        format!("{diff}s")
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86400 {
        format!("{}h", diff / 3600)
    } else {
        format!("{}d", diff / 86400)
    }
}

fn short_currency(cur: &str) -> String {
    match cur.trim().to_ascii_lowercase().as_str() {
        "divine" => "div".to_string(),
        "exalted" => "ex".to_string(),
        "chaos" => "cha".to_string(),
        "alch" => "alch".to_string(),
        "annul" => "annul".to_string(),
        "mirror" => "mir".to_string(),
        other => other.to_string(),
    }
}

/// Cleans GGG PoE 2 glossary markup:
/// `"[EnergyShield|Energy Shield]"` -> `"Energy Shield"`, `"[Armour]"` -> `"Armour"`.
pub fn clean_poe2_markup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let display = inner.rsplit('|').next().unwrap_or(&inner);
                out.push_str(display);
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.trim().to_string()
}

/// Extracts mods from PoE 2 fetch JSON, supporting BOTH plain strings and
/// PoE 2's structured objects `{ "description": "...", "mods": [{ "tier": "P2" }] }`.
fn extract_preview_mods(obj: &Value, key: &str) -> Vec<PreviewModLine> {
    let mut out = Vec::new();
    let Some(arr) = obj.get(key).and_then(|v| v.as_array()) else {
        return out;
    };
    for entry in arr {
        if let Some(s) = entry.as_str() {
            let txt = clean_poe2_markup(s);
            if !txt.is_empty() {
                out.push(PreviewModLine { tier: None, text: txt });
            }
        } else if let Some(desc) = entry.get("description").and_then(|v| v.as_str()) {
            let txt = clean_poe2_markup(desc);
            if txt.is_empty() {
                continue;
            }
            let tiers: Vec<String> = entry
                .get("mods")
                .and_then(|v| v.as_array())
                .map(|ms| {
                    ms.iter()
                        .filter_map(|m| m.get("tier").and_then(|t| t.as_str()).map(str::to_string))
                        .filter(|t| !t.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let tier = if tiers.is_empty() {
                None
            } else {
                Some(tiers.join("+"))
            };
            out.push(PreviewModLine { tier, text: txt });
        }
    }
    out
}

fn extract_properties_from_item_json(item: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(props) = item.get("properties").and_then(|v| v.as_array()) else {
        return out;
    };
    for p in props {
        let Some(raw_name) = p.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = clean_poe2_markup(raw_name);
        if name.is_empty() {
            continue;
        }
        let vals: Vec<String> = p
            .get("values")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|pair| {
                        pair.as_array()
                            .and_then(|a| a.first())
                            .and_then(|s| s.as_str())
                            .map(clean_poe2_markup)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if vals.is_empty() {
            out.push(name);
        } else {
            out.push(format!("{name}: {}", vals.join(", ")));
        }
    }
    out
}

fn extract_quality_from_item_json(item: &Value) -> Option<u32> {
    let props = item.get("properties")?.as_array()?;
    for p in props {
        let name = p
            .get("name")
            .and_then(|v| v.as_str())
            .map(clean_poe2_markup)
            .unwrap_or_default();
        if name.eq_ignore_ascii_case("Quality") {
            let val = p
                .get("values")?
                .as_array()?
                .first()?
                .as_array()?
                .first()?
                .as_str()?;
            return parse_first_u32(val);
        }
    }
    None
}

/// Phase 2: Executes a live Trade 2 search + fetch (up to 20 listings) and estimates market value.
pub fn parse_rate_limit_error(err: &str) -> Option<(u64, &str)> {
    let rest = err.strip_prefix("RATE_LIMIT:")?;
    let (secs_str, msg) = rest.split_once(':')?;
    let secs = secs_str.parse::<u64>().ok()?;
    Some((secs, msg))
}

fn extract_rate_limit_wait(headers: &reqwest::header::HeaderMap, default_429: u64) -> u64 {
    if let Some(ra) = headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return ra.max(1);
    }
    let rec = crate::stash_api::recommended_wait_secs(headers);
    if rec > 0 {
        rec
    } else {
        default_429
    }
}

pub fn query_trade2_for_item(
    item: &ParsedItem,
    league: &str,
    opts: SearchOptions,
    rates: &CurrencyRates,
) -> Result<TradeSearchResult, String> {
    let client = Client::builder()
        .user_agent(TRADE_UA)
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Error HTTP: {e}"))?;

    let url = format!(
        "https://www.pathofexile.com/api/trade2/search/poe2/{}",
        url_encode(league)
    );
    let payload = build_item_search_payload(item, opts);
    let resp = client
        .post(&url)
        .header("Accept", "application/json")
        .json(&payload)
        .send()
        .map_err(|e| format!("Error Trade 2: {e}"))?;

    let status = resp.status();
    let search_wait = crate::stash_api::recommended_wait_secs(resp.headers());
    if status.as_u16() == 429 {
        let wait = extract_rate_limit_wait(resp.headers(), 15);
        return Err(format!(
            "RATE_LIMIT:{wait}:Rate limit Trade 2 (429). Espera {wait}s."
        ));
    }
    if !status.is_success() {
        let detail = resp.text().ok().and_then(|t| {
            serde_json::from_str::<Value>(&t).ok().and_then(|v| {
                v.pointer("/error/message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            })
        });
        return Err(match detail {
            Some(msg) => format!("Trade 2 devolvió HTTP {status}: {msg}"),
            None => format!("Trade 2 devolvió HTTP {status}"),
        });
    }
    let body: Value = resp.json().map_err(|e| format!("JSON search: {e}"))?;
    let query_id = body
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let total = body.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let trade_url = format!(
        "https://www.pathofexile.com/trade2/search/poe2/{}/{}",
        url_encode(league),
        url_encode(&query_id)
    );
    let ids: Vec<String> = body
        .get("result")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .take(20)
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    if ids.is_empty() {
        return Ok(TradeSearchResult {
            total,
            query_id,
            trade_url,
            listings: Vec::new(),
            estimate: None,
        });
    }

    if search_wait > 0 && search_wait <= 4 {
        thread::sleep(Duration::from_secs(search_wait));
    }

    let mut listings = Vec::new();
    for (ci, chunk) in ids.chunks(10).enumerate() {
        if ci > 0 {
            thread::sleep(Duration::from_millis(450));
        }
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{}?query={}",
            chunk.join(","),
            url_encode(&query_id)
        );
        let fresp = client
            .get(&fetch_url)
            .header("Accept", "application/json")
            .send()
            .map_err(|e| format!("Error fetch Trade 2: {e}"))?;
        if fresp.status().as_u16() == 429 {
            let wait = extract_rate_limit_wait(fresp.headers(), 15);
            if listings.is_empty() {
                return Err(format!(
                    "RATE_LIMIT:{wait}:Rate limit Trade 2 (429). Espera {wait}s."
                ));
            }
            break;
        }
        if !fresp.status().is_success() {
            if listings.is_empty() {
                return Err(format!("Trade 2 fetch HTTP {}", fresp.status()));
            }
            break;
        }
        let fetch_wait = crate::stash_api::recommended_wait_secs(fresp.headers());
        let fbody: Value = fresp.json().map_err(|e| format!("JSON fetch: {e}"))?;
        let _ = fetch_wait;
        if let Some(arr) = fbody.get("result").and_then(|v| v.as_array()) {
            for entry in arr {
                let Some(lst) = entry.get("listing") else {
                    continue;
                };
                let Some(price) = lst.get("price") else {
                    continue;
                };
                let amount = price.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let cur = price
                    .get("currency")
                    .and_then(|v| v.as_str())
                    .map(short_currency)
                    .unwrap_or_else(|| "?".to_string());
                let indexed = lst
                    .get("indexed")
                    .and_then(|v| v.as_str())
                    .map(format_indexed_ago)
                    .unwrap_or_else(|| "-".to_string());
                let is_ange = lst.get("fee").is_some();
                let account = lst
                    .get("account")
                    .and_then(|a| a.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let item_json = entry.get("item");
                let ilvl = item_json
                    .and_then(|i| i.get("ilvl"))
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32);
                let quality = item_json.and_then(extract_quality_from_item_json);
                let item_name = item_json
                    .and_then(|i| i.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let item_base = item_json
                    .and_then(|i| i.get("baseType").or_else(|| i.get("typeLine")))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let item_title = if !item_name.is_empty() && item_name != item_base {
                    format!("{item_name} — {item_base}")
                } else if !item_name.is_empty() {
                    item_name
                } else {
                    item_base.clone()
                };
                let rarity = item_json
                    .and_then(|i| i.get("rarity"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Rare")
                    .to_string();
                let corrupted = item_json
                    .and_then(|i| i.get("corrupted"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let rune_sockets = item_json
                    .and_then(|i| i.get("sockets"))
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let properties = item_json
                    .map(extract_properties_from_item_json)
                    .unwrap_or_default();
                let rune_mods = item_json
                    .map(|i| extract_preview_mods(i, "runeMods"))
                    .unwrap_or_default();
                let mut implicit_mods = item_json
                    .map(|i| extract_preview_mods(i, "enchantMods"))
                    .unwrap_or_default();
                if let Some(i) = item_json {
                    implicit_mods.extend(extract_preview_mods(i, "implicitMods"));
                }
                let mut explicit_mods = Vec::new();
                if let Some(i) = item_json {
                    for k in ["fracturedMods", "explicitMods", "desecratedMods", "craftedMods"] {
                        explicit_mods.extend(extract_preview_mods(i, k));
                    }
                }
                listings.push(MarketListing {
                    price_amount: amount,
                    price_currency: cur,
                    indexed_ago: indexed,
                    is_ange,
                    ilvl,
                    quality,
                    account,
                    item_title,
                    item_base,
                    rarity,
                    corrupted,
                    rune_sockets,
                    properties,
                    rune_mods,
                    implicit_mods,
                    explicit_mods,
                });
            }
        }
    }

    let estimate = estimate_market_value(item, &listings, rates);
    Ok(TradeSearchResult {
        total,
        query_id,
        trade_url,
        listings,
        estimate,
    })
}

/// Sends `Ctrl+C` to the active game window and reads the copied PoE 2 item text from the clipboard.
pub fn copy_item_under_cursor() -> Option<String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    unsafe {
        if !crate::capture::is_poe2_foreground() {
            let poe_hwnd = FindWindowW(PCWSTR::null(), w!("Path of Exile 2"))
                .ok()
                .filter(|h| h.0 as isize != 0)
                .or_else(|| {
                    FindWindowW(PCWSTR::null(), w!("Path of Exile"))
                        .ok()
                        .filter(|h| h.0 as isize != 0)
                });
            if let Some(h) = poe_hwnd {
                let _ = SetForegroundWindow(h);
                thread::sleep(Duration::from_millis(35));
            }
        }

        let before_seq = GetClipboardSequenceNumber();

        let mk_key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        // Release 'D' (in case Ctrl+D is still physically held) and send Ctrl+C cleanly
        let inputs = [
            mk_key(0x44, true),
            mk_key(VK_CONTROL.0, false),
            mk_key(0x43, false),
            mk_key(0x43, true),
            mk_key(VK_CONTROL.0, true),
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);

        for _ in 0..20 {
            thread::sleep(Duration::from_millis(20));
            if GetClipboardSequenceNumber() != before_seq {
                break;
            }
        }
        if GetClipboardSequenceNumber() == before_seq {
            return None;
        }

        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut text: Option<String> = None;
        if let Ok(h) = GetClipboardData(13) {
            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(h.0)) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 16384 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                text = Some(String::from_utf16_lossy(slice));
                let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_mod_template_and_extract_value() {
        assert_eq!(
            normalize_mod_template("+210(200-224) to maximum Life"),
            "# to maximum life"
        );
        assert_eq!(
            normalize_mod_template("Skills generate 3(3-5) Glory when you Warcry"),
            "skills generate # glory when you warcry"
        );
        assert_eq!(
            normalize_mod_template("Adds 12 to 24 Fire Damage (fractured)"),
            "adds # to # fire damage"
        );
        assert_eq!(
            extract_mod_value("+210(200-224) to maximum Life"),
            Some(210.0)
        );
        assert_eq!(extract_mod_value("Adds 12 to 24 Fire Damage"), Some(18.0));
    }

    #[test]
    fn test_parse_advanced_glorious_plate_with_tiers_and_pseudos() {
        let sample = "\
Item Class: Body Armours
Rarity: Rare
Beast Salvation
Glorious Plate
--------
Quality: +20% (augmented)
Armour: 1362 (augmented)
--------
Requires: Level 65, 105 Str
--------
Sockets: S S S
--------
Item Level: 82
--------
{ Rune Modifier }
54% increased Armour, Evasion and Energy Shield (rune)
--------
{ Implicit Modifier }
Skills generate 3(3-5) Glory when you Warcry (implicit)
--------
{ Prefix Modifier \"Rapturous\" (Tier: 2) — Life }
+210(200-224) to maximum Life
{ Prefix Modifier \"Stout\" (Tier: 2) — Life, Defences }
+36(30-40) to maximum Life
{ Suffix Modifier \"of the Magma\" (Tier: 1) — Elemental, Fire, Resistance }
+43(41-45)% to Fire Resistance
{ Suffix Modifier \"of the Walrus\" (Tier: 3) — Elemental, Cold, Resistance }
+35(31-35)% to Cold Resistance
--------
Corrupted";

        let item = parse_poe2_clipboard(sample).expect("parsed glorious plate");
        assert_eq!(item.rarity, ItemRarity::Rare);
        assert_eq!(item.name, "Beast Salvation");
        assert_eq!(item.base_type, "Glorious Plate");
        assert_eq!(item.ilvl, Some(82));
        assert_eq!(item.req_level, Some(65));
        assert_eq!(item.quality, Some(20));
        assert_eq!(item.rune_sockets, Some(3));
        assert_eq!(item.armour, Some(1362));
        assert!(item.corrupted);

        // No "{ Prefix Modifier ... }" or "Requires:" leaked into mods
        assert!(item.mods.iter().all(|m| !m.raw_text.starts_with('{')));
        assert!(item.mods.iter().all(|m| !m.raw_text.starts_with("Requires:")));

        // Pseudo totals computed accurately: 210 + 36 = 246 Life, 43 + 35 = 78% Ele Res
        let p_life = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("pseudo.pseudo_total_life"))
            .expect("pseudo life");
        assert_eq!(p_life.value, Some(246.0));
        assert!(p_life.enabled);

        let p_res = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance"))
            .expect("pseudo ele res");
        assert_eq!(p_res.value, Some(78.0));
        assert!(p_res.enabled);

        // Tiers extracted cleanly
        assert!(item.mods.iter().any(|m| m.tier_label.as_deref() == Some("P2")));
        assert!(item.mods.iter().any(|m| m.tier_label.as_deref() == Some("S1")));
        assert!(item.mods.iter().any(|m| m.tier_label.as_deref() == Some("S3")));
    }

    #[test]
    fn test_payload_with_dropdowns_and_estimate_market_value() {
        let sample = "\
Item Class: Gloves
Rarity: Unique
Nightscale
Wrapped Mitts
--------
Energy Shield: 24
--------
Item Level: 72
--------
+40 to maximum Mana";
        let mut item = parse_poe2_clipboard(sample).expect("parsed unique");
        assert_eq!(item.mods[0].min_filter, Some(40.0));
        item.filter_corrupted = CorruptedFilter::Yes;
        let opts = SearchOptions {
            currency: CurrencyFilter::Divine,
            mode: SearchMode::Securable,
            indexed: IndexedFilter::Day1,
        };
        let payload = build_item_search_payload(&item, opts);
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""option":"securable""#));
        assert!(s.contains(r#""option":"divine""#));
        assert!(s.contains(r#""option":"1day""#));
        assert!(s.contains(r#""corrupted":{"option":"true"}"#));

        let rates = CurrencyRates {
            exalted_per_divine: 200.0,
            chaos_per_divine: 30.0,
        };
        let mk_lst = |amt: f64, acct: &str| MarketListing {
            price_amount: amt,
            price_currency: "div".into(),
            indexed_ago: "1h".into(),
            is_ange: true,
            ilvl: Some(72),
            quality: None,
            account: acct.into(),
            item_title: "Nightscale — Wrapped Mitts".into(),
            item_base: "Wrapped Mitts".into(),
            rarity: "Unique".into(),
            corrupted: false,
            rune_sockets: 0,
            properties: vec!["Energy Shield: 24".into()],
            rune_mods: vec![],
            implicit_mods: vec![],
            explicit_mods: vec![PreviewModLine {
                tier: None,
                text: "+40 to maximum Mana".into(),
            }],
        };
        let listings = vec![mk_lst(1.0, "A"), mk_lst(1.5, "B"), mk_lst(2.0, "C")];
        let est = estimate_market_value(&item, &listings, &rates).expect("estimate");
        assert_eq!(est.recommended_text, "1–2 div");
        assert_eq!(est.comparables, 3);
        assert_eq!(est.confidence, "baja");
        assert!(est.why_not_more.contains("Por qué no vale"));

        // Verify PoE 2 object-format explicitMods & bracket markup cleaner
        assert_eq!(
            clean_poe2_markup("+52 to maximum [EnergyShield|Energy Shield]"),
            "+52 to maximum Energy Shield"
        );
        assert_eq!(clean_poe2_markup("[Armour]"), "Armour");
        let mock_item = json!({
            "explicitMods": [
                {
                    "description": "+246 to maximum [Life]",
                    "mods": [{ "tier": "P1" }]
                }
            ]
        });
        let pmods = extract_preview_mods(&mock_item, "explicitMods");
        assert_eq!(pmods.len(), 1);
        assert_eq!(pmods[0].tier.as_deref(), Some("P1"));
        assert_eq!(pmods[0].text, "+246 to maximum Life");
    }

    #[test]
    fn test_unidentified_unique_and_cultivated_vaal_unique_payloads() {
        let unid_clip = "\
Item Class: Gloves
Rarity: Unique
Moulded Mitts
--------
Armour: 80
--------
Item Level: 75
--------
Unidentified";
        let mut unid = parse_poe2_clipboard(unid_clip).expect("parsed unid unique");
        assert!(unid.unidentified);
        assert_eq!(unid.filter_identified, IdentifiedFilter::Unidentified);
        let p_unid = build_item_search_payload(&unid, SearchOptions::default());
        let s_unid = serde_json::to_string(&p_unid).unwrap();
        assert!(!s_unid.contains(r#""name":"#), "must not send name for unidentified: {s_unid}");
        assert!(s_unid.contains(r#""type":"Moulded Mitts""#));
        assert!(s_unid.contains(r#""identified":{"option":"false"}"#));
        assert!(s_unid.contains(r#""rarity":{"option":"unique"}"#));

        // Switching the unidentified chip to Identified searches identified items on the same base
        unid.filter_identified = unid.filter_identified.next();
        assert_eq!(unid.filter_identified, IdentifiedFilter::Identified);
        let s_id = serde_json::to_string(&build_item_search_payload(&unid, SearchOptions::default())).unwrap();
        assert!(!s_id.contains(r#""name":"#));
        assert!(s_id.contains(r#""type":"Moulded Mitts""#));
        assert!(s_id.contains(r#""identified":{"option":"true"}"#));

        // Cycling again to Any omits the identified filter
        unid.filter_identified = unid.filter_identified.next();
        assert_eq!(unid.filter_identified, IdentifiedFilter::Any);
        let s_any = serde_json::to_string(&build_item_search_payload(&unid, SearchOptions::default())).unwrap();
        assert!(!s_any.contains(r#""identified":"#));

        let cult_clip = "\
Item Class: Gloves
Rarity: Unique
Atziri's Acuity
Moulded Mitts
--------
Armour: 241
--------
Item Level: 73
--------
39% increased Magnitude of Bleeding you inflict (mutated)
+119 to maximum Life
--------
Corrupted";
        let cult = parse_poe2_clipboard(cult_clip).expect("parsed cultivated");
        assert!(cult.mutated);
        assert!(cult.filter_mutated);
        assert_eq!(cult.filter_corrupted, CorruptedFilter::Yes);
        let p_cult = build_item_search_payload(&cult, SearchOptions::default());
        let s_cult = serde_json::to_string(&p_cult).unwrap();
        assert!(s_cult.contains(r#""mutated":{"option":"true"}"#));
        assert!(s_cult.contains(r#""corrupted":{"option":"true"}"#));
    }

    #[test]
    fn test_hammer_of_faith_fixed_shrine_mod_has_no_min_filter() {
        let clip = "\
Item Class: Two Hand Maces
Rarity: Unique
The Hammer of Faith
Giant Maul
--------
Item Level: 79
--------
316% increased Physical Damage
10% reduced Attack Speed
+10% to all Elemental Resistances
50% increased Mana Regeneration Rate
Every 10 seconds, gain a random non-damaging Shrine buff for 20 seconds";
        let mut item = parse_poe2_clipboard(clip).expect("parsed hammer");
        let mut db = Trade2StatsDb::default();
        db.by_group_template.insert(
            "explicit|every # seconds, gain a random non-damaging shrine buff for # seconds".into(),
            "explicit.stat_2879778895".into(),
        );
        db.no_value_stats.insert("explicit.stat_2879778895".into());
        db.bind_item_mods(&mut item);

        let shrine = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("explicit.stat_2879778895"))
            .expect("shrine mod bound");
        assert_eq!(shrine.min_filter, None);
        assert_eq!(shrine.value, None);

        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""id":"explicit.stat_2879778895""#));
        assert!(!s.contains(r#"explicit.stat_2879778895","value""#));
    }

    #[test]
    fn test_waystone_properties_bind_to_map_filters() {
        let clip = "\
Item Class: Waystones
Rarity: Rare
Desolate Navigation
Waystone (Tier 15)
--------
Monster Level: 79
Revives Available: 0 (augmented)
Item Rarity: +42% (augmented)
Monster Rarity: +18% (augmented)
Monster Effectiveness: +29% (augmented)
Waystone Drop Chance: +100% (augmented)
--------
Item Level: 81";
        let mut item = parse_poe2_clipboard(clip).expect("parsed waystone");
        let db = Trade2StatsDb::default();
        db.bind_item_mods(&mut item);

        for m in &item.mods {
            assert!(m.stat_id.is_some(), "waystone mod '{}' should be bindable", m.clean_text);
            if m.kind == ModKind::Explicit {
                assert!(m.enabled, "waystone EXP mod '{}' should be enabled by default", m.clean_text);
            }
        }

        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""category":{"option":"map.waystone"}"#));
        assert!(s.contains(r#""map_tier":{"min":15.0}"#));
        assert!(s.contains(r#""map_revives":{"min":0.0}"#));
        assert!(s.contains(r#""map_iir":{"min":37.0}"#));
        assert!(s.contains(r#""map_rare_monsters":{"min":16.0}"#));
        assert!(s.contains(r#""map_magic_monsters":{"min":26.0}"#));
        assert!(s.contains(r#""map_bonus":{"min":90.0}"#));
    }

    #[test]
    fn test_t1_mods_covered_by_enabled_total_are_not_enabled_by_default() {
        let clip = "\
Item Class: Boots
Rarity: Rare
Storm Stride
Steeltoe Boots
--------
Item Level: 82
--------
{ Prefix Modifier \"Vigorous\" (Tier: 1) — Life }
+110 to maximum Life
{ Prefix Modifier \"Cheetah's\" (Tier: 1) — Speed }
30% increased Movement Speed
{ Suffix Modifier \"of the Yeti\" (Tier: 1) — Elemental, Cold, Resistance }
+45% to Cold Resistance
{ Suffix Modifier \"of Bameth\" (Tier: 1) — Chaos, Resistance }
+25% to Chaos Resistance";
        let item = parse_poe2_clipboard(clip).expect("parsed boots");
        let tot_life = item.mods.iter().find(|m| m.stat_id.as_deref() == Some("pseudo.pseudo_total_life")).unwrap();
        let tot_ele = item.mods.iter().find(|m| m.stat_id.as_deref() == Some("pseudo.pseudo_total_elemental_resistance")).unwrap();
        assert!(tot_life.enabled);
        assert!(tot_ele.enabled);

        let life_mod = item.mods.iter().find(|m| m.template == "# to maximum life").unwrap();
        let cold_mod = item.mods.iter().find(|m| m.template == "#% to cold resistance").unwrap();
        let ms_mod = item.mods.iter().find(|m| m.template == "#% increased movement speed").unwrap();
        let chaos_mod = item.mods.iter().find(|m| m.template == "#% to chaos resistance").unwrap();

        assert!(!life_mod.enabled, "P1 life covered by TOT life must not be enabled");
        assert!(!cold_mod.enabled, "S1 cold res covered by TOT ele res must not be enabled");
        assert!(ms_mod.enabled, "P1 movement speed not covered by TOT must be enabled");
        assert!(chaos_mod.enabled, "S1 chaos res (TOT chaos is disabled) must be enabled");
    }

    #[test]
    fn test_parse_simulacrum_splinter_stack() {
        let clip = "\
Item Class: Stackable Currency
Rarity: Currency
Simulacrum Splinter
--------
Stack Size: 11/300
--------
Combine 300 Splinters to create a Simulacrum.
Shift click to unstack.";
        let item = parse_poe2_clipboard(clip).expect("parsed simulacrum splinter");
        assert_eq!(item.rarity, ItemRarity::Currency);
        assert_eq!(item.name, "Simulacrum Splinter");
        assert_eq!(item.base_type, "Simulacrum Splinter");
        assert_eq!(item.stack_size, 11);
    }

    #[test]
    fn test_unidentified_selected_unique_candidate_payload() {
        let clip = "\
Item Class: Jewel
Rarity: Unique
Diamond
--------
Item Level: 82
--------
Unidentified";
        let mut item = parse_poe2_clipboard(clip).expect("parsed unid diamond");
        item.selected_unique_name = Some("Prism of Belief".to_string());
        item.selected_unique_icon_key = Some("SacredFlameJewel.png".to_string());
        assert_eq!(item.display_title(), "Prism of Belief — Diamond");

        // While Unidentified with a selected unique name, sends `name` + `type` + `identified: false`
        let s_unid = serde_json::to_string(&build_item_search_payload(&item, SearchOptions::default())).unwrap();
        assert!(s_unid.contains(r#""name":"Prism of Belief""#));
        assert!(s_unid.contains(r#""type":"Diamond""#));
        assert!(s_unid.contains(r#""identified":{"option":"false"}"#));

        // When switched to Identified, sends `name: "Prism of Belief"` + `identified: true`
        item.filter_identified = IdentifiedFilter::Identified;
        let s_id = serde_json::to_string(&build_item_search_payload(&item, SearchOptions::default())).unwrap();
        assert!(s_id.contains(r#""name":"Prism of Belief""#));
        assert!(s_id.contains(r#""identified":{"option":"true"}"#));
    }

    #[test]
    fn test_unidentified_tablet_is_never_marked_as_ange_exchange() {
        let clip = "\
Item Class: Tablet
Rarity: Normal
Breach Precursor Tablet
--------
Item Level: 80
--------
Unidentified";
        let item = parse_poe2_clipboard(clip).expect("parsed unid tablet");
        let db = crate::prices::PriceDb::from_cache(crate::prices::PriceCache {
            league: "Standard".into(),
            updated_at_unix: 0,
            updated_at_iso: String::new(),
            rates: crate::prices::CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![crate::prices::PriceItem {
                id: "breach-tablet".into(),
                name: "Breach Precursor Tablet".into(),
                category: "Tablet:Precursor".into(),
                divine_value: 0.1,
                chaos_value: 2.5,
                exalted_value: 15.0,
                volume_primary_value: 100.0,
                icon_url: None,
            }],
        });
        let lp = lookup_local_price(&item, &db).expect("local price");
        assert!(!lp.is_ange_exchange, "tablets are traded on Trade 2, never Ange");
    }

    #[test]
    fn test_local_vs_global_armour_stat_resolution() {
        let mut map = HashMap::new();
        map.insert(
            "explicit|#% increased armour (local)".to_string(),
            "explicit.stat_1062208444".to_string(),
        );
        map.insert(
            "explicit|#% increased armour".to_string(),
            "explicit.stat_2866361420".to_string(),
        );
        let sdb = Trade2StatsDb {
            by_group_template: map,
            ..Default::default()
        };
        assert_eq!(
            sdb.resolve_mod(ModKind::Explicit, "#% increased armour", true).as_deref(),
            Some("explicit.stat_1062208444")
        );
        assert_eq!(
            sdb.resolve_mod(ModKind::Explicit, "#% increased armour", false).as_deref(),
            Some("explicit.stat_2866361420")
        );
        assert!(is_local_equipment_class("Gloves"));
        assert!(is_local_equipment_class("Body Armours"));
        assert!(!is_local_equipment_class("Rings"));
        assert!(!is_local_equipment_class("Amulets"));
    }

    #[test]
    fn test_vaal_gloves_atziri_auto_enables_enchant_skill_and_mutated_mod() {
        // Exact real PoE 2 Ctrl+C clipboard from Atziri's Acuity (Cultivated Vaal Unique)
        let clip = "\
Item Class: Gloves
Rarity: Unique
Atziri's Acuity
Moulded Mitts
--------
Armour: 241 (augmented)
--------
Requires: Level 33, 42 Str
--------
Sockets: S 
--------
Item Level: 73
--------
{ Corruption Enhancement — Damage, Elemental, Fire }
Damage Penetrates 13(10-15)% Fire Resistance
--------
Grants Skill: Level 16 Herald of the Royal Queen
--------
{ Unique Modifier — Armour }
171(150-200)% increased Armour
{ Unique Modifier — Life }
+119(100-150) to maximum Life
{ Unique Modifier — Life, Physical, Attack }
Leech 10% of Physical Attack Damage as Life
{ Unique Modifier }
10% of Physical damage dealt by your Hits causes Blood Loss — Unscalable Value
{ Vaal Unique Modifier — Damage, Physical, Attack, Ailment }
39(30-50)% increased Magnitude of Bleeding you inflict
--------
\"The heart is the herald. 
It will tell me when it is best to strike.\"
- Atziri, Queen of the Vaal
--------
Corrupted";

        let item = parse_poe2_clipboard(clip).expect("parsed vaal atziri");
        assert!(item.mutated);
        assert!(item.filter_mutated);
        assert_eq!(item.filter_corrupted, CorruptedFilter::Yes);
        assert_eq!(item.ilvl, Some(73));
        assert_eq!(item.rune_sockets, Some(1));

        // First 3 special mods at the top must be ENC, SKL, VAL (all non-Rune/non-Pseudo mods enabled, TOT/RUN disabled)
        let enabled: Vec<&ParsedMod> = item.mods.iter().filter(|m| m.enabled).collect();
        assert!(enabled.len() >= 3, "expected >= 3 enabled mods, got {enabled:?}");
        assert_eq!(enabled[0].kind, ModKind::Enchant);
        assert_eq!(enabled[0].tier_label.as_deref(), Some("ENC"));
        assert_eq!(enabled[1].kind, ModKind::Skill);
        assert_eq!(enabled[1].tier_label.as_deref(), Some("SKL"));
        assert!(enabled.iter().any(|m| m.tier_label.as_deref() == Some("VAL") && m.template.contains("magnitude of bleeding")));
        assert!(item.mods.iter().filter(|m| matches!(m.kind, ModKind::Rune | ModKind::Pseudo)).all(|m| !m.enabled));
    }

    #[test]
    fn test_empty_prefix_and_suffix_counting_and_payload() {
        let clip = "\
Item Class: Amulets
Rarity: Magic
Athlete's Gold Amulet of Ruin
--------
Requires: Level 48
--------
Item Level: 81
--------
{ Implicit Modifier — Rarity }
13(12-20)% increased Rarity of Items found
--------
{ Prefix Modifier \"Athlete's\" (Tier: 1) — Life }
+149(140-159) to maximum Life
{ Suffix Modifier \"of Ruin\" (Tier: 2) — Critical }
30(26-31)% increased Critical Hit Chance";

        let mut item = parse_poe2_clipboard(clip).expect("parsed magic amulet");
        assert_eq!(item.open_prefixes, Some(2));
        assert_eq!(item.open_suffixes, Some(2));
        assert_eq!(item.filter_empty_prefixes, None);
        assert_eq!(item.filter_empty_suffixes, None);

        item.filter_empty_prefixes = Some(2);
        item.filter_empty_suffixes = Some(1);
        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""id":"pseudo.pseudo_number_of_empty_prefix_mods","value":{"min":2}"#));
        assert!(s.contains(r#""id":"pseudo.pseudo_number_of_empty_suffix_mods","value":{"min":1}"#));
    }

    #[test]
    fn test_normal_belt_rarity_filter_and_charm_slots_resolution() {
        let clip = "\
Item Class: Belts
Rarity: Normal
Heavy Belt
--------
Requires: Level 50
--------
Item Level: 80
--------
{ Implicit Modifier }
22(20-30)% increased Stun Threshold
{ Implicit Modifier }
Has 2 Charm Slots";

        let mut map = HashMap::new();
        map.insert(
            "implicit|has # charm slot".to_string(),
            "implicit.stat_1416292992".to_string(),
        );
        map.insert(
            "implicit|#% increased stun threshold".to_string(),
            "implicit.stat_3879011313".to_string(),
        );
        let sdb = Trade2StatsDb {
            by_group_template: map,
            ..Default::default()
        };

        let mut item = parse_poe2_clipboard(clip).expect("parsed normal belt");
        assert_eq!(item.filter_rarity, RarityFilter::Normal);
        sdb.bind_item_mods(&mut item);

        let charm_mod = item
            .mods
            .iter()
            .find(|m| m.template.contains("charm slot"))
            .expect("charm slot mod");
        assert_eq!(charm_mod.stat_id.as_deref(), Some("implicit.stat_1416292992"));
        assert!(charm_mod.enabled);

        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""rarity":{"option":"normal"}"#));
        assert!(s.contains(r#""id":"implicit.stat_1416292992""#));
    }

    #[test]
    fn test_exceptional_and_superior_prefix_stripped_from_base_type() {
        let clip = "\
Item Class: Helmets
Rarity: Normal
Exceptional Divine Crown
--------
Armour: 197
Energy Shield: 55
--------
Requires: Level 75, 59 Str, 59 Int
--------
Sockets: S S 
--------
Item Level: 82";

        let item = parse_poe2_clipboard(clip).expect("parsed exceptional helmet");
        assert_eq!(item.base_type, "Divine Crown");
        assert_eq!(item.rune_sockets, Some(2));
        assert!(item.exceptional);
        assert!(item.filter_base);
        assert!(item.filter_sockets);
        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""type":"Divine Crown""#));
        assert!(s.contains(r#""rune_sockets":{"min":2}"#));
        assert!(!s.contains("Exceptional Divine Crown"));
    }

    #[test]
    fn test_svalinn_ignores_socketed_rune_and_skill_auto_enables_numeric_mods() {
        let clip = "\
Item Class: Shields
Rarity: Unique
Svalinn
Crucible Tower Shield
--------
Armour: 492 (augmented)
--------
Requires: Level 60
--------
Sockets: S 
--------
Item Level: 81
--------
Grants Skill: Level 18 Cast on Block
--------
+12 to Strength (rune)
--------
+95 to maximum Runic Ward
224% increased Armour
Chance to Block Damage is Lucky
You take 5% of damage from Blocked Hits";

        let item = parse_poe2_clipboard(clip).expect("parsed svalinn");
        assert!(!item.filter_sockets);
        let rune_mod = item.mods.iter().find(|m| m.kind == ModKind::Rune).unwrap();
        assert!(!rune_mod.enabled);
        let skill_mod = item.mods.iter().find(|m| m.kind == ModKind::Skill).unwrap();
        assert!(!skill_mod.enabled);
        let enabled_count = item.mods.iter().filter(|m| m.enabled).count();
        assert_eq!(enabled_count, 4);

        // "Regenerate 2 Life per second for every 10 Intelligence" must extract 2.0, NOT average (2+10)/2 = 6.0!
        assert_eq!(
            extract_mod_value("Regenerate 2 Life per second for every 10 Intelligence"),
            Some(2.0)
        );

        assert_eq!(
            parse_rate_limit_error("RATE_LIMIT:18:Rate limit Trade 2 (429). Espera 18s."),
            Some((18, "Rate limit Trade 2 (429). Espera 18s."))
        );
    }

    fn make_greatsword_listing(
        price_div: f64,
        indexed_ago: &str,
        dps_dmg: &str,
        aps: &str,
        melee_lvl: u32,
        as_pct: u32,
    ) -> MarketListing {
        MarketListing {
            price_amount: price_div,
            price_currency: "div".to_string(),
            indexed_ago: indexed_ago.to_string(),
            is_ange: true,
            ilvl: Some(79),
            quality: Some(20),
            account: "Seller#1234".to_string(),
            item_title: "Test Blade — Greatsword".to_string(),
            item_base: "Greatsword".to_string(),
            rarity: "Rare".to_string(),
            corrupted: false,
            rune_sockets: 0,
            properties: vec![
                format!("Physical Damage: {dps_dmg}"),
                format!("Attacks per Second: {aps}"),
            ],
            rune_mods: vec![],
            implicit_mods: vec![],
            explicit_mods: vec![
                PreviewModLine {
                    tier: Some("P2".to_string()),
                    text: format!("{as_pct}% increased Attack Speed"),
                },
                PreviewModLine {
                    tier: Some("S1".to_string()),
                    text: format!("+{melee_lvl} to Level of all Melee Skills"),
                },
                PreviewModLine {
                    tier: Some("S3".to_string()),
                    text: "Gain 10 Mana per enemy killed".to_string(),
                },
            ],
        }
    }

    #[test]
    fn test_greatsword_406_dps_outliers_discarded_and_floor_anchored() {
        let clip = "\
Item Class: Two Hand Swords
Rarity: Rare
Grim Slicer
Greatsword
--------
Quality: +20%
Physical Damage: 208-463
Attacks per Second: 1.21
--------
Requires: Level 73, 274 Str, 98 Dex
--------
Item Level: 79
--------
21% increased Attack Speed
+4 to Level of all Melee Skills
Gain 10 Mana per enemy killed";

        let mut item = parse_poe2_clipboard(clip).expect("parsed greatsword");
        for m in &mut item.mods {
            m.enabled = m.kind != ModKind::Pseudo;
        }
        assert!(item.phys_dps.unwrap() > 405.0 && item.phys_dps.unwrap() < 407.0);

        let rates = CurrencyRates {
            exalted_per_divine: 345.0,
            chaos_per_divine: 20.0,
        };

        // Real market: 2, 3, 4, 5, 7 div + absurd outliers 80, 123, 150 div + 1 dead 5-day listing
        let mut dead_listing = make_greatsword_listing(25.0, "5d", "208-463", "1.21", 4, 21);
        dead_listing.indexed_ago = "5d".to_string();

        let listings = vec![
            make_greatsword_listing(2.0, "6h", "200-450", "1.21", 4, 20),
            make_greatsword_listing(3.0, "2h", "206-460", "1.21", 4, 21),
            make_greatsword_listing(4.0, "1h", "208-463", "1.21", 4, 21),
            make_greatsword_listing(5.0, "3h", "210-465", "1.21", 4, 21),
            make_greatsword_listing(7.0, "12h", "212-470", "1.21", 4, 22),
            make_greatsword_listing(80.0, "4h", "208-463", "1.21", 4, 21),
            make_greatsword_listing(123.0, "5h", "208-463", "1.21", 4, 21),
            make_greatsword_listing(150.0, "8h", "208-463", "1.21", 4, 21),
            dead_listing,
        ];

        let est = estimate_market_value(&item, &listings, &rates).expect("estimate");
        assert_eq!(est.comparables, 5, "outliers & dead listings must be discarded");
        assert_eq!(est.confidence, "media");
        assert!(est.min_div <= 2.1 && est.max_div <= 7.1);
        assert!(
            est.recommended_text == "4 div" || est.recommended_text == "4.5 div" || est.recommended_text == "5 div",
            "expected ~4-5 div, got {}",
            est.recommended_text
        );
        assert!(est.quick_sell_text.contains("Venta rápida"), "{}", est.quick_sell_text);
        assert!(est.quick_sell_text.contains("Paciente 5 div") || est.quick_sell_text.contains("Paciente 7 div"), "{}", est.quick_sell_text);
        assert!(est.cluster_text.contains("Basado en 5 comp."), "{}", est.cluster_text);
    }

    #[test]
    fn test_estimate_low_confidence_under_5_comparables() {
        let clip = "\
Item Class: Two Hand Swords
Rarity: Rare
Grim Slicer
Greatsword
--------
Quality: +20%
Physical Damage: 208-463
Attacks per Second: 1.21
--------
Item Level: 79
--------
21% increased Attack Speed
+4 to Level of all Melee Skills
Gain 10 Mana per enemy killed";

        let mut item = parse_poe2_clipboard(clip).expect("parsed greatsword");
        for m in &mut item.mods {
            m.enabled = m.kind != ModKind::Pseudo;
        }
        let rates = CurrencyRates {
            exalted_per_divine: 345.0,
            chaos_per_divine: 20.0,
        };

        // Mandatory < 5 comparables case: 2, 3, 5, 7 div + outliers 80, 123, 150 div
        let listings = vec![
            make_greatsword_listing(2.0, "6h", "200-450", "1.21", 4, 20),
            make_greatsword_listing(3.0, "2h", "206-460", "1.21", 4, 21),
            make_greatsword_listing(5.0, "3h", "210-465", "1.21", 4, 21),
            make_greatsword_listing(7.0, "12h", "212-470", "1.21", 4, 22),
            make_greatsword_listing(80.0, "4h", "208-463", "1.21", 4, 21),
            make_greatsword_listing(123.0, "5h", "208-463", "1.21", 4, 21),
            make_greatsword_listing(150.0, "8h", "208-463", "1.21", 4, 21),
        ];

        let est = estimate_market_value(&item, &listings, &rates).expect("estimate");
        assert_eq!(est.comparables, 4);
        assert_eq!(est.confidence, "baja");
        assert_eq!(est.recommended_text, "2–7 div");
        assert!(est.quick_sell_text.contains("confianza baja"));
        assert!(est.quick_sell_text.contains("Paciente 7 div"));
    }

    #[test]
    fn test_stale_competition_days_discounts_price_and_warns() {
        let clip = "\
Item Class: Rings
Rarity: Rare
Mind Knuckle
Amethyst Ring
--------
Item Level: 81
--------
+12% to Chaos Resistance (implicit)
18% increased Cast Speed
+26 to Intelligence";

        let mut item = parse_poe2_clipboard(clip).expect("parsed ring");
        for m in &mut item.mods {
            m.enabled = m.kind != ModKind::Pseudo;
        }
        let rates = CurrencyRates {
            exalted_per_divine: 350.0,
            chaos_per_divine: 20.0,
        };
        let mk_ring = |price_div: f64, age: &str| MarketListing {
            price_amount: price_div,
            price_currency: "div".to_string(),
            indexed_ago: age.to_string(),
            is_ange: true,
            ilvl: Some(81),
            quality: None,
            account: "S#1".to_string(),
            item_title: "Ring — Amethyst Ring".to_string(),
            item_base: "Amethyst Ring".to_string(),
            rarity: "Rare".to_string(),
            corrupted: false,
            rune_sockets: 0,
            properties: vec![],
            rune_mods: vec![],
            implicit_mods: vec![PreviewModLine {
                tier: Some("IMP".to_string()),
                text: "+12% to Chaos Resistance".to_string(),
            }],
            explicit_mods: vec![
                PreviewModLine {
                    tier: Some("S2".to_string()),
                    text: "18% increased Cast Speed".to_string(),
                },
                PreviewModLine {
                    tier: Some("S3".to_string()),
                    text: "+26 to Intelligence".to_string(),
                },
            ],
        };

        let listings = vec![
            mk_ring(0.9, "1h"),
            mk_ring(1.0, "36m"),
            mk_ring(1.0, "12h"),
            mk_ring(1.0, "16h"),
            mk_ring(1.0, "1d"),
            // Competing 1 div rings sitting unsold for 2–6 days
            mk_ring(1.0, "2d"),
            mk_ring(1.0, "4d"),
            mk_ring(1.0, "5d"),
            mk_ring(1.0, "6d"),
        ];

        let est = estimate_market_value(&item, &listings, &rates).expect("estimate");
        assert!(est.quick_sell_text.contains("comp. ≥2d"), "{}", est.quick_sell_text);
        // Discounted below 1.0 div because 4 competing listings sat unsold >= 2 days
        assert!(est.recommended_text.contains("0.8 div") || est.recommended_text.contains("0.9 div"), "{}", est.recommended_text);
    }

    #[test]
    fn test_tablet_uses_remaining_and_all_tablet_implicits_resolve() {
        let clip = "\
Item Class: Tablet
Rarity: Rare
Voidtouched Secrets
Overseer Tablet
--------
Item Level: 82
--------
{ Implicit Modifier }
Empowers the Map Boss of a Map
{ Implicit Modifier }
7 uses remaining
--------
{ Prefix Modifier \"\" (Tier: 1) }
11(9-14)% increased Rarity of Items found in Map
{ Suffix Modifier \"\" (Tier: 1) }
Map contains 2 additional Strongboxes — Unscalable Value";

        let mut item = parse_poe2_clipboard(clip).expect("parsed tablet");
        let sdb = Trade2StatsDb::default();
        sdb.bind_item_mods(&mut item);

        let empower = item
            .mods
            .iter()
            .find(|m| m.template == "empowers the map boss of a map")
            .expect("empower boss mod");
        assert_eq!(empower.stat_id.as_deref(), Some("implicit.stat_3376302538"));

        let uses = item
            .mods
            .iter()
            .find(|m| m.template == "# uses remaining")
            .expect("uses remaining mod");
        assert_eq!(
            uses.stat_id.as_deref(),
            Some("pseudo.pseudo_number_of_uses_remaining")
        );
        assert_eq!(uses.value, Some(7.0));

        assert_eq!(
            sdb.resolve_mod(ModKind::Implicit, "adds irradiated to a map", false).as_deref(),
            Some("implicit.stat_4041853756")
        );
        assert_eq!(
            sdb.resolve_mod(ModKind::Implicit, "adds ritual altars to a map", false).as_deref(),
            Some("implicit.stat_3166002380")
        );

        let sb = item
            .mods
            .iter()
            .find(|m| m.template == "map contains # additional strongboxes")
            .expect("strongboxes mod");
        assert_eq!(sb.stat_id.as_deref(), Some("explicit.stat_3040603554"));
    }

    #[test]
    fn test_magic_bow_base_type_extraction_and_payload() {
        let clip = "\
Item Class: Bows
Rarity: Magic
Devastating Warmonger Bow of Unmaking
--------
Physical Damage: 51-95
Critical Hit Chance: 8.05%
Attacks per Second: 1.25
--------
Requirements:
Level: 77
--------
Item Level: 82
--------
{ Prefix Modifier \"Devastating\" (Tier: 1) }
92% increased Elemental Damage with Attacks
{ Suffix Modifier \"of Unmaking\" (Tier: 1) }
61% increased Critical Hit Chance";

        let mut item = parse_poe2_clipboard(clip).expect("parsed magic bow");
        let idb = Trade2ItemsDb {
            base_types_desc: vec![
                "Warmonger Bow".to_string(),
                "Composite Bow".to_string(),
                "Shortbow".to_string(),
            ],
        };
        idb.resolve_magic_item(&mut item);
        assert_eq!(item.base_type, "Warmonger Bow");

        item.filter_base = true;
        let payload = build_item_search_payload(&item, SearchOptions::default());
        assert_eq!(
            payload.pointer("/query/type").and_then(|v| v.as_str()),
            Some("Warmonger Bow")
        );
    }

    #[test]
    fn test_waystone_t16_preserves_tier_on_preset_and_does_not_auto_enable_random_explicit_mods() {
        let clip = "\
Item Class: Waystones
Rarity: Rare
Grim Frontier
Waystone (Tier 16)
--------
Monster Level: 80
Revives Available: 0 (augmented)
Item Rarity: +40% (augmented)
Monster Effectiveness: +41% (augmented)
Waystone Drop Chance: +80% (augmented)
--------
Item Level: 80
--------
{ Prefix Modifier \"\" (Tier: 1) }
Monsters have 15% chance to inflict Bleeding on Hit
--------
Corrupted";

        let mut item = parse_poe2_clipboard(clip).expect("parsed t16 waystone");
        let mut by_group_template = HashMap::new();
        by_group_template.insert(
            "explicit|monsters have #% chance to inflict bleeding on hit".to_string(),
            "explicit.stat_2506820610".to_string(),
        );
        let sdb = Trade2StatsDb {
            by_group_template,
            no_value_stats: std::collections::HashSet::new(),
        };
        sdb.bind_item_mods(&mut item);

        let bleed = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("explicit.stat_2506820610"))
            .expect("bleed mod");
        assert!(
            !bleed.enabled,
            "random explicit waystone mod should not be auto-enabled by bind_item_mods"
        );

        item.apply_preset(SearchPreset::QuickPrice);
        let payload = build_item_search_payload(&item, SearchOptions::default());
        let tier = payload
            .pointer("/query/filters/map_filters/filters/map_tier/min")
            .and_then(|v| v.as_f64());
        assert_eq!(tier, Some(16.0));
    }

    #[test]
    fn test_from_nothing_diamond_empty_parens_and_option_stat_id() {
        let clip = "\
Item Class: Jewels
Rarity: Unique
From Nothing
Diamond
--------
Item Level: 81
--------
{ Corruption Enhancement }
Limited to: 1
Radius: Small
--------
{ Explicit Modifier }
Passives in Radius of Bulwark() can be Allocated
without being connected to your tree — Unscalable Value
--------
Corrupted";

        let mut item = parse_poe2_clipboard(clip).expect("parsed From Nothing");
        let mut by_group_template = HashMap::new();
        by_group_template.insert(
            "explicit|passives in radius of bulwark can be allocated".to_string(),
            "explicit.stat_2422708892|56605".to_string(),
        );
        let mut no_value_stats = std::collections::HashSet::new();
        no_value_stats.insert("explicit.stat_2422708892|56605".to_string());
        let sdb = Trade2StatsDb {
            by_group_template,
            no_value_stats,
        };
        sdb.bind_item_mods(&mut item);

        let bulwark = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("explicit.stat_2422708892|56605"))
            .expect("Bulwark option mod should bind");
        assert!(bulwark.enabled);
        assert!(bulwark.min_filter.is_none());

        let payload = build_item_search_payload(&item, SearchOptions::default());
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#"{"id":"explicit.stat_2422708892|56605"}"#));
    }
}
