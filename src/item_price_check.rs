//! Exiled-Exchange-2-style single-item Price Check (`Ctrl+D`) for Path of Exile 2.
//!
//! - Phase 1 (instant, 0 ms): local `poe.ninja` lookup (`PriceDb`) for Currency, Essences,
//!   Runes, Fragments, Uniques, Omens, Catalysts, etc.
//! - Phase 2 (live Trade 2): parses PoE 2 clipboard item text (`Item Class`, `Rarity`, DPS,
//!   defenses, ilvl, Implicit/Explicit/Fractured/Enchant/Rune mods), maps mods against GGG's
//!   cached `/api/trade2/data/stats` catalog, and runs interactive filtered Trade 2 queries.

use crate::config::app_dir;
use crate::prices::{url_encode, PriceDb};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TRADE_UA: &str = "RunePOE2/1.1.0 (contact: github.com/AlbertoBeCi/RunePOE2)";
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKind {
    Explicit,
    Implicit,
    Fractured,
    Enchant,
    Rune,
    Crafted,
    Desecrated,
}

impl ModKind {
    pub fn group_key(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Implicit => "implicit",
            Self::Fractured => "fractured",
            Self::Enchant => "enchant",
            Self::Rune => "rune",
            Self::Crafted => "crafted",
            Self::Desecrated => "desecrated",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Explicit => "EXP",
            Self::Implicit => "IMP",
            Self::Fractured => "FRC",
            Self::Enchant => "ENC",
            Self::Rune => "RUN",
            Self::Crafted => "CRF",
            Self::Desecrated => "DES",
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedMod {
    pub raw_text: String,
    pub template: String,
    pub kind: ModKind,
    pub value: Option<f64>,
    pub min_filter: Option<f64>,
    pub stat_id: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedItem {
    pub item_class: String,
    pub rarity: ItemRarity,
    pub name: String,
    pub base_type: String,
    pub ilvl: Option<u32>,
    pub quality: Option<u32>,
    pub stack_size: u32,
    pub corrupted: bool,
    pub phys_dps: Option<f64>,
    pub ele_dps: Option<f64>,
    pub total_dps: Option<f64>,
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub filter_dps: bool,
    pub filter_ilvl: bool,
    pub filter_base: bool,
    pub mods: Vec<ParsedMod>,
}

impl ParsedItem {
    pub fn display_title(&self) -> String {
        if !self.name.is_empty() && self.name != self.base_type {
            format!("{} — {}", self.name, self.base_type)
        } else if !self.name.is_empty() {
            self.name.clone()
        } else {
            self.base_type.clone()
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
}

#[derive(Debug, Clone)]
pub struct MarketListing {
    pub price_amount: f64,
    pub price_currency: String,
    pub indexed_ago: String,
    pub is_ange: bool,
    pub ilvl: Option<u32>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TradeSearchResult {
    pub total: usize,
    pub query_id: String,
    pub trade_url: String,
    pub listings: Vec<MarketListing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Available, // Instant Buyout + Online (default, like Exiled Exchange 2)
    Securable, // Instant Buyout (Ange) only
    Online,    // In-person online only
}

impl SearchMode {
    pub fn api_status(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Securable => "securable",
            Self::Online => "online",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Todos",
            Self::Securable => "Ange",
            Self::Online => "Online",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Available => Self::Securable,
            Self::Securable => Self::Online,
            Self::Online => Self::Available,
        }
    }
}

/// Normalizes a PoE 2 mod string into a GGG Trade 2 stat template key:
/// `"+84 to maximum Life"` -> `"# to maximum life"`
/// `"Adds 12 to 24 Fire Damage"` -> `"adds # to # fire damage"`
pub fn normalize_mod_template(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Strip trailing PoE 2 tags like "(implicit)", "(fractured)", "(enchant)", "(rune)", "(desecrated)"
    for tag in [
        "(implicit)",
        "(fractured)",
        "(enchant)",
        "(rune)",
        "(crafted)",
        "(desecrated)",
        "(augmented)",
    ] {
        if let Some(pos) = s.to_ascii_lowercase().rfind(tag) {
            s.truncate(pos);
            s = s.trim_end().to_string();
        }
    }
    // Replace numeric tokens (including optional leading +/- and decimals) with `#`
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

/// Extracts all numeric values from a mod line and returns their average (or single value).
pub fn extract_mod_value(raw: &str) -> Option<f64> {
    let mut nums = Vec::new();
    let bytes = raw.as_bytes();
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
            if let Ok(v) = raw[start..i].parse::<f64>() {
                nums.push(v);
            }
        } else {
            i += 1;
        }
    }
    if nums.is_empty() {
        None
    } else {
        Some(nums.iter().sum::<f64>() / nums.len() as f64)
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
    // Handles "120-210 (augmented)" or "15-30 (augmented), 20-40 (augmented)"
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

fn should_auto_enable_mod(template: &str, rarity: ItemRarity) -> bool {
    if rarity != ItemRarity::Rare {
        return false;
    }
    let t = template;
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
        || t.contains("increased physical damage")
        || t.contains("adds # to #")
}

fn clean_superior(s: &str) -> String {
    let t = s.trim();
    t.strip_prefix("Superior ").unwrap_or(t).to_string()
}

/// Parses a Path of Exile 2 `Ctrl+C` item description into structured data.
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
    let mut quality: Option<u32> = None;
    let mut stack_size: u32 = 1;
    let mut corrupted = false;
    let mut phys_avg = 0.0f64;
    let mut ele_avg = 0.0f64;
    let mut aps = 0.0f64;
    let mut armour: Option<u32> = None;
    let mut evasion: Option<u32> = None;
    let mut energy_shield: Option<u32> = None;
    let mut mods: Vec<ParsedMod> = Vec::new();
    let mut saw_ilvl = false;

    for sec in sections.iter().skip(1) {
        // Single-line metadata sections
        if sec.len() == 1 && sec[0].eq_ignore_ascii_case("Corrupted") {
            corrupted = true;
            continue;
        }
        if sec.len() == 1 && sec[0].eq_ignore_ascii_case("Unidentified") {
            continue;
        }
        if sec[0].starts_with("Requirements:") || sec[0].starts_with("Sockets:") {
            continue;
        }
        if sec[0].starts_with("Note:") || sec[0].starts_with("Place into") {
            continue;
        }

        // Check if this is a property / stats block
        let mut is_prop_sec = false;
        for &line in sec {
            if let Some(rest) = line.strip_prefix("Item Level:") {
                ilvl = parse_first_u32(rest);
                saw_ilvl = true;
                is_prop_sec = true;
            } else if let Some(rest) = line.strip_prefix("Quality:") {
                quality = parse_first_u32(rest);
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

        // Skip Unique flavor text (usually appears after explicit mods & has no numbers or starts with quotes)
        if rarity == ItemRarity::Unique
            && !mods.is_empty()
            && sec.iter().all(|l| extract_mod_value(l).is_none() && !l.contains('('))
        {
            continue;
        }
        if !saw_ilvl && matches!(rarity, ItemRarity::Currency | ItemRarity::Gem) {
            continue;
        }

        for &line in sec {
            let low = line.to_ascii_lowercase();
            if low.starts_with("right click")
                || low.starts_with("shift click")
                || low.starts_with("can be")
                || low.starts_with("corrupted")
                || low.starts_with("mirrored")
                || low.starts_with("grants skill:")
            {
                if low == "corrupted" {
                    corrupted = true;
                }
                continue;
            }
            let kind = if low.ends_with("(implicit)") {
                ModKind::Implicit
            } else if low.ends_with("(fractured)") {
                ModKind::Fractured
            } else if low.ends_with("(enchant)") {
                ModKind::Enchant
            } else if low.ends_with("(rune)") {
                ModKind::Rune
            } else if low.ends_with("(crafted)") {
                ModKind::Crafted
            } else if low.ends_with("(desecrated)") {
                ModKind::Desecrated
            } else {
                ModKind::Explicit
            };
            let template = normalize_mod_template(line);
            if template.len() < 4 {
                continue;
            }
            let val = extract_mod_value(line);
            let min_filter = val.map(|v| {
                if v > 0.0 {
                    (v * 0.85).floor().max(1.0)
                } else {
                    v
                }
            });
            let enabled = should_auto_enable_mod(&template, rarity);
            mods.push(ParsedMod {
                raw_text: line.to_string(),
                template,
                kind,
                value: val,
                min_filter,
                stat_id: None,
                enabled,
            });
        }
    }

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

    // Keep at most 4 auto-enabled mods so the initial Rare query isn't overly restrictive
    let mut enabled_cnt = 0usize;
    for m in &mut mods {
        if m.enabled {
            enabled_cnt += 1;
            if enabled_cnt > 4 {
                m.enabled = false;
            }
        }
    }

    Some(ParsedItem {
        item_class,
        rarity,
        name,
        base_type,
        ilvl,
        quality,
        stack_size,
        corrupted,
        phys_dps,
        ele_dps,
        total_dps,
        armour,
        evasion,
        energy_shield,
        filter_dps: total_dps.is_some() && rarity == ItemRarity::Rare,
        filter_ilvl: false,
        filter_base: rarity == ItemRarity::Unique,
        mods,
    })
}

/// Phase 1: Instant 0ms local lookup against `poe.ninja` `PriceDb`.
pub fn lookup_local_price(item: &ParsedItem, db: &PriceDb) -> Option<LocalPriceMatch> {
    if item.rarity == ItemRarity::Rare {
        return None;
    }
    let candidates = [item.name.as_str(), item.base_type.as_str()];
    for c in candidates {
        if c.trim().is_empty() {
            continue;
        }
        if let Some(p) = db.find_stash_item(c) {
            return Some(LocalPriceMatch {
                name: p.name.clone(),
                div: p.divine_value,
                ex: p.exalted_value,
                cha: p.chaos_value,
            });
        }
        if let Some(p) = db.find_item(c) {
            return Some(LocalPriceMatch {
                name: p.name.clone(),
                div: p.divine_value,
                ex: p.exalted_value,
                cha: p.chaos_value,
            });
        }
    }
    None
}

// ---------- Trade 2 Stats Catalog Cache ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StatsCacheFile {
    updated_at_unix: u64,
    /// Map: `"group|normalized_template"` -> `"explicit.stat_..."`
    by_group_template: HashMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Trade2StatsDb {
    by_group_template: HashMap<String, String>,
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

impl Trade2StatsDb {
    pub fn load_or_fetch() -> Self {
        let path = stats_cache_path();
        if path.exists() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(file) = serde_json::from_str::<StatsCacheFile>(&raw) {
                    if now_unix().saturating_sub(file.updated_at_unix) < STATS_CACHE_TTL_SECS
                        && !file.by_group_template.is_empty()
                    {
                        return Self {
                            by_group_template: file.by_group_template,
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
                        let norm = normalize_mod_template(text);
                        let key = format!("{gid}|{norm}");
                        map.entry(key).or_insert_with(|| id.to_string());
                    }
                }
            }
        }
        let cache = StatsCacheFile {
            updated_at_unix: now_unix(),
            by_group_template: map.clone(),
        };
        if let Ok(json_str) = serde_json::to_string(&cache) {
            let _ = fs::write(stats_cache_path(), json_str);
        }
        Ok(Self {
            by_group_template: map,
        })
    }

    pub fn resolve_mod(&self, kind: ModKind, template: &str) -> Option<String> {
        let primary = format!("{}|{}", kind.group_key(), template);
        if let Some(id) = self.by_group_template.get(&primary) {
            return Some(id.clone());
        }
        // Fallback: try explicit, then implicit, then rune
        for grp in ["explicit", "implicit", "fractured", "enchant", "rune"] {
            let k = format!("{grp}|{template}");
            if let Some(id) = self.by_group_template.get(&k) {
                return Some(id.clone());
            }
        }
        None
    }

    pub fn bind_item_mods(&self, item: &mut ParsedItem) {
        for m in &mut item.mods {
            m.stat_id = self.resolve_mod(m.kind, &m.template);
            if m.stat_id.is_none() {
                m.enabled = false;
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
    } else {
        None
    }
}

/// Builds the official Trade 2 JSON search payload for a single parsed item.
pub fn build_item_search_payload(item: &ParsedItem, mode: SearchMode) -> Value {
    let mut query = serde_json::Map::new();
    query.insert("status".into(), json!({ "option": mode.api_status() }));

    match item.rarity {
        ItemRarity::Unique => {
            if !item.name.is_empty() {
                query.insert("name".into(), json!(item.name));
            }
            if !item.base_type.is_empty() && item.base_type != item.name {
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

    let mut filters = serde_json::Map::new();

    // Type / category / ilvl filter
    let mut type_inner = serde_json::Map::new();
    if item.rarity != ItemRarity::Unique && !item.filter_base {
        if let Some(cat) = item_class_to_trade_category(&item.item_class) {
            type_inner.insert("category".into(), json!({ "option": cat }));
        }
    }
    if item.filter_ilvl {
        if let Some(ilvl) = item.ilvl {
            type_inner.insert("ilvl".into(), json!({ "min": ilvl }));
        }
    }
    if !type_inner.is_empty() {
        filters.insert("type_filters".into(), json!({ "filters": type_inner }));
    }

    // Weapon DPS filter
    if item.filter_dps {
        if let Some(dps) = item.total_dps {
            let min_dps = (dps * 0.85).floor().max(1.0);
            filters.insert(
                "equipment_filters".into(),
                json!({ "filters": { "dps": { "min": min_dps } } }),
            );
        }
    }

    // Stat filters
    let mut stat_filters = Vec::new();
    for m in &item.mods {
        if !m.enabled {
            continue;
        }
        let Some(ref sid) = m.stat_id else {
            continue;
        };
        if let Some(min_v) = m.min_filter {
            stat_filters.push(json!({
                "id": sid,
                "value": { "min": min_v }
            }));
        } else {
            stat_filters.push(json!({ "id": sid }));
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

fn format_indexed_ago(iso: &str) -> String {
    // Minimal RFC3339 parser for "YYYY-MM-DDTHH:MM:SSZ"
    if iso.len() < 19 {
        return "-".to_string();
    }
    let y: i64 = iso[0..4].parse().unwrap_or(2026);
    let mo: i64 = iso[5..7].parse().unwrap_or(1);
    let d: i64 = iso[8..10].parse().unwrap_or(1);
    let hh: i64 = iso[11..13].parse().unwrap_or(0);
    let mm: i64 = iso[14..16].parse().unwrap_or(0);
    let ss: i64 = iso[17..19].parse().unwrap_or(0);
    // Civil date to days since 1970-01-01 (Howard Hinnant algorithm)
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

/// Phase 2: Executes a live Trade 2 search + fetch for the given parsed item and returns top 10 listings.
pub fn query_trade2_for_item(
    item: &ParsedItem,
    league: &str,
    mode: SearchMode,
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
    let payload = build_item_search_payload(item, mode);
    let resp = client
        .post(&url)
        .header("Accept", "application/json")
        .json(&payload)
        .send()
        .map_err(|e| format!("Error Trade 2: {e}"))?;

    let status = resp.status();
    if status.as_u16() == 429 {
        return Err("Rate limit de Trade 2 (429). Espera unos segundos.".to_string());
    }
    if !status.is_success() {
        return Err(format!("Trade 2 devolvió HTTP {status}"));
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
                .take(10)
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
        });
    }

    let fetch_url = format!(
        "https://www.pathofexile.com/api/trade2/fetch/{}?query={}",
        ids.join(","),
        url_encode(&query_id)
    );
    let fresp = client
        .get(&fetch_url)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("Error fetch Trade 2: {e}"))?;
    if !fresp.status().is_success() {
        return Err(format!("Trade 2 fetch HTTP {}", fresp.status()));
    }
    let fbody: Value = fresp.json().map_err(|e| format!("JSON fetch: {e}"))?;
    let mut listings = Vec::new();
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
            let ilvl = entry
                .get("item")
                .and_then(|i| i.get("ilvl"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            listings.push(MarketListing {
                price_amount: amount,
                price_currency: cur,
                indexed_ago: indexed,
                is_ange,
                ilvl,
            });
        }
    }

    Ok(TradeSearchResult {
        total,
        query_id,
        trade_url,
        listings,
    })
}

/// Sends `Ctrl+C` to the active game window and reads the copied PoE 2 item text from the clipboard.
pub fn copy_item_under_cursor() -> Option<String> {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_CONTROL,
    };

    unsafe {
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
            mk_key(0x44, true),       // D up
            mk_key(VK_CONTROL.0, false),
            mk_key(0x43, false),      // C down
            mk_key(0x43, true),       // C up
            mk_key(VK_CONTROL.0, true),
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);

        // Wait up to 240 ms for PoE 2 to populate the clipboard
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(20));
            if GetClipboardSequenceNumber() != before_seq {
                break;
            }
        }

        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut text: Option<String> = None;
        if let Ok(h) = GetClipboardData(13) {
            // CF_UNICODETEXT = 13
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
            normalize_mod_template("+84 to maximum Life"),
            "# to maximum life"
        );
        assert_eq!(
            normalize_mod_template("Adds 12 to 24 Fire Damage (fractured)"),
            "adds # to # fire damage"
        );
        assert_eq!(
            normalize_mod_template("+32% to Cold Resistance (implicit)"),
            "#% to cold resistance"
        );
        assert_eq!(extract_mod_value("+84 to maximum Life"), Some(84.0));
        assert_eq!(extract_mod_value("Adds 12 to 24 Fire Damage"), Some(18.0));
    }

    #[test]
    fn test_parse_poe2_rare_weapon_clipboard() {
        let sample = "\
Item Class: Quarterstaves
Rarity: Rare
Storm Pillar
Gothic Quarterstaff
--------
Physical Damage: 110-210 (augmented)
Elemental Damage: 20-40 (augmented)
Critical Hit Chance: 11.50%
Attacks per Second: 1.50 (augmented)
--------
Requirements:
Level: 65
--------
Item Level: 81
--------
+15% to Cold Resistance (implicit)
--------
140% increased Physical Damage
Adds 20 to 40 Fire Damage
+84 to maximum Life
+36% to Lightning Resistance
--------
Corrupted";

        let item = parse_poe2_clipboard(sample).expect("parsed rare");
        assert_eq!(item.rarity, ItemRarity::Rare);
        assert_eq!(item.name, "Storm Pillar");
        assert_eq!(item.base_type, "Gothic Quarterstaff");
        assert_eq!(item.ilvl, Some(81));
        assert!(item.corrupted);
        assert_eq!(item.phys_dps, Some(240.0));
        assert_eq!(item.ele_dps, Some(45.0));
        assert_eq!(item.total_dps, Some(285.0));
        assert_eq!(item.mods.len(), 5);
        assert_eq!(item.mods[0].kind, ModKind::Implicit);
        assert_eq!(item.mods[3].template, "# to maximum life");
        assert_eq!(item.mods[3].min_filter, Some(71.0));
    }

    #[test]
    fn test_parse_poe2_unique_and_build_payload() {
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
+40 to maximum Mana
+18% to Cold Resistance
--------
Some flavor text here";

        let mut item = parse_poe2_clipboard(sample).expect("parsed unique");
        assert_eq!(item.rarity, ItemRarity::Unique);
        assert_eq!(item.name, "Nightscale");
        assert_eq!(item.base_type, "Wrapped Mitts");
        assert_eq!(item.mods.len(), 2);

        item.mods[0].stat_id = Some("explicit.stat_1050105434".to_string());
        item.mods[0].enabled = true;
        let payload = build_item_search_payload(&item, SearchMode::Available);
        let s = serde_json::to_string(&payload).unwrap();
        assert!(s.contains(r#""name":"Nightscale""#));
        assert!(s.contains(r#""type":"Wrapped Mitts""#));
        assert!(s.contains(r#""option":"available""#));
        assert!(s.contains("explicit.stat_1050105434"));
    }
}
