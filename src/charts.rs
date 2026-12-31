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

#[inline]
fn shade_rgb(c: (u8, u8, u8), factor: f32) -> (u8, u8, u8) {
    (
        (c.0 as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.1 as f32 * factor).clamp(0.0, 255.0) as u8,
        (c.2 as f32 * factor).clamp(0.0, 255.0) as u8,
    )
}

#[inline]
fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * t).clamp(0.0, 255.0) as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * t).clamp(0.0, 255.0) as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * t).clamp(0.0, 255.0) as u8,
    )
}

/// Renders a smooth 3D-elevated area-line chart into an existing BGRA buffer.
pub fn render_area_chart_on_bgra(
    buf: &mut [u8],
    w: usize,
    h: usize,
    values: &[f64],
    line_col: (u8, u8, u8),
) -> (f64, f64) {
    if values.is_empty() || w < 20 || h < 20 {
        return (0.0, 1.0);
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
            blend_px(buf, w, h, gx, gy, (165, 145, 195), 0.14);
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
    let shadow_tint = (8, 5, 14);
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
                let alpha = (depth * depth * 0.30).clamp(0.0, 0.30);
                let edge_fade = (y as f32 + 0.5 - cy).clamp(0.0, 1.0);
                blend_px(buf, w, h, x, y, line_col, alpha * edge_fade);
            }
        }
    }

    // 3D drop shadow under the curve so it floats above the card
    for seg in coords.windows(2) {
        draw_line_aa(
            buf,
            w,
            h,
            seg[0].0 + 1.0,
            seg[0].1 + 3.0,
            seg[1].0 + 1.0,
            seg[1].1 + 3.0,
            shadow_tint,
            3.6,
        );
    }

    // Smooth primary stroke + top specular bevel highlight
    let hi_col = mix_rgb(line_col, (255, 240, 225), 0.52);
    for seg in coords.windows(2) {
        draw_line_aa(buf, w, h, seg[0].0, seg[0].1, seg[1].0, seg[1].1, line_col, 2.5);
        draw_line_aa(
            buf,
            w,
            h,
            seg[0].0,
            seg[0].1 - 0.8,
            seg[1].0,
            seg[1].1 - 0.8,
            hi_col,
            0.9,
        );
    }

    // Highlight latest point with 3D glossy orb + soft shadow
    if let Some(&(lx, ly)) = coords.last() {
        draw_circle_aa(buf, w, h, lx + 1.0, ly + 3.0, 4.2, shadow_tint, 0.45);
        draw_circle_aa(buf, w, h, lx, ly, 7.2, line_col, 0.22);
        draw_circle_aa(buf, w, h, lx, ly, 3.6, line_col, 1.0);
        draw_circle_aa(buf, w, h, lx - 0.9, ly - 0.9, 1.6, (255, 246, 230), 0.95);
    }

    (min_v, max_v)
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
    let (min_v, max_v) = render_area_chart_on_bgra(&mut buf, w, h, values, line_col);
    (buf, min_v, max_v)
}

fn find_slice_color(spans: &[(f32, f32, (u8, u8, u8))], dx: f32, dy: f32, gap_rad: f32) -> Option<(u8, u8, u8)> {
    let mut ang = dy.atan2(dx);
    if ang < -PI * 0.5 {
        ang += 2.0 * PI;
    }
    let hgap = gap_rad * 0.5;
    for &(a0, a1, col) in spans {
        if ang >= a0 + hgap && ang <= a1 - hgap {
            return Some(col);
        }
    }
    None
}

/// Renders a 3D tilted, extruded & beveled donut ring chart onto an existing BGRA buffer.
pub fn render_donut_chart_on_bgra(buf: &mut [u8], size: usize, slices: &[CategorySlice]) {
    let cx = size as f32 * 0.5;
    let tilt = 0.80f32;
    let depth = (size as f32 * 0.085).clamp(6.0, 12.0);
    let cy_top = size as f32 * 0.455;
    let outer_rx = size as f32 * 0.44;
    let inner_rx = size as f32 * 0.265;
    let outer_ry = outer_rx * tilt;
    let inner_ry = inner_rx * tilt;

    let total: f64 = slices.iter().map(|s| s.value_div.max(0.0)).sum();
    if total <= 1e-6 || slices.is_empty() {
        for y in 0..size {
            for x in 0..size {
                let dx = (x as f32 + 0.5 - cx) / outer_rx;
                let dy = (y as f32 + 0.5 - cy_top) / outer_ry;
                let r_out = (dx * dx + dy * dy).sqrt();
                let dx_in = (x as f32 + 0.5 - cx) / inner_rx;
                let dy_in = (y as f32 + 0.5 - cy_top) / inner_ry;
                let r_in = (dx_in * dx_in + dy_in * dy_in).sqrt();
                if r_out <= 1.0 && r_in >= 1.0 {
                    blend_px(buf, size, size, x as i32, y as i32, (88, 76, 108), 0.45);
                }
            }
        }
        return;
    }

    let mut spans: Vec<(f32, f32, (u8, u8, u8))> = Vec::with_capacity(slices.len());
    let mut cur = -PI * 0.5;
    for s in slices {
        let frac = (s.value_div.max(0.0) / total) as f32;
        let sweep = frac * 2.0 * PI;
        spans.push((cur, cur + sweep, s.color));
        cur += sweep;
    }
    let gap_rad = if spans.len() > 1 { 0.036f32 } else { 0.0 };

    // 1) Soft 3D drop shadow underneath the extruded ring
    let shadow_cy = cy_top + depth + 4.0;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5 - (cx + 1.5)) / (outer_rx * 1.04);
            let dy = (y as f32 + 0.5 - shadow_cy) / (outer_ry * 1.04);
            let r_out = (dx * dx + dy * dy).sqrt();
            let dx_in = (x as f32 + 0.5 - (cx + 1.5)) / (inner_rx * 0.96);
            let dy_in = (y as f32 + 0.5 - shadow_cy) / (inner_ry * 0.96);
            let r_in = (dx_in * dx_in + dy_in * dy_in).sqrt();
            if r_out <= 1.15 && r_in >= 0.85 {
                let edge_out = ((1.15 - r_out) / 0.22).clamp(0.0, 1.0);
                let edge_in = ((r_in - 0.85) / 0.22).clamp(0.0, 1.0);
                let a = edge_out.min(edge_in) * 0.38;
                if a > 0.01 {
                    blend_px(buf, size, size, x as i32, y as i32, (6, 4, 12), a);
                }
            }
        }
    }

    // 2) Extruded 3D side wall (drawn bottom-up so top face sits cleanly on top)
    let depth_steps = depth.ceil() as i32;
    for d in (1..=depth_steps).rev() {
        let df = d as f32;
        let cy_d = cy_top + df;
        let depth_shade = 0.44 + (1.0 - df / depth.max(1.0)) * 0.16;
        for y in 0..size {
            for x in 0..size {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let u = (px - cx) / outer_rx;
                let v = (py - cy_d) / outer_ry;
                let r_out = (u * u + v * v).sqrt();
                let ui = (px - cx) / inner_rx;
                let vi = (py - cy_d) / inner_ry;
                let r_in = (ui * ui + vi * vi).sqrt();
                if r_out <= 1.0 && r_in >= 1.0 {
                    // Only draw visible front/inner-back wall segments
                    if let Some(col) = find_slice_color(&spans, u, v, gap_rad) {
                        let light = (1.0 - (u * 0.22 + v * 0.18)).clamp(0.72, 1.15);
                        let wall_col = shade_rgb(col, depth_shade * light);
                        let aa = ((1.0 - r_out) * outer_rx).min((r_in - 1.0) * inner_rx).clamp(0.0, 1.0);
                        blend_px(buf, size, size, x as i32, y as i32, wall_col, aa);
                    }
                }
            }
        }
    }

    // 3) Top 3D beveled face with 2x2 supersampling & directional specular lighting
    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0f32;
            let mut g_acc = 0.0f32;
            let mut b_acc = 0.0f32;
            let mut a_acc = 0.0f32;
            for sy in [0.25f32, 0.75] {
                for sx in [0.25f32, 0.75] {
                    let px = x as f32 + sx;
                    let py = y as f32 + sy;
                    let u = (px - cx) / outer_rx;
                    let v = (py - cy_top) / outer_ry;
                    let r_out = (u * u + v * v).sqrt();
                    let ui = (px - cx) / inner_rx;
                    let vi = (py - cy_top) / inner_ry;
                    let r_in = (ui * ui + vi * vi).sqrt();
                    if r_out <= 1.0 && r_in >= 1.0 {
                        if let Some(col) = find_slice_color(&spans, u, v, gap_rad) {
                            // 3D directional lighting from top-left + subtle inner/outer bevel
                            let radial_t = ((r_out - inner_rx / outer_rx) / (1.0 - inner_rx / outer_rx)).clamp(0.0, 1.0);
                            let bevel = 1.08 - (radial_t - 0.35).abs() * 0.28;
                            let dir_light = (1.06 - u * 0.14 - v * 0.18).clamp(0.84, 1.24);
                            let mut lit = shade_rgb(col, bevel * dir_light);
                            // Crisp top-left rim highlight
                            if r_out > 0.91 && v < 0.25 {
                                lit = mix_rgb(lit, (255, 244, 255), 0.24);
                            }
                            r_acc += lit.0 as f32;
                            g_acc += lit.1 as f32;
                            b_acc += lit.2 as f32;
                            a_acc += 1.0;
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
                blend_px(buf, size, size, x as i32, y as i32, col, cov);
            }
        }
    }
}

/// Renders an anti-aliased 3D donut ring chart into a BGRA buffer.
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
    render_donut_chart_on_bgra(&mut buf, size, slices);
    buf
}
