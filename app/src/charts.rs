//! Battery charts drawn with GPUI paths. Lines and areas are painted on a canvas; labels are
//! ordinary text placed over it, so they use the system font and scale with it.

use crate::fmt::{bar_domain, runs};
use crate::theme::Palette;
use gpui::{
    AnyElement, Bounds, Hsla, IntoElement, LineCap, LineJoin, ParentElement, Path, PathBuilder, PathStyle, Pixels, Point, StrokeOptions,
    Styled, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, px, relative,
};
use lastclick_core::analysis::{Cycle, ForecastPoint};
use std::cell::Cell;
use std::rc::Rc;

pub const CHART_H: f32 = 140.0;
const TOP: f32 = 12.0;
const BOTTOM: f32 = 20.0;

/// One hourly history point; `x` is hours relative to now (0 = now).
#[derive(Clone, Copy, Debug)]
pub struct Pt {
    pub x: f64,
    pub v: Option<f64>,
    pub ch: bool,
}

pub struct LevelChart {
    pub x0: f64,
    pub x1: f64,
    pub past: Vec<Pt>,
    pub future: Vec<ForecastPoint>,
    pub low: u8,
    pub scrub: Option<u32>,
    pub ticks: Vec<(f64, String)>,
    /// Filled in at paint time so pointer events can be mapped to hours.
    pub bounds: Option<Rc<Cell<Bounds<Pixels>>>>,
}

fn y_of(v: f64) -> f32 {
    TOP + (1.0 - v as f32 / 100.0) * (CHART_H - TOP - BOTTOM)
}

fn stroke(width: f32) -> PathBuilder {
    PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

fn paint(window: &mut Window, b: Option<Path>, color: impl Into<gpui::Background>) {
    if let Some(p) = b {
        window.paint_path(p, color);
    }
}

fn hline(o: Point<Pixels>, w: f32, y: f32, width: f32, dash: Option<&[Pixels]>) -> Option<Path> {
    let mut b = stroke(width);
    if let Some(d) = dash {
        b = b.dash_array(d);
    }
    b.move_to(o + point(px(0.), px(y)));
    b.line_to(o + point(px(w), px(y)));
    b.build().ok()
}

fn vline(o: Point<Pixels>, x: f32, y0: f32, y1: f32, width: f32) -> Option<Path> {
    let mut b = stroke(width);
    b.move_to(o + point(px(x), px(y0)));
    b.line_to(o + point(px(x), px(y1)));
    b.build().ok()
}

/// A chart label on a halo of the chart background, so lines under it stay readable.
fn label(text: impl Into<gpui::SharedString>, color: Hsla, halo: Hsla) -> gpui::Div {
    div()
        .absolute()
        .px(px(2.))
        .rounded(px(3.))
        .bg(halo.opacity(0.85))
        .text_size(px(10.))
        .line_height(px(12.))
        .text_color(color)
        .child(text.into())
}

impl LevelChart {
    pub fn render(self, p: &Palette) -> AnyElement {
        let LevelChart { x0, x1, past, future, low, scrub, ticks, bounds } = self;
        let span = x1 - x0;
        let pal = *p;
        let tick_list = ticks.clone();
        let painter = canvas(
            move |b, _, _| {
                if let Some(cell) = &bounds {
                    cell.set(b);
                }
            },
            move |b, (), window, _| {
                let o = b.origin;
                let w: f32 = b.size.width.into();
                let x_of = |x: f64| ((x - x0) / span) as f32 * w;
                // Charging periods.
                let mut i = 0;
                while i < past.len() {
                    if !past[i].ch {
                        i += 1;
                        continue;
                    }
                    let mut j = i;
                    while j + 1 < past.len() && past[j + 1].ch {
                        j += 1;
                    }
                    let a = x_of(past[i].x - 1.0).max(0.0);
                    let width = (x_of(past[j].x) - a).max(2.0);
                    window.paint_quad(fill(
                        Bounds { origin: o + point(px(a), px(TOP)), size: gpui::size(px(width), px(CHART_H - TOP - BOTTOM)) },
                        pal.charge.opacity(0.18),
                    ));
                    i = j + 1;
                }
                for v in [0.0, 50.0, 100.0] {
                    paint(window, hline(o, w, y_of(v), 1.0, None), pal.line);
                }
                for (x, _) in &tick_list {
                    paint(window, vline(o, x_of(*x), TOP, CHART_H - BOTTOM, 1.0), pal.line);
                }
                paint(window, hline(o, w, y_of(low as f64), 1.0, Some(&[px(3.), px(3.)])), pal.warn);
                // History, broken at unknown hours with a faint connector.
                let series: Vec<(f64, Option<f64>)> = past.iter().map(|q| (q.x, q.v)).collect();
                let segs = runs(&series);
                for (k, r) in segs.iter().enumerate() {
                    if k > 0 {
                        let a = segs[k - 1][segs[k - 1].len() - 1];
                        let mut g = stroke(1.0).dash_array(&[px(2.), px(3.)]);
                        g.move_to(o + point(px(x_of(a.0)), px(y_of(a.1))));
                        g.line_to(o + point(px(x_of(r[0].0)), px(y_of(r[0].1))));
                        paint(window, g.build().ok(), pal.text_3);
                    }
                    if r.len() < 2 {
                        let c = o + point(px(x_of(r[0].0)), px(y_of(r[0].1)));
                        window.paint_quad(
                            fill(Bounds { origin: c - point(px(1.5), px(1.5)), size: gpui::size(px(3.), px(3.)) }, pal.accent)
                                .corner_radii(px(1.5)),
                        );
                        continue;
                    }
                    let mut area = PathBuilder::fill();
                    area.move_to(o + point(px(x_of(r[0].0)), px(y_of(0.0))));
                    for &(x, v) in r {
                        area.line_to(o + point(px(x_of(x)), px(y_of(v))));
                    }
                    area.line_to(o + point(px(x_of(r[r.len() - 1].0)), px(y_of(0.0))));
                    area.close();
                    let grad = linear_gradient(
                        180.,
                        linear_color_stop(pal.accent.opacity(0.32), 0.),
                        linear_color_stop(pal.accent.opacity(0.), 1.),
                    );
                    paint(window, area.build().ok(), grad);
                    let mut line = stroke(2.0);
                    line.move_to(o + point(px(x_of(r[0].0)), px(y_of(r[0].1))));
                    for &(x, v) in &r[1..] {
                        line.line_to(o + point(px(x_of(x)), px(y_of(v))));
                    }
                    paint(window, line.build().ok(), pal.accent);
                }
                // Forecast: likely range and central estimate.
                if future.len() > 1 {
                    let mut band = PathBuilder::fill();
                    band.move_to(o + point(px(x_of(future[0].f as f64)), px(y_of(future[0].hi))));
                    for q in &future[1..] {
                        band.line_to(o + point(px(x_of(q.f as f64)), px(y_of(q.hi))));
                    }
                    for q in future.iter().rev() {
                        band.line_to(o + point(px(x_of(q.f as f64)), px(y_of(q.lo))));
                    }
                    band.close();
                    paint(window, band.build().ok(), pal.accent.opacity(0.14));
                    let mut line = stroke(2.0).dash_array(&[px(4.), px(4.)]);
                    line.move_to(o + point(px(x_of(future[0].f as f64)), px(y_of(future[0].v))));
                    for q in &future[1..] {
                        line.line_to(o + point(px(x_of(q.f as f64)), px(y_of(q.v))));
                    }
                    paint(window, line.build().ok(), pal.accent);
                }
                if x1 > 0.0 {
                    paint(window, vline(o, x_of(0.0), TOP - 6.0, CHART_H - BOTTOM, 1.0), pal.text_2);
                }
                if let Some(f) = scrub {
                    let x = x_of(f as f64);
                    paint(window, vline(o, x, TOP - 6.0, CHART_H - BOTTOM, 1.0), pal.text);
                    let v = future.get(f as usize).map_or(0.0, |q| q.v);
                    let c = o + point(px(x), px(y_of(v)));
                    window.paint_quad(
                        fill(Bounds { origin: c - point(px(6.), px(6.)), size: gpui::size(px(12.), px(12.)) }, pal.accent)
                            .corner_radii(px(6.)),
                    );
                    window.paint_quad(
                        fill(Bounds { origin: c - point(px(3.5), px(3.5)), size: gpui::size(px(7.), px(7.)) }, pal.surface)
                            .corner_radii(px(3.5)),
                    );
                }
            },
        )
        .size_full();

        let frac = |x: f64| ((x - x0) / span) as f32;
        let mut el = div()
            .relative()
            .w_full()
            .h(px(CHART_H))
            .rounded(px(10.))
            .bg(pal.sunken)
            .overflow_hidden()
            .child(painter)
            .child(label("100%", pal.text_3, pal.sunken).right(px(4.)).top(px(y_of(100.0) + 1.0)))
            .child(label("50%", pal.text_3, pal.sunken).right(px(4.)).top(px(y_of(50.0) - 13.0)))
            .child(
                label(format!("{low}% alert"), pal.warn, pal.sunken)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .left(px(4.))
                    .top(px(y_of(low as f64) - 14.0)),
            );
        for (x, l) in ticks {
            el = el.child(label(l, pal.text_3, pal.sunken).left(relative(frac(x))).ml(px(3.)).bottom(px(4.)));
        }
        if x1 > 0.0 {
            el = el.child(
                label("Now", pal.text_2, pal.sunken)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .left(relative(frac(0.0)))
                    .ml(px(-26.))
                    .top(px(0.)),
            );
        }
        el.into_any_element()
    }
}

/// Hours of use per full charge, one bar per measured discharge, with the first-charges baseline.
pub fn bars(cycles: &[Cycle], base: f64, p: &Palette, first_label: String) -> AnyElement {
    const H: f32 = 132.0;
    const T: f32 = 10.0;
    const B: f32 = 20.0;
    let hours: Vec<f64> = cycles.iter().map(|c| c.h).collect();
    let (lo, hi) = bar_domain(&hours, base);
    let y = move |v: f64| T + (1.0 - ((v - lo) / (hi - lo)) as f32) * (H - T - B);
    let pal = *p;
    let n = hours.len();
    let hs = hours.clone();
    let painter = canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let o = b.origin;
            let w: f32 = b.size.width.into();
            for v in [lo, (lo + hi) / 2.0, hi] {
                paint(window, hline(o, w, y(v), 1.0, None), pal.line);
            }
            let bw = w / n as f32;
            for (i, h) in hs.iter().enumerate() {
                let top = y(*h);
                let color = if i + 5 >= n { pal.accent } else { pal.accent.opacity(0.35) };
                window.paint_quad(
                    fill(
                        Bounds {
                            origin: o + point(px(i as f32 * bw + 1.0), px(top)),
                            size: gpui::size(px((bw - 2.0).max(1.0)), px((y(lo) - top).max(0.0))),
                        },
                        color,
                    )
                    .corner_radii(px(1.5)),
                );
            }
            paint(window, hline(o, w, y(base), 1.2, Some(&[px(4.), px(3.)])), pal.text_2);
        },
    )
    .size_full();
    let mut el = div().relative().w_full().h(px(H)).rounded(px(10.)).bg(pal.sunken).overflow_hidden().child(painter);
    // Bars are drawn first, so the axis labels sit on top with a halo.
    el = el
        .child(label(format!("{} h", hi.round()), pal.text_3, pal.sunken).left(px(4.)).top(px(y(hi) + 1.0)))
        .child(label(format!("{} h", lo.round()), pal.text_3, pal.sunken).left(px(4.)).top(px(y(lo) - 13.0)))
        .child(label(first_label, pal.text_3, pal.sunken).left(px(2.)).bottom(px(4.)))
        .child(label("Latest", pal.text_3, pal.sunken).right(px(2.)).bottom(px(4.)));
    el.into_any_element()
}

/// The level ring in the Now tab.
pub fn ring(level: u8, color: Hsla, track: Hsla, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let r = size / 2.0 - 8.0;
            let c = b.origin + point(px(size / 2.0), px(size / 2.0));
            let circle = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                let mut p = stroke(9.0);
                let at = |a: f32| c + point(px(r * a.sin()), px(-r * a.cos()));
                p.move_to(at(from));
                // Arcs above half a turn are drawn in two pieces to stay unambiguous.
                let mid = (from + to) / 2.0;
                for end in [mid, to] {
                    p.arc_to(point(px(r), px(r)), px(0.), false, true, at(end));
                }
                paint(window, p.build().ok(), color);
            };
            let tau = std::f32::consts::TAU;
            circle(0.0, tau * 0.999, track, window);
            if level > 0 {
                circle(0.0, tau * (level.min(100) as f32 / 100.0).min(0.999), color, window);
            }
        },
    )
    .w(px(size))
    .h(px(size))
}

/// Circular arrow for the refresh button.
pub fn refresh_glyph(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let c = b.origin + point(px(8.), px(8.));
            let r = 5.5;
            let at = |deg: f32| {
                let a = deg.to_radians();
                c + point(px(r * a.cos()), px(r * a.sin()))
            };
            let mut p = stroke(1.6);
            p.move_to(at(-60.));
            p.arc_to(point(px(r), px(r)), px(0.), false, true, at(110.));
            p.arc_to(point(px(r), px(r)), px(0.), false, true, at(230.));
            paint(window, p.build().ok(), color);
            // Arrow head at the start of the arc, pointing along it.
            let tip = at(-60.);
            let mut h = PathBuilder::fill();
            h.move_to(tip + point(px(1.2), px(-3.6)));
            h.line_to(tip + point(px(2.6), px(1.4)));
            h.line_to(tip + point(px(-2.4), px(0.6)));
            h.close();
            paint(window, h.build().ok(), color);
        },
    )
    .size(px(16.))
}

/// Lightning bolt for charging.
pub fn bolt_glyph(color: Hsla, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let k = size / 16.0;
            let o = b.origin;
            let q = |x: f32, y: f32| o + point(px(x * k), px(y * k));
            let mut p = PathBuilder::fill();
            p.move_to(q(9.5, 1.0));
            p.line_to(q(3.0, 9.0));
            p.line_to(q(7.5, 9.0));
            p.line_to(q(6.5, 15.0));
            p.line_to(q(13.0, 7.0));
            p.line_to(q(8.5, 7.0));
            p.close();
            paint(window, p.build().ok(), color);
        },
    )
    .size(px(size))
}
