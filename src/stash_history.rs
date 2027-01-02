//! Persistent history snapshots & category breakdown for the Alijo dashboard charts.

use crate::config::app_dir;
use crate::prices::PriceDb;
use crate::stash_api::StashValuation;
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const MAX_SNAPSHOTS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StashSnapshot {
    pub timestamp_unix: i64,
    pub tab_name: String,
    pub total_div: f64,
    pub total_ex: f64,
    pub total_cha: f64,
    pub item_count: usize,
    #[serde(default)]
    pub delta_div: f64,
    #[serde(default)]
    pub delta_pct: f64,
    #[serde(default)]
    pub tabs_summary: Vec<(String, f64)>,
    #[serde(default)]
    pub top_deltas: Vec<String>,
}

impl StashSnapshot {
    pub fn short_label(&self) -> String {
        if let Some(dt) = DateTime::from_timestamp(self.timestamp_unix, 0) {
            dt.with_timezone(&Local).format("%H:%M").to_string()
        } else {
            "--:--".to_string()
        }
    }

    pub fn date_time_label(&self) -> String {
        if let Some(dt) = DateTime::from_timestamp(self.timestamp_unix, 0) {
            dt.with_timezone(&Local).format("%d %b, %H:%M").to_string()
        } else {
            String::new()
        }
    }
}

#[derive(Debug, Clone)]
pub struct CategorySlice {
    pub label: String,
    pub value_div: f64,
    pub color: (u8, u8, u8),
}

pub fn history_path() -> PathBuf {
    app_dir().join("stash_history.json")
}

pub fn load_history() -> Vec<StashSnapshot> {
    let path = history_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(list) = serde_json::from_str::<Vec<StashSnapshot>>(&raw) {
            return list;
        }
    }
    Vec::new()
}

pub fn save_history(list: &[StashSnapshot]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(list)
        .map_err(|e| format!("Error serializando historial: {e}"))?;
    fs::write(history_path(), json).map_err(|e| format!("Error guardando historial: {e}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CachedItem {
    pub name: String,
    pub qty: u32,
    pub total_div: f64,
    #[serde(default)]
    pub rarity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CachedTab {
    pub tab_key: String,
    pub label: String,
    pub source: String, // "public" | "ocr"
    pub total_div: f64,
    pub total_ex: f64,
    pub total_cha: f64,
    pub item_count: usize,
    pub updated_unix: i64,
    #[serde(default)]
    pub items: Vec<CachedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StashCache {
    pub date_key: String,
    pub tabs: HashMap<String, CachedTab>,
}

#[derive(Debug, Clone, Default)]
pub struct CacheDiff {
    pub delta_div: f64,
    pub delta_pct: f64,
    pub top_deltas: Vec<String>,
}

pub fn stash_cache_path() -> PathBuf {
    app_dir().join("stash_cache.json")
}

pub fn load_stash_cache() -> StashCache {
    if let Ok(raw) = fs::read_to_string(stash_cache_path()) {
        if let Ok(mut c) = serde_json::from_str::<StashCache>(&raw) {
            c.date_key = DailyBalance::today_key();
            return c;
        }
    }
    StashCache {
        date_key: DailyBalance::today_key(),
        tabs: HashMap::new(),
    }
}

pub fn save_stash_cache(cache: &StashCache) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cache)
        .map_err(|e| format!("Error serializando caché del alijo: {e}"))?;
    fs::write(stash_cache_path(), json)
        .map_err(|e| format!("Error guardando caché del alijo: {e}"))
}

fn aggregate_cached_items<'a, I>(items: I) -> Vec<CachedItem>
where
    I: IntoIterator<Item = &'a crate::stash_api::StashItem>,
{
    let mut agg: HashMap<String, (u32, f64, String)> = HashMap::new();
    for it in items {
        let e = agg
            .entry(it.name.clone())
            .or_insert_with(|| (0, 0.0, it.rarity.clone()));
        e.0 += it.stack_size;
        e.1 += it.total_div;
        if e.2.is_empty() && !it.rarity.is_empty() {
            e.2 = it.rarity.clone();
        }
    }
    agg.into_iter()
        .map(|(name, (qty, total_div, rarity))| CachedItem {
            name,
            qty,
            total_div,
            rarity,
        })
        .collect()
}

fn is_currency_tab_items(items: &[&crate::stash_api::StashItem], label: &str) -> bool {
    let low = label.trim().to_ascii_lowercase();
    if matches!(low.as_str(), "currency" | "money" | "divisas" | "divisa") {
        return true;
    }
    let cur_div: f64 = items
        .iter()
        .filter(|it| {
            matches!(
                it.name.as_str(),
                "Divine Orb" | "Chaos Orb" | "Exalted Orb" | "Orb of Annulment" | "Mirror of Kalandra"
            )
        })
        .map(|it| it.total_div)
        .sum();
    let tot_div: f64 = items.iter().map(|it| it.total_div).sum();
    tot_div > 1.0 && (cur_div / tot_div) >= 0.55
}

fn is_essences_tab_items(items: &[&crate::stash_api::StashItem], label: &str) -> bool {
    let low = label.trim().to_ascii_lowercase();
    if matches!(low.as_str(), "essences" | "essence" | "esencias") {
        return true;
    }
    let ess_cnt = items
        .iter()
        .filter(|it| it.name.to_ascii_lowercase().contains("essence"))
        .count();
    !items.is_empty() && ess_cnt * 2 >= items.len()
}

impl StashCache {
    pub fn ensure_today(&mut self) {
        self.date_key = DailyBalance::today_key();
    }

    pub fn clear_today(&mut self) {
        self.date_key = DailyBalance::today_key();
        self.tabs.clear();
    }

    pub fn totals(&self) -> (f64, f64, f64, usize) {
        let mut d = 0.0;
        let mut e = 0.0;
        let mut c = 0.0;
        let mut n = 0usize;
        for t in self.tabs.values() {
            d += t.total_div;
            e += t.total_ex;
            c += t.total_cha;
            n += t.item_count;
        }
        (d, e, c, n)
    }

    pub fn item_map(&self) -> HashMap<String, (i64, f64)> {
        let mut map: HashMap<String, (i64, f64)> = HashMap::new();
        for tab in self.tabs.values() {
            for it in &tab.items {
                let entry = map.entry(it.name.clone()).or_insert((0, 0.0));
                entry.0 += it.qty as i64;
                entry.1 += it.total_div;
            }
        }
        map
    }

    pub fn tabs_summary(&self) -> Vec<(String, f64)> {
        let mut list: Vec<(String, f64)> = self
            .tabs
            .values()
            .filter(|t| t.total_div > 0.001 || t.item_count > 0)
            .map(|t| (t.label.clone(), t.total_div))
            .collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }

    /// Reconstructs a combined `StashValuation` across all cached tabs (public + local OCR)
    /// so the Donut breakdown and Snapshot Details table always show every valued tab together.
    pub fn to_combined_valuation(
        &self,
        rates: &crate::prices::CurrencyRates,
        account_name: &str,
        league: &str,
    ) -> Option<StashValuation> {
        if self.tabs.is_empty() {
            return None;
        }
        let ex_per_div = rates.exalted_per_divine.max(1.0);
        let cha_per_div = rates.chaos_per_divine.max(1.0);
        let mut items = Vec::new();
        let (mut total_div, mut total_ex, mut total_cha) = (0.0, 0.0, 0.0);
        let (mut priced_count, mut unpriced_count) = (0usize, 0usize);

        for tab in self.tabs.values() {
            total_div += tab.total_div;
            total_ex += tab.total_ex;
            total_cha += tab.total_cha;
            for it in &tab.items {
                let has_price = it.total_div > 0.0;
                if has_price {
                    priced_count += 1;
                } else {
                    unpriced_count += 1;
                }
                items.push(crate::stash_api::StashItem {
                    listing_id: String::new(),
                    name: it.name.clone(),
                    base_type: String::new(),
                    rarity: it.rarity.clone(),
                    stack_size: it.qty,
                    stash_name: tab.label.clone(),
                    x: 0,
                    y: 0,
                    has_price,
                    total_div: it.total_div,
                    total_ex: it.total_div * ex_per_div,
                    total_cha: it.total_div * cha_per_div,
                });
            }
        }

        Some(StashValuation {
            account_name: account_name.to_string(),
            tab_filter: String::new(),
            league: league.to_string(),
            items,
            total_div,
            total_ex,
            total_cha,
            priced_count,
            unpriced_count,
            rare_count: 0,
            total_account_unpriced: 0,
            truncated: false,
            tab_badges: Vec::new(),
        })
    }

    /// Updates the cache with either a full public Trade 2 scan (`is_full_public == true`)
    /// or a single-tab OCR scan (`Currency` / `Essences`), deduplicating overlapping tabs
    /// and returning the real diff against what was previously cached.
    pub fn apply_valuation(&mut self, val: &StashValuation, is_full_public: bool) -> CacheDiff {
        self.ensure_today();
        let prev_total_div = self.totals().0;
        let prev_items = self.item_map();
        let has_prev = !self.tabs.is_empty();
        let now = Utc::now().timestamp();

        if is_full_public {
            // Remove previous public tabs (they will be replaced with the fresh full scan)
            self.tabs.retain(|_, t| t.source != "public");

            let mut by_tab: HashMap<String, Vec<&crate::stash_api::StashItem>> = HashMap::new();
            for it in &val.items {
                let lbl = if it.stash_name.trim().is_empty() {
                    "Pública".to_string()
                } else {
                    it.stash_name.trim().to_string()
                };
                by_tab.entry(lbl).or_default().push(it);
            }

            for (label, items) in by_tab {
                let is_cur = is_currency_tab_items(&items, &label);
                let is_ess = is_essences_tab_items(&items, &label);
                let key = if is_cur {
                    "tab:currency".to_string()
                } else if is_ess {
                    "tab:essences".to_string()
                } else {
                    format!("tab:{}", label.to_ascii_lowercase())
                };
                let (mut td, mut te, mut tc) = (0.0, 0.0, 0.0);
                for it in &items {
                    if it.has_price {
                        td += it.total_div;
                        te += it.total_ex;
                        tc += it.total_cha;
                    }
                }
                let cached_items = aggregate_cached_items(items.iter().copied());
                self.tabs.insert(
                    key.clone(),
                    CachedTab {
                        tab_key: key,
                        label,
                        source: "public".to_string(),
                        total_div: td,
                        total_ex: te,
                        total_cha: tc,
                        item_count: items.len(),
                        updated_unix: now,
                        items: cached_items,
                    },
                );
            }
        } else {
            let (key, label) = if val.tab_filter == "Essences (privada)" {
                ("tab:essences".to_string(), "Essences".to_string())
            } else if !val.tab_badges.is_empty() {
                ("tab:currency".to_string(), "Currency".to_string())
            } else if val.tab_filter.is_empty() {
                ("tab:public_misc".to_string(), "Pública".to_string())
            } else {
                (
                    format!("tab:{}", val.tab_filter.trim().to_ascii_lowercase()),
                    val.tab_filter.trim().to_string(),
                )
            };

            let cached_items = aggregate_cached_items(val.items.iter());
            self.tabs.insert(
                key.clone(),
                CachedTab {
                    tab_key: key,
                    label,
                    source: "ocr".to_string(),
                    total_div: val.total_div,
                    total_ex: val.total_ex,
                    total_cha: val.total_cha,
                    item_count: val.items.len(),
                    updated_unix: now,
                    items: cached_items,
                },
            );
        }

        if !has_prev {
            return CacheDiff::default();
        }

        let new_total_div = self.totals().0;
        let delta_div = new_total_div - prev_total_div;
        let delta_pct = if prev_total_div.abs() > 1e-6 {
            (delta_div / prev_total_div) * 100.0
        } else {
            0.0
        };

        let new_items = self.item_map();
        let mut all_names: std::collections::HashSet<String> =
            prev_items.keys().cloned().collect();
        all_names.extend(new_items.keys().cloned());

        let mut changes: Vec<(String, i64, f64)> = Vec::new();
        for name in all_names {
            let (pq, pd) = prev_items.get(&name).copied().unwrap_or((0, 0.0));
            let (nq, nd) = new_items.get(&name).copied().unwrap_or((0, 0.0));
            let dq = nq - pq;
            let dd = nd - pd;
            if dq != 0 || dd.abs() >= 0.05 {
                changes.push((name, dq, dd));
            }
        }
        changes.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));

        let top_deltas = changes
            .into_iter()
            .take(4)
            .map(|(name, dq, dd)| {
                let q_sign = if dq > 0 { "+" } else { "" };
                let d_sign = if dd >= 0.0 { "+" } else { "" };
                if dq != 0 {
                    format!("{q_sign}{dq} {name} ({d_sign}{dd:.1}d)")
                } else {
                    format!("{name} ({d_sign}{dd:.1}d)")
                }
            })
            .collect();

        CacheDiff {
            delta_div,
            delta_pct,
            top_deltas,
        }
    }
}

impl DailyBalance {
    pub fn sync_from_cache(&mut self, cache: &StashCache) {
        self.date_key = cache.date_key.clone();
        self.sources.clear();
        for (k, t) in &cache.tabs {
            self.sources.insert(
                k.clone(),
                DailySourceTotal {
                    label: t.label.clone(),
                    total_div: t.total_div,
                    total_ex: t.total_ex,
                    total_cha: t.total_cha,
                    item_count: t.item_count,
                    updated_unix: t.updated_unix,
                },
            );
        }
    }
}

pub fn record_snapshot_from_cache(
    list: &mut Vec<StashSnapshot>,
    cache: &StashCache,
    diff: &CacheDiff,
) {
    let (total_div, total_ex, total_cha, item_count) = cache.totals();
    if item_count == 0 && total_div <= 0.0 {
        return;
    }
    let now = Utc::now().timestamp();
    let snap = StashSnapshot {
        timestamp_unix: now,
        tab_name: "Balance del día".to_string(),
        total_div,
        total_ex,
        total_cha,
        item_count,
        delta_div: diff.delta_div,
        delta_pct: diff.delta_pct,
        tabs_summary: cache.tabs_summary(),
        top_deltas: diff.top_deltas.clone(),
    };
    if let Some(last) = list.last_mut() {
        if last.tab_name == snap.tab_name && (now - last.timestamp_unix).abs() < 20 {
            *last = snap;
            let _ = save_history(list);
            return;
        }
    }
    list.push(snap);
    if list.len() > MAX_SNAPSHOTS {
        let drop = list.len() - MAX_SNAPSHOTS;
        list.drain(0..drop);
    }
    let _ = save_history(list);
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DailySourceTotal {
    pub label: String,
    pub total_div: f64,
    pub total_ex: f64,
    pub total_cha: f64,
    pub item_count: usize,
    pub updated_unix: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DailyBalance {
    /// Local calendar date key (`YYYY-MM-DD`); auto-resets when day changes.
    pub date_key: String,
    pub sources: HashMap<String, DailySourceTotal>,
}

impl DailyBalance {
    pub fn today_key() -> String {
        Local::now().format("%Y-%m-%d").to_string()
    }

    pub fn ensure_today(&mut self) {
        let today = Self::today_key();
        if self.date_key != today {
            self.date_key = today;
            self.sources.clear();
        }
    }

    #[cfg(test)]
    pub fn upsert(&mut self, source_key: &str, label: &str, val: &StashValuation) {
        self.ensure_today();
        let entry = DailySourceTotal {
            label: label.to_string(),
            total_div: val.total_div,
            total_ex: val.total_ex,
            total_cha: val.total_cha,
            item_count: val.items.len(),
            updated_unix: Utc::now().timestamp(),
        };
        self.sources.insert(source_key.to_string(), entry);
    }

    pub fn clear_today(&mut self) {
        self.date_key = Self::today_key();
        self.sources.clear();
    }

    pub fn totals(&self) -> (f64, f64, f64, usize) {
        let mut d = 0.0;
        let mut e = 0.0;
        let mut c = 0.0;
        let mut n = 0usize;
        for s in self.sources.values() {
            d += s.total_div;
            e += s.total_ex;
            c += s.total_cha;
            n += s.item_count;
        }
        (d, e, c, n)
    }

    pub fn summary_line(&self) -> String {
        if self.sources.is_empty() {
            return "Sin lecturas hoy".to_string();
        }
        let mut parts: Vec<(&String, &DailySourceTotal)> = self.sources.iter().collect();
        parts.sort_by(|a, b| b.1.total_div.total_cmp(&a.1.total_div));
        parts
            .into_iter()
            .map(|(_, s)| format!("{} {:.1}d", s.label, s.total_div))
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

pub fn daily_balance_path() -> PathBuf {
    app_dir().join("daily_balance.json")
}

pub fn load_daily_balance() -> DailyBalance {
    if let Ok(raw) = fs::read_to_string(daily_balance_path()) {
        if let Ok(mut b) = serde_json::from_str::<DailyBalance>(&raw) {
            b.ensure_today();
            return b;
        }
    }
    DailyBalance {
        date_key: DailyBalance::today_key(),
        sources: HashMap::new(),
    }
}

pub fn save_daily_balance(b: &DailyBalance) -> Result<(), String> {
    let json = serde_json::to_string_pretty(b)
        .map_err(|e| format!("Error serializando balance diario: {e}"))?;
    fs::write(daily_balance_path(), json)
        .map_err(|e| format!("Error guardando balance diario: {e}"))
}

#[allow(dead_code)]
pub fn record_daily_snapshot(list: &mut Vec<StashSnapshot>, balance: &DailyBalance) {
    let (total_div, total_ex, total_cha, item_count) = balance.totals();
    if item_count == 0 && total_div <= 0.0 {
        return;
    }
    let now = Utc::now().timestamp();
    let snap = StashSnapshot {
        timestamp_unix: now,
        tab_name: "Balance del día".to_string(),
        total_div,
        total_ex,
        total_cha,
        item_count,
        delta_div: 0.0,
        delta_pct: 0.0,
        tabs_summary: Vec::new(),
        top_deltas: Vec::new(),
    };
    if let Some(last) = list.last_mut() {
        if last.tab_name == snap.tab_name && (now - last.timestamp_unix).abs() < 20 {
            *last = snap;
            let _ = save_history(list);
            return;
        }
    }
    list.push(snap);
    if list.len() > MAX_SNAPSHOTS {
        let drop = list.len() - MAX_SNAPSHOTS;
        list.drain(0..drop);
    }
    let _ = save_history(list);
}

#[allow(dead_code)]
pub fn record_snapshot(list: &mut Vec<StashSnapshot>, val: &StashValuation) {
    if val.items.is_empty() && val.total_div <= 0.0 {
        return;
    }
    let now = Utc::now().timestamp();
    let snap = StashSnapshot {
        timestamp_unix: now,
        tab_name: val.tab_filter.clone(),
        total_div: val.total_div,
        total_ex: val.total_ex,
        total_cha: val.total_cha,
        item_count: val.items.len(),
        delta_div: 0.0,
        delta_pct: 0.0,
        tabs_summary: Vec::new(),
        top_deltas: Vec::new(),
    };
    // Avoid spamming duplicate points when user hits F7 twice within 20 seconds on the same tab
    if let Some(last) = list.last_mut() {
        if last.tab_name == snap.tab_name && (now - last.timestamp_unix).abs() < 20 {
            *last = snap;
            let _ = save_history(list);
            return;
        }
    }
    list.push(snap);
    if list.len() > MAX_SNAPSHOTS {
        let drop = list.len() - MAX_SNAPSHOTS;
        list.drain(0..drop);
    }
    let _ = save_history(list);
}

/// Returns `(delta_div, delta_pct)` between the latest two snapshots (if >= 2 exist).
pub fn latest_delta(list: &[StashSnapshot]) -> Option<(f64, f64)> {
    if list.len() < 2 {
        return None;
    }
    let prev = &list[list.len() - 2];
    let cur = &list[list.len() - 1];
    let d_div = cur.total_div - prev.total_div;
    let pct = if prev.total_div.abs() > 1e-6 {
        (d_div / prev.total_div) * 100.0
    } else {
        0.0
    };
    Some((d_div, pct))
}

fn friendly_category(raw: &str) -> &'static str {
    if raw.starts_with("Unique:") {
        "Únicos"
    } else if raw.starts_with("Tablet:") {
        "Tablets"
    } else {
        match raw {
            "Currency" => "Divisas",
            "Breach" => "Breach",
            "Ritual" => "Ritual",
            "Delirium" => "Delirium",
            "Expedition" => "Expedición",
            "Fragments" => "Fragmentos",
            "Runes" => "Runas",
            "Essences" => "Esencias",
            "Vaal" => "Vaal",
            "Abyss" => "Abyss",
            "UncutGems" | "LineageSupportGems" => "Gemas",
            "Verisium" => "Verisium",
            "Forgemarks" => "Forgemarks",
            _ => "Otros",
        }
    }
}

const SLICE_PALETTE: &[(u8, u8, u8)] = &[
    (184, 158, 102), // warm antique gold
    (176, 110, 96),  // terracotta rose
    (112, 168, 128), // sage green
    (108, 148, 186), // muted slate blue
    (150, 134, 108), // stone bronze
];

/// Computes the top 4 value categories plus "Otros" for the Donut Chart.
pub fn compute_category_breakdown(val: &StashValuation, db: &PriceDb) -> Vec<CategorySlice> {
    let mut totals: HashMap<&'static str, f64> = HashMap::new();
    for it in &val.items {
        if !it.has_price || it.total_div <= 0.0 {
            continue;
        }
        let cat = db
            .find_stash_item(&it.name)
            .map(|p| friendly_category(&p.category))
            .unwrap_or("Otros");
        *totals.entry(cat).or_insert(0.0) += it.total_div;
    }

    let mut ranked: Vec<(&'static str, f64)> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut slices = Vec::new();
    let mut others = 0.0_f64;
    for (idx, (label, v)) in ranked.into_iter().enumerate() {
        if idx < 4 {
            slices.push(CategorySlice {
                label: label.to_string(),
                value_div: v,
                color: SLICE_PALETTE[idx],
            });
        } else {
            others += v;
        }
    }
    if others > 0.0001 {
        slices.push(CategorySlice {
            label: "Otros".to_string(),
            value_div: others,
            color: SLICE_PALETTE[4],
        });
    }
    slices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::{CurrencyRates, PriceCache, PriceItem};
    use crate::stash_api::StashItem;

    #[test]
    fn test_latest_delta_and_breakdown() {
        let snaps = vec![
            StashSnapshot {
                timestamp_unix: 1000,
                tab_name: "runepoe".into(),
                total_div: 10.0,
                total_ex: 3000.0,
                total_cha: 200.0,
                item_count: 10,
                delta_div: 0.0,
                delta_pct: 0.0,
                tabs_summary: vec![],
                top_deltas: vec![],
            },
            StashSnapshot {
                timestamp_unix: 2000,
                tab_name: "runepoe".into(),
                total_div: 12.5,
                total_ex: 3750.0,
                total_cha: 250.0,
                item_count: 12,
                delta_div: 2.5,
                delta_pct: 25.0,
                tabs_summary: vec![],
                top_deltas: vec![],
            },
        ];
        let (dd, dp) = latest_delta(&snaps).unwrap();
        assert!((dd - 2.5).abs() < 1e-6);
        assert!((dp - 25.0).abs() < 1e-6);

        let db = PriceDb::from_cache(PriceCache {
            league: "Standard".into(),
            updated_at_unix: 0,
            updated_at_iso: String::new(),
            rates: CurrencyRates {
                exalted_per_divine: 300.0,
                chaos_per_divine: 20.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![
                PriceItem {
                    id: "c".into(),
                    name: "Reaver Catalyst".into(),
                    category: "Breach".into(),
                    divine_value: 1.0,
                    chaos_value: 20.0,
                    exalted_value: 300.0,
                    volume_primary_value: 100.0,
                    icon_url: None,
                },
                PriceItem {
                    id: "u".into(),
                    name: "Seven-League Step".into(),
                    category: "Unique:UniqueArmours".into(),
                    divine_value: 2.0,
                    chaos_value: 40.0,
                    exalted_value: 600.0,
                    volume_primary_value: 10.0,
                    icon_url: None,
                },
            ],
        });
        let val = StashValuation {
            account_name: "T#1".into(),
            tab_filter: "runepoe".into(),
            league: "Standard".into(),
            items: vec![
                StashItem {
                    listing_id: "1".into(),
                    name: "Seven-League Step".into(),
                    base_type: "Boots".into(),
                    rarity: "Unique".into(),
                    stack_size: 1,
                    stash_name: "runepoe".into(),
                    x: 0,
                    y: 0,
                    has_price: true,
                    total_div: 2.0,
                    total_ex: 600.0,
                    total_cha: 40.0,
                },
                StashItem {
                    listing_id: "2".into(),
                    name: "Reaver Catalyst".into(),
                    base_type: "Catalyst".into(),
                    rarity: "Currency".into(),
                    stack_size: 1,
                    stash_name: "runepoe".into(),
                    x: 1,
                    y: 0,
                    has_price: true,
                    total_div: 1.0,
                    total_ex: 300.0,
                    total_cha: 20.0,
                },
            ],
            total_div: 3.0,
            total_ex: 900.0,
            total_cha: 60.0,
            priced_count: 2,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 2,
            truncated: false,
            tab_badges: vec![],
        };
        let slices = compute_category_breakdown(&val, &db);
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].label, "Únicos");
        assert_eq!(slices[1].label, "Breach");
    }

    #[test]
    fn test_daily_balance_merges_without_duplicates() {
        let mut bal = DailyBalance::default();
        bal.ensure_today();
        let mk = |div: f64, label: &str| StashValuation {
            account_name: String::new(),
            tab_filter: label.into(),
            league: "Standard".into(),
            items: vec![],
            total_div: div,
            total_ex: div * 300.0,
            total_cha: div * 20.0,
            priced_count: 1,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 0,
            truncated: false,
            tab_badges: vec![],
        };
        bal.upsert("currency_private", "Currency", &mk(150.0, "Currency (privada)"));
        // Re-scanning Currency must overwrite, not double-count!
        bal.upsert("currency_private", "Currency", &mk(160.0, "Currency (privada)"));
        bal.upsert("public_all", "Públicas", &mk(12.5, ""));
        let (d, _, _, _) = bal.totals();
        assert!((d - 172.5).abs() < 1e-6);
        assert!(bal.summary_line().contains("Currency 160.0d"));
        assert!(bal.summary_line().contains("Públicas 12.5d"));
    }

    #[test]
    fn test_stash_cache_deduplicates_public_money_and_ocr_currency_and_tracks_deltas() {
        let mut cache = StashCache {
            date_key: DailyBalance::today_key(),
            tabs: HashMap::new(),
        };
        let mk_item = |name: &str, qty: u32, div: f64, tab: &str| StashItem {
            listing_id: format!("{name}-{tab}"),
            name: name.into(),
            base_type: name.into(),
            rarity: "Currency".into(),
            stack_size: qty,
            stash_name: tab.into(),
            x: 0,
            y: 0,
            has_price: true,
            total_div: div,
            total_ex: div * 350.0,
            total_cha: div * 20.0,
        };

        // 1) Full public scan: MONEY (280d) + Runas (3.6d)
        let pub_val = StashValuation {
            account_name: "T#1".into(),
            tab_filter: String::new(),
            league: "Standard".into(),
            items: vec![
                mk_item("Divine Orb", 165, 165.0, "MONEY"),
                mk_item("Chaos Orb", 1235, 115.0, "MONEY"),
                mk_item("Greater Rune", 10, 3.6, "Runas"),
            ],
            total_div: 283.6,
            total_ex: 283.6 * 350.0,
            total_cha: 283.6 * 20.0,
            priced_count: 3,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 3,
            truncated: false,
            tab_badges: vec![],
        };
        cache.apply_valuation(&pub_val, true);
        assert!((cache.totals().0 - 283.6).abs() < 1e-6);

        // 2) OCR scan on Currency (236.3d) MUST replace MONEY ("tab:currency"), NEVER add 283.6 + 236.3!
        let ocr_cur = StashValuation {
            account_name: String::new(),
            tab_filter: String::new(),
            league: "Standard".into(),
            items: vec![
                mk_item("Divine Orb", 165, 165.0, "Currency"),
                mk_item("Chaos Orb", 1000, 71.3, "Currency"),
            ],
            total_div: 236.3,
            total_ex: 236.3 * 350.0,
            total_cha: 236.3 * 20.0,
            priced_count: 2,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 2,
            truncated: false,
            tab_badges: vec![(100, 100, "165".into())],
        };
        cache.apply_valuation(&ocr_cur, false);
        assert!((cache.totals().0 - (236.3 + 3.6)).abs() < 1e-6);

        // 3) Next full public scan with +4 Divine Orb shows real diff (+4.0d)
        let pub_val2 = StashValuation {
            account_name: "T#1".into(),
            tab_filter: String::new(),
            league: "Standard".into(),
            items: vec![
                mk_item("Divine Orb", 169, 169.0, "MONEY"),
                mk_item("Chaos Orb", 1000, 71.3, "MONEY"),
                mk_item("Greater Rune", 10, 3.6, "Runas"),
            ],
            total_div: 243.9,
            total_ex: 243.9 * 350.0,
            total_cha: 243.9 * 20.0,
            priced_count: 3,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 3,
            truncated: false,
            tab_badges: vec![],
        };
        let diff = cache.apply_valuation(&pub_val2, true);
        assert!((diff.delta_div - 4.0).abs() < 1e-6);
        assert!(diff.top_deltas.iter().any(|s| s.contains("+4 Divine Orb")));
    }

    #[test]
    fn test_stash_cache_persists_across_midnight_and_updates_single_tab() {
        let mut cache = StashCache {
            date_key: "1999-01-01".to_string(),
            tabs: HashMap::new(),
        };
        cache.tabs.insert(
            "tab:currency".to_string(),
            CachedTab {
                tab_key: "tab:currency".to_string(),
                label: "Currency".to_string(),
                source: "ocr".to_string(),
                total_div: 50.0,
                total_ex: 15000.0,
                total_cha: 1000.0,
                item_count: 1,
                updated_unix: 1000,
                items: vec![CachedItem {
                    name: "Divine Orb".to_string(),
                    qty: 50,
                    total_div: 50.0,
                    rarity: String::new(),
                }],
            },
        );
        let ess = StashValuation {
            account_name: String::new(),
            tab_filter: "Essences (privada)".to_string(),
            league: "Standard".to_string(),
            items: vec![StashItem {
                listing_id: String::new(),
                name: "Greater Essence of Torment".to_string(),
                base_type: String::new(),
                rarity: "Currency".to_string(),
                stack_size: 2,
                stash_name: "Essences (privada)".to_string(),
                x: 0,
                y: 0,
                has_price: true,
                total_div: 1.5,
                total_ex: 450.0,
                total_cha: 30.0,
            }],
            total_div: 1.5,
            total_ex: 450.0,
            total_cha: 30.0,
            priced_count: 1,
            unpriced_count: 0,
            rare_count: 0,
            total_account_unpriced: 0,
            truncated: false,
            tab_badges: vec![],
        };
        let diff = cache.apply_valuation(&ess, false);
        assert!(cache.tabs.contains_key("tab:currency"));
        assert!(cache.tabs.contains_key("tab:essences"));
        assert!((cache.totals().0 - 51.5).abs() < 1e-6);
        assert!((diff.delta_div - 1.5).abs() < 1e-6);
    }
}
