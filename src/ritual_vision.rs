//! Ritual Favours screen detector & Omen icon matcher for Path of Exile 2.
//! Scans the 11x10 Ritual Favours grid, identifies Omens by matching against official poe.ninja
//! Omen icons, and overlays Chaos/Divine values above each Omen (highlighting the highest-value one).

use crate::config::app_dir;
use crate::ocr::OcrLine;
use crate::prices::PriceDb;
use crate::stash_api::{StashItem, StashValuation};
use reqwest::blocking::Client;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const GRID_COLS: usize = 11;
const GRID_ROWS: usize = 10;
const FEAT_SZ: usize = 24;

#[derive(Clone)]
pub(crate) struct OmenTemplate {
    name: String,
    /// Normalized RGB+luma-edge descriptor (FEAT_SZ * FEAT_SZ * 4 floats, L2-normalized)
    feat: Vec<f32>,
}

static OMEN_TEMPLATES: OnceLock<Mutex<Vec<OmenTemplate>>> = OnceLock::new();

fn omen_icons_dir() -> PathBuf {
    app_dir().join("omen_icons")
}

/// Checks if the Ritual `FAVOURS` window is currently open on screen.
pub fn is_ritual_favours_open(ocr_lines: &[OcrLine], width: u32, height: u32) -> bool {
    if width < 500 || height < 400 {
        return false;
    }
    let hf = height as f32;
    let has_favours = ocr_lines.iter().any(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) < 0.28 * hf
            && (low.contains("favours")
                || low.contains("favors")
                || strsim::jaro_winkler(&low, "favours") >= 0.84)
    });
    let has_tribute = ocr_lines.iter().any(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) < 0.35 * hf && low.contains("tribute")
    });
    let has_offer = ocr_lines.iter().any(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) > 0.72 * hf && (low.contains("offer tribute") || low.contains("to the king"))
    });
    (has_favours && has_tribute) || (has_tribute && has_offer) || (has_favours && has_offer)
}

#[inline]
fn px_rgb(bgra: &[u8], w: u32, h: u32, x: i32, y: i32) -> (u8, u8, u8) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return (0, 0, 0);
    }
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    (bgra[idx + 2], bgra[idx + 1], bgra[idx])
}

/// Decodes PNG/WebP/JPG bytes into `(width, height, bgra)` using Windows WinRT BitmapDecoder.
pub fn decode_image_to_bgra(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(bytes).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.FlushAsync().ok()?.get().ok()?;
    stream.Seek(0).ok()?;

    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let w = decoder.PixelWidth().ok()?;
    let h = decoder.PixelHeight().ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let provider = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &BitmapTransform::new().ok()?,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .get()
        .ok()?;
    let pixels = provider.DetachPixelData().ok()?.to_vec();
    Some((w, h, pixels))
}

/// Extracts an L2-normalized descriptor combining:
/// 1) `FEAT_SZ x FEAT_SZ` auto-exposure-normalized RGB + edge magnitudes
/// 2) `3 x 3` spatial color-chroma `[r-g, g-b, r-b]` weighted at 1.4x to separate
///    similar-silhouette Omens of different colors (yellow/blue/purple/red/green/dark).
fn extract_feature(bgra: &[u8], w: u32, h: u32, rx: i32, ry: i32, rw: i32, rh: i32, ignore_transparent: bool) -> Vec<f32> {
    let mut rgb_grid = vec![[0.0f32; 3]; FEAT_SZ * FEAT_SZ];
    let mut lumas = Vec::with_capacity(FEAT_SZ * FEAT_SZ);
    for gy in 0..FEAT_SZ {
        for gx in 0..FEAT_SZ {
            let sx = rx + ((gx as f32 + 0.5) / FEAT_SZ as f32 * rw as f32) as i32;
            let sy = ry + ((gy as f32 + 0.5) / FEAT_SZ as f32 * rh as f32) as i32;
            if sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32 {
                let idx = ((sy as usize) * (w as usize) + (sx as usize)) * 4;
                let a = if ignore_transparent {
                    bgra[idx + 3] as f32 / 255.0
                } else {
                    1.0
                };
                if a > 0.08 {
                    let c = [
                        bgra[idx + 2] as f32,
                        bgra[idx + 1] as f32,
                        bgra[idx] as f32,
                    ];
                    lumas.push(0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
                    rgb_grid[gy * FEAT_SZ + gx] = c;
                }
            }
        }
    }

    // Loop 4: Auto-exposure compensation so dimmed/unaffordable Omens match bright reference icons
    if !lumas.is_empty() {
        lumas.sort_by(|a, b| a.total_cmp(b));
        let p90 = lumas[(lumas.len() * 9) / 10].max(28.0);
        let gain = (200.0 / p90).clamp(0.8, 3.2);
        for c in &mut rgb_grid {
            c[0] = (c[0] * gain).min(255.0);
            c[1] = (c[1] * gain).min(255.0);
            c[2] = (c[2] * gain).min(255.0);
        }
    }

    // Zero-mean per-channel RGB + edge magnitude
    let mut mean = [0.0f32; 3];
    let n = (FEAT_SZ * FEAT_SZ) as f32;
    for c in &rgb_grid {
        mean[0] += c[0];
        mean[1] += c[1];
        mean[2] += c[2];
    }
    mean[0] /= n;
    mean[1] /= n;
    mean[2] /= n;

    let mut feat = Vec::with_capacity(FEAT_SZ * FEAT_SZ * 4 + 27);
    let mut norm_sq = 0.0f32;
    for gy in 0..FEAT_SZ {
        for gx in 0..FEAT_SZ {
            let c = rgb_grid[gy * FEAT_SZ + gx];
            let r = c[0] - mean[0];
            let g = c[1] - mean[1];
            let b = c[2] - mean[2];
            let lum = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
            let lum_r = if gx + 1 < FEAT_SZ {
                let cr = rgb_grid[gy * FEAT_SZ + gx + 1];
                0.299 * cr[0] + 0.587 * cr[1] + 0.114 * cr[2]
            } else {
                lum
            };
            let lum_d = if gy + 1 < FEAT_SZ {
                let cd = rgb_grid[(gy + 1) * FEAT_SZ + gx];
                0.299 * cd[0] + 0.587 * cd[1] + 0.114 * cd[2]
            } else {
                lum
            };
            let edge = ((lum_r - lum).abs() + (lum_d - lum).abs()) * 1.4;
            for v in [r, g, b, edge] {
                feat.push(v);
                norm_sq += v * v;
            }
        }
    }

    // Loop 3: 3x3 spatial chroma descriptor [r-g, g-b, r-b]
    let block = FEAT_SZ / 3;
    for by in 0..3 {
        for bx in 0..3 {
            let mut crg = 0.0f32;
            let mut cgb = 0.0f32;
            let mut crb = 0.0f32;
            for dy in 0..block {
                for dx in 0..block {
                    let c = rgb_grid[(by * block + dy) * FEAT_SZ + (bx * block + dx)];
                    crg += c[0] - c[1];
                    cgb += c[1] - c[2];
                    crb += c[0] - c[2];
                }
            }
            let scale = 1.6 / (block * block) as f32;
            for v in [crg * scale, cgb * scale, crb * scale] {
                feat.push(v);
                norm_sq += v * v;
            }
        }
    }

    let norm = norm_sq.sqrt().max(1e-6);
    for v in &mut feat {
        *v /= norm;
    }
    feat
}

fn cosine_sim(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Ensures all Omen icon templates from `db` are downloaded/cached and loaded into memory.
pub(crate) fn ensure_omen_templates(db: &PriceDb) -> Vec<OmenTemplate> {
    let lock = OMEN_TEMPLATES.get_or_init(|| Mutex::new(Vec::new()));
    {
        let g = lock.lock().unwrap();
        if !g.is_empty() {
            return g.clone();
        }
    }

    let dir = omen_icons_dir();
    let _ = fs::create_dir_all(&dir);
    let client = Client::builder()
        .user_agent("ExileOracle/1.4")
        .timeout(Duration::from_secs(8))
        .build()
        .ok();

    let mut omen_urls: Vec<(String, String)> = db
        .cache
        .stash_items
        .iter()
        .filter(|it| it.name.starts_with("Omen of "))
        .filter_map(|it| it.icon_url.as_ref().map(|u| (it.name.clone(), u.clone())))
        .collect();

    if omen_urls.is_empty() {
        if let Some(ref cl) = client {
            let lg = db.cache.league.replace(' ', "%20");
            let url = format!(
                "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={lg}&type=Ritual"
            );
            if let Ok(resp) = cl.get(&url).header("Accept", "application/json").send() {
                if let Ok(v) = resp.json::<serde_json::Value>() {
                    if let Some(arr) = v.get("items").and_then(|x| x.as_array()) {
                        for it in arr {
                            let name = it.get("name").and_then(|s| s.as_str()).unwrap_or("");
                            let img = it.get("image").and_then(|s| s.as_str()).unwrap_or("");
                            if name.starts_with("Omen of ") && !img.is_empty() {
                                omen_urls.push((name.to_string(), img.to_string()));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut loaded = Vec::new();
    for (name, url) in omen_urls {
        let safe_name: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let file_path = dir.join(format!("{safe_name}.webp"));
        let bytes = if file_path.exists() {
            fs::read(&file_path).ok()
        } else if let Some(ref cl) = client {
            if let Ok(resp) = cl.get(&url).send() {
                if resp.status().is_success() {
                    if let Ok(b) = resp.bytes() {
                        let b_vec = b.to_vec();
                        let _ = fs::write(&file_path, &b_vec);
                        Some(b_vec)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(b) = bytes {
            if let Some((iw, ih, bgra)) = decode_image_to_bgra(&b) {
                // Crop 8% inset to match the center crop of grid cells
                let ix = (iw as f32 * 0.08) as i32;
                let iy = (ih as f32 * 0.08) as i32;
                let irw = (iw as i32 - ix * 2).max(4);
                let irh = (ih as i32 - iy * 2).max(4);
                let feat = extract_feature(&bgra, iw, ih, ix, iy, irw, irh, true);
                loaded.push(OmenTemplate {
                    name,
                    feat,
                });
            }
        }
    }

    let mut g = lock.lock().unwrap();
    if g.is_empty() && !loaded.is_empty() {
        *g = loaded.clone();
    }
    g.clone()
}

/// Estimates the `(grid_x0, grid_y0, cell_w, cell_h)` of the 11x10 Ritual Favours grid.
fn locate_ritual_grid(bgra: &[u8], width: u32, height: u32, ocr_lines: &[OcrLine]) -> Option<(f32, f32, f32, f32)> {
    let wf = width as f32;
    let hf = height as f32;

    let favours = ocr_lines.iter().find(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) < 0.28 * hf && (low.contains("favours") || low.contains("favors"))
    });
    let tribute = ocr_lines.iter().find(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) < 0.35 * hf && low.contains("tribute")
    });
    let offer = ocr_lines.iter().find(|l| {
        let low = l.text.trim().to_ascii_lowercase();
        (l.y as f32) > 0.72 * hf && (low.contains("offer tribute") || low.contains("to the king"))
    });

    let center_x = offer
        .map(|l| l.x as f32 + l.width as f32 * 0.5)
        .or_else(|| tribute.map(|l| l.x as f32 + l.width as f32 * 0.5))
        .or_else(|| favours.map(|l| l.x as f32 + l.width as f32 * 0.5))
        .unwrap_or(wf * 0.5);

    // Estimate cell size from vertical landmarks
    let mut cell_s = if let (Some(fav), Some(off)) = (favours, offer) {
        let span = (off.y - fav.y) as f32;
        (span / 12.52).clamp(28.0, hf * 0.09)
    } else if let (Some(fav), Some(trib)) = (favours, tribute) {
        let dy = (trib.y - fav.y) as f32;
        (dy / 1.22).clamp(28.0, hf * 0.085)
    } else {
        (hf * 0.077).clamp(28.0, 96.0)
    };

    let grid_y0 = if let Some(trib) = tribute {
        // Refine top edge by scanning down from tribute bottom for the dark grid interior
        let scan_start = (trib.y + trib.height + (cell_s * 0.25) as i32).max(0);
        let scan_end = (scan_start + (cell_s * 1.1) as i32).min(height as i32 - 20);
        let mut found_y = trib.y as f32 + trib.height as f32 + cell_s * 0.48;
        for y in scan_start..scan_end {
            let mut dark = 0;
            for k in 0..8 {
                let sx = (center_x + (k as f32 - 3.5) * cell_s * 0.8) as i32;
                let (r, g, b) = px_rgb(bgra, width, height, sx, y + 6);
                if r < 24 && g < 24 && b < 28 {
                    dark += 1;
                }
            }
            if dark >= 5 {
                found_y = y as f32;
                break;
            }
        }
        found_y
    } else {
        hf * 0.175
    };

    // Refine cell_s using the actual Col-0 left item border when `offer` is missing,
    // or keep `span / 12.52` which is exact when both `favours` and `offer` are present.
    if offer.is_none() {
        let approx_x0 = (center_x - cell_s * 5.5).max(0.0) as i32;
        let scan_l = (approx_x0 - (cell_s * 0.5) as i32).max((hf * 0.036) as i32);
        let scan_r = (approx_x0 + (cell_s * 0.5) as i32).min(width as i32 - 2);
        let y_a = (grid_y0 + cell_s * 0.5) as i32;
        let y_b = (grid_y0 + cell_s * 7.5).min(hf - 4.0) as i32;
        for x in scan_l..=scan_r {
            let mut border_hits = 0;
            let mut y = y_a;
            while y <= y_b {
                let (r, g, b) = px_rgb(bgra, width, height, x, y);
                if (r > 90 && g < 55 && b < 55) || (b > 95 && r < 60) || (r > 130 && g > 100 && b < 70) {
                    border_hits += 1;
                }
                y += 4;
            }
            if border_hits >= 14 {
                let refined = (center_x - x as f32) / 5.5;
                if refined >= 28.0 && refined <= hf * 0.082 {
                    cell_s = refined;
                }
                break;
            }
        }
    }

    let grid_w = cell_s * GRID_COLS as f32;
    let grid_x0 = (center_x - grid_w * 0.5).clamp(0.0, (wf - grid_w).max(0.0));
    Some((grid_x0, grid_y0, cell_s, cell_s))
}

/// Checks whether a 1x1 cell contains a stack-count `1` (top-left) and/or Ritual emblem (bottom-right)
/// and is not an empty dark slot.
fn is_omen_candidate_cell(bgra: &[u8], w: u32, h: u32, cx0: i32, cy0: i32, cw: i32, ch: i32) -> bool {
    let mut bright_center = 0u32;
    let mut total_center = 0u32;
    for py in (cy0 + ch / 5)..(cy0 + (ch * 4) / 5) {
        for px in (cx0 + cw / 5)..(cx0 + (cw * 4) / 5) {
            let (r, g, b) = px_rgb(bgra, w, h, px, py);
            if r > 36 || g > 36 || b > 40 {
                bright_center += 1;
            }
            total_center += 1;
        }
    }
    if total_center == 0 || (bright_center as f32 / total_center as f32) < 0.14 {
        return false; // empty grid slot
    }

    // Loop 2: Strict 1x1 Omen checks (tuned for both lit and dimmed/unaffordable Omens):
    // 1) White/grey stack digit `1` in top-left (neutral chroma, bright luma)
    let mut top_left_white = 0u32;
    for py in (cy0 + 2)..(cy0 + (ch * 30) / 100) {
        for px in (cx0 + 2)..(cx0 + (cw * 26) / 100) {
            let (r, g, b) = px_rgb(bgra, w, h, px, py);
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            if max_c > 98 && (max_c - min_c) < 46 {
                top_left_white += 1;
            }
        }
    }

    // 2) Bottom-right Ritual emblem (gold or dimmed silver circle in bottom-right 34%x34%)
    let mut bot_right_emblem = 0u32;
    for py in (cy0 + (ch * 64) / 100)..(cy0 + ch - 2) {
        for px in (cx0 + (cw * 64) / 100)..(cx0 + cw - 2) {
            let (r, g, b) = px_rgb(bgra, w, h, px, py);
            if r > 65 && g > 58 && b > 38 {
                bot_right_emblem += 1;
            }
        }
    }

    top_left_white >= 4 && bot_right_emblem >= 6
}

fn format_chaos_badge(chaos: f64, _div: f64, is_best: bool) -> String {
    let val = if chaos >= 10.0 {
        format!("{chaos:.0}c")
    } else if chaos >= 1.0 {
        format!("{chaos:.1}c")
    } else {
        format!("{chaos:.2}c")
    };
    if is_best {
        format!("★ {val}")
    } else {
        val
    }
}

/// Scans the Ritual Favours screen, detects Omens by icon matching, and returns a `StashValuation`
/// with `tab_badges` positioned directly above each Omen cell.
pub fn analyze_ritual_favours_bgra(
    bgra: &[u8],
    width: u32,
    height: u32,
    ocr_lines: &[OcrLine],
    db: &PriceDb,
) -> Option<StashValuation> {
    if !is_ritual_favours_open(ocr_lines, width, height) {
        return None;
    }
    let templates = ensure_omen_templates(db);
    if templates.is_empty() {
        return None;
    }
    let (gx0, gy0, cw, ch) = locate_ritual_grid(bgra, width, height, ocr_lines)?;

    #[derive(Clone)]
    struct DetectedOmen {
        name: String,
        bx: i32,
        by: i32,
        chaos: f64,
        div: f64,
        ex: f64,
    }

    let mut found: Vec<DetectedOmen> = Vec::new();
    for row in 0..GRID_ROWS {
        for col in 0..GRID_COLS {
            let x0 = (gx0 + col as f32 * cw).round() as i32;
            let y0 = (gy0 + row as f32 * ch).round() as i32;
            let w_i = cw.round() as i32;
            let h_i = ch.round() as i32;
            if !is_omen_candidate_cell(bgra, width, height, x0, y0, w_i, h_i) {
                continue;
            }
            // Crop center region excluding top-left `1` and bottom-right emblem
            let ix = x0 + (w_i as f32 * 0.14) as i32;
            let iy = y0 + (h_i as f32 * 0.14) as i32;
            let iw = (w_i as f32 * 0.70).max(8.0) as i32;
            let ih = (h_i as f32 * 0.70).max(8.0) as i32;
            let feat = extract_feature(bgra, width, height, ix, iy, iw, ih, false);

            let mut best_name: Option<&str> = None;
            let mut best_sim = 0.0f32;
            for tpl in &templates {
                let sim = cosine_sim(&feat, &tpl.feat);
                if sim > best_sim {
                    best_sim = sim;
                    best_name = Some(tpl.name.as_str());
                }
            }
            if best_sim < 0.30 {
                continue;
            }
            if let Some(name) = best_name {
                if let Some(p) = db.find_stash_item(name) {
                    found.push(DetectedOmen {
                        name: p.name.clone(),
                        bx: x0 + w_i / 2,
                        by: (y0 - 4).max(4),
                        chaos: p.chaos_value,
                        div: p.divine_value,
                        ex: p.exalted_value,
                    });
                }
            }
        }
    }

    let max_chaos = found.iter().map(|o| o.chaos).fold(0.0f64, f64::max);
    let mut items = Vec::with_capacity(found.len());
    let mut tab_badges = Vec::with_capacity(found.len());
    let (mut total_div, mut total_ex, mut total_cha) = (0.0, 0.0, 0.0);

    for o in &found {
        let is_best = max_chaos > 0.01 && (o.chaos - max_chaos).abs() < 1e-6;
        tab_badges.push((o.bx, o.by, format_chaos_badge(o.chaos, o.div, is_best)));
        total_div += o.div;
        total_ex += o.ex;
        total_cha += o.chaos;
        items.push(StashItem {
            listing_id: String::new(),
            name: o.name.clone(),
            base_type: String::new(),
            rarity: "Currency".to_string(),
            stack_size: 1,
            stash_name: "Ritual Favours".to_string(),
            x: 0,
            y: 0,
            has_price: o.chaos > 0.0,
            total_div: o.div,
            total_ex: o.ex,
            total_cha: o.chaos,
        });
    }

    let priced_count = items.iter().filter(|i| i.has_price).count();
    let unpriced_count = items.len().saturating_sub(priced_count);
    Some(StashValuation {
        account_name: String::new(),
        tab_filter: "Ritual Favours".to_string(),
        league: db.cache.league.clone(),
        items,
        total_div,
        total_ex,
        total_cha,
        priced_count,
        unpriced_count,
        rare_count: 0,
        total_account_unpriced: 0,
        truncated: false,
        tab_badges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr;

    #[test]
    fn test_real_ritual_screenshots() {
        let Ok(cache) = crate::prices::PriceDb::load_from_file(&crate::config::cache_path()) else {
            return;
        };
        for path in [
            "C:/Users/Muro/.gemini/antigravity/brain/e9887287-acae-4812-a0d9-c9a1974bb2cb/.user_uploaded/media_1798917063785_349a15eb.jpg",
            "C:/Users/Muro/.gemini/antigravity/brain/e9887287-acae-4812-a0d9-c9a1974bb2cb/.user_uploaded/media_1798917235412_d29c1f44.jpg",
        ] {
            if !std::path::Path::new(path).exists() {
                continue;
            }
            let bytes = std::fs::read(path).expect("read ritual screenshot");
            let (w, h, bgra) = decode_image_to_bgra(&bytes).expect("decode ritual screenshot");
            ocr::init_winrt();
            let lines = ocr::ocr_from_bgra(&bgra, w, h).expect("ocr ritual");
            assert!(is_ritual_favours_open(&lines, w, h), "should detect Ritual Favours in {path}");
            let grid = locate_ritual_grid(&bgra, w, h, &lines);
            println!("GRID {path}: {:?}", grid);
            let val = analyze_ritual_favours_bgra(&bgra, w, h, &lines, &cache)
                .expect("should analyze ritual favours");
            println!("FOUND {} omens in {path}:", val.items.len());
            for (it, b) in val.items.iter().zip(val.tab_badges.iter()) {
                println!("  @{}x{}: {} -> {} ({:.2}c)", b.0, b.1, it.name, b.2, it.total_cha);
            }
            assert!(val.items.len() >= 8, "expected >=8 omens detected in {path}, got {}", val.items.len());
        }
    }
}
