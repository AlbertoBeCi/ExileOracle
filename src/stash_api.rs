//! Public PoE 2 Stash Tab valuation using GGG's official public Trade 2 API
//! (`/api/trade2/search/poe2/{league}` + `/api/trade2/fetch/{ids}?query={queryId}`)
//! combined with `poe.ninja` prices cached in `PriceDb`.
//!
//! No OAuth credentials, passwords, or `POESESSID` cookies are used.

use crate::prices::{format_div_ex_cha, url_encode, PriceDb};
use reqwest::blocking::Client;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::thread;
use std::time::Duration;

const TRADE_USER_AGENT: &str = "ExileOracle/1.4.4 (contact: github.com/AlbertoBeCi/ExileOracle)";
const FETCH_CHUNK_SIZE: usize = 10;
const MAX_FETCH_IDS_PER_SEARCH: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitRule {
    pub limit: u32,
    pub window_secs: u64,
    pub penalty_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitState {
    pub count: u32,
    pub window_secs: u64,
    pub active_timeout_secs: u64,
}

/// Parses GGG headers like `5:10:60,15:60:300` into `(limit, window, penalty)` tuples.
pub fn parse_rate_limit_header(header: &str) -> Vec<RateLimitRule> {
    header
        .split(',')
        .filter_map(|part| {
            let mut it = part.trim().split(':');
            let limit = it.next()?.parse::<u32>().ok()?;
            let window_secs = it.next()?.parse::<u64>().ok()?;
            let penalty_secs = it.next()?.parse::<u64>().ok()?;
            Some(RateLimitRule {
                limit,
                window_secs,
                penalty_secs,
            })
        })
        .collect()
}

/// Parses GGG state headers like `1:10:0,1:60:0`.
pub fn parse_rate_limit_state(header: &str) -> Vec<RateLimitState> {
    header
        .split(',')
        .filter_map(|part| {
            let mut it = part.trim().split(':');
            let count = it.next()?.parse::<u32>().ok()?;
            let window_secs = it.next()?.parse::<u64>().ok()?;
            let active_timeout_secs = it.next()?.parse::<u64>().ok()?;
            Some(RateLimitState {
                count,
                window_secs,
                active_timeout_secs,
            })
        })
        .collect()
}

/// Computes how many seconds to wait before the next request to avoid a `429` lockout.
/// Checks both IP-level and Account-level rate-limit headers returned by GGG Trade 2.
pub fn recommended_wait_secs(headers: &HeaderMap) -> u64 {
    let mut wait = 0u64;
    for (rule_hdr, state_hdr) in [
        ("x-rate-limit-ip", "x-rate-limit-ip-state"),
        ("x-rate-limit-account", "x-rate-limit-account-state"),
    ] {
        let rules = headers
            .get(rule_hdr)
            .and_then(|v| v.to_str().ok())
            .map(parse_rate_limit_header)
            .unwrap_or_default();
        let states = headers
            .get(state_hdr)
            .and_then(|v| v.to_str().ok())
            .map(parse_rate_limit_state)
            .unwrap_or_default();

        for rule in &rules {
            let Some(state) = states.iter().find(|s| s.window_secs == rule.window_secs) else {
                continue;
            };
            if state.active_timeout_secs > 0 {
                wait = wait.max(state.active_timeout_secs);
            } else if rule.limit > 0 {
                let safe_cap = rule.limit.saturating_sub(1).max(1);
                if state.count >= safe_cap {
                    // Stay 1 request below the burst cap to avoid hitting 429
                    wait = wait.max(rule.window_secs.min(30));
                }
            }
        }
    }
    wait
}

fn pace_or_bail<F: FnMut(String)>(wait: u64, default_ms: u64, prog: &mut F) -> Result<(), String> {
    if wait > 90 {
        return Err(format!(
            "Rate limit de Trade 2 activo ({wait}s). Espera antes de volver a intentarlo."
        ));
    }
    if wait > 0 {
        prog(format!("Esperando {wait}s (límite Trade 2)…"));
        thread::sleep(Duration::from_secs(wait));
    } else {
        thread::sleep(Duration::from_millis(default_ms));
    }
    Ok(())
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct StashItem {
    pub listing_id: String,
    pub name: String,
    pub base_type: String,
    pub rarity: String,
    pub stack_size: u32,
    pub stash_name: String,
    pub x: u32,
    pub y: u32,
    pub has_price: bool,
    pub total_div: f64,
    pub total_ex: f64,
    pub total_cha: f64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct StashValuation {
    pub account_name: String,
    pub tab_filter: String,
    pub league: String,
    pub items: Vec<StashItem>,
    pub total_div: f64,
    pub total_ex: f64,
    pub total_cha: f64,
    pub priced_count: usize,
    pub unpriced_count: usize,
    pub rare_count: usize,
    pub total_account_unpriced: usize,
    pub truncated: bool,
    /// Optional screen-space badges `(cx, cy, label)` for private fixed-layout tabs (e.g. Currency).
    pub tab_badges: Vec<(i32, i32, String)>,
}

impl StashValuation {
    pub fn total_formatted(&self) -> String {
        format_div_ex_cha(self.total_div, self.total_ex, self.total_cha)
    }

    /// Returns `(tab_name, total_div, total_ex, total_cha, item_count)` sorted by `total_div` desc.
    pub fn tab_totals(&self) -> Vec<(String, f64, f64, f64, usize)> {
        let mut map: std::collections::HashMap<String, (f64, f64, f64, usize)> =
            std::collections::HashMap::new();
        for it in &self.items {
            let key = if it.stash_name.trim().is_empty() {
                "Pública".to_string()
            } else {
                it.stash_name.trim().to_string()
            };
            let entry = map.entry(key).or_insert((0.0, 0.0, 0.0, 0));
            if it.has_price {
                entry.0 += it.total_div;
                entry.1 += it.total_ex;
                entry.2 += it.total_cha;
            }
            entry.3 += 1;
        }
        let mut out: Vec<(String, f64, f64, f64, usize)> = map
            .into_iter()
            .map(|(k, (d, e, c, n))| (k, d, e, c, n))
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

#[derive(Debug, Serialize)]
struct SearchPayload<'a> {
    query: SearchQuery<'a>,
    sort: SearchSort<'a>,
}

#[derive(Debug, Serialize)]
struct SearchQuery<'a> {
    status: OptionValue<'a>,
    filters: SearchFilters<'a>,
}

#[derive(Debug, Serialize)]
struct SearchFilters<'a> {
    trade_filters: TradeFiltersWrap<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    type_filters: Option<TypeFiltersWrap<'a>>,
}

#[derive(Debug, Serialize)]
struct TypeFiltersWrap<'a> {
    filters: TypeFiltersInner<'a>,
}

#[derive(Debug, Serialize)]
struct TypeFiltersInner<'a> {
    category: OptionValue<'a>,
}

#[derive(Debug, Serialize)]
struct TradeFiltersWrap<'a> {
    filters: TradeFiltersInner<'a>,
}

#[derive(Debug, Serialize)]
struct TradeFiltersInner<'a> {
    account: InputValue<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sale_type: Option<OptionValue<'a>>,
}

#[derive(Debug, Serialize)]
struct OptionValue<'a> {
    option: &'a str,
}

#[derive(Debug, Serialize)]
struct InputValue<'a> {
    input: &'a str,
}

#[derive(Debug, Serialize)]
struct SearchSort<'a> {
    indexed: &'a str,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Deserialize)]
struct FetchResponse {
    #[serde(default)]
    result: Vec<FetchEntry>,
}

#[derive(Debug, Deserialize)]
struct FetchEntry {
    id: String,
    #[serde(default)]
    gone: Option<bool>,
    item: Option<FetchItem>,
    listing: Option<FetchListing>,
}

#[derive(Debug, Deserialize)]
struct FetchItem {
    #[serde(default)]
    name: String,
    #[serde(rename = "typeLine", default)]
    type_line: String,
    #[serde(rename = "baseType", default)]
    base_type: String,
    #[serde(default)]
    rarity: String,
    #[serde(rename = "stackSize", default)]
    stack_size: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct FetchListing {
    stash: Option<FetchStash>,
    /// Present (gold buyout tax) exclusively on PoE 2 Ange / Merchant Tab (Instant Buyout) listings.
    #[serde(default)]
    fee: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct FetchStash {
    #[serde(default)]
    name: String,
    #[serde(default)]
    x: u32,
    #[serde(default)]
    y: u32,
}

#[derive(Debug, Clone)]
pub struct RawStashEntry {
    pub listing_id: String,
    pub display_name: String,
    pub name: String,
    pub type_line: String,
    pub base_type: String,
    pub rarity: String,
    pub stack_size: u32,
    pub stash_name: String,
    pub x: u32,
    pub y: u32,
}

fn clean_item_label(raw: &str) -> String {
    raw.trim()
        .strip_prefix("Superior ")
        .unwrap_or(raw.trim())
        .to_string()
}

fn lookup_price<'a>(db: &'a PriceDb, entry: &RawStashEntry) -> Option<&'a crate::prices::PriceItem> {
    let candidates = [
        entry.name.as_str(),
        entry.type_line.as_str(),
        entry.base_type.as_str(),
    ];
    for c in candidates {
        let cleaned = clean_item_label(c);
        if cleaned.is_empty() {
            continue;
        }
        if let Some(p) = db.find_stash_item(&cleaned) {
            return Some(p);
        }
    }
    None
}

fn fold_accents_lower(s: &str) -> String {
    s.trim()
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

pub fn parse_excluded_tabs(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(fold_accents_lower)
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
pub fn is_tab_excluded(stash_name: &str, excluded_csv: &str) -> bool {
    let tab = fold_accents_lower(stash_name);
    if tab.is_empty() {
        return false;
    }
    parse_excluded_tabs(excluded_csv)
        .into_iter()
        .any(|ex| ex == tab)
}

/// Values a list of raw Trade 2 entries filtered by `tab_filter` (empty = all tabs).
#[cfg(test)]
pub fn value_entries(
    entries: &[RawStashEntry],
    account_name: &str,
    tab_filter: &str,
    league: &str,
    total_account_unpriced: usize,
    truncated: bool,
    db: &PriceDb,
) -> StashValuation {
    value_entries_with_exclusions(
        entries,
        account_name,
        tab_filter,
        "",
        league,
        total_account_unpriced,
        truncated,
        db,
    )
}

/// Ignores items from the "Tablets" and "Trials" sub-tabs of the Fragment Stash Tab
/// (Precursor Tablets, Djinn Baryas, Inscribed Ultimatums), keeping Fragments intact.
pub fn is_tablet_or_trial_item(e: &RawStashEntry) -> bool {
    let check = |s: &str| {
        let low = s.trim().to_lowercase();
        low.contains("precursor tablet")
            || low.contains("djinn barya")
            || low.contains("inscribed ultimatum")
    };
    check(&e.base_type) || check(&e.type_line) || check(&e.name)
}

/// Ignores regular Skill Gems, Meta/Spirit Gems, Uncut Gems, and non-Lineage Support Gems,
/// keeping ONLY Lineage Support Gems (`category == "LineageSupportGems"` in `PriceDb`).
pub fn is_non_lineage_gem(e: &RawStashEntry, db: &PriceDb) -> bool {
    let is_uncut = |s: &str| {
        let low = s.trim().to_lowercase();
        low.starts_with("uncut skill gem")
            || low.starts_with("uncut support gem")
            || low.starts_with("uncut spirit gem")
    };
    let is_gem = e.rarity.eq_ignore_ascii_case("gem")
        || is_uncut(&e.base_type)
        || is_uncut(&e.type_line)
        || is_uncut(&e.name);
    if !is_gem {
        return false;
    }
    match lookup_price(db, e) {
        Some(p) => !p.category.eq_ignore_ascii_case("LineageSupportGems"),
        None => true,
    }
}

/// Values raw Trade 2 entries filtered by `tab_filter` (empty = all tabs) while skipping
/// any stash tab whose name appears in the comma-separated `excluded_tabs_csv` list.
pub fn value_entries_with_exclusions(
    entries: &[RawStashEntry],
    account_name: &str,
    tab_filter: &str,
    excluded_tabs_csv: &str,
    league: &str,
    total_account_unpriced: usize,
    truncated: bool,
    db: &PriceDb,
) -> StashValuation {
    let filter_norm = tab_filter.trim().to_lowercase();
    let excluded = parse_excluded_tabs(excluded_tabs_csv);
    let mut seen_ids = HashSet::new();
    let mut items = Vec::new();
    let mut total_div = 0.0_f64;
    let mut total_ex = 0.0_f64;
    let mut total_cha = 0.0_f64;
    let mut priced_count = 0usize;
    let mut unpriced_count = 0usize;
    let mut rare_count = 0usize;

    for e in entries {
        if !seen_ids.insert(e.listing_id.as_str()) {
            continue;
        }
        if is_tablet_or_trial_item(e) || is_non_lineage_gem(e, db) {
            continue;
        }
        if !excluded.is_empty() {
            let tab_norm = fold_accents_lower(&e.stash_name);
            if excluded.iter().any(|ex| ex == &tab_norm) {
                continue;
            }
        }
        if !filter_norm.is_empty() && e.stash_name.trim().to_lowercase() != filter_norm {
            continue;
        }
        let qty = e.stack_size.max(1);
        let is_rare = e.rarity.eq_ignore_ascii_case("rare");
        let (has_price, div, ex, cha) = if is_rare {
            rare_count += 1;
            (false, 0.0, 0.0, 0.0)
        } else if let Some(p) = lookup_price(db, e) {
            let q = qty as f64;
            (true, p.divine_value * q, p.exalted_value * q, p.chaos_value * q)
        } else {
            (false, 0.0, 0.0, 0.0)
        };

        if has_price {
            priced_count += 1;
            total_div += div;
            total_ex += ex;
            total_cha += cha;
        } else {
            unpriced_count += 1;
        }

        items.push(StashItem {
            listing_id: e.listing_id.clone(),
            name: e.display_name.clone(),
            base_type: e.base_type.clone(),
            rarity: e.rarity.clone(),
            stack_size: qty,
            stash_name: e.stash_name.clone(),
            x: e.x,
            y: e.y,
            has_price,
            total_div: div,
            total_ex: ex,
            total_cha: cha,
        });
    }

    // Sort priced items highest-value first; unpriced items grouped at bottom
    items.sort_by(|a, b| {
        b.has_price
            .cmp(&a.has_price)
            .then_with(|| b.total_ex.total_cmp(&a.total_ex))
            .then_with(|| a.name.cmp(&b.name))
    });

    StashValuation {
        account_name: account_name.trim().to_string(),
        tab_filter: tab_filter.trim().to_string(),
        league: league.to_string(),
        items,
        total_div,
        total_ex,
        total_cha,
        priced_count,
        unpriced_count,
        rare_count,
        total_account_unpriced,
        truncated,
        tab_badges: Vec::new(),
    }
}

#[allow(dead_code)]
fn build_client() -> Result<Client, String> {
    build_client_with_session("")
}

fn build_client_with_session(poesessid: &str) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(TRADE_USER_AGENT)
        .timeout(Duration::from_secs(15));
    let sid = poesessid.trim();
    if !sid.is_empty() {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Ok(val) = reqwest::header::HeaderValue::from_str(&format!("POESESSID={sid}")) {
            headers.insert(reqwest::header::COOKIE, val);
            builder = builder.default_headers(headers);
        }
    }
    builder
        .build()
        .map_err(|e| format!("Error creando cliente HTTP: {e}"))
}

fn build_search_payload<'a>(
    account_name: &'a str,
    order: &'a str,
    status: &'a str,
    sale_type: Option<&'a str>,
    category: Option<&'a str>,
) -> SearchPayload<'a> {
    SearchPayload {
        query: SearchQuery {
            status: OptionValue { option: status },
            filters: SearchFilters {
                trade_filters: TradeFiltersWrap {
                    filters: TradeFiltersInner {
                        account: InputValue {
                            input: account_name.trim(),
                        },
                        sale_type: sale_type.map(|option| OptionValue { option }),
                    },
                },
                type_filters: category.map(|option| TypeFiltersWrap {
                    filters: TypeFiltersInner {
                        category: OptionValue { option },
                    },
                }),
            },
        },
        sort: SearchSort { indexed: order },
    }
}

fn post_search_filtered(
    client: &Client,
    league: &str,
    account_name: &str,
    order: &str,
    status: &str,
    sale_type: Option<&str>,
    category: Option<&str>,
) -> Result<(SearchResponse, u64), String> {
    let url = format!(
        "https://www.pathofexile.com/api/trade2/search/poe2/{}",
        url_encode(league)
    );
    let payload = build_search_payload(account_name, order, status, sale_type, category);

    let resp = client
        .post(&url)
        .header("Accept", "application/json")
        .json(&payload)
        .send()
        .map_err(|e| format!("Error consultando Trade 2: {e}"))?;

    let status = resp.status();
    let wait = recommended_wait_secs(resp.headers());
    if status.as_u16() == 429 {
        let retry = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(wait.max(30));
        return Err(format!(
            "Rate limit de Trade 2 alcanzado (429). Espera {retry}s y vuelve a intentarlo."
        ));
    }
    if status.as_u16() == 400 {
        let body = resp.text().unwrap_or_default();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
                let lower = msg.to_ascii_lowercase();
                if lower.contains("logging in") || lower.contains("too complex") {
                    return Err(
                        "Trade 2 exige sesión (POESESSID) para buscar por cuenta. Pégalo en Ajustes -> POESESSID."
                            .to_string(),
                    );
                }
                return Err(format!("Trade 2 rechazó la consulta (HTTP 400): {msg}"));
            }
        }
        return Err(
            "Trade 2 rechazó la consulta (HTTP 400). Revisa Nombre#1234, la liga y tu POESESSID."
                .to_string(),
        );
    }
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(format!(
            "Sesión POESESSID inválida o caducada (HTTP {}). Renuévalo en Ajustes.",
            status.as_u16()
        ));
    }
    if !status.is_success() {
        return Err(format!("Trade 2 devolvió HTTP {status}"));
    }
    let parsed: SearchResponse = resp
        .json()
        .map_err(|e| format!("Respuesta inválida de Trade 2 (search): {e}"))?;
    Ok((parsed, wait))
}

#[cfg(test)]
fn post_search(
    client: &Client,
    league: &str,
    account_name: &str,
    order: &str,
) -> Result<(SearchResponse, u64), String> {
    post_search_filtered(client, league, account_name, order, "any", Some("unpriced"), None)
}

fn is_ange_merchant_listing(listing: &FetchListing) -> bool {
    listing.fee.is_some()
}

fn parse_fetch_entries(parsed: FetchResponse) -> Vec<RawStashEntry> {
    let mut out = Vec::new();
    for entry in parsed.result {
        if entry.gone == Some(true) {
            continue;
        }
        let (Some(item), Some(listing)) = (entry.item, entry.listing) else {
            continue;
        };
        // Always exclude Ange / Merchant Tab (Instant Buyout) listings regardless of tab name
        if is_ange_merchant_listing(&listing) {
            continue;
        }
        let Some(stash) = listing.stash else {
            continue;
        };
        let display_name = if !item.name.trim().is_empty() {
            item.name.trim().to_string()
        } else if !item.type_line.trim().is_empty() {
            item.type_line.trim().to_string()
        } else {
            item.base_type.trim().to_string()
        };
        out.push(RawStashEntry {
            listing_id: entry.id,
            display_name,
            name: item.name,
            type_line: item.type_line,
            base_type: item.base_type,
            rarity: item.rarity,
            stack_size: item.stack_size.unwrap_or(1).max(1),
            stash_name: stash.name,
            x: stash.x,
            y: stash.y,
        });
    }
    out
}

fn fetch_batch(
    client: &Client,
    query_id: &str,
    ids: &[String],
) -> Result<(Vec<RawStashEntry>, u64), String> {
    let url = format!(
        "https://www.pathofexile.com/api/trade2/fetch/{}?query={}",
        ids.join(","),
        url_encode(query_id)
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("Error descargando ítems de Trade 2: {e}"))?;

    let status = resp.status();
    let wait = recommended_wait_secs(resp.headers());
    if status.as_u16() == 429 {
        return Err(
            "Rate limit de Trade 2 alcanzado (429) al leer ítems. Espera unos segundos."
                .to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!("Trade 2 fetch devolvió HTTP {status}"));
    }
    let parsed: FetchResponse = resp
        .json()
        .map_err(|e| format!("Respuesta inválida de Trade 2 (fetch): {e}"))?;

    Ok((parse_fetch_entries(parsed), wait))
}

/// Queries public unpriced listings for `account_name` in `league` and values items in `tab_name`.
#[cfg(test)]
pub fn fetch_and_value_stash(
    account_name: &str,
    tab_name: &str,
    league: &str,
    db: &PriceDb,
) -> Result<StashValuation, String> {
    let acct = account_name.trim();
    if acct.is_empty() {
        return Err("Configura tu cuenta PoE 2 (Nombre#1234) en la pestaña Ajustes.".to_string());
    }
    if !acct.contains('#') {
        return Err(format!(
            "La cuenta \"{acct}\" no incluye #número. Usa el formato Nombre#1234."
        ));
    }
    let client = build_client()?;

    // 1) Newest listings (up to 50 IDs)
    let (newest, search_wait) = post_search(&client, league, acct, "desc")?;
    let total_account_unpriced = newest.total;
    if newest.result.is_empty() {
        return Ok(value_entries(&[], acct, tab_filter_or_empty(tab_name), league, 0, false, db));
    }

    let mut entries = Vec::new();
    let mut seen_ids = HashSet::new();
    for id in &newest.result {
        seen_ids.insert(id.clone());
    }

    let fetch_ids = |query_id: &str, ids: &[String], acc: &mut Vec<RawStashEntry>| -> Result<(), String> {
        for chunk in ids.iter().take(MAX_FETCH_IDS_PER_SEARCH).cloned().collect::<Vec<_>>().chunks(FETCH_CHUNK_SIZE) {
            let (batch, wait) = fetch_batch(&client, query_id, chunk)?;
            acc.extend(batch);
            if wait > 0 {
                thread::sleep(Duration::from_secs(wait.min(6)));
            } else {
                thread::sleep(Duration::from_millis(350));
            }
        }
        Ok(())
    };

    fetch_ids(&newest.id, &newest.result, &mut entries)?;

    // 2) If there are more than 50 unpriced listings, pull the oldest 50 as well (covers up to 100)
    let mut truncated = total_account_unpriced > 100;
    if total_account_unpriced > newest.result.len() {
        if search_wait > 0 {
            thread::sleep(Duration::from_secs(search_wait.min(10)));
        } else {
            thread::sleep(Duration::from_millis(900));
        }
        let (oldest, _) = post_search(&client, league, acct, "asc")?;
        let extra_ids: Vec<String> = oldest
            .result
            .into_iter()
            .filter(|id| seen_ids.insert(id.clone()))
            .collect();
        if !extra_ids.is_empty() {
            fetch_ids(&oldest.id, &extra_ids, &mut entries)?;
        }
        truncated = total_account_unpriced > seen_ids.len();
    }

    Ok(value_entries(
        &entries,
        acct,
        tab_name,
        league,
        total_account_unpriced,
        truncated,
        db,
    ))
}

/// Queries ALL public stash tabs (priced + unpriced) for `account_name` in `league`.
/// Automatically segments by item category if total > 100 items, respecting GGG rate limits.
pub fn fetch_and_value_all_public_stashes<F>(
    account_name: &str,
    poesessid: &str,
    league: &str,
    excluded_tabs_csv: &str,
    db: &PriceDb,
    mut on_progress: F,
) -> Result<StashValuation, String>
where
    F: FnMut(String),
{
    let acct = account_name.trim();
    if acct.is_empty() {
        return Err("Configura tu cuenta PoE 2 (Nombre#1234) en la pestaña Ajustes.".to_string());
    }
    if !acct.contains('#') {
        return Err(format!(
            "La cuenta \"{acct}\" no incluye #número. Usa el formato Nombre#1234."
        ));
    }
    let client = build_client_with_session(poesessid)?;
    on_progress("Consultando pestañas públicas (sin Ange)…".to_string());

    // Query "online" + sale_type "any" first:
    // - sale_type "any" includes BOTH unpriced and priced regular public stash tabs
    //   (omitting sale_type defaults to Buyout/Fixed Price only in PoE 2 Trade 2!).
    // - status "online" excludes Ange Merchant Tabs (Instant Buyout) at the server level
    //   so they never consume our 50-item search quota.
    // If the player is offline (0 results), fall back to status "any" + sale_type "any"
    // while parse_fetch_entries still strips any Ange listing (listing.fee.is_some()).
    let mut search_status = "online";
    let (mut first, mut first_wait) =
        post_search_filtered(&client, league, acct, "desc", search_status, Some("any"), None)?;
    if first.result.is_empty() {
        if first_wait > 0 {
            thread::sleep(Duration::from_secs(first_wait.min(6)));
        } else {
            thread::sleep(Duration::from_millis(600));
        }
        search_status = "any";
        let (fb, fb_wait) =
            post_search_filtered(&client, league, acct, "desc", search_status, Some("any"), None)?;
        first = fb;
        first_wait = fb_wait;
    }
    let total_all = first.total;
    if first.result.is_empty() {
        return Ok(value_entries_with_exclusions(
            &[],
            acct,
            "",
            excluded_tabs_csv,
            league,
            0,
            false,
            db,
        ));
    }

    let mut entries = Vec::new();
    let mut seen_ids = HashSet::new();

    let fetch_unique = |query_id: &str,
                        ids: Vec<String>,
                        label: &str,
                        seen: &mut HashSet<String>,
                        acc: &mut Vec<RawStashEntry>,
                        prog: &mut F|
     -> Result<(), String> {
        let fresh: Vec<String> = ids
            .into_iter()
            .filter(|id| seen.insert(id.clone()))
            .take(MAX_FETCH_IDS_PER_SEARCH)
            .collect();
        let total_fresh = fresh.len();
        for (ci, chunk) in fresh.chunks(FETCH_CHUNK_SIZE).enumerate() {
            prog(format!(
                "Leyendo públicas · {label}: {}/{} ({} ítems)…",
                ((ci + 1) * FETCH_CHUNK_SIZE).min(total_fresh),
                total_fresh,
                acc.len()
            ));
            let mut attempt = 0u8;
            let (batch, wait) = loop {
                match fetch_batch(&client, query_id, chunk) {
                    Ok(ok) => break ok,
                    Err(e) if e.contains("429") && attempt < 2 => {
                        attempt += 1;
                        let pause = 12 * attempt as u64;
                        prog(format!(
                            "Rate limit Trade 2 — esperando {pause}s ({label})…"
                        ));
                        thread::sleep(Duration::from_secs(pause));
                    }
                    Err(e) => return Err(e),
                }
            };
            acc.extend(batch);
            pace_or_bail(wait, 600, &mut *prog)?;
        }
        Ok(())
    };

    // Fast path: <= 100 items total across all public tabs -> fetch first page directly.
    // When > 100 items, skip the uncategorized Pass-1 fetch so we don't waste API fetch calls
    // on regular Skill/Meta/Uncut gems or Tablets before segmenting by filtered categories.
    let mut truncated = false;
    if total_all <= 100 {
        fetch_unique(
            &first.id,
            first.result,
            "pestañas",
            &mut seen_ids,
            &mut entries,
            &mut on_progress,
        )?;
        if total_all > seen_ids.len() {
            pace_or_bail(first_wait, 900, &mut on_progress)?;
            let (oldest, _) = post_search_filtered(
                &client,
                league,
                acct,
                "asc",
                search_status,
                Some("any"),
                None,
            )?;
            fetch_unique(
                &oldest.id,
                oldest.result,
                "pestañas (resto)",
                &mut seen_ids,
                &mut entries,
                &mut on_progress,
            )?;
            truncated = total_all > seen_ids.len();
        }
    } else {
        pace_or_bail(first_wait, 900, &mut on_progress)?;
        // Segment by Trade 2 category so we safely cover hundreds of public items.
        // For Gems we query ONLY `gem.supportgem` (Support Gems / Lineage) so regular
        // Skill Gems, Meta/Spirit Gems, and Uncut Gems never saturate the Trade 2 API.
        const CATS: &[(&str, &str)] = &[
            ("currency", "Divisas"),
            ("gem.supportgem", "Support Lineage"),
            ("accessory", "Accesorios"),
            ("armour", "Armaduras"),
            ("weapon", "Armas"),
            ("jewel", "Joyas"),
            ("flask", "Frascos"),
            ("map.fragment", "Fragmentos"),
            ("map.breachstone", "Breachstones"),
            ("map.bosskey", "Pinnacle Keys"),
        ];
        for &(cat_id, cat_label) in CATS {
            if seen_ids.len() >= total_all {
                break;
            }
            on_progress(format!(
                "Públicas · tipo {cat_label} ({} / {total_all})…",
                seen_ids.len()
            ));
            let mut search_attempt = 0u8;
            let (resp_desc, wait_d) = loop {
                match post_search_filtered(
                    &client,
                    league,
                    acct,
                    "desc",
                    search_status,
                    Some("any"),
                    Some(cat_id),
                ) {
                    Ok(ok) => break ok,
                    Err(e) if e.contains("429") && search_attempt < 2 => {
                        search_attempt += 1;
                        let pause = 14 * search_attempt as u64;
                        on_progress(format!(
                            "Rate limit Trade 2 — esperando {pause}s ({cat_label})…"
                        ));
                        thread::sleep(Duration::from_secs(pause));
                    }
                    Err(_) => {
                        break (
                            SearchResponse {
                                id: String::new(),
                                result: Vec::new(),
                                total: 0,
                            },
                            0,
                        )
                    }
                }
            };
            if !resp_desc.result.is_empty() {
                let cat_total = resp_desc.total;
                fetch_unique(
                    &resp_desc.id,
                    resp_desc.result,
                    cat_label,
                    &mut seen_ids,
                    &mut entries,
                    &mut on_progress,
                )?;
                if cat_total > 50 {
                    pace_or_bail(wait_d.max(2), 2000, &mut on_progress)?;
                    if let Ok((resp_asc, _)) = post_search_filtered(
                        &client,
                        league,
                        acct,
                        "asc",
                        search_status,
                        Some("any"),
                        Some(cat_id),
                    ) {
                        fetch_unique(
                            &resp_asc.id,
                            resp_asc.result,
                            cat_label,
                            &mut seen_ids,
                            &mut entries,
                            &mut on_progress,
                        )?;
                    }
                }
            }
            pace_or_bail(wait_d, 1600, &mut on_progress)?;
        }
        truncated = total_all > seen_ids.len();
    }

    Ok(value_entries_with_exclusions(
        &entries,
        acct,
        "",
        excluded_tabs_csv,
        league,
        total_all,
        truncated,
        db,
    ))
}

#[cfg(test)]
fn tab_filter_or_empty(s: &str) -> &str {
    s.trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::{CurrencyRates, PriceCache, PriceItem};

    fn sample_db() -> PriceDb {
        PriceDb::from_cache(PriceCache {
            league: "Conquerors of Wraeclast".into(),
            updated_at_unix: 0,
            updated_at_iso: "2026-01-01T00:00:00Z".into(),
            rates: CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![
                PriceItem {
                    id: "exalted".into(),
                    name: "Exalted Orb".into(),
                    category: "Currency".into(),
                    divine_value: 1.0 / 150.0,
                    chaos_value: 25.0 / 150.0,
                    exalted_value: 1.0,
                    volume_primary_value: 1000.0,
                    icon_url: None,
                },
                PriceItem {
                    id: "divine".into(),
                    name: "Divine Orb".into(),
                    category: "Currency".into(),
                    divine_value: 1.0,
                    chaos_value: 25.0,
                    exalted_value: 150.0,
                    volume_primary_value: 1000.0,
                    icon_url: None,
                },
            ],
        })
    }

    #[test]
    fn test_parse_rate_limit_headers_and_wait() {
        let rules = parse_rate_limit_header("5:10:60,15:60:300,30:300:1800");
        assert_eq!(rules.len(), 3);
        assert_eq!(rules[0].limit, 5);
        assert_eq!(rules[0].window_secs, 10);
        assert_eq!(rules[2].penalty_secs, 1800);

        let states = parse_rate_limit_state("4:10:0,2:60:0");
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].count, 4);

        let mut hdrs = HeaderMap::new();
        hdrs.insert("x-rate-limit-ip", "5:10:60,15:60:300".parse().unwrap());
        hdrs.insert("x-rate-limit-ip-state", "4:10:0,2:60:0".parse().unwrap());
        assert_eq!(recommended_wait_secs(&hdrs), 10);
    }

    #[test]
    fn test_value_entries_filters_tab_dedups_and_sums_div_ex_cha() {
        let db = sample_db();
        let raw = vec![
            RawStashEntry {
                listing_id: "1".into(),
                display_name: "Divine Orb".into(),
                name: "".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 2,
                stash_name: "RunePoe".into(),
                x: 0,
                y: 0,
            },
            // Duplicate listing id must be ignored
            RawStashEntry {
                listing_id: "1".into(),
                display_name: "Divine Orb".into(),
                name: "".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 2,
                stash_name: "RunePoe".into(),
                x: 0,
                y: 0,
            },
            RawStashEntry {
                listing_id: "2".into(),
                display_name: "Exalted Orb".into(),
                name: "".into(),
                type_line: "Exalted Orb".into(),
                base_type: "Exalted Orb".into(),
                rarity: "Currency".into(),
                stack_size: 30,
                stash_name: "runepoe".into(),
                x: 1,
                y: 0,
            },
            // Wrong tab must be filtered out
            RawStashEntry {
                listing_id: "3".into(),
                display_name: "Divine Orb".into(),
                name: "".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 10,
                stash_name: "OtherTab".into(),
                x: 2,
                y: 0,
            },
            // Rare item counted as unpriced rare
            RawStashEntry {
                listing_id: "4".into(),
                display_name: "Dread Coil".into(),
                name: "Dread Coil".into(),
                type_line: "Ruby Ring".into(),
                base_type: "Ruby Ring".into(),
                rarity: "Rare".into(),
                stack_size: 1,
                stash_name: "runepoe".into(),
                x: 3,
                y: 0,
            },
        ];

        let val = value_entries(&raw, "Test#1234", "runepoe", "Conquerors of Wraeclast", 4, false, &db);
        assert_eq!(val.items.len(), 3);
        assert_eq!(val.priced_count, 2);
        assert_eq!(val.unpriced_count, 1);
        assert_eq!(val.rare_count, 1);
        assert!((val.total_div - 2.2).abs() < 1e-6);
        assert!((val.total_ex - 330.0).abs() < 1e-6);
        assert!((val.total_cha - 55.0).abs() < 1e-6);
        assert_eq!(val.total_formatted(), "2.20 div / 330 ex / 55 cha");
        assert_eq!(val.items[0].name, "Divine Orb"); // sorted highest first
    }

    #[test]
    fn test_rate_limit_window_match_and_limit_one() {
        let mut hdrs = HeaderMap::new();
        // Deliberately reversed order in state header
        hdrs.insert("x-rate-limit-ip", "1:5:60,5:10:60".parse().unwrap());
        hdrs.insert("x-rate-limit-ip-state", "4:10:0,0:5:0".parse().unwrap());
        assert_eq!(recommended_wait_secs(&hdrs), 10);

        // Active timeout takes priority
        let mut hdrs2 = HeaderMap::new();
        hdrs2.insert("x-rate-limit-ip", "5:10:60".parse().unwrap());
        hdrs2.insert("x-rate-limit-ip-state", "5:10:42".parse().unwrap());
        assert_eq!(recommended_wait_secs(&hdrs2), 42);

        // Account-level headers (used when POESESSID is set) are also respected
        let mut hdrs3 = HeaderMap::new();
        hdrs3.insert("x-rate-limit-account", "10:60:300".parse().unwrap());
        hdrs3.insert("x-rate-limit-account-state", "10:60:3600".parse().unwrap());
        assert_eq!(recommended_wait_secs(&hdrs3), 3600);
    }

    #[test]
    fn test_empty_tab_filter_includes_all_and_strips_superior() {
        let db = sample_db();
        let raw = vec![
            RawStashEntry {
                listing_id: "10".into(),
                display_name: "Superior Exalted Orb".into(),
                name: "".into(),
                type_line: "Superior Exalted Orb".into(),
                base_type: "Exalted Orb".into(),
                rarity: "Currency".into(),
                stack_size: 10,
                stash_name: "Dump1".into(),
                x: 0,
                y: 0,
            },
            RawStashEntry {
                listing_id: "11".into(),
                display_name: "Divine Orb".into(),
                name: "".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 1,
                stash_name: "Dump2".into(),
                x: 0,
                y: 0,
            },
        ];
        let val = value_entries(&raw, "Test#1234", "", "Conquerors of Wraeclast", 2, false, &db);
        assert_eq!(val.items.len(), 2);
        assert_eq!(val.priced_count, 2);
        assert!((val.total_ex - 160.0).abs() < 1e-6);

        let tabs = val.tab_totals();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].0, "Dump2"); // 1 div > 10 ex
        assert_eq!(tabs[1].0, "Dump1");
        assert_eq!(tabs[0].4, 1);
    }

    #[test]
    fn test_missing_discriminator_rejected() {
        let db = sample_db();
        let err = fetch_and_value_stash("SoloNombre", "runepoe", "Standard", &db).unwrap_err();
        assert!(err.contains('#'));
    }

    #[test]
    fn test_unique_item_priced_by_name() {
        let db = PriceDb::from_cache(PriceCache {
            league: "Conquerors of Wraeclast".into(),
            updated_at_unix: 0,
            updated_at_iso: "2026-01-01T00:00:00Z".into(),
            rates: CurrencyRates {
                exalted_per_divine: 360.0,
                chaos_per_divine: 24.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![PriceItem {
                id: "unique-boots".into(),
                name: "Luminous Pace".into(),
                category: "Unique:UniqueArmours".into(),
                divine_value: 0.5,
                chaos_value: 12.0,
                exalted_value: 180.0,
                volume_primary_value: 50.0,
                icon_url: None,
            }],
        });
        let raw = vec![RawStashEntry {
            listing_id: "u1".into(),
            display_name: "Luminous Pace".into(),
            name: "Luminous Pace".into(),
            type_line: "Straw Sandals".into(),
            base_type: "Straw Sandals".into(),
            rarity: "Unique".into(),
            stack_size: 1,
            stash_name: "runepoe".into(),
            x: 1,
            y: 0,
        }];
        let val = value_entries(&raw, "Test#1234", "runepoe", "Conquerors of Wraeclast", 1, false, &db);
        assert_eq!(val.priced_count, 1);
        assert_eq!(val.unpriced_count, 0);
        assert_eq!(val.total_formatted(), "0.50 div / 180 ex / 12 cha");
    }

    #[test]
    fn test_excluded_tabs_skips_uniques_and_custom_names() {
        let db = sample_db();
        let raw = vec![
            RawStashEntry {
                listing_id: "u1".into(),
                display_name: "Divine Orb".into(),
                name: "Divine Orb".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 1,
                stash_name: "Únicos".into(),
                x: 0,
                y: 0,
            },
            RawStashEntry {
                listing_id: "u2".into(),
                display_name: "Divine Orb".into(),
                name: "Divine Orb".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 2,
                stash_name: "Uniques".into(),
                x: 1,
                y: 0,
            },
            RawStashEntry {
                listing_id: "c4".into(),
                display_name: "Divine Orb".into(),
                name: "Divine Orb".into(),
                type_line: "Divine Orb".into(),
                base_type: "Divine Orb".into(),
                rarity: "Currency".into(),
                stack_size: 1,
                stash_name: "4".into(),
                x: 2,
                y: 0,
            },
            RawStashEntry {
                listing_id: "ok".into(),
                display_name: "Exalted Orb".into(),
                name: "Exalted Orb".into(),
                type_line: "Exalted Orb".into(),
                base_type: "Exalted Orb".into(),
                rarity: "Currency".into(),
                stack_size: 5,
                stash_name: "Venta".into(),
                x: 3,
                y: 0,
            },
        ];

        assert!(is_tab_excluded("Únicos", "uniques, únicos, unique"));
        assert!(is_tab_excluded("unicos", "uniques, únicos, unique"));
        assert!(is_tab_excluded("UNIQUES", "uniques, únicos, unique"));
        assert!(!is_tab_excluded("Venta", "uniques, únicos, unique"));

        let val = value_entries_with_exclusions(
            &raw,
            "Test#1234",
            "",
            "uniques, únicos, unique, 4",
            "Standard",
            4,
            false,
            &db,
        );
        assert_eq!(val.items.len(), 1);
        assert_eq!(val.items[0].stash_name, "Venta");
        assert!((val.total_ex - 5.0).abs() < 1e-6);
    }

    #[test]
    fn test_fetch_listing_skips_ange_merchant_fee() {
        let json = r#"{
            "result": [
                {
                    "id": "ange_1",
                    "item": { "name": "Nightscale", "typeLine": "Wrapped Mitts", "baseType": "Wrapped Mitts", "rarity": "Unique" },
                    "listing": { "fee": 1356, "method": "psapi", "stash": { "name": "4", "x": 0, "y": 0 } }
                },
                {
                    "id": "ange_zero",
                    "item": { "name": "Visage of Ayah", "typeLine": "Mask", "baseType": "Mask", "rarity": "Unique" },
                    "listing": { "fee": 0, "method": "psapi", "stash": { "name": "5", "x": 1, "y": 0 } }
                },
                {
                    "id": "regular_1",
                    "item": { "name": "", "typeLine": "Exalted Orb", "baseType": "Exalted Orb", "rarity": "Currency", "stackSize": 3 },
                    "listing": { "method": "psapi", "whisper": "@player hi", "stash": { "name": "Venta", "x": 2, "y": 1 } }
                }
            ]
        }"#;
        let parsed: FetchResponse = serde_json::from_str(json).expect("valid fetch json");
        let entries = parse_fetch_entries(parsed);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].listing_id, "regular_1");
        assert_eq!(entries[0].stash_name, "Venta");
        assert_eq!(entries[0].stack_size, 3);
    }

    #[test]
    fn test_search_payload_includes_explicit_sale_type_any_and_online() {
        let p = build_search_payload("Player#1234", "desc", "online", Some("any"), None);
        let json = serde_json::to_string(&p).expect("serialize payload");
        assert!(json.contains(r#""status":{"option":"online"}"#));
        assert!(json.contains(r#""sale_type":{"option":"any"}"#));
    }

    #[test]
    fn test_ignores_tablets_and_trials_keeps_fragments() {
        let db = PriceDb::from_cache(PriceCache {
            league: "Standard".into(),
            updated_at_unix: 0,
            updated_at_iso: "2026-01-01T00:00:00Z".into(),
            rates: CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![PriceItem {
                id: "breachstone".into(),
                name: "Breachstone".into(),
                category: "Fragment".into(),
                divine_value: 0.5,
                chaos_value: 12.5,
                exalted_value: 75.0,
                volume_primary_value: 500.0,
                icon_url: None,
            }],
        });
        let raw = vec![
            RawStashEntry {
                listing_id: "t1".into(),
                display_name: "Breach Precursor Tablet".into(),
                name: "".into(),
                type_line: "Breach Precursor Tablet".into(),
                base_type: "Breach Precursor Tablet".into(),
                rarity: "Magic".into(),
                stack_size: 1,
                stash_name: "Fragments".into(),
                x: 0,
                y: 0,
            },
            RawStashEntry {
                listing_id: "t2".into(),
                display_name: "Visions of Paradise".into(),
                name: "Visions of Paradise".into(),
                type_line: "Precursor Tablet".into(),
                base_type: "Precursor Tablet".into(),
                rarity: "Unique".into(),
                stack_size: 1,
                stash_name: "Fragments".into(),
                x: 1,
                y: 0,
            },
            RawStashEntry {
                listing_id: "tr1".into(),
                display_name: "Djinn Barya".into(),
                name: "".into(),
                type_line: "Djinn Barya".into(),
                base_type: "Djinn Barya".into(),
                rarity: "Normal".into(),
                stack_size: 1,
                stash_name: "Fragments".into(),
                x: 2,
                y: 0,
            },
            RawStashEntry {
                listing_id: "tr2".into(),
                display_name: "Inscribed Ultimatum".into(),
                name: "".into(),
                type_line: "Inscribed Ultimatum".into(),
                base_type: "Inscribed Ultimatum".into(),
                rarity: "Normal".into(),
                stack_size: 1,
                stash_name: "Fragments".into(),
                x: 3,
                y: 0,
            },
            RawStashEntry {
                listing_id: "f1".into(),
                display_name: "Breachstone".into(),
                name: "".into(),
                type_line: "Breachstone".into(),
                base_type: "Breachstone".into(),
                rarity: "Currency".into(),
                stack_size: 1,
                stash_name: "Fragments".into(),
                x: 4,
                y: 0,
            },
        ];

        let val = value_entries_with_exclusions(
            &raw,
            "Test#1234",
            "",
            "uniques, únicos, unique",
            "Standard",
            5,
            false,
            &db,
        );
        assert_eq!(val.items.len(), 1);
        assert_eq!(val.items[0].name, "Breachstone");
        assert!((val.total_div - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_skill_gems_tab_keeps_only_lineage_support_gems() {
        let db = PriceDb::from_cache(PriceCache {
            league: "Conquerors of Wraeclast".into(),
            updated_at_unix: 0,
            updated_at_iso: "2026-01-01T00:00:00Z".into(),
            rates: CurrencyRates {
                exalted_per_divine: 150.0,
                chaos_per_divine: 25.0,
            },
            items: vec![],
            unique_bases: Default::default(),
            stash_items: vec![
                PriceItem {
                    id: "ataluis-bloodletting".into(),
                    name: "Atalui's Bloodletting".into(),
                    category: "LineageSupportGems".into(),
                    divine_value: 4.5,
                    chaos_value: 112.5,
                    exalted_value: 675.0,
                    volume_primary_value: 200.0,
                    icon_url: None,
                },
                PriceItem {
                    id: "uncut-skill-gem-19".into(),
                    name: "Uncut Skill Gem".into(),
                    category: "UncutGems".into(),
                    divine_value: 0.05,
                    chaos_value: 1.25,
                    exalted_value: 7.5,
                    volume_primary_value: 500.0,
                    icon_url: None,
                },
            ],
        });
        let raw = vec![
            RawStashEntry {
                listing_id: "g1".into(),
                display_name: "Atalui's Bloodletting".into(),
                name: "".into(),
                type_line: "Atalui's Bloodletting".into(),
                base_type: "Atalui's Bloodletting".into(),
                rarity: "Gem".into(),
                stack_size: 1,
                stash_name: "Skill Gems".into(),
                x: 0,
                y: 0,
            },
            RawStashEntry {
                listing_id: "g2".into(),
                display_name: "Lightning Arrow".into(),
                name: "".into(),
                type_line: "Lightning Arrow".into(),
                base_type: "Lightning Arrow".into(),
                rarity: "Gem".into(),
                stack_size: 1,
                stash_name: "Skill Gems".into(),
                x: 1,
                y: 0,
            },
            RawStashEntry {
                listing_id: "g3".into(),
                display_name: "Martial Tempo".into(),
                name: "".into(),
                type_line: "Martial Tempo".into(),
                base_type: "Martial Tempo".into(),
                rarity: "Gem".into(),
                stack_size: 1,
                stash_name: "Skill Gems".into(),
                x: 2,
                y: 0,
            },
            RawStashEntry {
                listing_id: "g4".into(),
                display_name: "Uncut Skill Gem (Level 19)".into(),
                name: "".into(),
                type_line: "Uncut Skill Gem".into(),
                base_type: "Uncut Skill Gem".into(),
                rarity: "Currency".into(),
                stack_size: 3,
                stash_name: "Skill Gems".into(),
                x: 3,
                y: 0,
            },
        ];

        let val = value_entries_with_exclusions(
            &raw,
            "Test#1234",
            "",
            "uniques, únicos, unique",
            "Conquerors of Wraeclast",
            4,
            false,
            &db,
        );
        assert_eq!(val.items.len(), 1);
        assert_eq!(val.items[0].name, "Atalui's Bloodletting");
        assert!((val.total_div - 4.5).abs() < 1e-6);
    }
}
