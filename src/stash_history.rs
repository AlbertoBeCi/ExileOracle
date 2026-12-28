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
            },
            StashSnapshot {
                timestamp_unix: 2000,
                tab_name: "runepoe".into(),
                total_div: 12.5,
                total_ex: 3750.0,
                total_cha: 250.0,
                item_count: 12,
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
            stash_items: vec![
                PriceItem {
                    id: "c".into(),
                    name: "Reaver Catalyst".into(),
                    category: "Breach".into(),
                    divine_value: 1.0,
                    chaos_value: 20.0,
                    exalted_value: 300.0,
                    volume_primary_value: 100.0,
                },
                PriceItem {
                    id: "u".into(),
                    name: "Seven-League Step".into(),
                    category: "Unique:UniqueArmours".into(),
                    divine_value: 2.0,
                    chaos_value: 40.0,
                    exalted_value: 600.0,
                    volume_primary_value: 10.0,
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
}
