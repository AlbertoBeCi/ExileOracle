//! Shared Win32 GDI Vaal-relic texture & beveled metallic button renderer for ExileOracle.
//! Used when `ThemeId::ExileOracle` is active; classic themes fall back to clean flat `RoundRect`.

use std::sync::Mutex;
use windows::Win32::Foundation::{COLORREF, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, FillRect, LineTo, MoveToEx, Polygon, RoundRect,
    SelectObject, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
    PS_SOLID, SRCCOPY,
};

static VAAL_BG_CACHE: Mutex<Option<(i32, i32, i32, Vec<u8>)>> = Mutex::new(None);
static BENTO_BG_CACHE: Mutex<Option<(i32, i32, i32, Vec<u8>)>> = Mutex::new(None);

#[inline]
fn rgb(c: (u8, u8, u8)) -> COLORREF {
    COLORREF((c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16))
}

#[inline]
fn hash2d(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

#[inline]
fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t).round() as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t).round() as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t).round() as u8,
    )
}

#[inline]
fn add_rgb(c: (u8, u8, u8), d: i32) -> (u8, u8, u8) {
    (
        (c.0 as i32 + d).clamp(0, 255) as u8,
        (c.1 as i32 + d).clamp(0, 255) as u8,
        (c.2 as i32 + d).clamp(0, 255) as u8,
    )
}

/// Draws the cached carved Vaal obsidian stone background with subtle geometric meanders
/// and faint crimson/amber embers (0% CPU overhead on subsequent repaints).
pub unsafe fn draw_vaal_stone_bg(hdc: HDC, cw: i32, ch: i32, sidebar_w: i32) {
    if cw <= 0 || ch <= 0 {
        return;
    }
    let mut guard = VAAL_BG_CACHE.lock().unwrap();
    let need_build = match *guard {
        Some((w, h, sw, _)) => w != cw || h != ch || sw != sidebar_w,
        None => true,
    };
    if need_build {
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        for y in 0..ch {
            let fy = y as f32 / ch.max(1) as f32;
            for x in 0..cw {
                let is_side = sidebar_w > 0 && x < sidebar_w;
                let mut r: f32 = if is_side { 15.0 } else { 11.0 };
                let mut g: f32 = if is_side { 13.0 } else { 10.0 };
                let mut b: f32 = if is_side { 18.0 } else { 14.0 };

                // Coarse + fine stone grain
                let coarse = ((hash2d(x >> 2, y >> 2) & 0xFF) as f32 / 255.0 - 0.5) * 5.0;
                let fine = ((hash2d(x, y) & 0xFF) as f32 / 255.0 - 0.5) * 3.0;
                r += coarse + fine;
                g += coarse + fine;
                b += coarse + fine;

                // Subtle carved Vaal stone meander grid lines
                let gx = (x + 12) % 96;
                let gy = (y + 12) % 96;
                if (gx == 0 && gy >= 16 && gy <= 80) || (gy == 0 && gx >= 16 && gx <= 80) {
                    r -= 2.5;
                    g -= 2.2;
                    b -= 2.0;
                } else if (gx == 1 && gy >= 16 && gy <= 80) || (gy == 1 && gx >= 16 && gx <= 80) {
                    r += 2.0;
                    g += 1.6;
                    b += 1.0;
                }

                // Faint Vaal ember warmth along bottom/corners
                let ember = (fy * fy) * 5.5;
                r += ember;
                g += ember * 0.25;

                // Subtle vignette on outer edges
                let fx = x as f32 / cw.max(1) as f32;
                let edge = ((fx - 0.5).abs() * 1.4).powi(2) * 3.5;
                r -= edge;
                g -= edge;
                b -= edge;

                let idx = ((y as usize) * (cw as usize) + (x as usize)) * 4;
                buf[idx] = b.clamp(0.0, 255.0) as u8;
                buf[idx + 1] = g.clamp(0.0, 255.0) as u8;
                buf[idx + 2] = r.clamp(0.0, 255.0) as u8;
                buf[idx + 3] = 255;
            }
        }
        *guard = Some((cw, ch, sidebar_w, buf));
    }

    if let Some((_, _, _, ref buf)) = *guard {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cw,
                biHeight: -ch,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let _ = StretchDIBits(
            hdc,
            0,
            0,
            cw,
            ch,
            0,
            0,
            cw,
            ch,
            Some(buf.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}

/// Draws a cached orange/magenta/purple gradient mesh background for the Bento Glass theme.
pub unsafe fn draw_bento_mesh_bg(hdc: HDC, cw: i32, ch: i32, sidebar_w: i32) {
    if cw <= 0 || ch <= 0 {
        return;
    }
    let mut guard = BENTO_BG_CACHE.lock().unwrap();
    let need_build = match *guard {
        Some((w, h, sw, _)) => w != cw || h != ch || sw != sidebar_w,
        None => true,
    };
    if need_build {
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        let fw = cw.max(1) as f32;
        let fh = ch.max(1) as f32;
        // Mesh nodes: (nx, ny, radius_sq, (r, g, b), intensity)
        let blobs: [(f32, f32, f32, (f32, f32, f32), f32); 4] = [
            (0.28, 0.16, 0.24, (249.0, 115.0, 22.0), 0.36),  // Vivid orange top-left
            (0.84, 0.22, 0.26, (236.0, 72.0, 153.0), 0.38),  // Vibrant magenta top-right
            (0.42, 0.84, 0.30, (139.0, 92.0, 246.0), 0.38),  // Deep purple bottom-left
            (0.88, 0.80, 0.24, (217.0, 70.0, 239.0), 0.28),  // Orchid-magenta bottom-right
        ];
        for y in 0..ch {
            let py = y as f32 / fh;
            for x in 0..cw {
                let px = x as f32 / fw;
                let mut r: f32 = 15.0;
                let mut g: f32 = 10.0;
                let mut b: f32 = 25.0;

                for &(bx, by, rad2, col, weight) in &blobs {
                    let dx = px - bx;
                    let dy = (py - by) * (fh / fw);
                    let d2 = dx * dx + dy * dy;
                    let falloff = (-d2 / rad2).exp() * weight;
                    r += (col.0 - r) * falloff;
                    g += (col.1 - g) * falloff;
                    b += (col.2 - b) * falloff;
                }

                // Subtle frosted dither to prevent gradient banding
                let grain = ((hash2d(x, y) & 0xFF) as f32 / 255.0 - 0.5) * 2.2;
                r += grain;
                g += grain;
                b += grain;

                if sidebar_w > 0 && x < sidebar_w {
                    r = r * 0.58 + 14.0 * 0.42;
                    g = g * 0.58 + 9.0 * 0.42;
                    b = b * 0.58 + 22.0 * 0.42;
                }

                let idx = ((y as usize) * (cw as usize) + (x as usize)) * 4;
                buf[idx] = b.clamp(0.0, 255.0) as u8;
                buf[idx + 1] = g.clamp(0.0, 255.0) as u8;
                buf[idx + 2] = r.clamp(0.0, 255.0) as u8;
                buf[idx + 3] = 255;
            }
        }
        *guard = Some((cw, ch, sidebar_w, buf));
    }

    if let Some((_, _, _, ref buf)) = *guard {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cw,
                biHeight: -ch,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let _ = StretchDIBits(
            hdc,
            0,
            0,
            cw,
            ch,
            0,
            0,
            cw,
            ch,
            Some(buf.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}

/// Samples the exact frosted-glass card pixels for a sub-rectangle `(dst_x, dst_y, w, h)`
/// inside a Bento card spanning vertically `[card_t .. card_t + card_h]`, so charts blend
/// seamlessly into the glassmorphism card instead of looking like opaque stickers.
pub fn sample_bento_glass_rect(
    dst_x: i32,
    dst_y: i32,
    w: i32,
    h: i32,
    card_t: i32,
    card_h: i32,
    fill: (u8, u8, u8),
) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 || !crate::theme::is_bento_mesh_style() {
        return None;
    }
    let guard = BENTO_BG_CACHE.lock().unwrap();
    let (cw, ch, _, ref bg_buf) = (*guard).as_ref()?;
    if dst_x < 0 || dst_y < 0 || dst_x + w > *cw || dst_y + h > *ch {
        return None;
    }
    let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
    let ch_f = card_h.max(1) as f32;
    for py in 0..h {
        let gy = dst_y + py;
        let fy = ((gy - card_t) as f32 / ch_f).clamp(0.0, 1.0);
        let sheen = (1.0 - fy) * 10.0 - fy * 4.0;
        for px in 0..w {
            let gx = dst_x + px;
            let idx_bg = ((gy as usize) * (*cw as usize) + (gx as usize)) * 4;
            let bg_b = bg_buf[idx_bg] as f32;
            let bg_g = bg_buf[idx_bg + 1] as f32;
            let bg_r = bg_buf[idx_bg + 2] as f32;
            let frost = ((hash2d(gx, gy) & 0xFF) as f32 / 255.0 - 0.5) * 2.0;
            let cr = bg_r * 0.32 + fill.0 as f32 * 0.68 + sheen + frost;
            let cg = bg_g * 0.32 + fill.1 as f32 * 0.68 + sheen * 0.8 + frost;
            let cb = bg_b * 0.32 + fill.2 as f32 * 0.68 + sheen * 1.1 + frost;
            let idx_o = ((py as usize) * (w as usize) + (px as usize)) * 4;
            out[idx_o] = cb.clamp(0.0, 255.0) as u8;
            out[idx_o + 1] = cg.clamp(0.0, 255.0) as u8;
            out[idx_o + 2] = cr.clamp(0.0, 255.0) as u8;
            out[idx_o + 3] = 255;
        }
    }
    Some(out)
}

/// Renders a frosted glassmorphism Bento card by blending the cached mesh background
/// behind `(l, t, r, b)` with a translucent dark-plum glass tint, specular rim, and soft shadow.
unsafe fn draw_bento_glass_card(
    hdc: HDC,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    radius: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let rad = radius.max(12);
    // Soft outer drop shadow (2-step)
    for (off, sh_col) in [(3, (9, 6, 16)), (2, (12, 8, 22))] {
        let sbr = CreateSolidBrush(rgb(sh_col));
        let spen = CreatePen(PS_SOLID, 1, rgb(sh_col));
        let ob = SelectObject(hdc, sbr);
        let op = SelectObject(hdc, spen);
        let _ = RoundRect(hdc, l + off, t + off, r + off, b + off, rad, rad);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(sbr);
        let _ = DeleteObject(spen);
    }

    let w = r - l;
    let h = b - t;
    let guard = BENTO_BG_CACHE.lock().unwrap();
    if let Some((cw, ch, _, ref bg_buf)) = *guard {
        if w > 4 && h > 4 && l >= 0 && t >= 0 && r <= cw && b <= ch {
            let mut card_buf = vec![0u8; (w as usize) * (h as usize) * 4];
            let r_rad = (rad / 2).max(4) as f32;
            for py in 0..h {
                let gy = t + py;
                let fy = py as f32 / h.max(1) as f32;
                for px in 0..w {
                    let gx = l + px;
                    let idx_bg = ((gy as usize) * (cw as usize) + (gx as usize)) * 4;
                    let bg_b = bg_buf[idx_bg] as f32;
                    let bg_g = bg_buf[idx_bg + 1] as f32;
                    let bg_r = bg_buf[idx_bg + 2] as f32;

                    // Distance to rounded-rect edge for clean anti-aliased corners & specular border
                    let dx = (r_rad - px as f32).max(px as f32 - (w as f32 - 1.0 - r_rad)).max(0.0);
                    let dy = (r_rad - py as f32).max(py as f32 - (h as f32 - 1.0 - r_rad)).max(0.0);
                    let corner_dist = (dx * dx + dy * dy).sqrt();
                    let in_corner = dx > 0.0 && dy > 0.0;
                    let inside = !in_corner || corner_dist <= r_rad;

                    let idx_c = ((py as usize) * (w as usize) + (px as usize)) * 4;
                    if !inside {
                        card_buf[idx_c] = bg_b as u8;
                        card_buf[idx_c + 1] = bg_g as u8;
                        card_buf[idx_c + 2] = bg_r as u8;
                        card_buf[idx_c + 3] = 255;
                        continue;
                    }

                    // Frosted glass: 68% tinted glass + 32% underlying mesh + subtle top sheen
                    let sheen = (1.0 - fy) * 10.0 - fy * 4.0;
                    let frost = ((hash2d(gx, gy) & 0xFF) as f32 / 255.0 - 0.5) * 2.0;
                    let mut cr = bg_r * 0.32 + fill.0 as f32 * 0.68 + sheen + frost;
                    let mut cg = bg_g * 0.32 + fill.1 as f32 * 0.68 + sheen * 0.8 + frost;
                    let mut cb = bg_b * 0.32 + fill.2 as f32 * 0.68 + sheen * 1.1 + frost;

                    // Specular glass rim on 1px perimeter
                    let on_rim = px == 0
                        || py == 0
                        || px == w - 1
                        || py == h - 1
                        || (in_corner && corner_dist >= r_rad - 1.3);
                    if on_rim {
                        let top_left_bias = (1.0 - fy * 0.7) * (1.0 - (px as f32 / w.max(1) as f32) * 0.4);
                        let rim_r = lerp_rgb(border, (250, 210, 245), top_left_bias * 0.55).0 as f32;
                        let rim_g = lerp_rgb(border, (250, 210, 245), top_left_bias * 0.55).1 as f32;
                        let rim_b = lerp_rgb(border, (250, 210, 245), top_left_bias * 0.55).2 as f32;
                        cr = cr * 0.35 + rim_r * 0.65;
                        cg = cg * 0.35 + rim_g * 0.65;
                        cb = cb * 0.35 + rim_b * 0.65;
                    }

                    card_buf[idx_c] = cb.clamp(0.0, 255.0) as u8;
                    card_buf[idx_c + 1] = cg.clamp(0.0, 255.0) as u8;
                    card_buf[idx_c + 2] = cr.clamp(0.0, 255.0) as u8;
                    card_buf[idx_c + 3] = 255;
                }
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let _ = StretchDIBits(
                hdc,
                l,
                t,
                w,
                h,
                0,
                0,
                w,
                h,
                Some(card_buf.as_ptr() as *const _),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            return;
        }
    }
    drop(guard);

    let br = CreateSolidBrush(rgb(fill));
    let pen = CreatePen(PS_SOLID, 1, rgb(border));
    let ob = SelectObject(hdc, br);
    let op = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, l, t, r, b, rad, rad);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
}

/// Renders a neumorphism pill/button with soft dark bottom-right shadow & soft light top-left rim.
unsafe fn draw_bento_neumorphic_box(
    hdc: HDC,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    radius: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let w = r - l;
    let h = b - t;
    let is_compact = w <= 36 || h <= 24;
    let rad = if is_compact {
        radius.max(4).min(h / 2)
    } else {
        radius.max(8)
    };

    if is_compact {
        // Compact inline controls (- / +, checkboxes, mod rows): keep shadow tight so it never
        // overflows or clips against parent row borders.
        let sbr = CreateSolidBrush(rgb((10, 6, 18)));
        let spen = CreatePen(PS_SOLID, 1, rgb((10, 6, 18)));
        let ob = SelectObject(hdc, sbr);
        let op = SelectObject(hdc, spen);
        let _ = RoundRect(hdc, l + 1, t + 1, r + 1, b + 1, rad, rad);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(sbr);
        let _ = DeleteObject(spen);
    } else {
        // Soft bottom-right outer drop shadow
        for (off, sh_col) in [(2, (10, 6, 18)), (1, (15, 9, 28))] {
            let sbr = CreateSolidBrush(rgb(sh_col));
            let spen = CreatePen(PS_SOLID, 1, rgb(sh_col));
            let ob = SelectObject(hdc, sbr);
            let op = SelectObject(hdc, spen);
            let _ = RoundRect(hdc, l + off, t + off, r + off, b + off, rad, rad);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            let _ = DeleteObject(sbr);
            let _ = DeleteObject(spen);
        }

        // Soft top-left neumorphic light highlight
        let hi_rim = lerp_rgb(fill, (255, 200, 235), 0.28);
        let hbr = CreateSolidBrush(rgb(hi_rim));
        let hpen = CreatePen(PS_SOLID, 1, rgb(hi_rim));
        let ob = SelectObject(hdc, hbr);
        let op = SelectObject(hdc, hpen);
        let _ = RoundRect(hdc, l - 1, t - 1, r - 1, b - 1, rad, rad);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(hbr);
        let _ = DeleteObject(hpen);
    }

    // Main button body with crisp subtle border
    let hi_rim = lerp_rgb(fill, (255, 200, 235), 0.24);
    let body_col = add_rgb(fill, 4);
    let br = CreateSolidBrush(rgb(body_col));
    let pen = CreatePen(PS_SOLID, 1, rgb(lerp_rgb(border, hi_rim, 0.22)));
    let ob2 = SelectObject(hdc, br);
    let op2 = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, l, t, r, b, rad, rad);
    SelectObject(hdc, ob2);
    SelectObject(hdc, op2);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
}

/// Draws a small Vaal diamond rivet/gem centered at `(cx, cy)`.
pub unsafe fn draw_vaal_diamond(
    hdc: HDC,
    cx: i32,
    cy: i32,
    half: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let pts = [
        POINT { x: cx, y: cy - half },
        POINT { x: cx + half, y: cy },
        POINT { x: cx, y: cy + half },
        POINT { x: cx - half, y: cy },
    ];
    let br = CreateSolidBrush(rgb(fill));
    let pen = CreatePen(PS_SOLID, 1, rgb(border));
    let ob = SelectObject(hdc, br);
    let op = SelectObject(hdc, pen);
    let _ = Polygon(hdc, &pts);
    SelectObject(hdc, ob);
    SelectObject(hdc, op);
    let _ = DeleteObject(br);
    let _ = DeleteObject(pen);
}

unsafe fn fill_textured_bands(
    hdc: HDC,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    top_col: (u8, u8, u8),
    bot_col: (u8, u8, u8),
) {
    let h = (b - t).max(1);
    let steps = h.min(16).max(2);
    for s in 0..steps {
        let y0 = t + (s * h) / steps;
        let y1 = t + ((s + 1) * h) / steps;
        if y1 <= y0 {
            continue;
        }
        let frac = s as f32 / (steps - 1).max(1) as f32;
        let c = lerp_rgb(top_col, bot_col, frac);
        let br = CreateSolidBrush(rgb(c));
        let rc = RECT {
            left: l,
            top: y0,
            right: r,
            bottom: y1,
        };
        FillRect(hdc, &rc, br);
        let _ = DeleteObject(br);
    }
}

/// Renders a card or button in the active style:
/// - Classic themes (`Obsidian`, `Sakura`, `Ember`, `CyberNeon`): crisp flat `RoundRect`.
/// - `ExileOracle` default theme: carved Vaal stone cards with double bronze/gold borders & corner
///   diamond rivets, and beveled metallic buttons with top highlight, bottom shadow & side accents.
pub unsafe fn draw_styled_box(
    hdc: HDC,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    radius: i32,
    fill: (u8, u8, u8),
    border: (u8, u8, u8),
) {
    let w = r - l;
    let h = b - t;
    if w <= 2 || h <= 2 {
        return;
    }

    // Small swatch dots (e.g. 10x10 theme dots) stay clean
    if w <= 16 && h <= 16 {
        let br = CreateSolidBrush(rgb(fill));
        let pen = CreatePen(PS_SOLID, 1, rgb(border));
        let ob = SelectObject(hdc, br);
        let op = SelectObject(hdc, pen);
        let _ = RoundRect(hdc, l, t, r, b, radius, radius);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(br);
        let _ = DeleteObject(pen);
        return;
    }

    if crate::theme::is_bento_mesh_style() {
        let is_card = w >= 210 && h >= 74;
        if is_card {
            draw_bento_glass_card(hdc, l, t, r, b, radius, fill, border);
        } else {
            draw_bento_neumorphic_box(hdc, l, t, r, b, radius, fill, border);
        }
        return;
    }

    if !crate::theme::is_exile_oracle_style() {
        let br = CreateSolidBrush(rgb(fill));
        let pen = CreatePen(PS_SOLID, 1, rgb(border));
        let ob = SelectObject(hdc, br);
        let op = SelectObject(hdc, pen);
        let _ = RoundRect(hdc, l, t, r, b, radius, radius);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(br);
        let _ = DeleteObject(pen);
        return;
    }

    let is_card = w >= 210 && h >= 74;
    let top_col = if is_card {
        add_rgb(fill, 6)
    } else {
        add_rgb(fill, 14)
    };
    let bot_col = if is_card {
        add_rgb(fill, -4)
    } else {
        add_rgb(fill, -10)
    };

    // Metallic gradient body
    fill_textured_bands(hdc, l + 1, t + 1, r - 1, b - 1, top_col, bot_col);

    // Top inner metallic bevel highlight + bottom shadow
    let hi_col = lerp_rgb(top_col, border, 0.42);
    let sh_col = add_rgb(bot_col, -8);
    let p_hi = CreatePen(PS_SOLID, 1, rgb(hi_col));
    let op = SelectObject(hdc, p_hi);
    let _ = MoveToEx(hdc, l + 2, t + 1, None);
    let _ = LineTo(hdc, r - 2, t + 1);
    SelectObject(hdc, op);
    let _ = DeleteObject(p_hi);

    let p_sh = CreatePen(PS_SOLID, 1, rgb(sh_col));
    let op2 = SelectObject(hdc, p_sh);
    let _ = MoveToEx(hdc, l + 2, b - 2, None);
    let _ = LineTo(hdc, r - 2, b - 2);
    SelectObject(hdc, op2);
    let _ = DeleteObject(p_sh);

    // Outer metallic/bronze border
    let p_out = CreatePen(PS_SOLID, 1, rgb(border));
    let br_null = CreateSolidBrush(rgb(fill));
    let op3 = SelectObject(hdc, p_out);
    let ob3 = SelectObject(
        hdc,
        windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::NULL_BRUSH),
    );
    let _ = RoundRect(hdc, l, t, r, b, radius.min(4), radius.min(4));
    SelectObject(hdc, op3);
    SelectObject(hdc, ob3);
    let _ = DeleteObject(p_out);
    let _ = DeleteObject(br_null);

    if is_card {
        // Inner relic double-border + 4 corner gold diamond rivets
        let inner_col = lerp_rgb(fill, (122, 94, 52), 0.38);
        let p_in = CreatePen(PS_SOLID, 1, rgb(inner_col));
        let op4 = SelectObject(hdc, p_in);
        let ob4 = SelectObject(
            hdc,
            windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::NULL_BRUSH),
        );
        let _ = RoundRect(hdc, l + 3, t + 3, r - 3, b - 3, 2, 2);
        SelectObject(hdc, op4);
        SelectObject(hdc, ob4);
        let _ = DeleteObject(p_in);

        let rivet_fill = (214, 170, 86);
        let rivet_edge = (90, 66, 32);
        draw_vaal_diamond(hdc, l + 5, t + 5, 3, rivet_fill, rivet_edge);
        draw_vaal_diamond(hdc, r - 6, t + 5, 3, rivet_fill, rivet_edge);
        draw_vaal_diamond(hdc, l + 5, b - 6, 3, rivet_fill, rivet_edge);
        draw_vaal_diamond(hdc, r - 6, b - 6, 3, rivet_fill, rivet_edge);
    } else if w >= 72 && h >= 22 {
        // Side diamond accent notches on active/highlighted buttons
        let is_highlighted = (border.0 as i32 - border.2 as i32).abs() > 45;
        if is_highlighted {
            let cy = (t + b) / 2;
            draw_vaal_diamond(hdc, l + 5, cy, 2, border, add_rgb(border, -60));
            draw_vaal_diamond(hdc, r - 6, cy, 2, border, add_rgb(border, -60));
        }
    }
}
