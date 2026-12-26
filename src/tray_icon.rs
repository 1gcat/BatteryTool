use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use chrono::Local;
use cpui::Bitmap;

use crate::history::BatteryDisplay;
use crate::protocol::{BatteryReading, BatteryState, DeviceKind, DeviceModel, ReadingDetail};

pub const TRAY_SIZE: u32 = 64;
pub const PREVIEW_SIZE: u32 = 128;

/// Picks the display for one tray half:
/// 1. Lowest battery percentage among fresh (`!is_stale`) readings with a valid percentage.
/// 2. Lowest battery percentage among stale cached readings with a valid percentage.
/// 3. `None` (renders unknown `?`).
pub fn select_display(displays: &[BatteryDisplay], kind: DeviceKind) -> Option<&BatteryDisplay> {
    let lowest_fresh = displays
        .iter()
        .filter(|d| d.reading.kind == kind && !d.is_stale && d.percent.is_some())
        .min_by_key(|d| d.percent.unwrap_or(u8::MAX));
    if lowest_fresh.is_some() {
        return lowest_fresh;
    }
    displays
        .iter()
        .filter(|d| d.reading.kind == kind && d.percent.is_some())
        .min_by_key(|d| d.percent.unwrap_or(u8::MAX))
}

/// Renders the dual-device tray icon as non-premultiplied RGBA at `size × size` pixels
/// using 2×2 supersampled signed-distance-field geometry.
pub fn render_rgba(
    keyboard: Option<&BatteryDisplay>,
    mouse: Option<&BatteryDisplay>,
    size: u32,
) -> Vec<u8> {
    let size = size.max(1);
    let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
    let scale = 64.0 / (size as f32);
    let kb_state = HalfVisual::from_display(keyboard);
    let ms_state = HalfVisual::from_display(mouse);

    // 2×2 stratified subpixel offsets for smooth anti-aliasing at every icon scale.
    const OFFSETS: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];

    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for (ox, oy) in OFFSETS {
                let x = (px as f32 + ox) * scale;
                let y = (py as f32 + oy) * scale;
                let sample = if x < 32.0 {
                    sample_half(x, y, 16.0, kb_state, true)
                } else {
                    sample_half(x, y, 48.0, ms_state, false)
                };
                // Accumulate in premultiplied space so transparent edges blend cleanly.
                acc_r += sample.r * sample.a;
                acc_g += sample.g * sample.a;
                acc_b += sample.b * sample.a;
                acc_a += sample.a;
            }

            let avg_a = (acc_a * 0.25).clamp(0.0, 1.0);
            let idx = ((py * size + px) as usize) * 4;
            if avg_a > 1e-4 {
                let inv = 1.0 / (acc_a);
                out[idx] = ((acc_r * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 1] = ((acc_g * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 2] = ((acc_b * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 3] = (avg_a * 255.0).round() as u8;
            }
        }
    }

    out
}

pub fn create_bitmap(keyboard: Option<&BatteryDisplay>, mouse: Option<&BatteryDisplay>) -> Bitmap {
    let rgba = render_rgba(keyboard, mouse, TRAY_SIZE);
    Bitmap::from_rgba(TRAY_SIZE, TRAY_SIZE, rgba).expect("64×64 RGBA tray bitmap")
}

/// Renders the 6 canonical tray states at 128×128 PNGs for documentation and visual review.
pub fn export_preview_set(output_dir: &Path) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(output_dir)?;

    let normal_kb = preview_display(DeviceKind::CherryKeyboard, 87, false, false);
    let normal_ms = preview_display(DeviceKind::RogMouse, 66, false, false);
    let chg_kb = preview_display(DeviceKind::CherryKeyboard, 100, true, false);
    let chg_ms = preview_display(DeviceKind::RogMouse, 40, true, false);
    let low_kb = preview_display(DeviceKind::CherryKeyboard, 15, false, false);
    let low_ms = preview_display(DeviceKind::RogMouse, 25, false, false);
    let stale_kb = preview_display(DeviceKind::CherryKeyboard, 87, false, true);
    let stale_ms = preview_display(DeviceKind::RogMouse, 66, false, true);

    let scenarios: [(&str, Option<&BatteryDisplay>, Option<&BatteryDisplay>); 6] = [
        ("normal", Some(&normal_kb), Some(&normal_ms)),
        ("charging", Some(&chg_kb), Some(&chg_ms)),
        ("low", Some(&low_kb), Some(&low_ms)),
        ("stale", Some(&stale_kb), Some(&stale_ms)),
        ("unknown", None, None),
        ("mixed", Some(&normal_kb), None),
    ];

    let mut written = Vec::with_capacity(scenarios.len());
    for (name, kb, ms) in scenarios {
        let rgba = render_rgba(kb, ms, PREVIEW_SIZE);
        let path = output_dir.join(format!("{name}.png"));
        write_png(&path, PREVIEW_SIZE, PREVIEW_SIZE, &rgba)?;
        written.push(path);
    }

    Ok(written)
}

fn preview_display(kind: DeviceKind, percent: u8, charging: bool, stale: bool) -> BatteryDisplay {
    BatteryDisplay {
        reading: BatteryReading {
            id: "preview".into(),
            kind,
            model: match kind {
                DeviceKind::CherryKeyboard => DeviceModel::CherryMx3,
                DeviceKind::RogMouse => DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
            },
            vid: None,
            pid: None,
            state: if stale {
                BatteryState::NoResponse
            } else {
                BatteryState::Ready
            },
            percent: (!stale).then_some(percent),
            charging: (!stale).then_some(charging),
            detail: ReadingDetail::Ok,
            checked_at: Local::now(),
        },
        percent: Some(percent),
        charging: (!stale).then_some(charging),
        last_success: Some(Local::now()),
        is_stale: stale,
    }
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|err| io::Error::other(err.to_string()))?;
    png_writer
        .write_image_data(rgba)
        .map_err(|err| io::Error::other(err.to_string()))?;
    Ok(())
}

#[derive(Clone, Copy)]
struct HalfVisual {
    percent: Option<u8>,
    stale: bool,
    charging: bool,
}

impl HalfVisual {
    fn from_display(display: Option<&BatteryDisplay>) -> Self {
        match display {
            Some(d) => Self {
                percent: d.percent,
                stale: d.is_stale,
                charging: d.charging == Some(true) && !d.is_stale,
            },
            None => Self {
                percent: None,
                stale: true,
                charging: false,
            },
        }
    }

    fn is_low(self) -> bool {
        !self.stale && self.percent.is_some_and(|p| p <= 20)
    }
}

#[derive(Clone, Copy)]
struct Rgba {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Rgba {
    const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    const fn hex(rgb: u32, a: f32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a,
        }
    }

    fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    fn over(self, dst: Self) -> Self {
        let out_a = self.a + dst.a * (1.0 - self.a);
        if out_a <= 1e-5 {
            return Self::TRANSPARENT;
        }
        Self {
            r: (self.r * self.a + dst.r * dst.a * (1.0 - self.a)) / out_a,
            g: (self.g * self.a + dst.g * dst.a * (1.0 - self.a)) / out_a,
            b: (self.b * self.a + dst.b * dst.a * (1.0 - self.a)) / out_a,
            a: out_a,
        }
    }
}

fn cov(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

fn layer(dst: Rgba, sdf: f32, color: Rgba) -> Rgba {
    let c = cov(sdf);
    if c <= 0.0 {
        return dst;
    }
    Rgba {
        a: color.a * c,
        ..color
    }
    .over(dst)
}

fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh);
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn sd_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let (cx, cy) = c;
    let d0 = sd_segment(px, py, ax, ay, bx, by);
    let d1 = sd_segment(px, py, bx, by, cx, cy);
    let d2 = sd_segment(px, py, cx, cy, ax, ay);
    let dist = d0.min(d1).min(d2);

    let e0 = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
    let e1 = (cx - bx) * (py - by) - (cy - by) * (px - bx);
    let e2 = (ax - cx) * (py - cy) - (ay - cy) * (px - cx);
    let inside = (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
    if inside { -dist } else { dist }
}

fn sample_half(x: f32, y: f32, cx: f32, state: HalfVisual, is_keyboard: bool) -> Rgba {
    // Keep y in [46.3, 48.7] strictly transparent between capsule and lower glyph.
    if y < 46.2 {
        sample_capsule(x, y, cx, state)
    } else if y > 48.8 {
        sample_glyph(x, y, cx, state, is_keyboard)
    } else {
        Rgba::TRANSPARENT
    }
}

fn sample_capsule(x: f32, y: f32, cx: f32, state: HalfVisual) -> Rgba {
    let mut color = Rgba::TRANSPARENT;

    let dark_outer = if state.is_low() {
        Rgba::hex(0x7F1D1D, 0.96)
    } else {
        Rgba::hex(0x0F172A, 0.95)
    };
    let light_rim = if state.is_low() {
        Rgba::hex(0xFCA5A5, 1.0)
    } else if state.stale || state.percent.is_none() {
        Rgba::hex(0x94A3B8, 0.92)
    } else {
        Rgba::hex(0xF8FAFC, 1.0)
    };
    let well_bg = Rgba::hex(0x0F172A, 0.80);

    // 1. Terminal cap (top center of battery)
    let cap_outer = sd_rounded_box(x, y, cx, 4.0, 5.8, 2.6, 1.8);
    let cap_inner = sd_rounded_box(x, y, cx, 4.3, 4.2, 1.5, 1.0);
    color = layer(color, cap_outer, dark_outer);
    color = layer(color, cap_inner, light_rim);

    // 2. Dual-contrast battery capsule body (y: 5.8..45.4 -> center 25.6, hh = 19.8)
    let body_outer = sd_rounded_box(x, y, cx, 25.6, 12.6, 19.8, 5.4);
    let body_light = sd_rounded_box(x, y, cx, 25.6, 10.4, 17.6, 3.8);
    let body_well = sd_rounded_box(x, y, cx, 25.6, 8.2, 15.4, 2.4);
    color = layer(color, body_outer, dark_outer);
    color = layer(color, body_light, light_rim);
    color = layer(color, body_well, well_bg);

    // 3. Battery fill bar or unknown '?'
    if let Some(percent) = state.percent {
        let p = f32::from(percent.clamp(1, 100)) / 100.0;
        let max_h = 28.4f32;
        let fill_h = (max_h * p).max(4.6);
        let bottom = 39.8f32;
        let top = bottom - fill_h;
        let fill_cy = (top + bottom) * 0.5;
        let fill_sdf = sd_rounded_box(x, y, cx, fill_cy, 7.1, fill_h * 0.5, 1.8);

        let (top_col, bot_col) = if state.stale {
            (Rgba::hex(0xCBD5E1, 0.86), Rgba::hex(0x64748B, 0.86))
        } else if percent <= 20 {
            (Rgba::hex(0xF87171, 1.0), Rgba::hex(0xDC2626, 1.0))
        } else if percent <= 50 {
            (Rgba::hex(0xFBBF24, 1.0), Rgba::hex(0xD97706, 1.0))
        } else {
            (Rgba::hex(0x34D399, 1.0), Rgba::hex(0x16A34A, 1.0))
        };
        let grad_t = ((y - top) / fill_h.max(1.0)).clamp(0.0, 1.0);
        let fill_col = top_col.mix(bot_col, grad_t);
        color = layer(color, fill_sdf, fill_col);
    } else {
        // Crisp SDF question mark (no font dependency)
        let q_sdf = sd_question_mark(x, y, cx, 25.4);
        color = layer(color, q_sdf - 1.2, Rgba::hex(0x0F172A, 0.88));
        color = layer(color, q_sdf, Rgba::hex(0xF8FAFC, 1.0));
    }

    // 4. High-contrast haloed white lightning bolt when charging
    if state.charging {
        let bolt_sdf = sd_lightning_bolt(x, y, cx, 25.6);
        color = layer(color, bolt_sdf - 1.9, Rgba::hex(0x0F172A, 0.94));
        color = layer(color, bolt_sdf, Rgba::hex(0xFFFFFF, 1.0));
    }

    color
}

fn sd_lightning_bolt(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    // Upper triangle pointing down-left, lower triangle pointing down-right
    let t1 = sd_triangle(
        (x, y),
        (cx + 2.2, cy - 10.5),
        (cx - 5.2, cy + 1.0),
        (cx + 1.2, cy + 1.0),
    );
    let t2 = sd_triangle(
        (x, y),
        (cx - 1.2, cy - 1.0),
        (cx + 5.2, cy - 1.0),
        (cx - 2.2, cy + 10.5),
    );
    t1.min(t2)
}

fn sd_question_mark(x: f32, y: f32, cx: f32, cy: f32) -> f32 {
    let stroke = 1.65;
    // Smooth circular arc from 195 deg (left-slightly-up) over the top (270 deg) to 45 deg (lower-right)
    let acx = cx;
    let acy = cy - 4.5;
    let r = 3.55f32;
    let dx = x - acx;
    let dy = y - acy;
    let dist_center = (dx * dx + dy * dy).sqrt();
    // Angle in degrees [0, 360) clockwise from +x (since +y is down)
    let angle = dy.atan2(dx).to_degrees().rem_euclid(360.0);
    // Arc spans from 175° clockwise through 270° (top) to 42° (right-below center)
    let on_arc = angle >= 175.0 || angle <= 42.0;
    let arc_dist = if on_arc {
        (dist_center - r).abs()
    } else {
        let a0 = 175.0f32.to_radians();
        let a1 = 42.0f32.to_radians();
        let e0 = (acx + r * a0.cos(), acy + r * a0.sin());
        let e1 = (acx + r * a1.cos(), acy + r * a1.sin());
        ((x - e0.0).hypot(y - e0.1)).min((x - e1.0).hypot(y - e1.1))
    };

    // Smooth curved transition from arc end (42°) into vertical stem
    let a1 = 42.0f32.to_radians();
    let end_x = acx + r * a1.cos();
    let end_y = acy + r * a1.sin();
    let stem = sd_segment(x, y, end_x, end_y, cx, cy + 0.5).min(sd_segment(
        x,
        y,
        cx,
        cy + 0.5,
        cx,
        cy + 2.8,
    ));

    let body = arc_dist.min(stem) - stroke;
    let dot = sd_circle(x, y, cx, cy + 7.4, 1.85);
    body.min(dot)
}

fn sample_glyph(x: f32, y: f32, cx: f32, state: HalfVisual, is_keyboard: bool) -> Rgba {
    let mut color = Rgba::TRANSPARENT;
    let halo = Rgba::hex(0x0F172A, 0.94);
    let glyph_fill = if state.stale || state.percent.is_none() {
        Rgba::hex(0x94A3B8, 0.95)
    } else {
        Rgba::hex(0xF8FAFC, 1.0)
    };
    let cutout = Rgba::hex(0x0F172A, 0.92);

    if is_keyboard {
        // Wide horizontal rounded keyboard bar (y: 50.0..61.4, w: 23.6)
        let outer = sd_rounded_box(x, y, cx, 55.7, 12.2, 5.7, 3.2);
        let inner = sd_rounded_box(x, y, cx, 55.7, 10.2, 3.9, 2.0);
        color = layer(color, outer, halo);
        color = layer(color, inner, glyph_fill);

        // Subtle keycap indentations (3 dots top + spacebar slit bottom)
        let k1 = sd_rounded_box(x, y, cx - 5.6, 54.0, 1.6, 1.1, 0.5);
        let k2 = sd_rounded_box(x, y, cx, 54.0, 1.6, 1.1, 0.5);
        let k3 = sd_rounded_box(x, y, cx + 5.6, 54.0, 1.6, 1.1, 0.5);
        let space = sd_rounded_box(x, y, cx, 57.6, 5.5, 0.95, 0.45);
        color = layer(color, k1.min(k2).min(k3).min(space), cutout);
    } else {
        // Sleek upright mouse silhouette matching the brand logo proportions
        let outer = sd_rounded_box(x, y, cx, 55.7, 6.2, 6.4, 4.8);
        let inner = sd_rounded_box(x, y, cx, 55.7, 4.3, 4.6, 3.3);
        color = layer(color, outer, halo);
        color = layer(color, inner, glyph_fill);

        // Center scroll wheel tick + subtle button split
        let wheel = sd_rounded_box(x, y, cx, 53.6, 0.95, 1.8, 0.7);
        let split = sd_rounded_box(x, y, cx, 56.0, 4.2, 0.45, 0.2);
        color = layer(color, wheel.min(split), cutout);
    }

    color
}

#[cfg(test)]
mod tests {
    use chrono::Local;

    use super::*;
    use crate::protocol::{BatteryReading, BatteryState, DeviceModel, ReadingDetail};

    fn make_display(
        id: &str,
        kind: DeviceKind,
        state: BatteryState,
        percent: Option<u8>,
        charging: Option<bool>,
        is_stale: bool,
    ) -> BatteryDisplay {
        BatteryDisplay {
            reading: BatteryReading {
                id: id.into(),
                kind,
                model: match kind {
                    DeviceKind::CherryKeyboard => DeviceModel::CherryMx3,
                    DeviceKind::RogMouse => DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                },
                vid: None,
                pid: None,
                state,
                percent: if is_stale { None } else { percent },
                charging,
                detail: ReadingDetail::Ok,
                checked_at: Local::now(),
            },
            percent,
            charging,
            last_success: percent.map(|_| Local::now()),
            is_stale,
        }
    }

    #[test]
    fn select_display_prefers_lowest_fresh_then_lowest_stale_over_null_fresh() {
        let kb_high = make_display(
            "kb1",
            DeviceKind::CherryKeyboard,
            BatteryState::Ready,
            Some(85),
            Some(false),
            false,
        );
        let kb_low = make_display(
            "kb2",
            DeviceKind::CherryKeyboard,
            BatteryState::Ready,
            Some(22),
            Some(false),
            false,
        );
        let kbs = [kb_high, kb_low];
        let picked = select_display(&kbs, DeviceKind::CherryKeyboard).unwrap();
        assert_eq!(picked.percent, Some(22));

        let ms_placeholder = make_display(
            "rog-unavailable",
            DeviceKind::RogMouse,
            BatteryState::Disconnected,
            None,
            None,
            false,
        );
        let ms_stale_high = make_display(
            "ms1",
            DeviceKind::RogMouse,
            BatteryState::NoResponse,
            Some(68),
            None,
            true,
        );
        let ms_stale_low = make_display(
            "ms2",
            DeviceKind::RogMouse,
            BatteryState::Disconnected,
            Some(42),
            None,
            true,
        );
        let mice = [ms_placeholder, ms_stale_high, ms_stale_low];
        let picked_ms = select_display(&mice, DeviceKind::RogMouse).unwrap();
        assert_eq!(picked_ms.percent, Some(42));
        assert!(picked_ms.is_stale);

        let only_null = [make_display(
            "kb-none",
            DeviceKind::CherryKeyboard,
            BatteryState::Disconnected,
            None,
            None,
            false,
        )];
        assert!(select_display(&only_null, DeviceKind::CherryKeyboard).is_none());
    }

    #[test]
    fn low_battery_red_fill_is_visible_in_upper_capsule_and_separate_from_bottom_glyph() {
        let kb = make_display(
            "kb",
            DeviceKind::CherryKeyboard,
            BatteryState::Ready,
            Some(15),
            Some(false),
            false,
        );
        let ms = make_display(
            "ms",
            DeviceKind::RogMouse,
            BatteryState::Ready,
            Some(5),
            Some(false),
            false,
        );
        let rgba = render_rgba(Some(&kb), Some(&ms), 64);
        assert_eq!(rgba.len(), 64 * 64 * 4);

        let mut red_upper_left = 0usize;
        let mut red_upper_right = 0usize;
        let mut gutter_opaque = 0usize;
        let mut bottom_glyph_bright = 0usize;

        for y in 0..64usize {
            for x in 0..64usize {
                let i = (y * 64 + x) * 4;
                let (r, g, b, a) = (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]);
                if (6..45).contains(&y) && a > 200 && r > 180 && g < 110 && b < 110 {
                    if x < 32 {
                        red_upper_left += 1;
                    } else {
                        red_upper_right += 1;
                    }
                }
                if (47..=48).contains(&y) && a > 20 {
                    gutter_opaque += 1;
                }
                if (50..62).contains(&y) && a > 200 && r > 200 && g > 200 && b > 200 {
                    bottom_glyph_bright += 1;
                }
            }
        }

        assert!(
            red_upper_left >= 20,
            "expected clearly visible red pixels for 15% keyboard, got {red_upper_left}"
        );
        assert!(
            red_upper_right >= 12,
            "expected clearly visible red pixels for 5% mouse, got {red_upper_right}"
        );
        assert_eq!(
            gutter_opaque, 0,
            "upper battery capsule and lower device glyph must remain strictly separated"
        );
        assert!(
            bottom_glyph_bright >= 24,
            "expected bright separated device glyphs in lower zone, got {bottom_glyph_bright}"
        );
    }

    #[test]
    fn dual_contrast_border_remains_distinct_on_light_and_dark_taskbars() {
        let kb = make_display(
            "kb",
            DeviceKind::CherryKeyboard,
            BatteryState::Ready,
            Some(80),
            Some(false),
            false,
        );
        let ms = make_display(
            "ms",
            DeviceKind::RogMouse,
            BatteryState::Ready,
            Some(65),
            Some(false),
            false,
        );
        let rgba = render_rgba(Some(&kb), Some(&ms), 64);

        let mut dark_rim_pixels = 0usize;
        let mut light_rim_pixels = 0usize;
        for y in 6..45usize {
            for x in 2..62usize {
                let i = (y * 64 + x) * 4;
                let (r, g, b, a) = (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]);
                if a > 200 && r < 45 && g < 55 && b < 75 {
                    dark_rim_pixels += 1;
                }
                if a > 200 && r > 210 && g > 215 && b > 225 {
                    light_rim_pixels += 1;
                }
            }
        }
        assert!(
            dark_rim_pixels >= 80,
            "expected dark outer rim for Light taskbar visibility, got {dark_rim_pixels}"
        );
        assert!(
            light_rim_pixels >= 80,
            "expected bright inner rim for Dark taskbar visibility, got {light_rim_pixels}"
        );
    }

    #[test]
    fn unknown_state_renders_question_mark_without_panic_and_differs_from_normal() {
        let kb = make_display(
            "kb",
            DeviceKind::CherryKeyboard,
            BatteryState::Ready,
            Some(87),
            Some(false),
            false,
        );
        let unknown = render_rgba(None, None, 64);
        let normal = render_rgba(Some(&kb), None, 64);
        assert_ne!(unknown, normal);

        let mut white_center = 0usize;
        for y in 14..38usize {
            for x in 10..24usize {
                let i = (y * 64 + x) * 4;
                if rgba_is_white(&unknown[i..i + 4]) {
                    white_center += 1;
                }
            }
        }
        assert!(
            white_center >= 16,
            "expected crisp white '?' pixels in unknown capsule, got {white_center}"
        );
    }

    fn rgba_is_white(px: &[u8]) -> bool {
        px[3] > 200 && px[0] > 220 && px[1] > 220 && px[2] > 220
    }

    #[test]
    fn export_preview_set_writes_six_valid_128x128_pngs() {
        let dir = std::env::temp_dir().join("batterytool-test-tray-preview");
        let _ = fs::remove_dir_all(&dir);
        let files = export_preview_set(&dir).expect("export preview set");
        assert_eq!(files.len(), 6);
        for file in &files {
            let bytes = fs::read(file).unwrap();
            let bitmap = Bitmap::from_png(&bytes).expect("valid PNG");
            assert_eq!(bitmap.size(), (PREVIEW_SIZE, PREVIEW_SIZE));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "regenerates docs/tray/*.png preview assets"]
    fn regenerate_docs_tray_previews() {
        let out = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs")
            .join("tray");
        let files = export_preview_set(&out).expect("export docs/tray previews");
        assert_eq!(files.len(), 6);
    }
}
