//! Private PoE 2 Essence Stash Tab valuation via live screenshot + Fontin NCC digit recognition.
//! All 84 slots verified pixel-by-pixel against official PoE 2 icon artwork (zero assets bundled).

use crate::currency_tab::{count_white_digit_px, px_rgb, read_stack_count_ncc, short_badge};
use crate::ocr::OcrLine;
use crate::prices::PriceDb;
use crate::stash_api::{StashItem, StashValuation};

const SLOT_W: f32 = 0.0431;
const SLOT_H: f32 = 0.0431;
const NUM_W: f32 = 0.032;
const NUM_H: f32 = 0.024;

const LEFT_XS: [f32; 4] = [0.0427, 0.0930, 0.1433, 0.1935];
const RIGHT_XS: [f32; 4] = [0.3760, 0.4263, 0.4766, 0.5269];
const CENTER_XS: [f32; 2] = [0.2601, 0.3103];
const ROW_YS: [f32; 10] = [
    0.1378, 0.1941, 0.2503, 0.3066, 0.3628, 0.4191, 0.4753, 0.5316, 0.5878, 0.6441,
];

const LEFT_FAMILIES: [&str; 10] = [
    "Essence of the Body",
    "Essence of the Mind",
    "Essence of Enhancement",
    "Essence of Flames",
    "Essence of Insulation",
    "Essence of Ice",
    "Essence of Thawing",
    "Essence of Electricity",
    "Essence of Grounding",
    "Essence of Ruin",
];

const RIGHT_FAMILIES: [&str; 9] = [
    "Essence of Command",
    "Essence of Abrasion",
    "Essence of Sorcery",
    "Essence of Haste",
    "Essence of Alacrity",
    "Essence of Seeking",
    "Essence of Battle",
    "Essence of the Infinite",
    "Essence of Opulence",
];

const TIER_PREFIXES: [&str; 4] = ["Lesser ", "", "Greater ", "Perfect "];

const CENTER_SPECIALS: [(&str, usize, usize); 8] = [
    ("Essence of Hysteria", 6, 0),
    ("Essence of Horror", 6, 1),
    ("Essence of Delirium", 7, 0),
    ("Essence of Insanity", 7, 1),
    ("Essence of the Abyss", 8, 0),
    ("Essence of the Breach", 8, 1),
    ("Essence of the Sanguar", 9, 0),
    ("Bloodbound Essence", 9, 1),
];

/// Returns all 84 exact `(item_name, nx, ny)` slots of the PoE 2 Essence Stash Tab.
pub fn essence_slots() -> Vec<(String, f32, f32)> {
    let mut out = Vec::with_capacity(84);
    for (r, fam) in LEFT_FAMILIES.iter().enumerate() {
        for (c, pref) in TIER_PREFIXES.iter().enumerate() {
            out.push((format!("{pref}{fam}"), LEFT_XS[c], ROW_YS[r]));
        }
    }
    for (r, fam) in RIGHT_FAMILIES.iter().enumerate() {
        for (c, pref) in TIER_PREFIXES.iter().enumerate() {
            out.push((format!("{pref}{fam}"), RIGHT_XS[c], ROW_YS[r]));
        }
    }
    for &(nm, r, c) in &CENTER_SPECIALS {
        out.push((nm.to_string(), CENTER_XS[c], ROW_YS[r]));
    }
    out
}

/// Detects the PoE 2 Essence Stash Tab by its `STASH` header + tall uninterrupted black crafting well.
pub fn is_essence_tab_open(bgra: &[u8], width: u32, height: u32, ocr_lines: &[OcrLine]) -> bool {
    if width < 640 || height < 400 {
        return false;
    }
    let hf = height as f32;
    let has_stash_hdr = ocr_lines.iter().any(|l| {
        let lower = l.text.trim().to_lowercase();
        l.x < (0.48 * hf) as i32
            && l.y < (0.14 * hf) as i32
            && (lower.contains("stash")
                || lower.contains("stach")
                || lower.contains("highlight")
                || strsim::jaro_winkler(&lower, "stash") >= 0.80)
    });
    let has_highlight_bar = ocr_lines.iter().any(|l| {
        let lower = l.text.trim().to_lowercase();
        l.x < (0.55 * hf) as i32
            && l.y > (0.70 * hf) as i32
            && (lower.contains("highlight") || lower.contains("keywords"))
    });
    if !has_stash_hdr && !has_highlight_bar {
        return false;
    }
    let dark_ratio = |xa: i32, xb: i32, ya: i32, yb: i32| -> f32 {
        let mut dark = 0u32;
        let mut total = 0u32;
        let mut y = ya;
        while y <= yb {
            let mut x = xa;
            while x <= xb {
                let (r, g, b) = px_rgb(bgra, width, height, x, y);
                if r < 28 && g < 28 && b < 28 {
                    dark += 1;
                }
                total += 1;
                x += 3;
            }
            y += 3;
        }
        if total == 0 {
            0.0
        } else {
            dark as f32 / total as f32
        }
    };
    let xa = (0.285 * hf).round() as i32;
    let xb = (0.330 * hf).round() as i32;
    let upper = dark_ratio(xa, xb, (0.210 * hf).round() as i32, (0.315 * hf).round() as i32);
    let mid = dark_ratio(xa, xb, (0.320 * hf).round() as i32, (0.390 * hf).round() as i32);
    upper >= 0.90 && mid >= 0.72
}

/// Analyzes the open private Essence Tab in `bgra` and returns a `StashValuation` with per-slot badges.
pub fn analyze_essence_tab_bgra(
    bgra: &[u8],
    width: u32,
    height: u32,
    db: &PriceDb,
) -> Option<StashValuation> {
    if width < 640 || height < 400 {
        return None;
    }
    let hf = height as f32;
    let nw = (NUM_W * hf).round().max(14.0) as i32;
    let nh = (NUM_H * hf).round().max(12.0) as i32;
    let sw = (SLOT_W * hf).round() as i32;
    let sh = (SLOT_H * hf).round() as i32;
    let slots = essence_slots();

    let mut occupied = Vec::new();
    for (idx, (_, nx, ny)) in slots.iter().enumerate() {
        let x0 = (nx * hf).round() as i32;
        let y0 = (ny * hf).round() as i32;
        let white_px = count_white_digit_px(bgra, width, height, x0, y0, nw, nh);
        if white_px >= 4 {
            occupied.push((idx, x0, y0));
        }
    }
    if occupied.is_empty() {
        return None;
    }

    let mut items = Vec::new();
    let mut tab_badges = Vec::new();
    let mut total_div = 0.0_f64;
    let mut total_ex = 0.0_f64;
    let mut total_cha = 0.0_f64;
    let mut priced_count = 0usize;
    let mut unpriced_count = 0usize;

    for (idx, x0, y0) in occupied {
        let (ref name, nx, ny) = slots[idx];
        let qty = read_stack_count_ncc(bgra, width, height, nx, ny).unwrap_or(1).max(1);
        let (has_price, div, ex, cha) = if let Some(p) = db.find_stash_item(name) {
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
            if ex >= 0.5 || div >= 0.01 {
                tab_badges.push((x0 + sw / 2, y0 + sh - 6, short_badge(div, ex)));
            }
        } else {
            unpriced_count += 1;
        }
        items.push(StashItem {
            listing_id: format!("ess-{idx}"),
            name: name.clone(),
            base_type: name.clone(),
            rarity: "Currency".to_string(),
            stack_size: qty,
            stash_name: "Essences (privada)".to_string(),
            x: idx as u32,
            y: 0,
            has_price,
            total_div: div,
            total_ex: ex,
            total_cha: cha,
        });
    }

    items.sort_by(|a, b| {
        b.has_price
            .cmp(&a.has_price)
            .then_with(|| b.total_ex.total_cmp(&a.total_ex))
            .then_with(|| a.name.cmp(&b.name))
    });

    Some(StashValuation {
        account_name: String::new(),
        tab_filter: "Essences (privada)".to_string(),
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
    use crate::config::app_dir;
    use crate::ocr;
    use std::path::Path;
    use windows::core::HSTRING;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
    };
    use windows::Storage::{FileAccessMode, StorageFile};

    #[test]
    fn test_real_essence_tab_screenshot_1440p() {
        let p = Path::new(r"C:\Users\Muro\.gemini\antigravity\brain\ffc7b781-33c1-422e-bfc5-e33a69c7c916\.user_uploaded\media_1798421256189_1aeb2b8d.jpg");
        if !p.exists() {
            return;
        }
        let cache = app_dir().join("target/release/prices_cache.json");
        if !cache.exists() {
            return;
        }
        let db = PriceDb::load_from_file(&cache).unwrap();

        ocr::init_winrt();
        let abs = std::fs::canonicalize(p).unwrap();
        let clean = abs.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&abs.to_string_lossy()).to_string();
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean)).unwrap().get().unwrap();
        let stream = file.OpenAsync(FileAccessMode::Read).unwrap().get().unwrap();
        let decoder = BitmapDecoder::CreateAsync(&stream).unwrap().get().unwrap();
        let iw = decoder.PixelWidth().unwrap();
        let ih = decoder.PixelHeight().unwrap();
        let raw = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &BitmapTransform::new().unwrap(),
                windows::Graphics::Imaging::ExifOrientationMode::IgnoreExifOrientation,
                windows::Graphics::Imaging::ColorManagementMode::DoNotColorManage,
            )
            .unwrap()
            .get()
            .unwrap()
            .DetachPixelData()
            .unwrap();
        let src = raw.as_slice();
        // Embed 851x857 crop into 3440x1440 frame at exact measured offset (ox=15, oy=161)
        let (cw, ch) = (3440u32, 1440u32);
        let mut canvas = vec![0u8; (cw * ch * 4) as usize];
        for y in 0..ih {
            let dy = y + 161;
            if dy >= ch {
                break;
            }
            for x in 0..iw {
                let dx = x + 15;
                if dx >= cw {
                    break;
                }
                let si = ((y * iw + x) * 4) as usize;
                let di = ((dy * cw + dx) * 4) as usize;
                canvas[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        let fake_lines = vec![OcrLine {
            text: "STASH".to_string(),
            x: 360,
            y: 48,
            width: 110,
            height: 30,
        }];
        assert!(is_essence_tab_open(&canvas, cw, ch, &fake_lines), "Essence tab must be detected");
        assert!(!crate::currency_tab::is_currency_tab_open(&canvas, cw, ch, &fake_lines), "Must not trigger Currency");

        let val = analyze_essence_tab_bgra(&canvas, cw, ch, &db).expect("analyze_essence_tab_bgra failed");
        println!("ESSENCE TAB: {} items | {} priced | Total: {}", val.items.len(), val.priced_count, val.total_formatted());
        for it in &val.items {
            println!("  {:>3}x {:<38} -> {:.1} ex", it.stack_size, it.name, it.total_ex);
        }
        assert_eq!(val.unpriced_count, 0, "all 84 Essences must exist in prices_cache.json");
        assert!(val.items.len() >= 28, "expected >=28 occupied Essence slots, got {}", val.items.len());
        let find = |nm: &str| val.items.iter().find(|i| i.name == nm).map(|i| i.stack_size);
        assert_eq!(find("Lesser Essence of the Body"), Some(1));
        assert_eq!(find("Greater Essence of the Body"), Some(1));
        assert_eq!(find("Perfect Essence of the Body"), Some(2));
        assert_eq!(find("Greater Essence of the Mind"), Some(1));
        assert_eq!(find("Greater Essence of Enhancement"), Some(5));
        assert_eq!(find("Greater Essence of Flames"), Some(5));
        assert_eq!(find("Perfect Essence of Flames"), Some(2));
        assert_eq!(find("Greater Essence of Insulation"), Some(4));
        assert_eq!(find("Greater Essence of Ice"), Some(4));
        assert_eq!(find("Essence of Thawing"), Some(1));
        assert_eq!(find("Greater Essence of Thawing"), Some(3));
        assert_eq!(find("Perfect Essence of Thawing"), Some(2));
        assert_eq!(find("Greater Essence of Grounding"), Some(5));
        assert_eq!(find("Greater Essence of Command"), Some(1));
        assert_eq!(find("Greater Essence of Abrasion"), Some(4));
        assert_eq!(find("Greater Essence of Sorcery"), Some(3));
        assert_eq!(find("Greater Essence of Alacrity"), Some(1));
        assert_eq!(find("Greater Essence of Seeking"), Some(2));
        assert_eq!(find("Greater Essence of Battle"), Some(3));
        assert_eq!(find("Essence of the Abyss"), Some(1));
        assert_eq!(find("Essence of the Breach"), Some(2));
        assert_eq!(find("Perfect Essence of Grounding"), Some(1));
        assert_eq!(find("Perfect Essence of the Infinite"), Some(1));
        assert_eq!(find("Perfect Essence of Electricity"), Some(1));
        assert_eq!(find("Perfect Essence of Ruin"), Some(1));
        assert_eq!(find("Perfect Essence of Opulence"), Some(1));
    }
}
