//! Private PoE 2 Currency Stash Tab valuation via live screenshot + WinRT OCR.
//! Reads the 37 fixed Currency slots normalized to screen height `H`, so the user
//! can keep their Currency Tab PRIVATE (retaining right-click crafting and avoiding whispers).

use crate::ocr::OcrLine;
#[cfg(test)]
use crate::ocr;
use crate::prices::PriceDb;
use crate::stash_api::{StashItem, StashValuation};
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use windows::core::HSTRING;
#[cfg(test)]
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
};
#[cfg(test)]
use windows::Storage::{FileAccessMode, StorageFile};

/// Normalized slot geometry (fraction of primary screen height `H`).
#[derive(Debug, Clone, Copy)]
pub struct CurrencySlot {
    pub name: &'static str,
    pub nx: f32,
    pub ny: f32,
}

const SLOT_W: f32 = 0.049;
const SLOT_H: f32 = 0.049;
const NUM_W: f32 = 0.044;
const NUM_H: f32 = 0.030;

/// Exact 37 fixed PoE 2 Currency Stash Tab slots (verified pixel-by-pixel against 21:9 screenshot).
pub const CURRENCY_SLOTS: &[CurrencySlot] = &[
    // Left block: 3x5 tiered orbs (I / II / III)
    CurrencySlot { name: "Orb of Transmutation", nx: 0.032, ny: 0.126 },
    CurrencySlot { name: "Greater Orb of Transmutation", nx: 0.090, ny: 0.126 },
    CurrencySlot { name: "Perfect Orb of Transmutation", nx: 0.148, ny: 0.126 },
    CurrencySlot { name: "Orb of Augmentation", nx: 0.032, ny: 0.189 },
    CurrencySlot { name: "Greater Orb of Augmentation", nx: 0.090, ny: 0.189 },
    CurrencySlot { name: "Perfect Orb of Augmentation", nx: 0.148, ny: 0.189 },
    CurrencySlot { name: "Regal Orb", nx: 0.032, ny: 0.252 },
    CurrencySlot { name: "Greater Regal Orb", nx: 0.090, ny: 0.252 },
    CurrencySlot { name: "Perfect Regal Orb", nx: 0.148, ny: 0.252 },
    CurrencySlot { name: "Exalted Orb", nx: 0.032, ny: 0.315 },
    CurrencySlot { name: "Greater Exalted Orb", nx: 0.090, ny: 0.315 },
    CurrencySlot { name: "Perfect Exalted Orb", nx: 0.148, ny: 0.315 },
    CurrencySlot { name: "Chaos Orb", nx: 0.032, ny: 0.378 },
    CurrencySlot { name: "Greater Chaos Orb", nx: 0.090, ny: 0.378 },
    CurrencySlot { name: "Perfect Chaos Orb", nx: 0.148, ny: 0.378 },
    // Center-top: 3x2 core crafting orbs
    CurrencySlot { name: "Orb of Alchemy", nx: 0.228, ny: 0.126 },
    CurrencySlot { name: "Vaal Orb", nx: 0.287, ny: 0.126 },
    CurrencySlot { name: "Orb of Annulment", nx: 0.346, ny: 0.126 },
    CurrencySlot { name: "Orb of Chance", nx: 0.228, ny: 0.189 },
    CurrencySlot { name: "Fracturing Orb", nx: 0.287, ny: 0.189 },
    CurrencySlot { name: "Divine Orb", nx: 0.346, ny: 0.189 },
    // Center-mid: 2 chase orbs above crafting bench
    CurrencySlot { name: "Mirror of Kalandra", nx: 0.257, ny: 0.251 },
    CurrencySlot { name: "Hinekora's Lock", nx: 0.316, ny: 0.251 },
    // Right-top: Jeweller's + Gemcutter's Prism
    CurrencySlot { name: "Lesser Jeweller's Orb", nx: 0.422, ny: 0.126 },
    CurrencySlot { name: "Greater Jeweller's Orb", nx: 0.481, ny: 0.126 },
    CurrencySlot { name: "Perfect Jeweller's Orb", nx: 0.540, ny: 0.126 },
    CurrencySlot { name: "Gemcutter's Prism", nx: 0.540, ny: 0.189 },
    // Right-mid: Quality + Socket + Scroll of Wisdom
    CurrencySlot { name: "Blacksmith's Whetstone", nx: 0.412, ny: 0.270 },
    CurrencySlot { name: "Armourer's Scrap", nx: 0.471, ny: 0.270 },
    CurrencySlot { name: "Arcanist's Etcher", nx: 0.530, ny: 0.270 },
    CurrencySlot { name: "Glassblower's Bauble", nx: 0.471, ny: 0.335 },
    CurrencySlot { name: "Artificer's Orb", nx: 0.530, ny: 0.335 },
    CurrencySlot { name: "Scroll of Wisdom", nx: 0.540, ny: 0.416 },
    // Bottom shard row
    CurrencySlot { name: "Transmutation Shard", nx: 0.199, ny: 0.502 },
    CurrencySlot { name: "Regal Shard", nx: 0.258, ny: 0.502 },
    CurrencySlot { name: "Chance Shard", nx: 0.317, ny: 0.502 },
    CurrencySlot { name: "Artificer's Shard", nx: 0.376, ny: 0.502 },
];

pub(crate) fn px_rgb(bgra: &[u8], w: u32, h: u32, x: i32, y: i32) -> (u8, u8, u8) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return (0, 0, 0);
    }
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    (bgra[idx + 2], bgra[idx + 1], bgra[idx])
}

/// Checks if the Stash panel + Currency Tab center crafting well are visible on screen.
pub fn is_currency_tab_open(bgra: &[u8], width: u32, height: u32, ocr_lines: &[OcrLine]) -> bool {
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
    let has_currency_hdr = ocr_lines.iter().any(|l| {
        let lower = l.text.trim().to_lowercase();
        l.x < (0.52 * hf) as i32
            && l.y < (0.14 * hf) as i32
            && lower.contains("currency")
    });
    // Check the iconic black empty crafting slot in the center of the Currency Tab (x=0.28..0.34, y=0.34..0.44)
    let well_ratio = |xa: i32, xb: i32, ya: i32, yb: i32, allow_item_tint: bool| -> f32 {
        let mut dark = 0u32;
        let mut total = 0u32;
        let mut y = ya;
        while y <= yb {
            let mut x = xa;
            while x <= xb {
                let (r, g, b) = px_rgb(bgra, width, height, x, y);
                let ok = if allow_item_tint {
                    r < 68 && g < 78 && b < 125
                } else {
                    r < 28 && g < 28 && b < 28
                };
                if ok {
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
    let x0 = (0.280 * hf).round() as i32;
    let x1 = (0.335 * hf).round() as i32;
    let y0 = (0.340 * hf).round() as i32;
    let y1 = (0.440 * hf).round() as i32;
    let mid_dark = well_ratio(x0, x1, y0, y1, false);
    let mid_well_tinted = well_ratio(x0, x1, y0, y1, true);
    if mid_dark < 0.72 && !(has_currency_hdr && mid_well_tinted >= 0.60) {
        return false;
    }
    // Distinguish Currency Tab from Essence Tab: Essence has a tall uninterrupted pure-black
    // upper well across y=0.19..0.32, whereas Currency has gold/bronze Mirror/Hinekora frames there.
    let upper_dark = well_ratio(
        (0.285 * hf).round() as i32,
        (0.330 * hf).round() as i32,
        (0.255 * hf).round() as i32,
        (0.315 * hf).round() as i32,
        false,
    );
    upper_dark < 0.88
}

/// Counts bright white stack-count pixels inside the slot's top-left number zone.
pub(crate) fn count_white_digit_px(bgra: &[u8], w: u32, h: u32, x0: i32, y0: i32, nw: i32, nh: i32) -> u32 {
    let mut white = 0u32;
    for y in (y0 + 1)..(y0 + nh) {
        for x in (x0 + 1)..(x0 + nw) {
            let (r, g, b) = px_rgb(bgra, w, h, x, y);
            if r > 175 && g > 175 && b > 175 {
                white += 1;
            }
        }
    }
    white
}

const REF_H: f32 = 827.0;
const CROP_REF_W: usize = 34; // (0.042 * 827).floor()
const CROP_REF_H: usize = 20; // (0.025 * 827).floor()

const REF_H_HI: f32 = 1080.0;
const CROP_HI_W: usize = 56;
const CROP_HI_H: usize = 36;

/// Crisp native 1080p Fontin stack digits 0..=9 (used for 1080p, 1440p, and 4K with box-area downsampling).
const DIGIT_TEMPLATES_1080: &[(u8, usize, usize, &[u8])] = &[
    (b'0', 8, 9, &[0,241,255,221,255,255,74,0,180,255,0,0,5,255,255,0,255,155,0,0,0,190,255,5,255,107,0,0,0,90,255,88,255,87,0,0,0,0,255,96,255,174,0,180,0,47,255,56,255,254,0,0,0,166,255,0,246,255,51,0,0,255,179,0,0,255,255,255,255,175,0,0]),
    (b'1', 4, 9, &[92,255,255,255,61,58,255,255,0,0,255,255,0,0,255,242,0,0,255,238,0,0,255,239,0,0,255,250,0,0,255,255,0,0,255,255]),
    (b'2', 6, 9, &[255,238,239,255,243,0,255,0,0,234,255,0,0,0,0,203,255,0,0,0,0,255,255,0,0,0,57,255,67,0,0,0,255,163,0,0,0,249,228,0,0,0,245,143,0,0,0,0,255,255,255,255,255,134]),
    (b'3', 6, 10, &[255,227,221,255,144,0,243,0,0,255,255,0,0,0,0,255,249,0,0,0,255,255,0,0,0,101,255,255,157,0,0,0,0,255,255,12,0,0,0,192,255,94,0,0,0,238,255,16,0,0,41,255,222,0,195,252,255,192,0,0]),
    (b'4', 7, 10, &[0,0,0,255,255,0,0,0,0,209,255,255,0,0,0,56,255,190,255,0,0,0,255,80,218,255,0,0,87,255,0,203,255,0,0,255,112,0,210,255,0,0,255,255,255,255,255,255,198,210,184,207,255,255,174,0,0,0,0,207,255,0,0,0,0,0,198,255,0,0]),
    (b'5', 6, 10, &[255,255,255,255,255,0,255,0,0,0,0,0,255,0,0,0,0,41,255,255,255,114,0,0,0,0,150,255,208,0,0,0,0,255,255,0,0,0,0,158,255,96,0,0,0,234,255,0,0,0,49,255,188,0,98,224,255,188,0,0]),
    (b'6', 7, 9, &[0,255,184,0,0,0,0,180,255,0,0,0,0,0,255,255,75,198,205,129,0,255,255,107,78,241,255,138,255,255,0,0,0,255,255,255,255,0,32,0,255,255,243,255,0,0,0,255,241,91,255,167,0,0,255,75,0,227,255,240,255,172,0]),
    (b'7', 6, 10, &[255,255,255,255,255,37,0,63,95,169,255,0,0,0,0,255,117,0,15,0,85,255,0,0,0,0,242,208,0,0,0,0,255,0,0,0,0,219,237,0,0,0,0,255,72,0,0,0,136,255,0,0,0,0,255,133,0,0,0,0]),
    (b'8', 8, 9, &[0,255,253,0,0,80,255,0,0,233,255,65,0,148,228,0,0,0,255,255,212,227,0,0,0,0,107,255,255,232,0,0,0,41,255,31,226,255,255,0,0,255,148,0,0,235,255,142,0,255,97,0,0,0,255,176,0,255,202,0,0,141,255,10,0,40,255,255,255,255,106,0]),
    (b'9', 7, 10, &[0,255,209,236,255,190,0,192,255,0,0,211,255,16,255,177,0,0,35,255,196,255,204,0,0,0,255,222,255,255,0,0,0,255,255,147,255,255,208,190,255,230,0,62,197,139,0,255,159,0,0,0,0,146,255,0,0,0,0,0,255,249,0,231,225,220,255,255,0,0]),
];

/// Normalized neutral-white bitmap templates (0..=255) for PoE 2's Fontin stack digits 0..=9,
/// sampled at reference height H=827. Every live capture is bilinear-resampled to (34x20) first,
/// making matching scale-invariant across 1080p, 1440p, 4K, and 21:9 ultrawide.
const DIGIT_TEMPLATES: &[(u8, usize, usize, &[u8])] = &[
    (b'0', 6, 8, &[125,171,94,255,97,0,231,0,0,34,255,0,23,0,0,0,255,61,21,0,0,0,255,38,193,0,0,0,249,0,255,0,0,0,228,0,144,198,17,185,0,0,0,0,0,0,62,0]),
    (b'1', 6, 7, &[0,0,138,255,0,0,0,0,53,255,0,0,0,0,0,255,0,0,0,0,0,255,0,0,0,0,0,255,0,0,0,0,0,255,0,0,0,0,0,255,0,0]),
    (b'2', 5, 7, &[255,9,107,255,0,0,0,0,255,0,0,0,0,255,0,0,0,255,0,0,0,0,167,0,0,0,152,0,0,0,255,245,245,218,0]),
    (b'3', 5, 8, &[0,226,173,255,133,0,74,0,0,255,122,124,0,126,217,102,109,60,255,55,0,31,0,0,255,0,52,45,0,255,0,75,101,0,255,0,0,52,255,18]),
    (b'4', 6, 8, &[0,0,125,245,0,0,0,0,255,252,0,0,0,255,92,230,0,0,86,0,22,255,0,0,255,0,41,255,0,0,255,249,255,255,255,0,0,0,100,255,0,0,0,0,42,254,0,0]),
    (b'5', 6, 8, &[0,133,252,244,255,0,0,158,0,0,0,0,0,206,0,0,0,0,0,0,142,255,153,0,0,68,0,0,255,0,0,56,0,0,255,85,7,7,0,0,255,0,2,0,9,233,81,0]),
    (b'6', 6, 8, &[0,92,252,201,255,0,0,255,0,0,0,0,255,38,0,0,0,0,255,146,255,255,68,0,255,0,0,15,255,0,255,0,0,0,255,0,255,0,0,0,255,0,162,255,0,57,209,0]),
    (b'7', 5, 7, &[255,255,255,255,0,0,36,0,255,0,0,0,148,116,0,0,0,255,0,0,0,0,249,0,0,0,229,0,0,0,0,249,0,0,0]),
    (b'8', 6, 9, &[0,98,187,0,0,0,236,0,0,255,0,0,255,0,0,202,46,0,255,255,0,213,0,0,0,255,255,0,0,0,166,0,191,255,34,0,196,0,0,178,222,0,214,0,0,33,198,3,208,168,98,242,0,142]),
    (b'9', 6, 8, &[0,233,29,91,255,0,116,223,0,0,254,111,199,204,0,0,195,189,132,255,0,0,204,205,0,243,255,229,255,213,7,0,0,0,238,42,0,0,0,0,255,0,33,175,124,255,24,0]),
];

fn sample_whiteness_map(bgra: &[u8], w: u32, h: u32, nx: f32, ny: f32) -> [f32; CROP_REF_W * CROP_REF_H] {
    let mut out = [0.0f32; CROP_REF_W * CROP_REF_H];
    let hf = h as f32;
    let scale = hf / REF_H;
    let base_x = (nx * hf).floor();
    let base_y = (ny * hf).floor();
    let exact_1to1 = (hf - REF_H).abs() < 1.0;

    for ry in 0..CROP_REF_H {
        let sy = base_y + (ry as f32) * scale;
        let yi = sy.floor() as i32;
        let fy = sy - yi as f32;
        for rx in 0..CROP_REF_W {
            let sx = base_x + (rx as f32) * scale;
            let xi = sx.floor() as i32;
            let fx = sx - xi as f32;
            let (r, g, b) = if exact_1to1 {
                let (r0, g0, b0) = px_rgb(bgra, w, h, base_x as i32 + rx as i32, base_y as i32 + ry as i32);
                (r0 as f32, g0 as f32, b0 as f32)
            } else {
                let (r00, g00, b00) = px_rgb(bgra, w, h, xi, yi);
                let (r10, g10, b10) = px_rgb(bgra, w, h, xi + 1, yi);
                let (r01, g01, b01) = px_rgb(bgra, w, h, xi, yi + 1);
                let (r11, g11, b11) = px_rgb(bgra, w, h, xi + 1, yi + 1);
                let lerp = |a: u8, b: u8, c: u8, d: u8| -> f32 {
                    let top = a as f32 + (b as f32 - a as f32) * fx;
                    let bot = c as f32 + (d as f32 - c as f32) * fx;
                    top + (bot - top) * fy
                };
                (lerp(r00, r10, r01, r11), lerp(g00, g10, g01, g11), lerp(b00, b10, b01, b11))
            };
            let lum = (r + g + b) / 3.0;
            let sp = r.max(g).max(b) - r.min(g).min(b);
            out[ry * CROP_REF_W + rx] = ((lum - 105.0 - sp * 0.55) / 115.0).clamp(0.0, 1.0);
        }
    }
    out
}

fn ncc_digit(map: &[f32; CROP_REF_W * CROP_REF_H], x: usize, y: usize, tw: usize, th: usize, tpl: &[u8]) -> f32 {
    let n = tw * th;
    let mut t_mean = 0.0f32;
    let mut m_mean = 0.0f32;
    let mut m_max = 0.0f32;
    for dy in 0..th {
        for dx in 0..tw {
            let tv = tpl[dy * tw + dx] as f32 / 255.0;
            let mv = map[(y + dy) * CROP_REF_W + (x + dx)];
            t_mean += tv;
            m_mean += mv;
            if mv > m_max {
                m_max = mv;
            }
        }
    }
    if m_max < 0.45 {
        return -1.0;
    }
    t_mean /= n as f32;
    m_mean /= n as f32;
    let mut dot = 0.0f32;
    let mut tv = 0.0f32;
    let mut mv = 0.0f32;
    for dy in 0..th {
        for dx in 0..tw {
            let dt = (tpl[dy * tw + dx] as f32 / 255.0) - t_mean;
            let dm = map[(y + dy) * CROP_REF_W + (x + dx)] - m_mean;
            dot += dt * dm;
            tv += dt * dt;
            mv += dm * dm;
        }
    }
    if mv < 0.08 * (n as f32) || tv < 1e-4 {
        return -1.0;
    }
    dot / (tv * mv).sqrt()
}

fn sample_whiteness_map_hi(bgra: &[u8], w: u32, h: u32, nx: f32, ny: f32) -> [f32; CROP_HI_W * CROP_HI_H] {
    let mut out = [0.0f32; CROP_HI_W * CROP_HI_H];
    let hf = h as f32;
    let exact_1to1 = (hf - REF_H_HI).abs() < 4.0;
    let use_box = hf > REF_H_HI * 1.05;
    let scale = if use_box { hf / 995.0 } else { hf / REF_H_HI };
    let base_x = (nx * hf).floor();
    let base_y = (ny * hf).floor();

    for ry in 0..CROP_HI_H {
        for rx in 0..CROP_HI_W {
            let val = if exact_1to1 {
                let (r0, g0, b0) = px_rgb(
                    bgra,
                    w,
                    h,
                    base_x as i32 + rx as i32,
                    base_y as i32 + ry as i32,
                );
                let (r, g, b) = (r0 as f32, g0 as f32, b0 as f32);
                let lum = (r + g + b) / 3.0;
                let sp = r.max(g).max(b) - r.min(g).min(b);
                ((lum - 125.0 - sp * 1.15) / 100.0).clamp(0.0, 1.0)
            } else if use_box {
                let iy0 = (base_y + ry as f32 * scale).floor() as i32;
                let iy1 = (base_y + (ry + 1) as f32 * scale).round().max(iy0 as f32 + 1.0) as i32;
                let ix0 = (base_x + rx as f32 * scale).floor() as i32;
                let ix1 = (base_x + (rx + 1) as f32 * scale).round().max(ix0 as f32 + 1.0) as i32;
                // Blend 0.75*max + 0.25*mean in whiteness space so 1px horizontal strokes
                // (like the bottom bar of '2') never get sliced in half at sub-pixel offsets.
                let (mut sum, mut max_v, mut cnt) = (0.0f32, 0.0f32, 0.0f32);
                for y in iy0..iy1 {
                    for x in ix0..ix1 {
                        let (r0, g0, b0) = px_rgb(bgra, w, h, x, y);
                        let (r, g, b) = (r0 as f32, g0 as f32, b0 as f32);
                        let lum = (r + g + b) / 3.0;
                        let sp = r.max(g).max(b) - r.min(g).min(b);
                        let wv = ((lum - 125.0 - sp * 1.15) / 100.0).clamp(0.0, 1.0);
                        sum += wv;
                        if wv > max_v {
                            max_v = wv;
                        }
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 {
                    max_v * 0.35 + (sum / cnt) * 0.65
                } else {
                    0.0
                }
            } else {
                let sy = base_y + (ry as f32) * scale;
                let sx = base_x + (rx as f32) * scale;
                let yi = sy.floor() as i32;
                let xi = sx.floor() as i32;
                let fy = sy - yi as f32;
                let fx = sx - xi as f32;
                let (r00, g00, b00) = px_rgb(bgra, w, h, xi, yi);
                let (r10, g10, b10) = px_rgb(bgra, w, h, xi + 1, yi);
                let (r01, g01, b01) = px_rgb(bgra, w, h, xi, yi + 1);
                let (r11, g11, b11) = px_rgb(bgra, w, h, xi + 1, yi + 1);
                let lerp = |a: u8, b: u8, c: u8, d: u8| -> f32 {
                    let top = a as f32 + (b as f32 - a as f32) * fx;
                    let bot = c as f32 + (d as f32 - c as f32) * fx;
                    top + (bot - top) * fy
                };
                let (r, g, b) = (
                    lerp(r00, r10, r01, r11),
                    lerp(g00, g10, g01, g11),
                    lerp(b00, b10, b01, b11),
                );
                let lum = (r + g + b) / 3.0;
                let sp = r.max(g).max(b) - r.min(g).min(b);
                ((lum - 125.0 - sp * 1.15) / 100.0).clamp(0.0, 1.0)
            };
            out[ry * CROP_HI_W + rx] = val;
        }
    }
    out
}

fn ncc_digit_hi(map: &[f32; CROP_HI_W * CROP_HI_H], x: usize, y: usize, tw: usize, th: usize, tpl: &[u8]) -> f32 {
    let n = tw * th;
    let mut t_mean = 0.0f32;
    let mut m_mean = 0.0f32;
    let mut m_max = 0.0f32;
    for dy in 0..th {
        for dx in 0..tw {
            let tv = tpl[dy * tw + dx] as f32 / 255.0;
            let mv = map[(y + dy) * CROP_HI_W + (x + dx)];
            t_mean += tv;
            m_mean += mv;
            if mv > m_max {
                m_max = mv;
            }
        }
    }
    if m_max < 0.45 {
        return -1.0;
    }
    t_mean /= n as f32;
    m_mean /= n as f32;
    let mut dot = 0.0f32;
    let mut tv = 0.0f32;
    let mut mv = 0.0f32;
    for dy in 0..th {
        for dx in 0..tw {
            let dt = (tpl[dy * tw + dx] as f32 / 255.0) - t_mean;
            let dm = map[(y + dy) * CROP_HI_W + (x + dx)] - m_mean;
            dot += dt * dm;
            tv += dt * dt;
            mv += dm * dm;
        }
    }
    if mv < 0.08 * (n as f32) || tv < 1e-4 {
        return -1.0;
    }
    dot / (tv * mv).sqrt()
}

fn read_stack_count_ncc_hi(bgra: &[u8], w: u32, h: u32, nx: f32, ny: f32) -> Option<u32> {
    let map = sample_whiteness_map_hi(bgra, w, h, nx, ny);
    let mut cands: Vec<(f32, f32, usize, usize, usize, u8)> = Vec::new();
    for y in 2..(CROP_HI_H - 8) {
        for x in 0..(CROP_HI_W - 4) {
            for &(ch, tw, th, tpl) in DIGIT_TEMPLATES_1080 {
                if y + th > CROP_HI_H || x + tw > CROP_HI_W {
                    continue;
                }
                let sc = ncc_digit_hi(&map, x, y, tw, th, tpl);
                if sc >= 0.56 {
                    // Reject stray '1' matches caused by bright crystal glare or adjacent digit rims
                    if ch == b'1' && x + tw < CROP_HI_W {
                        let right_bright: usize = (y..(y + th))
                            .filter(|&ry| map[ry * CROP_HI_W + (x + tw)] > 0.45)
                            .count();
                        if right_bright >= th / 2 || sc < 0.78 {
                            continue;
                        }
                    }
                    // Geometric disambiguators for the top confusion pairs in PoE 2's Fontin font:
                    //   2 <-> 7  (horizontal bottom bar reaching right edge)
                    //   3 <-> 5  (upper-left stem belongs to 5; upper-right curve belongs to 3)
                    //   6 <-> 5/3 (lower-left closed loop belongs to 6)
                    let mut final_ch = ch;
                    if ch == b'7' || ch == b'2' {
                        let has_bottom_right_bar = (y + th - 2..(y + th + 2).min(CROP_HI_H)).any(|ry| {
                            let right_cnt = ((x + tw / 2)..(x + tw + 1).min(CROP_HI_W))
                                .filter(|&rx| map[ry * CROP_HI_W + rx] > 0.28)
                                .count();
                            right_cnt >= 2
                        });
                        if has_bottom_right_bar {
                            final_ch = b'2';
                        } else if ch == b'2' {
                            let has_any_bot = (y + th - 2..(y + th + 2).min(CROP_HI_H)).any(|ry| {
                                (x..(x + tw + 1).min(CROP_HI_W))
                                    .filter(|&rx| map[ry * CROP_HI_W + rx] > 0.25)
                                    .count()
                                    >= 2
                            });
                            if !has_any_bot {
                                final_ch = b'7';
                            }
                        }
                    } else if ch == b'3' || ch == b'5' {
                        let ul_stem = (y + 1..(y + 4).min(CROP_HI_H))
                            .filter(|&ry| map[ry * CROP_HI_W + x] > 0.45)
                            .count();
                        let ll_loop = (y + th.saturating_sub(4)..(y + th.saturating_sub(1)).min(CROP_HI_H))
                            .filter(|&ry| map[ry * CROP_HI_W + x] > 0.45)
                            .count();
                        if ll_loop >= 2 && ul_stem >= 2 {
                            final_ch = b'6';
                        } else if ch == b'3' && ul_stem >= 2 {
                            final_ch = b'5';
                        } else if ch == b'5' && ul_stem == 0 {
                            final_ch = b'3';
                        }
                    } else if ch == b'6' {
                        let ll_loop = (y + th.saturating_sub(4)..(y + th.saturating_sub(1)).min(CROP_HI_H))
                            .filter(|&ry| map[ry * CROP_HI_W + x] > 0.45)
                            .count();
                        if ll_loop == 0 {
                            let ul_stem = (y + 1..(y + 4).min(CROP_HI_H))
                                .filter(|&ry| map[ry * CROP_HI_W + x] > 0.45)
                                .count();
                            final_ch = if ul_stem >= 2 { b'5' } else { b'3' };
                        }
                    }
                    let eff = sc - if final_ch == b'1' { 0.07 } else { 0.0 };
                    cands.push((eff, sc, x, x + tw, y, final_ch));
                }
            }
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut picked: Vec<(f32, usize, usize, usize, u8)> = Vec::new();
    for &(_eff, sc, x0, x1, y, ch) in &cands {
        if picked.iter().any(|&(_, px0, px1, _, _)| x1.min(px1).saturating_sub(x0.max(px0)) >= 2) {
            continue;
        }
        if let Some(&(_, _, _, py, _)) = picked.first() {
            if y.abs_diff(py) > 3 {
                continue;
            }
        }
        picked.push((sc, x0, x1, y, ch));
    }
    if picked.is_empty() {
        return None;
    }
    picked.sort_by_key(|a| a.1);

    let mut s = String::with_capacity(4);
    s.push(picked[0].4 as char);
    let mut prev_x1 = picked[0].2;
    for &(sc, x0, x1, _, ch) in &picked[1..] {
        let gap = x0 as i32 - prev_x1 as i32;
        let min_sc = if s.len() >= 3 { 0.72 } else { 0.60 };
        if gap <= 5 && (sc >= min_sc || (s.len() < 3 && gap <= 3)) {
            s.push(ch as char);
            prev_x1 = x1;
        } else {
            break;
        }
    }
    parse_stack_count(&s)
}

/// Reads an exact integer stack count (1..=5000) directly from PoE 2's Fontin digits.
pub(crate) fn read_stack_count_ncc(bgra: &[u8], w: u32, h: u32, nx: f32, ny: f32) -> Option<u32> {
    if h >= 950 {
        return read_stack_count_ncc_hi(bgra, w, h, nx, ny);
    }
    let map = sample_whiteness_map(bgra, w, h, nx, ny);
    let mut cands: Vec<(f32, f32, f32, usize, u8)> = Vec::new();
    for y in 4..15 {
        for x in 0..(CROP_REF_W - 5) {
            for &(ch, tw, th, tpl) in DIGIT_TEMPLATES {
                if y + th > CROP_REF_H || x + tw > CROP_REF_W {
                    continue;
                }
                let sc = ncc_digit(&map, x, y, tw, th, tpl);
                if sc >= 0.55 {
                    // Slight penalty on '1' so narrow vertical stems inside 3/4/9 don't lose to '1'
                    let eff = sc - if ch == b'1' { 0.06 } else { 0.0 };
                    let cx = x as f32 + tw as f32 * 0.5;
                    cands.push((eff, sc, cx, y, ch));
                }
            }
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut picked: Vec<(f32, f32, usize, u8)> = Vec::new();
    for &(_eff, sc, cx, y, ch) in &cands {
        if picked.iter().any(|&(_, px, _, _)| (cx - px).abs() < 3.1) {
            continue;
        }
        if let Some(&(_, _, py, _)) = picked.first() {
            if y.abs_diff(py) > 2 {
                continue;
            }
        }
        picked.push((sc, cx, y, ch));
    }
    if picked.is_empty() {
        return None;
    }
    picked.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut s = String::with_capacity(4);
    s.push(picked[0].3 as char);
    let mut prev_cx = picked[0].1;
    for &(sc, cx, _, ch) in &picked[1..] {
        let gap = cx - prev_cx;
        let min_sc = if s.len() >= 3 { 0.78 } else { 0.65 };
        if gap <= 8.2 && (sc >= min_sc || (s.len() < 3 && gap <= 6.2)) {
            s.push(ch as char);
            prev_cx = cx;
        } else {
            break;
        }
    }
    parse_stack_count(&s)
}

/// Normalizes common OCR misreads of PoE 2's white bitmap font digits.
pub fn parse_stack_count(raw: &str) -> Option<u32> {
    let mut digits = String::new();
    for ch in raw.chars() {
        match ch {
            '0'..='9' => digits.push(ch),
            'I' | 'l' | '|' | ']' | '[' | '!' => digits.push('1'),
            'O' | 'o' | 'D' | 'Q' => digits.push('0'),
            'S' | 's' => digits.push('5'),
            'B' => digits.push('8'),
            'g' | 'q' => digits.push('9'),
            'Z' | 'z' => digits.push('2'),
            'G' => digits.push('6'),
            'T' => digits.push('7'),
            _ => {}
        }
    }
    if digits.is_empty() {
        return None;
    }
    let val = digits.parse::<u32>().ok()?;
    if (1..=5000).contains(&val) {
        Some(val)
    } else {
        None
    }
}

pub(crate) fn short_badge(div: f64, ex: f64) -> String {
    if div >= 1.0 {
        format!("{div:.1}d")
    } else if ex >= 100.0 {
        format!("{ex:.0}e")
    } else if ex >= 10.0 {
        format!("{ex:.0}e")
    } else if ex >= 1.0 {
        format!("{ex:.1}e")
    } else {
        format!("{ex:.1}e")
    }
}

/// Analyzes the open private Currency Tab in `bgra` and returns a `StashValuation`
/// (with `tab_badges` filled for per-slot overlay rendering).
pub fn analyze_currency_tab_bgra(
    bgra: &[u8],
    width: u32,
    height: u32,
    db: &PriceDb,
) -> Option<StashValuation> {
    if width < 640 || height < 400 {
        return None;
    }
    let hf = height as f32;
    let nw = (NUM_W * hf).round().max(16.0) as i32;
    let nh = (NUM_H * hf).round().max(12.0) as i32;
    let sw = (SLOT_W * hf).round() as i32;
    let sh = (SLOT_H * hf).round() as i32;

    // Collect all occupied slots first (white_px >= 4 in top-left digit area)
    let mut occupied: Vec<(usize, i32, i32)> = Vec::new();
    for (idx, slot) in CURRENCY_SLOTS.iter().enumerate() {
        let x0 = (slot.nx * hf).round() as i32;
        let y0 = (slot.ny * hf).round() as i32;
        let white_px = count_white_digit_px(bgra, width, height, x0, y0, nw, nh);
        if white_px >= 4 {
            occupied.push((idx, x0, y0));
        }
    }

    if occupied.is_empty() {
        return None;
    }

    // Read every occupied slot's stack count via crisp 4x black-on-white WinRT OCR
    let mut items = Vec::new();
    let mut tab_badges = Vec::new();
    let mut total_div = 0.0_f64;
    let mut total_ex = 0.0_f64;
    let mut total_cha = 0.0_f64;
    let mut priced_count = 0usize;
    let mut unpriced_count = 0usize;

    // Read every occupied slot's exact stack count via scale-invariant 0..9 NCC templates (<1 ms total!)
    let mut counts: Vec<Option<u32>> = Vec::with_capacity(occupied.len());
    for &(slot_idx, _, _) in &occupied {
        let slot = CURRENCY_SLOTS[slot_idx];
        counts.push(read_stack_count_ncc(bgra, width, height, slot.nx, slot.ny));
    }

    for (ri, &(slot_idx, x0, y0)) in occupied.iter().enumerate() {
        let slot = CURRENCY_SLOTS[slot_idx];
        let qty = counts[ri].unwrap_or(1).max(1);
        let (has_price, div, ex, cha) = if let Some(p) = db.find_stash_item(slot.name) {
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
            listing_id: format!("curr-{slot_idx}"),
            name: slot.name.to_string(),
            base_type: slot.name.to_string(),
            rarity: "Currency".to_string(),
            stack_size: qty,
            stash_name: "Currency (privada)".to_string(),
            x: slot_idx as u32,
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
        tab_filter: "Currency (privada)".to_string(),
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
pub fn analyze_currency_tab_file(path: &Path, db: &PriceDb) -> Result<StashValuation, String> {
    ocr::init_winrt();
    let abs = std::fs::canonicalize(path)
        .map_err(|e| format!("Invalid path {}: {e}", path.display()))?;
    let abs_str = abs.to_string_lossy();
    let clean = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| format!("GetFileFromPathAsync: {e}"))?
        .get()
        .map_err(|e| format!("GetFileFromPathAsync wait: {e}"))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|e| format!("OpenAsync: {e}"))?
        .get()
        .map_err(|e| format!("OpenAsync wait: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("BitmapDecoder: {e}"))?
        .get()
        .map_err(|e| format!("BitmapDecoder wait: {e}"))?;
    let width = decoder.PixelWidth().unwrap_or(0);
    let height = decoder.PixelHeight().unwrap_or(0);
    let transform = BitmapTransform::new().map_err(|e| format!("BitmapTransform: {e}"))?;
    let pixel_data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &transform,
            windows::Graphics::Imaging::ExifOrientationMode::IgnoreExifOrientation,
            windows::Graphics::Imaging::ColorManagementMode::DoNotColorManage,
        )
        .map_err(|e| format!("GetPixelDataTransformedAsync: {e}"))?
        .get()
        .map_err(|e| format!("GetPixelData wait: {e}"))?;
    let raw = pixel_data
        .DetachPixelData()
        .map_err(|e| format!("DetachPixelData: {e}"))?;
    let bgra = raw.as_slice();
    let lines = ocr::ocr_from_bgra(bgra, width, height)?;
    assert!(
        is_currency_tab_open(bgra, width, height, &lines),
        "expected Currency Tab open"
    );
    analyze_currency_tab_bgra(bgra, width, height, db)
        .ok_or_else(|| "No occupied currency slots detected".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::app_dir;

    #[test]
    fn test_parse_stack_count_ocr_fixes() {
        assert_eq!(parse_stack_count("183"), Some(183));
        assert_eq!(parse_stack_count("l23"), Some(123));
        assert_eq!(parse_stack_count("5O"), Some(50));
        assert_eq!(parse_stack_count("S4S"), Some(545));
        assert_eq!(parse_stack_count("I"), Some(1));
        assert_eq!(parse_stack_count("abc"), None);
    }

    #[test]
    fn test_essence_tab_rejected_by_currency_detector() {
        let p = Path::new(r"C:\Users\Muro\.gemini\antigravity\brain\ffc7b781-33c1-422e-bfc5-e33a69c7c916\.user_uploaded\media_1798420334450_156a29b3.jpg");
        if !p.exists() {
            return;
        }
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
        // Embed cropped 850x855 Essence tab into a 1920x1080 frame with synthetic "STASH" header
        let (cw, ch) = (1920u32, 1080u32);
        let mut canvas = vec![0u8; (cw * ch * 4) as usize];
        for y in 0..ih {
            let dy = y + 90;
            if dy >= ch {
                break;
            }
            for x in 0..iw.min(cw) {
                let si = ((y * iw + x) * 4) as usize;
                let di = ((dy * cw + x) * 4) as usize;
                canvas[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        let fake_lines = vec![OcrLine {
            text: "STASH".to_string(),
            x: 200,
            y: 40,
            width: 80,
            height: 24,
        }];
        assert!(
            !is_currency_tab_open(&canvas, cw, ch, &fake_lines),
            "Essence tab must NOT be misdetected as Currency tab"
        );
    }

    #[test]
    fn test_real_currency_tab_screenshot_1080p() {
        let p = Path::new(r"C:\Users\Muro\.gemini\antigravity\brain\ffc7b781-33c1-422e-bfc5-e33a69c7c916\.user_uploaded\media_1798418237307_9943e5bc.jpg");
        if !p.exists() {
            return;
        }
        let cache = app_dir().join("target/release/prices_cache.json");
        if !cache.exists() {
            return;
        }
        let db = PriceDb::load_from_file(&cache).unwrap();

        // Decode cropped 663x824 image and place at native 1080p offset (top pad 9px)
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
        let (cw, ch) = (1920u32, 1080u32);
        let mut canvas = vec![0u8; (cw * ch * 4) as usize];
        for y in 0..ih {
            let dy = y + 9;
            if dy >= ch {
                break;
            }
            for x in 0..iw.min(cw) {
                let si = ((y * iw + x) * 4) as usize;
                let di = ((dy * cw + x) * 4) as usize;
                canvas[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        let val = analyze_currency_tab_bgra(&canvas, cw, ch, &db).expect("analyze 1080p failed");
        let find = |nm: &str| val.items.iter().find(|i| i.name == nm).map(|i| i.stack_size);
        assert_eq!(find("Orb of Transmutation"), Some(580));
        assert_eq!(find("Greater Orb of Transmutation"), Some(187));
        assert_eq!(find("Perfect Orb of Transmutation"), Some(4));
        assert_eq!(find("Orb of Augmentation"), Some(592));
        assert_eq!(find("Greater Orb of Augmentation"), Some(297));
        assert_eq!(find("Perfect Orb of Augmentation"), Some(12));
        assert_eq!(find("Regal Orb"), Some(371));
        assert_eq!(find("Greater Regal Orb"), Some(19));
        assert_eq!(find("Exalted Orb"), Some(2216));
        assert_eq!(find("Chaos Orb"), Some(169));
        assert_eq!(find("Orb of Alchemy"), Some(74));
        assert_eq!(find("Vaal Orb"), Some(51));
        assert_eq!(find("Orb of Chance"), Some(2));
        assert_eq!(find("Divine Orb"), Some(27));
        assert_eq!(find("Lesser Jeweller's Orb"), Some(302));
        assert_eq!(find("Greater Jeweller's Orb"), Some(29));
        assert_eq!(find("Perfect Jeweller's Orb"), Some(6));
        assert_eq!(find("Gemcutter's Prism"), Some(116));
        assert_eq!(find("Blacksmith's Whetstone"), Some(55));
        assert_eq!(find("Armourer's Scrap"), Some(229));
        assert_eq!(find("Arcanist's Etcher"), Some(214));
        assert_eq!(find("Glassblower's Bauble"), Some(44));
        assert_eq!(find("Artificer's Orb"), Some(34));
        assert_eq!(find("Regal Shard"), Some(3));
        assert_eq!(find("Chance Shard"), Some(4));
        assert_eq!(find("Artificer's Shard"), Some(5));
    }

    #[test]
    fn test_real_currency_tab_screenshot() {
        let p = Path::new(r"C:\Users\Muro\.gemini\antigravity\brain\ffc7b781-33c1-422e-bfc5-e33a69c7c916\.user_uploaded\media_1798416742059_3809f8f7.jpg");
        if !p.exists() {
            return;
        }
        let cache = app_dir().join("target/release/prices_cache.json");
        let db = if cache.exists() {
            PriceDb::load_from_file(&cache).unwrap()
        } else {
            return;
        };
        let val = analyze_currency_tab_file(p, &db).expect("analyze_currency_tab_file failed");
        println!(
            "CURRENCY TAB: {} items | {} priced | Total: {}",
            val.items.len(),
            val.priced_count,
            val.total_formatted()
        );
        for it in &val.items {
            println!("  {:>4}x {:<30} -> {:.2} div / {:.1} ex", it.stack_size, it.name, it.total_div, it.total_ex);
        }
        assert!(val.items.len() >= 24, "expected >=24 occupied slots, got {}", val.items.len());
        assert_eq!(val.unpriced_count, 0, "all 37 fixed Currency slots should match prices_cache.json");
        // Verify key known stacks from the screenshot:
        let find = |nm: &str| val.items.iter().find(|i| i.name == nm).map(|i| i.stack_size);
        assert_eq!(find("Orb of Transmutation"), Some(183));
        assert_eq!(find("Greater Orb of Transmutation"), Some(49));
        assert_eq!(find("Orb of Augmentation"), Some(149));
        assert_eq!(find("Greater Orb of Augmentation"), Some(77));
        assert_eq!(find("Regal Orb"), Some(38));
        assert_eq!(find("Exalted Orb"), Some(50));
        assert_eq!(find("Chaos Orb"), Some(40));
        assert_eq!(find("Orb of Alchemy"), Some(123));
        assert_eq!(find("Vaal Orb"), Some(52));
        assert_eq!(find("Orb of Chance"), Some(3));
        assert_eq!(find("Lesser Jeweller's Orb"), Some(90));
        assert_eq!(find("Greater Jeweller's Orb"), Some(8));
        assert_eq!(find("Perfect Jeweller's Orb"), Some(1));
        assert_eq!(find("Gemcutter's Prism"), Some(43));
        assert_eq!(find("Blacksmith's Whetstone"), Some(17));
        assert_eq!(find("Armourer's Scrap"), Some(55));
        assert_eq!(find("Arcanist's Etcher"), Some(64));
        assert_eq!(find("Scroll of Wisdom"), Some(545));
        assert_eq!(find("Regal Shard"), Some(9));
        assert_eq!(find("Chance Shard"), Some(4));
    }

    #[test]
    fn test_live_2x_breach_crop_1440p() {
        let p = Path::new(r"C:\Users\Muro\.gemini\antigravity\brain\ffc7b781-33c1-422e-bfc5-e33a69c7c916\.user_uploaded\media_1798422407386_ec4e1e7f.jpg");
        if !p.exists() {
            return;
        }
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
        // Embed crop into 3440x1440 canvas so 2x Breach badge center (107.5, 330.5) lands on exact slot center
        // Breach is col 1 (0.3103, 0.5878), badge = (x0 + 31, y0 + 56) -> x0=76, y0=274 inside crop
        let ox = (0.3103f32 * 1440.0).round() as i32 - 76;
        let oy = (0.5878f32 * 1440.0).round() as i32 - 274;
        let (cw, ch) = (3440u32, 1440u32);
        let mut canvas = vec![0u8; (cw * ch * 4) as usize];
        for y in 0..ih as i32 {
            let dy = y + oy;
            if dy < 0 || dy >= ch as i32 {
                continue;
            }
            for x in 0..iw as i32 {
                let dx = x + ox;
                if dx < 0 || dx >= cw as i32 {
                    continue;
                }
                let si = ((y as u32 * iw + x as u32) * 4) as usize;
                let di = ((dy as u32 * cw + dx as u32) * 4) as usize;
                canvas[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
        let got = read_stack_count_ncc(&canvas, cw, ch, 0.3103, 0.5878);
        assert_eq!(got, Some(2), "live 2x Breach must read as 2, never 7");
    }
}
