//! Tray icon rasterizer. Draws the approved 16-unit designs at the system small-icon size
//! (16, 20, 24 or 32 px), so every scale gets crisp pixels instead of a resampled bitmap.

use ab_glyph::{Font, FontVec, OutlineCurve};
use steelmouse_core::settings::TrayStyle;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Level { level: u8, charging: bool, asleep: bool },
    NoMouse,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub style: TrayStyle,
    pub look: Look,
    pub low: u8,
    pub critical: u8,
    pub color: bool,
    pub light_taskbar: bool,
}

struct Palette {
    ink: Color,
    knockout: Color,
    muted: Color,
    track: Color,
    good: Color,
    warn: Color,
    crit: Color,
    charge: Color,
}

fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

fn palette(light: bool) -> Palette {
    if light {
        Palette {
            ink: rgb(0x151722),
            knockout: rgb(0xeef0f5),
            muted: rgb(0x62677b),
            track: Color::from_rgba8(16, 20, 36, 43),
            good: rgb(0x11804f),
            warn: rgb(0x9a5f08),
            crit: rgb(0xc73535),
            charge: rgb(0x0f74b3),
        }
    } else {
        Palette {
            ink: rgb(0xeceef4),
            knockout: rgb(0x1d1e25),
            muted: rgb(0x8a8fa2),
            track: Color::from_rgba8(255, 255, 255, 38),
            good: rgb(0x5bd6a0),
            warn: rgb(0xf2b84b),
            crit: rgb(0xff7070),
            charge: rgb(0x5cc8ff),
        }
    }
}

/// Mouse outline, 16-unit grid: M8 1.5c-2.9 0-4.5 1.9-4.5 4.6v3.9c0 2.8 1.75 4.5 4.5 4.5
/// s4.5-1.7 4.5-4.5V6.1c0-2.7-1.6-4.6-4.5-4.6Z
fn body() -> Path {
    let mut p = PathBuilder::new();
    p.move_to(8.0, 1.5);
    p.cubic_to(5.1, 1.5, 3.5, 3.4, 3.5, 6.1);
    p.line_to(3.5, 10.0);
    p.cubic_to(3.5, 12.8, 5.25, 14.5, 8.0, 14.5);
    p.cubic_to(10.8, 14.5, 12.5, 12.8, 12.5, 10.0);
    p.line_to(12.5, 6.1);
    p.cubic_to(12.5, 3.4, 10.9, 1.5, 8.0, 1.5);
    p.close();
    p.finish().unwrap()
}

/// Inner gauge clip: M8 2.25c-2.4 0-3.75 1.6-3.75 3.85v3.9c0 2.35 1.45 3.75 3.75 3.75
/// s3.75-1.4 3.75-3.75V6.1c0-2.25-1.35-3.85-3.75-3.85Z
fn gauge() -> Path {
    let mut p = PathBuilder::new();
    p.move_to(8.0, 2.25);
    p.cubic_to(5.6, 2.25, 4.25, 3.85, 4.25, 6.1);
    p.line_to(4.25, 10.0);
    p.cubic_to(4.25, 12.35, 5.7, 13.75, 8.0, 13.75);
    p.cubic_to(10.35, 13.75, 11.75, 12.35, 11.75, 10.0);
    p.line_to(11.75, 6.1);
    p.cubic_to(11.75, 3.85, 10.4, 2.25, 8.0, 2.25);
    p.close();
    p.finish().unwrap()
}

/// Bolt: M1.9 0 0 3h1.4L.8 5.6 3.2 2.3H1.8L2.9 0Z, placed with `t`.
fn bolt(t: Transform) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(1.9, 0.0);
    p.line_to(0.0, 3.0);
    p.line_to(1.4, 3.0);
    p.line_to(0.8, 5.6);
    p.line_to(3.2, 2.3);
    p.line_to(1.8, 2.3);
    p.line_to(2.9, 0.0);
    p.close();
    p.finish().unwrap().transform(t).unwrap()
}

fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(x0, y0);
    p.line_to(x1, y1);
    p.finish().unwrap()
}

fn arc(cx: f32, cy: f32, r: f32, fraction: f32) -> Option<Path> {
    if fraction <= 0.0 {
        return None;
    }
    let steps = 96;
    let n = ((steps as f32 * fraction).ceil() as usize).max(1);
    let mut p = PathBuilder::new();
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * fraction * i as f32 / n as f32;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
    }
    p.finish()
}

fn paint(c: Color, alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    let mut c = c;
    c.apply_opacity(alpha);
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

/// Render `spec` at `size` px. `font` is needed for the number style; without it the mouse is drawn.
pub fn render(spec: &Spec, size: u32, font: Option<&FontVec>) -> Pixmap {
    let mut pm = Pixmap::new(size, size).unwrap();
    let k = size as f32 / 16.0;
    let t = Transform::from_scale(k, k);
    let pal = palette(spec.light_taskbar);

    let (level, charging, asleep) = match spec.look {
        Look::NoMouse => {
            pm.stroke_path(&body(), &paint(pal.ink, 0.55), &stroke(1.5), t, None);
            let slash = line(3.0, 2.5, 13.0, 13.5);
            pm.stroke_path(&slash, &paint(pal.knockout, 1.0), &stroke(3.5), t, None);
            pm.stroke_path(&slash, &paint(pal.ink, 1.0), &stroke(1.5), t, None);
            return pm;
        }
        Look::Level { level, charging, asleep } => (level.min(100), charging, asleep),
    };
    let alpha = if asleep { 0.55 } else { 1.0 };
    let level_color = |force: bool| {
        if !spec.color && !force {
            pal.ink
        } else if charging {
            pal.charge
        } else if level <= spec.critical {
            pal.crit
        } else if level <= spec.low {
            pal.warn
        } else {
            pal.good
        }
    };
    let alert = !charging && !asleep && level <= spec.low;
    let outline = if alert { level_color(true) } else { pal.ink };

    match (spec.style, font) {
        (TrayStyle::Number, Some(font)) => {
            let hot = charging || level <= spec.low;
            let color = if hot { level_color(true) } else { pal.ink };
            let (px, baseline, spacing) = if level >= 100 { (9.0, 11.6, -0.7) } else { (13.0, 12.7, -0.6) };
            draw_text(&mut pm, font, &level.to_string(), px * k, baseline * k, spacing * k, paint(color, alpha));
        }
        (TrayStyle::Ring, _) => {
            let track = PathBuilder::from_circle(8.0, 8.0, 6.0);
            if let Some(track) = track {
                pm.stroke_path(&track, &paint(pal.track, alpha), &stroke(2.0), t, None);
            }
            let fill = if asleep { pal.muted } else { level_color(false) };
            if let Some(a) = arc(8.0, 8.0, 6.0, level as f32 / 100.0) {
                pm.stroke_path(&a, &paint(fill, alpha), &stroke(2.0), t, None);
            }
            if charging {
                pm.fill_path(&bolt(Transform::from_translate(6.4, 5.2)), &paint(pal.charge, alpha), FillRule::Winding, t, None);
            } else {
                // Rounded bar 6.75,5.25 2.5x5.5: a round-capped stroke is the same shape.
                pm.stroke_path(&line(8.0, 6.5, 8.0, 9.5), &paint(outline, alpha), &stroke(2.5), t, None);
            }
        }
        _ => {
            // Mouse: the body is the gauge.
            let fill = if asleep { pal.muted } else { level_color(false) };
            let top = 13.75 - 11.5 * level as f32 / 100.0;
            if let Some(mut mask) = Mask::new(size, size) {
                mask.fill_path(&gauge(), FillRule::Winding, true, t);
                let r = Rect::from_xywh(3.0, top, 10.0, 16.0 - top).unwrap();
                pm.fill_rect(r, &paint(fill, alpha), t, Some(&mask));
            }
            pm.stroke_path(&body(), &paint(outline, alpha), &stroke(1.5), t, None);
            pm.stroke_path(&line(8.0, 1.9, 8.0, 5.0), &paint(outline, alpha), &stroke(1.5), t, None);
            if charging {
                let b = bolt(Transform::from_scale(1.1, 1.1).post_translate(6.25, 6.3));
                pm.stroke_path(&b, &paint(pal.knockout, alpha), &stroke(0.7), t, None);
                pm.fill_path(&b, &paint(pal.ink, alpha), FillRule::Winding, t, None);
            }
        }
    }
    pm
}

/// Draw `text` centred horizontally with CSS-like sizing: `px` is the em size.
fn draw_text(pm: &mut Pixmap, font: &FontVec, text: &str, px: f32, baseline: f32, spacing: f32, paint: Paint) {
    let f = px / font.units_per_em().unwrap_or(2048.0);
    let ids: Vec<_> = text.chars().map(|c| font.glyph_id(c)).collect();
    let width = ids.iter().map(|&g| font.h_advance_unscaled(g) * f).sum::<f32>() + spacing * ids.len().saturating_sub(1) as f32;
    let mut x = (pm.width() as f32 - width) / 2.0;
    let mut pb = PathBuilder::new();
    for g in ids {
        if let Some(o) = font.outline(g) {
            let pt = |p: ab_glyph::Point| (x + p.x * f, baseline - p.y * f);
            let mut last: Option<ab_glyph::Point> = None;
            for c in &o.curves {
                let (start, end) = match *c {
                    OutlineCurve::Line(a, b) | OutlineCurve::Quad(a, _, b) | OutlineCurve::Cubic(a, _, _, b) => (a, b),
                };
                if last != Some(start) {
                    if last.is_some() {
                        pb.close();
                    }
                    let (sx, sy) = pt(start);
                    pb.move_to(sx, sy);
                }
                match *c {
                    OutlineCurve::Line(_, b) => {
                        let (bx, by) = pt(b);
                        pb.line_to(bx, by);
                    }
                    OutlineCurve::Quad(_, c1, b) => {
                        let ((cx, cy), (bx, by)) = (pt(c1), pt(b));
                        pb.quad_to(cx, cy, bx, by);
                    }
                    OutlineCurve::Cubic(_, c1, c2, b) => {
                        let ((c1x, c1y), (c2x, c2y), (bx, by)) = (pt(c1), pt(c2), pt(b));
                        pb.cubic_to(c1x, c1y, c2x, c2y, bx, by);
                    }
                }
                last = Some(end);
            }
            if last.is_some() {
                pb.close();
            }
        }
        x += font.h_advance_unscaled(g) * f + spacing;
    }
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// Straight RGBA for `tauri::image::Image`.
pub fn rgba(pm: &Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// Bold system font for the number style.
pub fn load_font() -> Option<FontVec> {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()).join("Fonts");
    ["segoeuib.ttf", "seguisb.ttf", "arialbd.ttf"]
        .iter()
        .find_map(|f| std::fs::read(dir.join(f)).ok())
        .and_then(|bytes| FontVec::try_from_vec(bytes).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(style: TrayStyle, look: Look) -> Spec {
        Spec { style, look, low: 20, critical: 10, color: true, light_taskbar: false }
    }

    fn opaque_pixels(pm: &Pixmap) -> usize {
        pm.pixels().iter().filter(|p| p.alpha() > 128).count()
    }

    #[test]
    fn gauge_fill_grows_with_level() {
        let at = |level| {
            let pm = render(&spec(TrayStyle::Mouse, Look::Level { level, charging: false, asleep: false }), 32, None);
            pm.pixels().iter().filter(|p| p.demultiply().green() > 150 && p.demultiply().red() < 140 && p.alpha() > 128).count()
        };
        assert!(at(25) < at(50) && at(50) < at(90), "{} {} {}", at(25), at(50), at(90));
    }

    #[test]
    fn low_level_tints_the_outline() {
        let pm = render(&spec(TrayStyle::Mouse, Look::Level { level: 15, charging: false, asleep: false }), 16, None);
        // Top of the outline (8, 1.5) at 16 px is amber, not ink.
        let p = pm.pixel(8, 1).unwrap().demultiply();
        assert!(p.red() > 200 && p.blue() < 120, "{p:?}");
    }

    #[test]
    fn number_style_draws_digits_with_a_font() {
        let Some(font) = test_font() else { return };
        let s = spec(TrayStyle::Number, Look::Level { level: 64, charging: false, asleep: false });
        let pm = render(&s, 32, Some(&font));
        assert!(opaque_pixels(&pm) > 60);
        let s100 = spec(TrayStyle::Number, Look::Level { level: 100, charging: false, asleep: false });
        let pm = render(&s100, 16, Some(&font));
        let cols: Vec<u32> = (0..16).filter(|&x| (0..16).any(|y| pm.pixel(x, y).unwrap().alpha() > 100)).collect();
        assert!(cols.len() <= 15 && cols.len() >= 8, "100 fits inside 16 px: {cols:?}");
    }

    fn test_font() -> Option<FontVec> {
        load_font().or_else(|| {
            ["/System/Library/Fonts/Supplemental/Arial Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"]
                .iter()
                .find_map(|p| std::fs::read(p).ok())
                .and_then(|b| FontVec::try_from_vec(b).ok())
        })
    }

    #[test]
    fn every_style_and_state_draws_something_at_every_size() {
        let looks = [
            Look::Level { level: 64, charging: false, asleep: false },
            Look::Level { level: 100, charging: true, asleep: false },
            Look::Level { level: 8, charging: false, asleep: false },
            Look::Level { level: 64, charging: false, asleep: true },
            Look::NoMouse,
        ];
        for style in [TrayStyle::Mouse, TrayStyle::Number, TrayStyle::Ring] {
            for look in looks {
                for light in [false, true] {
                    for size in [16, 20, 24, 32] {
                        let s = Spec { light_taskbar: light, ..spec(style, look) };
                        let pm = render(&s, size, None);
                        assert!(opaque_pixels(&pm) > (size * size / 20) as usize, "{style:?} {look:?} {size}");
                        assert_eq!(rgba(&pm).len(), (size * size * 4) as usize);
                    }
                }
            }
        }
    }
}
