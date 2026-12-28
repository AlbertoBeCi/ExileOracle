//! Pure-Rust anti-aliased software chart renderers (area-line + donut) blitted via Win32 GDI.
//! Zero extra dependencies, razor-sharp sub-pixel curves, matches PoE 2 obsidian/gold aesthetic.

use crate::stash_history::CategorySlice;
use std::f32::consts::PI;

fn blend_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, rgb: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || alpha <= 0.0 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let idx = (y as usize * w + x as usize) * 4;
    // BGRA layout for Win32 DIB
    buf[idx] = (buf[idx] as f32 * (1.0 - a) + rgb.2 as f32 * a) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * (1.0 - a) + rgb.1 as f32 * a) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * (1.0 - a) + rgb.0 as f32 * a) as u8;
    buf[idx + 3] = 255;
}

fn draw_line_aa(
    buf: &mut [u8],
    w: usize,
    h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: (u8, u8, u8),
    thickness: f32,
) {
    let min_x = (x0.min(x1) - thickness - 1.5).floor() as i32;
    let max_x = (x0.max(x1) + thickness + 1.5).ceil() as i32;
    let min_y = (y0.min(y1) - thickness - 1.5).floor() as i32;
    let max_y = (y0.max(y1) + thickness + 1.5).ceil() as i32;

    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    let half = thickness * 0.5;

    for y in min_y.max(0)..=max_y.min(h as i32 - 1) {
        for x in min_x.max(0)..=max_x.min(w as i32 - 1) {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let t = if len_sq > 1e-6 {
                (((px - x0) * dx + (py - y0) * dy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = x0 + t * dx;
            let cy = y0 + t * dy;
            let dist = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            let a = (half + 0.8 - dist).clamp(0.0, 1.0);
            if a > 0.0 {
                blend_px(buf, w, h, x, y, color, a);
            }
        }
    }
}

fn draw_circle_aa(
    buf: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    let min_x = (cx - radius - 1.5).floor() as i32;
    let max_x = (cx + radius + 1.5).ceil() as i32;
    let min_y = (cy - radius - 1.5).floor() as i32;
    let max_y = (cy + radius + 1.5).ceil() as i32;
    for y in min_y.max(0)..=max_y.min(h as i32 - 1) {
        for x in min_x.max(0)..=max_x.min(w as i32 - 1) {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = (radius + 0.7 - d).clamp(0.0, 1.0) * alpha;
            if a > 0.0 {
                blend_px(buf, w, h, x, y, color, a);
            }
        }
    }
}

/// Renders a smooth warm-gold area-line chart into a BGRA buffer (`bg` matches card fill).
pub fn render_area_chart_bgra(
    w: usize,
    h: usize,
    bg: (u8, u8, u8),
    values: &[f64],
    line_col: (u8, u8, u8),
) -> (Vec<u8>, f64, f64) {
    let mut buf = vec![0u8; w * h * 4];
    for px in buf.chunks_exact_mut(4) {
        px[0] = bg.2;
        px[1] = bg.1;
        px[2] = bg.0;
        px[3] = 255;
    }
    if values.is_empty() || w < 20 || h < 20 {
        return (buf, 0.0, 1.0);
    }

    let mut min_v = values.iter().copied().fold(f64::INFINITY, f64::min);
    let mut max_v = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if (max_v - min_v).abs() < 1e-4 {
        let pad = (max_v.abs() * 0.15).max(0.5);
        min_v = (min_v - pad).max(0.0);
        max_v += pad;
    } else {
        let span = max_v - min_v;
        min_v = (min_v - span * 0.18).max(0.0);
        max_v += span * 0.18;
    }

    let pad_l = 6.0f32;
    let pad_r = 10.0f32;
    let pad_t = 10.0f32;
    let pad_b = 6.0f32;
    let pw = (w as f32 - pad_l - pad_r).max(1.0);
    let ph = (h as f32 - pad_t - pad_b).max(1.0);

    // Subtle horizontal gridlines (4 lines)
    for gi in 0..4 {
        let fy = gi as f32 / 3.0;
        let gy = (pad_t + fy * ph).round() as i32;
        for gx in (pad_l as i32)..(w as i32 - pad_r as i32) {
            blend_px(&mut buf, w, h, gx, gy, (68, 62, 50), 0.35);
        }
    }

    let coords: Vec<(f32, f32)> = if values.len() == 1 {
        let y = pad_t + ph * 0.5;
        vec![(pad_l, y), (pad_l + pw, y)]
    } else {
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let fx = i as f32 / (values.len() - 1) as f32;
                let fy = ((v - min_v) / (max_v - min_v)).clamp(0.0, 1.0) as f32;
                (pad_l + fx * pw, pad_t + (1.0 - fy) * ph)
            })
            .collect()
    };

    // Interpolate polyline y(x) for smooth vertical gradient fill underneath curve
    let bottom_y = pad_t + ph;
    for seg in coords.windows(2) {
        let (x0, y0) = seg[0];
        let (x1, y1) = seg[1];
        let ix0 = x0.floor() as i32;
        let ix1 = x1.ceil() as i32;
        for x in ix0.max(0)..=ix1.min(w as i32 - 1) {
            let t = if (x1 - x0).abs() > 1e-4 {
                ((x as f32 + 0.5 - x0) / (x1 - x0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cy = y0 + t * (y1 - y0);
            let iy = cy.floor() as i32;
            for y in iy.max(0)..=(bottom_y.ceil() as i32).min(h as i32 - 1) {
                let depth = ((bottom_y - y as f32) / ph).clamp(0.0, 1.0);
                let alpha = (depth * 0.24).clamp(0.0, 0.24);
                let edge_fade = (y as f32 + 0.5 - cy).clamp(0.0, 1.0);
                blend_px(&mut buf, w, h, x, y, line_col, alpha * edge_fade);
            }
        }
    }

    // Smooth stroke
    for seg in coords.windows(2) {
        draw_line_aa(&mut buf, w, h, seg[0].0, seg[0].1, seg[1].0, seg[1].1, line_col, 2.2);
    }

    // Highlight latest point with subtle halo
    if let Some(&(lx, ly)) = coords.last() {
        draw_circle_aa(&mut buf, w, h, lx, ly, 6.5, line_col, 0.24);
        draw_circle_aa(&mut buf, w, h, lx, ly, 3.2, (250, 226, 150), 1.0);
    }

    (buf, min_v, max_v)
}

/// Renders an anti-aliased donut ring chart into a BGRA buffer.
pub fn render_donut_chart_bgra(
    size: usize,
    bg: (u8, u8, u8),
    slices: &[CategorySlice],
) -> Vec<u8> {
    let mut buf = vec![0u8; size * size * 4];
    for px in buf.chunks_exact_mut(4) {
        px[0] = bg.2;
        px[1] = bg.1;
        px[2] = bg.0;
        px[3] = 255;
    }

    let cx = size as f32 * 0.5;
    let cy = size as f32 * 0.5;
    let outer_r = size as f32 * 0.46;
    let inner_r = size as f32 * 0.285;
    let total: f64 = slices.iter().map(|s| s.value_div.max(0.0)).sum();

    if total <= 1e-6 || slices.is_empty() {
        // Subtle empty ring
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let r = (dx * dx + dy * dy).sqrt();
                let a_out = (outer_r + 0.7 - r).clamp(0.0, 1.0);
                let a_in = (r - inner_r + 0.7).clamp(0.0, 1.0);
                let a = a_out.min(a_in);
                if a > 0.0 {
                    blend_px(&mut buf, size, size, x as i32, y as i32, (56, 52, 46), a * 0.7);
                }
            }
        }
        return buf;
    }

    // Precompute angle ranges [start, end] in [-PI/2 .. 3*PI/2]
    let mut spans: Vec<(f32, f32, (u8, u8, u8))> = Vec::with_capacity(slices.len());
    let mut cur = -PI * 0.5;
    for s in slices {
        let frac = (s.value_div.max(0.0) / total) as f32;
        let sweep = frac * 2.0 * PI;
        spans.push((cur, cur + sweep, s.color));
        cur += sweep;
    }

    // Sub-pixel 2x2 supersampling for razor-sharp radial borders
    let gap_rad = if spans.len() > 1 { 0.032f32 } else { 0.0 };
    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0f32;
            let mut g_acc = 0.0f32;
            let mut b_acc = 0.0f32;
            let mut a_acc = 0.0f32;
            for sy in [0.25f32, 0.75] {
                for sx in [0.25f32, 0.75] {
                    let dx = x as f32 + sx - cx;
                    let dy = y as f32 + sy - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist >= inner_r && dist <= outer_r {
                        let mut ang = dy.atan2(dx);
                        if ang < -PI * 0.5 {
                            ang += 2.0 * PI;
                        }
                        for &(a0, a1, col) in &spans {
                            let hgap = gap_rad * 0.5;
                            if ang >= a0 + hgap && ang <= a1 - hgap {
                                r_acc += col.0 as f32;
                                g_acc += col.1 as f32;
                                b_acc += col.2 as f32;
                                a_acc += 1.0;
                                break;
                            }
                        }
                    }
                }
            }
            if a_acc > 0.0 {
                let cov = a_acc * 0.25;
                let col = (
                    (r_acc / a_acc) as u8,
                    (g_acc / a_acc) as u8,
                    (b_acc / a_acc) as u8,
                );
                blend_px(&mut buf, size, size, x as i32, y as i32, col, cov);
            }
        }
    }

    buf
}
