use chrono::{DateTime, Local, Utc};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;
use strsim::{jaro_winkler, levenshtein};

const USER_AGENT: &str = "RunePolle/0.1";

const EXCHANGE_CATEGORIES: &[&str] = &[
    "Currency",
    "Fragments",
    "Abyss",
    "UncutGems",
    "LineageSupportGems",
    "Essences",
    "SoulCores",
    "Idols",
    "Runes",
    "Ritual",
    "Expedition",
    "Delirium",
    "Breach",
    "Verisium",
    "Forgemarks",
];

const UNIQUE_STASH_CATEGORIES: &[&str] = &[
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueSanctumRelics",
    "UniqueTablets",
    "PrecursorTablets",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrencyRates {
    pub exalted_per_divine: f64,
    pub chaos_per_divine: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub divine_value: f64,
    pub chaos_value: f64,
    pub exalted_value: f64,
    pub volume_primary_value: f64,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniqueCandidate {
    pub name: String,
    pub base_type: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub icon_key: Option<String>,
}

pub fn extract_icon_key(url: &str) -> Option<String> {
    let clean = url.split('?').next().unwrap_or(url).trim();
    let last = clean.rsplit('/').next().unwrap_or("").trim();
    if last.is_empty() {
        None
    } else {
        Some(last.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceCache {
    pub league: String,
    pub updated_at_unix: i64,
    pub updated_at_iso: String,
    pub rates: CurrencyRates,
    pub items: Vec<PriceItem>,
    /// Full PoE 2 Exchange catalog (all 13 categories) used for public Stash Tab valuation.
    #[serde(default)]
    pub stash_items: Vec<PriceItem>,
    /// Unique item possibilities grouped by normalized `base_type` (for unidentified unique disambiguation).
    #[serde(default)]
    pub unique_bases: HashMap<String, Vec<UniqueCandidate>>,
}

#[derive(Debug, Deserialize)]
struct IndexStateResponse {
    #[serde(rename = "economyLeagues", default)]
    economy_leagues: Vec<LeagueEntry>,
}

#[derive(Debug, Deserialize)]
struct LeagueEntry {
    name: String,
    #[serde(default)]
    hardcore: bool,
    #[serde(default)]
    indexed: bool,
}

#[derive(Debug, Deserialize)]
struct ExchangeOverviewResponse {
    core: Option<ExchangeCore>,
    #[serde(default)]
    lines: Vec<ExchangeLine>,
    #[serde(default)]
    items: Vec<ExchangeItemMeta>,
}

#[derive(Debug, Deserialize)]
struct ExchangeCore {
    #[serde(default)]
    primary: String,
    #[serde(default)]
    rates: HashMap<String, f64>,
}

#[derive(Debug, Deserialize)]
struct ExchangeLine {
    id: String,
    #[serde(rename = "primaryValue", default)]
    primary_value: f64,
    #[serde(rename = "volumePrimaryValue", default)]
    volume_primary_value: f64,
}

#[derive(Debug, Deserialize)]
struct ExchangeItemMeta {
    id: String,
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    image: String,
}

#[derive(Debug, Deserialize)]
struct StashUniqueOverviewResponse {
    core: Option<ExchangeCore>,
    #[serde(default)]
    lines: Vec<StashUniqueLine>,
}

#[derive(Debug, Deserialize)]
struct StashUniqueLine {
    #[serde(default)]
    name: String,
    #[serde(rename = "baseType", default)]
    base_type: String,
    #[serde(default)]
    variant: String,
    #[serde(rename = "primaryValue", default)]
    primary_value: f64,
    #[serde(rename = "listingCount", default)]
    listing_count: u32,
    #[serde(default)]
    corrupted: bool,
    #[serde(default)]
    icon: String,
}

pub struct PriceDb {
    pub cache: PriceCache,
    exact_map: HashMap<String, usize>,
    compact_map: HashMap<String, usize>,
    names_norm: Vec<(String, String, usize)>,
    stash_exact_map: HashMap<String, usize>,
    stash_compact_map: HashMap<String, usize>,
}

impl PriceDb {
    pub fn from_cache(cache: PriceCache) -> Self {
        let mut exact_map = HashMap::with_capacity(cache.items.len());
        let mut compact_map = HashMap::with_capacity(cache.items.len());
        let mut names_norm = Vec::with_capacity(cache.items.len());
        for (idx, item) in cache.items.iter().enumerate() {
            let norm = normalize_name(&item.name);
            if !norm.is_empty() && !exact_map.contains_key(&norm) {
                let compact = norm.replace(' ', "");
                exact_map.insert(norm.clone(), idx);
                compact_map.entry(compact.clone()).or_insert(idx);
                names_norm.push((norm, compact, idx));
            }
        }
        let mut stash_exact_map = HashMap::with_capacity(cache.stash_items.len());
        let mut stash_compact_map = HashMap::with_capacity(cache.stash_items.len());
        for (idx, item) in cache.stash_items.iter().enumerate() {
            let norm = normalize_name(&item.name);
            if !norm.is_empty() && !stash_exact_map.contains_key(&norm) {
                let compact = norm.replace(' ', "");
                stash_exact_map.insert(norm, idx);
                stash_compact_map.entry(compact).or_insert(idx);
            }
        }
        Self {
            cache,
            exact_map,
            compact_map,
            names_norm,
            stash_exact_map,
            stash_compact_map,
        }
    }

    pub fn find_stash_item(&self, query: &str) -> Option<&PriceItem> {
        let norm = normalize_name(query);
        if norm.is_empty() {
            return None;
        }
        if !self.cache.stash_items.is_empty() {
            if let Some(&idx) = self.stash_exact_map.get(&norm) {
                return self.cache.stash_items.get(idx);
            }
            let compact = norm.replace(' ', "");
            if let Some(&idx) = self.stash_compact_map.get(&compact) {
                return self.cache.stash_items.get(idx);
            }
        }
        if let Some(&idx) = self.exact_map.get(&norm) {
            return self.cache.items.get(idx);
        }
        let compact = norm.replace(' ', "");
        if let Some(&idx) = self.compact_map.get(&compact) {
            return self.cache.items.get(idx);
        }
        None
    }

    pub fn find_uniques_by_base(&self, base_type: &str) -> Vec<UniqueCandidate> {
        let norm = normalize_name(base_type);
        if norm.is_empty() {
            return Vec::new();
        }
        self.cache.unique_bases.get(&norm).cloned().unwrap_or_default()
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let cache: PriceCache = serde_json::from_str(&raw)
            .map_err(|e| format!("Failed to parse {}: {e}", path.display()))?;
        Ok(Self::from_cache(cache))
    }

    pub fn is_stale(&self, refresh_interval_secs: u64) -> bool {
        let now = Utc::now().timestamp();
        let age = now.saturating_sub(self.cache.updated_at_unix);
        age >= refresh_interval_secs as i64
    }

    pub fn age_label(&self) -> String {
        let now = Utc::now().timestamp();
        let secs = now.saturating_sub(self.cache.updated_at_unix).max(0);
        if secs < 60 {
            format!("{secs}s")
        } else if secs < 3600 {
            format!("{}m", secs / 60)
        } else {
            format!("{}h{}m", secs / 3600, (secs % 3600) / 60)
        }
    }

    pub fn updated_at_local_str(&self, include_year: bool) -> String {
        if let Some(dt) = DateTime::from_timestamp(self.cache.updated_at_unix, 0) {
            let local = dt.with_timezone(&Local);
            if include_year {
                local.format("%d/%m/%Y %H:%M").to_string()
            } else {
                local.format("%d/%m %H:%M").to_string()
            }
        } else {
            self.age_label()
        }
    }

    pub fn find_item(&self, query: &str) -> Option<&PriceItem> {
        let norm = normalize_name(query);
        if norm.len() < 3 {
            return None;
        }
        if let Some(&idx) = self.exact_map.get(&norm) {
            return self.cache.items.get(idx);
        }
        let compact = norm.replace(' ', "");
        if let Some(&idx) = self.compact_map.get(&compact) {
            return self.cache.items.get(idx);
        }

        let mut best_idx: Option<usize> = None;
        let mut best_score = 0.0_f64;

        for (cand, cand_compact, idx) in &self.names_norm {
            let jw = jaro_winkler(&norm, cand).max(jaro_winkler(&compact, cand_compact));
            let lev_ok = (norm.len() >= 6 && cand.len() >= 6 && levenshtein(&norm, cand) <= 2)
                || (compact.len() >= 6
                    && cand_compact.len() >= 6
                    && levenshtein(&compact, cand_compact) <= 2);
            if (jw >= 0.87 || lev_ok) && jw > best_score {
                best_score = jw;
                best_idx = Some(*idx);
            }
        }

        best_idx.and_then(|i| self.cache.items.get(i))
    }
}

pub fn normalize_name(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            '’' | '‘' | '`' => '\'',
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            _ => c,
        })
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '\'')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn format_price(div: f64, ex: f64, chaos: f64, primary: &str) -> String {
    match primary.to_lowercase().as_str() {
        "divine" | "div" => {
            if div >= 0.1 {
                format!("{div:.2} div ({ex:.1} ex)")
            } else {
                format!("{ex:.1} ex")
            }
        }
        "chaos" | "c" => {
            if div >= 0.5 {
                format!("{div:.2} div ({chaos:.1} c)")
            } else if chaos >= 0.1 {
                format!("{chaos:.1} c ({ex:.1} ex)")
            } else {
                format!("{ex:.2} ex")
            }
        }
        _ => {
            if div >= 0.5 {
                format!("{div:.2} div ({ex:.0} ex)")
            } else if ex >= 1.0 {
                format!("{ex:.1} ex ({chaos:.1} c)")
            } else if ex >= 0.05 {
                format!("{ex:.2} ex")
            } else {
                "< 0.05 ex".to_string()
            }
        }
    }
}

pub fn format_unit_price(ex: f64, div: f64) -> String {
    if div >= 0.5 {
        format!("{div:.2} div/u")
    } else if ex >= 1.0 {
        format!("{ex:.1} ex/u")
    } else if ex >= 0.05 {
        format!("{ex:.2} ex/u")
    } else {
        "<0.05 ex/u".to_string()
    }
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn resolve_league(client: &Client, configured: &str) -> String {
    if !configured.eq_ignore_ascii_case("auto") && !configured.trim().is_empty() {
        return configured.trim().to_string();
    }

    let url = "https://poe.ninja/poe2/api/data/index-state";
    if let Ok(resp) = client.get(url).send() {
        if let Ok(state) = resp.json::<IndexStateResponse>() {
            if let Some(found) = state
                .economy_leagues
                .iter()
                .find(|l| l.indexed && !l.hardcore)
            {
                return found.name.clone();
            }
            if let Some(found) = state.economy_leagues.iter().find(|l| !l.hardcore) {
                return found.name.clone();
            }
        }
    }
    "Standard".to_string()
}

pub fn format_div_ex_cha(div: f64, ex: f64, cha: f64) -> String {
    let (u_div, u_ex, u_cha) = crate::theme::active_currency_format().labels();
    if div <= 0.0 && ex <= 0.0 && cha <= 0.0 {
        return format!("0 {u_div} / 0 {u_ex} / 0 {u_cha}");
    }
    let div_s = if div >= 10.0 {
        format!("{div:.1}")
    } else {
        format!("{div:.2}")
    };
    let ex_s = if ex >= 10.0 {
        format!("{ex:.0}")
    } else {
        format!("{ex:.1}")
    };
    let cha_s = if cha >= 10.0 {
        format!("{cha:.0}")
    } else {
        format!("{cha:.1}")
    };
    format!("{div_s} {u_div} / {ex_s} {u_ex} / {cha_s} {u_cha}")
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn fetch_and_save(league_cfg: &str, cache_path: &Path) -> Result<PriceCache, String> {
    let client = build_client()?;
    let league = resolve_league(&client, league_cfg);
    let encoded_league = url_encode(&league);

    let mut dedup: HashMap<String, PriceItem> = HashMap::new();
    let mut stash_dedup: HashMap<String, PriceItem> = HashMap::new();
    let mut exalted_per_divine = 0.0_f64;
    let mut chaos_per_divine = 0.0_f64;

    for &cat in EXCHANGE_CATEGORIES {
        let url = format!(
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={encoded_league}&type={cat}"
        );
        let resp = match client.get(&url).send() {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let data: ExchangeOverviewResponse = match resp.json() {
            Ok(d) => d,
            Err(_) => continue,
        };

        let (primary, rates) = match &data.core {
            Some(c) => (c.primary.as_str(), &c.rates),
            None => continue,
        };

        let ex_rate = rates.get("exalted").copied().unwrap_or(0.0);
        let ch_rate = rates.get("chaos").copied().unwrap_or(0.0);
        let div_rate = rates.get("divine").copied().unwrap_or(0.0);

        if primary == "divine" {
            if ex_rate > 0.0 {
                exalted_per_divine = ex_rate;
            }
            if ch_rate > 0.0 {
                chaos_per_divine = ch_rate;
            }
        } else if primary == "chaos" && div_rate > 0.0 {
            chaos_per_divine = 1.0 / div_rate;
            if ex_rate > 0.0 {
                exalted_per_divine = ex_rate / div_rate;
            }
        }

        let meta_by_id: HashMap<&str, &ExchangeItemMeta> =
            data.items.iter().map(|m| (m.id.as_str(), m)).collect();

        for line in &data.lines {
            let meta = match meta_by_id.get(line.id.as_str()) {
                Some(m) => m,
                None => continue,
            };

            let (div_val, ex_val, ch_val) = match primary {
                "divine" => {
                    let d = line.primary_value;
                    (d, d * ex_rate, d * ch_rate)
                }
                "chaos" => {
                    let c = line.primary_value;
                    let d = if div_rate > 0.0 { c * div_rate } else { 0.0 };
                    let e = if ex_rate > 0.0 { c * ex_rate } else { 0.0 };
                    (d, e, c)
                }
                "exalted" => {
                    let e = line.primary_value;
                    let d = if div_rate > 0.0 { e * div_rate } else { 0.0 };
                    let c = if ch_rate > 0.0 { e * ch_rate } else { 0.0 };
                    (d, e, c)
                }
                _ => (0.0, line.primary_value, 0.0),
            };

            let norm = normalize_name(&meta.name);
            let category = if meta.category.is_empty() {
                cat.to_string()
            } else {
                meta.category.clone()
            };

            let item = PriceItem {
                id: meta.id.clone(),
                name: meta.name.clone(),
                category,
                divine_value: div_val,
                chaos_value: ch_val,
                exalted_value: ex_val,
                volume_primary_value: line.volume_primary_value,
                icon_url: if meta.image.trim().is_empty() {
                    None
                } else {
                    Some(meta.image.trim().to_string())
                },
            };

            match stash_dedup.get(&norm) {
                Some(existing) if existing.volume_primary_value >= item.volume_primary_value => {}
                _ => {
                    stash_dedup.insert(norm.clone(), item.clone());
                }
            }

            if !crate::runeshape_items::is_runeshape_item(&norm) {
                continue;
            }

            match dedup.get(&norm) {
                Some(existing) if existing.volume_primary_value >= item.volume_primary_value => {}
                _ => {
                    dedup.insert(norm, item);
                }
            }
        }
    }

    // Also fetch all PoE 2 stash overview categories (uniques, relics, precursor tablets)
    let mut unique_scores: HashMap<String, (bool, bool, u32)> = HashMap::new();
    let mut unique_bases_dedup: HashMap<String, HashMap<String, UniqueCandidate>> = HashMap::new();
    for &cat in UNIQUE_STASH_CATEGORIES {
        let url = format!(
            "https://poe.ninja/poe2/api/economy/stash/current/item/overview?league={encoded_league}&type={cat}"
        );
        let resp = match client.get(&url).send() {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let data: StashUniqueOverviewResponse = match resp.json() {
            Ok(d) => d,
            Err(_) => continue,
        };
        let (primary, rates) = match &data.core {
            Some(c) => (c.primary.as_str(), &c.rates),
            None => continue,
        };
        let ex_rate = rates.get("exalted").copied().unwrap_or(exalted_per_divine);
        let ch_rate = rates.get("chaos").copied().unwrap_or(chaos_per_divine);
        let div_rate = rates.get("divine").copied().unwrap_or(0.0);

        for line in &data.lines {
            let u_name = line.name.trim();
            let u_base = line.base_type.trim();
            if cat != "PrecursorTablets" && !u_name.is_empty() && !u_base.is_empty() {
                let base_key = normalize_name(u_base);
                let name_key = normalize_name(u_name);
                let icon_url = if line.icon.trim().is_empty() {
                    None
                } else {
                    Some(line.icon.trim().to_string())
                };
                let icon_key = icon_url.as_deref().and_then(extract_icon_key);
                let by_name = unique_bases_dedup.entry(base_key).or_default();
                by_name
                    .entry(name_key)
                    .and_modify(|existing| {
                        if existing.icon_url.is_none() && icon_url.is_some() {
                            existing.icon_url = icon_url.clone();
                            existing.icon_key = icon_key.clone();
                        }
                    })
                    .or_insert_with(|| UniqueCandidate {
                        name: u_name.to_string(),
                        base_type: u_base.to_string(),
                        icon_url,
                        icon_key,
                    });
            }
            let label = if !u_name.is_empty() {
                u_name
            } else {
                u_base
            };
            if label.is_empty() || line.primary_value <= 0.0 {
                continue;
            }
            let (div_val, ex_val, ch_val) = match primary {
                "divine" => {
                    let d = line.primary_value;
                    (d, d * ex_rate, d * ch_rate)
                }
                "chaos" => {
                    let c = line.primary_value;
                    let d = if div_rate > 0.0 {
                        c * div_rate
                    } else if ch_rate > 0.0 {
                        c / ch_rate
                    } else {
                        0.0
                    };
                    let e = if ex_rate > 0.0 && div_rate > 0.0 {
                        c * ex_rate
                    } else {
                        d * ex_rate
                    };
                    (d, e, c)
                }
                "exalted" => {
                    let e = line.primary_value;
                    let d = if div_rate > 0.0 {
                        e * div_rate
                    } else if ex_rate > 0.0 {
                        e / ex_rate
                    } else {
                        0.0
                    };
                    let c = if ch_rate > 0.0 && div_rate > 0.0 {
                        e * ch_rate
                    } else {
                        d * ch_rate
                    };
                    (d, e, c)
                }
                _ => (0.0, line.primary_value, 0.0),
            };
            let norm = normalize_name(label);
            // Prefer non-corrupted, Normal/default variant, then highest listing count
            let is_base_variant = line.variant.is_empty()
                || line.variant.eq_ignore_ascii_case("normal");
            let cand_rank = (!line.corrupted, is_base_variant, line.listing_count);
            if let Some(&prev_rank) = unique_scores.get(&norm) {
                if cand_rank <= prev_rank {
                    continue;
                }
            }
            unique_scores.insert(norm.clone(), cand_rank);
            let category = if cat == "PrecursorTablets" {
                "Tablet:Precursor".to_string()
            } else {
                format!("Unique:{cat}")
            };
            stash_dedup.insert(
                norm,
                PriceItem {
                    id: format!("stash-{cat}-{}", label.to_lowercase().replace(' ', "-")),
                    name: label.to_string(),
                    category,
                    divine_value: div_val,
                    chaos_value: ch_val,
                    exalted_value: ex_val,
                    volume_primary_value: line.listing_count as f64,
                    icon_url: None,
                },
            );
        }
    }

    // Ensure Divine Orb, Exalted Orb, and Chaos Orb exist for baseline stash valuation
    for (name, id, div_v, ex_v, ch_v) in [
        ("Divine Orb", "divine", 1.0, exalted_per_divine, chaos_per_divine),
        (
            "Exalted Orb",
            "exalted",
            if exalted_per_divine > 0.0 { 1.0 / exalted_per_divine } else { 0.0 },
            1.0,
            if exalted_per_divine > 0.0 { chaos_per_divine / exalted_per_divine } else { 0.0 },
        ),
        (
            "Chaos Orb",
            "chaos",
            if chaos_per_divine > 0.0 { 1.0 / chaos_per_divine } else { 0.0 },
            if chaos_per_divine > 0.0 { exalted_per_divine / chaos_per_divine } else { 0.0 },
            1.0,
        ),
    ] {
        let knorm = normalize_name(name);
        let baseline = PriceItem {
            id: id.to_string(),
            name: name.to_string(),
            category: "Currency".to_string(),
            divine_value: div_v,
            chaos_value: ch_v,
            exalted_value: ex_v,
            volume_primary_value: 1_000_000.0,
            icon_url: None,
        };
        if !stash_dedup.contains_key(&knorm) && ex_v > 0.0 {
            stash_dedup.insert(knorm.clone(), baseline.clone());
        }
        if id == "divine" && !dedup.contains_key(&knorm) && exalted_per_divine > 0.0 {
            dedup.insert(knorm, baseline);
        }
    }

    if dedup.is_empty() && stash_dedup.is_empty() {
        return Err(format!(
            "No items returned from poe.ninja for league '{league}'"
        ));
    }

    let mut items: Vec<PriceItem> = dedup.into_values().collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    let mut stash_items: Vec<PriceItem> = stash_dedup.into_values().collect();
    stash_items.sort_by(|a, b| a.name.cmp(&b.name));
    let mut unique_bases: HashMap<String, Vec<UniqueCandidate>> = HashMap::new();
    for (base_key, by_name) in unique_bases_dedup {
        let mut list: Vec<UniqueCandidate> = by_name.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        unique_bases.insert(base_key, list);
    }

    let now = Utc::now();
    let cache = PriceCache {
        league,
        updated_at_unix: now.timestamp(),
        updated_at_iso: now.to_rfc3339(),
        rates: CurrencyRates {
            exalted_per_divine,
            chaos_per_divine,
        },
        items,
        stash_items,
        unique_bases,
    };

    let tmp_path = cache_path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(&cache)
        .map_err(|e| format!("Failed to serialize price cache: {e}"))?;
    fs::write(&tmp_path, json)
        .map_err(|e| format!("Failed to write {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, cache_path)
        .map_err(|e| format!("Failed to finalize {}: {e}", cache_path.display()))?;

    Ok(cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db(age_secs: i64) -> PriceDb {
        let cache = PriceCache {
            league: "Conquerors of Wraeclast".to_string(),
            updated_at_unix: Utc::now().timestamp() - age_secs,
            updated_at_iso: "2026-01-01T00:00:00Z".to_string(),
            rates: CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            items: vec![PriceItem {
                id: "thane-girt".into(),
                name: "Thane Girt's Rune of Wildness".into(),
                category: "Runes".into(),
                divine_value: 0.011,
                chaos_value: 0.25,
                exalted_value: 1.7,
                volume_primary_value: 50.0,
                icon_url: None,
            }],
            unique_bases: HashMap::new(),
            stash_items: vec![PriceItem {
                id: "exalted".into(),
                name: "Exalted Orb".into(),
                category: "Currency".into(),
                divine_value: 1.0 / 150.0,
                chaos_value: 25.0 / 150.0,
                exalted_value: 1.0,
                volume_primary_value: 1000.0,
                icon_url: None,
            }],
        };
        PriceDb::from_cache(cache)
    }

    #[test]
    fn test_find_item_space_split_and_typo() {
        let db = test_db(60);
        assert!(db.find_item("Thane Girt's Rune of Wildness").is_some());
        assert!(db.find_item("T hane Girt's Rune of Wildness").is_some());
        assert!(db.find_item("Thane Girt's Rune of Wlidness").is_some());
        assert!(!db.is_stale(7200));
        assert!(test_db(7205).is_stale(7200));
    }

    #[test]
    fn test_format_price_tiers() {
        assert_eq!(format_price(1.25, 190.0, 31.0, "exalted"), "1.25 div (190 ex)");
        assert_eq!(format_price(0.05, 5.3, 0.9, "exalted"), "5.3 ex (0.9 c)");
        assert_eq!(format_price(0.0, 0.01, 0.0, "exalted"), "< 0.05 ex");
        assert_eq!(format_div_ex_cha(2.2, 330.0, 55.0), "2.20 div / 330 ex / 55 cha");
        assert_eq!(format_div_ex_cha(0.0, 0.0, 0.0), "0 div / 0 ex / 0 cha");
        assert_eq!(format_div_ex_cha(12.34, 1851.0, 308.5), "12.3 div / 1851 ex / 308 cha");
    }
}
