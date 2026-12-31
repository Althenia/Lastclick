//! The tray flyout: Now, History, Health and Settings, drawn with GPUI.

use crate::backend::{Backend, View};
use crate::charts::{self, LevelChart, Pt};
use crate::fmt::{ago, cap, date, hm, month_year, next_nights, ticks};
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, FocusHandle, FontWeight, Hsla, Image, ImageFormat, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Render, Role, SharedString, Stateful, Toggled,
    Window, actions, div, img, prelude::*, px,
};
use lastclick_core::analysis::{Clock, ForecastPoint, crossing};
use lastclick_core::protocol::Connection;
use lastclick_core::settings::{Settings, TrayStyle};
use lastclick_core::snapshot::Status;
use lastclick_core::text::{at_hours, day_name, dur, when};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

actions!(lastclick, [FocusNext, FocusPrev, Close]);

pub const WIDTH: f32 = 388.0;
pub const HEIGHT: f32 = 620.0;
/// The Windows UI font. Other systems (the development Mac) use their own UI font.
const FONT: &str = if cfg!(windows) { "Segoe UI" } else { ".SystemUIFont" };
const MARK_PNG: &[u8] = include_bytes!("../icons/128x128.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Now,
    History,
    Health,
    Settings,
}

impl Tab {
    pub fn parse(s: &str) -> Tab {
        match s {
            "history" => Tab::History,
            "health" => Tab::Health,
            "settings" => Tab::Settings,
            _ => Tab::Now,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Tab::Now => "Now",
            Tab::History => "History",
            Tab::Health => "Health",
            Tab::Settings => "Settings",
        }
    }
}

#[derive(Clone)]
struct Note {
    text: String,
    err: bool,
}

impl Note {
    fn ok(text: impl Into<String>) -> Option<Note> {
        Some(Note { text: text.into(), err: false })
    }
    fn err(text: impl Into<String>) -> Option<Note> {
        Some(Note { text: text.into(), err: true })
    }
}

const RANGES: [(&str, u32); 3] = [("24 hours", 24), ("7 days", 168), ("30 days", 720)];

pub struct Flyout {
    backend: Arc<dyn Backend>,
    clock: Box<dyn Clock>,
    /// The harness freezes time at the snapshot; the app uses the wall clock.
    frozen: bool,
    view: View,
    tab: Tab,
    focus: FocusHandle,
    tab_focus: [FocusHandle; 4],
    meta: Option<Note>,
    busy: bool,
    scrub: u32,
    dragging: bool,
    chart: Rc<Cell<Bounds<Pixels>>>,
    range: usize,
    how_open: bool,
    confirm_reset: bool,
    start_note: Option<Note>,
    data_note: Option<Note>,
    analyze_note: Option<Note>,
    preview: Vec<Arc<Image>>,
    preview_key: Option<String>,
    mark: Arc<Image>,
}

impl Flyout {
    pub fn new(backend: Arc<dyn Backend>, view: View, tab: Tab, clock: Box<dyn Clock>, frozen: bool, cx: &mut Context<Self>) -> Self {
        if !frozen {
            // Keep "updated 4 min ago" current while the flyout is open.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(30)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let mut f = Flyout {
            backend,
            clock,
            frozen,
            view,
            tab,
            focus: cx.focus_handle(),
            tab_focus: std::array::from_fn(|i| cx.focus_handle().tab_index(i as isize + 1).tab_stop(i == 0)),
            meta: None,
            busy: false,
            scrub: 9,
            dragging: false,
            chart: Rc::new(Cell::new(Bounds::default())),
            range: 1,
            how_open: false,
            confirm_reset: false,
            start_note: None,
            data_note: None,
            analyze_note: None,
            preview: Vec::new(),
            preview_key: None,
            mark: Arc::new(Image::from_bytes(ImageFormat::Png, MARK_PNG.to_vec())),
        };
        f.scrub = next_nights(f.view.snap.now, &*f.clock).first().map_or(9, |n| n.0);
        f
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn close(&self) {
        self.backend.close_flyout();
    }

    pub fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn now(&self) -> i64 {
        if self.frozen { self.view.snap.now } else { chrono::Utc::now().timestamp() }
    }

    fn pal(&self) -> Palette {
        Palette::new(self.view.light)
    }

    /// Run a backend call off the UI thread, then apply its result.
    fn call<R: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&dyn Backend) -> R + Send + 'static,
        then: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
    ) {
        let b = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { f(&*b) }).await;
            let _ = this.update(cx, |s, cx| {
                then(s, r, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>, patch: impl FnOnce(&mut Settings)) {
        let mut s = self.view.snap.settings.clone();
        patch(&mut s);
        // Show the choice at once; the backend's answer replaces it.
        self.view.snap.settings = s.clone();
        cx.notify();
        self.call(cx, move |b| b.save_settings(s), |me, v, _| me.view = v);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.meta = Some(Note { text: "Checking…".into(), err: false });
        cx.notify();
        self.call(
            cx,
            |b| b.refresh(),
            |me, v, cx| {
                me.busy = false;
                me.meta = match v.snap.status {
                    Status::Asleep => Note::err("Couldn’t reach the mouse. Move it to wake it, then refresh."),
                    Status::None => Note::err("Still no mouse found · checked just now"),
                    _ => None,
                };
                me.view = v;
                if me.meta.is_some() {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_secs(6)).await;
                        let _ = this.update(cx, |me, cx| {
                            if !me.busy {
                                me.meta = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            },
        );
    }

    fn analyze(&mut self, cx: &mut Context<Self>) {
        self.analyze_note = Note::ok("Scanning SteelSeries devices…");
        cx.notify();
        self.call(
            cx,
            |b| b.analyze(),
            |me, r, _| {
                me.analyze_note = match r {
                    Ok(path) => Note::ok(format!(
                        "Saved {}. Attach it to an issue at github.com/yurtemre7/steel-mouse to add your mouse.",
                        file_name(&path)
                    )),
                    Err(e) => Note::err(e),
                }
            },
        );
    }

    fn tabs(&self) -> Vec<Tab> {
        let s = &self.view.snap;
        if s.status == Status::None && s.records == 0 {
            vec![Tab::Now, Tab::Settings]
        } else {
            vec![Tab::Now, Tab::History, Tab::Health, Tab::Settings]
        }
    }

    fn current(&self) -> Tab {
        if self.tabs().contains(&self.tab) { self.tab } else { Tab::Now }
    }

    fn hist(&self) -> Vec<Pt> {
        let h = &self.view.snap.hours;
        let n = h.len() as f64;
        h.iter().enumerate().map(|(k, b)| Pt { x: k as f64 - (n - 1.0), v: b.v, ch: b.ch }).collect()
    }

    fn fc(&self) -> &[ForecastPoint] {
        self.view.snap.forecast.as_deref().unwrap_or(&[])
    }

    fn when_h(&self, h: f64) -> String {
        let now = self.view.snap.now;
        when(at_hours(now, h), now, &*self.clock)
    }

    // ---- Small parts -----------------------------------------------------------------------

    fn button(&self, id: impl Into<ElementId>, text: impl Into<SharedString>, kind: Btn) -> Stateful<Div> {
        let p = self.pal();
        let (bg, fg, border, hover) = match kind {
            Btn::Primary => (p.accent, p.accent_ink, p.accent, p.accent.opacity(0.88)),
            Btn::Normal => (p.raised, p.text, p.line_2, p.raised_2),
            Btn::Danger => (p.raised, p.crit, p.line_2, p.raised_2),
        };
        let text = text.into();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(text.clone())
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .h(px(32.))
            .px(px(14.))
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .focus_visible(move |d| d.border_2().border_color(p.accent))
            .child(text)
    }

    fn seg<T: Copy + PartialEq + 'static>(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        label: &'static str,
        options: &[(T, String)],
        value: T,
        pick: impl Fn(&mut Self, T, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let p = self.pal();
        let mut row = div().flex().gap(px(4.)).p(px(4.)).bg(p.sunken).rounded(px(10.)).border_1().border_color(p.line);
        for (i, (v, text)) in options.iter().enumerate() {
            let on = *v == value;
            let v = *v;
            let pick = pick.clone();
            row = row.child(
                div()
                    .id((id, i))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{label}: {text}")))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .tab_index(0)
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .text_color(if on { p.text } else { p.text_2 })
                    .when(on, |d| d.bg(p.seg_on).shadow_xs())
                    .hover(move |d| d.text_color(p.text))
                    .focus_visible(move |d| d.border_2().border_color(p.accent))
                    .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| pick(me, v, cx)))
                    .child(text.clone()),
            );
        }
        row
    }

    fn switch(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        label: &str,
        help: Option<String>,
        on: bool,
        toggle: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = self.pal();
        let track = div()
            .flex_none()
            .w(px(40.))
            .h(px(22.))
            .rounded(px(11.))
            .border_1()
            .border_color(if on { p.accent } else { p.text_3 })
            .bg(if on { p.accent } else { gpui::transparent_black() })
            .relative()
            .child(
                div()
                    .absolute()
                    .top(px(if on { 3. } else { 4. }))
                    .left(px(if on { 21. } else { 4. }))
                    .size(px(if on { 14. } else { 12. }))
                    .rounded(px(7.))
                    .bg(if on { p.accent_ink } else { p.text_2 }),
            );
        let mut text = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).child(label.to_string()));
        if let Some(h) = &help {
            text = text.child(div().text_size(px(12.)).text_color(p.text_2).child(h.clone()));
        }
        let mut row = div()
            .id(id)
            .role(Role::Switch)
            .aria_label(SharedString::from(label.to_string()))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(8.))
            .px(px(4.))
            .mx(px(-4.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |d| d.bg(p.line))
            .focus_visible(move |d| d.border_2().border_color(p.accent))
            .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| toggle(me, !on, cx)))
            .child(text)
            .child(track);
        if let Some(h) = help {
            row = row.aria_description(h);
        }
        row
    }

    fn note(&self, n: &Option<Note>) -> Option<Div> {
        let p = self.pal();
        n.as_ref().map(|n| div().text_size(px(12.)).text_color(if n.err { p.warn } else { p.good }).py(px(2.)).child(n.text.clone()))
    }

    fn section(&self, title: &str, hint: Option<String>) -> Div {
        let p = self.pal();
        div()
            .flex()
            .items_end()
            .justify_between()
            .gap(px(8.))
            .mb(px(8.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
            .when_some(hint, |d, h| d.child(div().text_size(px(12.)).text_color(p.text_3).child(h)))
    }

    fn legend(&self, items: &[(Hsla, bool, String)]) -> Div {
        let p = self.pal();
        let mut row = div().flex().flex_wrap().gap(px(14.)).mt(px(8.)).text_size(px(12.)).text_color(p.text_2);
        for (color, dashed, text) in items {
            let sw = if *dashed {
                div().w(px(14.)).h(px(0.)).border_t_2().border_dashed().border_color(*color)
            } else {
                div().size(px(10.)).rounded(px(3.)).bg(*color)
            };
            row = row.child(div().flex().items_center().gap(px(6.)).child(sw).child(text.clone()));
        }
        row
    }

    // ---- Header, tabs, footer --------------------------------------------------------------

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal();
        let s = &self.view.snap;
        let name = match (&s.mouse, s.status) {
            (Some(m), st) if st != Status::None => m.clone(),
            _ => "Lastclick".into(),
        };
        let conn = match s.connection {
            Some(Connection::Cable) => "USB cable",
            Some(Connection::Bluetooth) => "Bluetooth",
            _ => "2.4 GHz",
        };
        let (meta, err) = match &self.meta {
            Some(n) => (n.text.clone(), n.err),
            None => (
                match s.status {
                    Status::None => "Looking for a receiver or cable".into(),
                    Status::Starting => "Checking…".into(),
                    Status::Asleep => {
                        format!("{conn} · asleep{}", s.read_at.map(|t| format!(" since {}", hm(t, &*self.clock))).unwrap_or_default())
                    }
                    Status::Reading => format!("{conn} · updated {}", ago(s.read_at.unwrap_or(s.now), self.now())),
                },
                false,
            ),
        };
        let busy = self.busy;
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .pt(px(14.))
            .pb(px(10.))
            .child(img(self.mark.clone()).size(px(36.)).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                    .child(div().text_size(px(12.)).text_color(if err { p.warn } else { p.text_2 }).truncate().child(meta)),
            )
            .child(
                div()
                    .id("refresh")
                    .role(Role::Button)
                    .aria_label("Refresh now")
                    .tab_index(0)
                    .flex_none()
                    .size(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |d| d.bg(p.line))
                    .focus_visible(move |d| d.border_2().border_color(p.accent))
                    .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.refresh(cx)))
                    .child(charts::refresh_glyph(if busy { p.accent } else { p.text_2 })),
            )
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal();
        let tabs = self.tabs();
        let current = self.current();
        let mut row = div().flex().gap(px(2.)).px(px(8.)).border_b_1().border_color(p.line);
        for (i, t) in tabs.iter().copied().enumerate() {
            let on = t == current;
            let list = tabs.clone();
            row = row.child(
                div()
                    .id(("tab", i))
                    .role(Role::Tab)
                    .aria_label(t.label())
                    .aria_selected(on)
                    .track_focus(&self.tab_focus[i])
                    .relative()
                    .h(px(40.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on { p.text } else { p.text_2 })
                    .cursor_pointer()
                    .hover(move |d| d.text_color(p.text))
                    .focus_visible(move |d| d.border_2().border_color(p.accent).rounded(px(6.)))
                    .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| me.set_tab(t, cx)))
                    .on_key_down(cx.listener(move |me, e: &KeyDownEvent, w, cx| {
                        let n = list.len();
                        let j = match e.keystroke.key.as_str() {
                            "right" => (i + 1) % n,
                            "left" => (i + n - 1) % n,
                            "home" => 0,
                            "end" => n - 1,
                            _ => return,
                        };
                        cx.stop_propagation();
                        me.set_tab(list[j], cx);
                        w.focus(&me.tab_focus[j], cx);
                    }))
                    .child(t.label())
                    .when(on, |d| {
                        d.child(div().absolute().left(px(12.)).right(px(12.)).bottom(px(-1.)).h(px(3.)).rounded(px(2.)).bg(p.accent))
                    }),
            );
        }
        row
    }

    fn footer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.pal();
        let until = self.view.snap.paused_until?;
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .border_t_1()
                .border_color(p.line)
                .pl(px(16.))
                .pr(px(10.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(p.text_2)
                .child(format!("Notifications paused until {}", hm(until, &*self.clock)))
                .child(
                    div()
                        .id("resume")
                        .role(Role::Button)
                        .tab_index(0)
                        .h(px(32.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .text_color(p.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .hover(move |d| d.bg(p.line))
                        .focus_visible(move |d| d.border_2().border_color(p.accent))
                        .on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                            me.view.snap.paused_until = None;
                            me.call(cx, |b| b.resume_notifications(), |me, v, _| me.view = v);
                        }))
                        .child("Resume"),
                ),
        )
    }

    // ---- Now -------------------------------------------------------------------------------

    fn empty_state(&self, title: &str, body: &str) -> Div {
        let p = self.pal();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .pt(px(40.))
            .pb(px(16.))
            .px(px(8.))
            .child(img(self.mark.clone()).size(px(64.)).mb(px(8.)))
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
            .child(div().text_size(px(13.)).text_color(p.text_2).text_center().child(body.to_string()))
    }

    fn now_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.view.snap;
        if s.level.is_none() || s.status == Status::None {
            if s.status == Status::Starting {
                return self.empty_state("Looking for your mouse…", "Lastclick is reading the receiver.").into_any_element();
            }
            // Found, but no level yet: say so, rather than claim there is no mouse.
            if let (Status::Asleep, Some(name)) = (s.status, &s.mouse) {
                let body = if s.connection == Some(Connection::Bluetooth) {
                    "Connected over Bluetooth. Windows has not reported its battery yet; move the mouse and check again."
                } else {
                    "The receiver is plugged in but the mouse did not answer. Move or click it to wake it, then check again."
                };
                let note = self.note(&self.analyze_note);
                return self
                    .empty_state(&format!("{name} is asleep"), body)
                    .child(div().flex().justify_center().mt(px(8.)).child(
                        self.button("check", "Check again", Btn::Primary).on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.refresh(cx))),
                    ))
                    .children(note)
                    .into_any_element();
            }
            let note = self.note(&self.analyze_note);
            return self
                .empty_state(
                    "No SteelSeries wireless mouse found",
                    "Plug in the 2.4 GHz receiver, connect the USB cable or pair the mouse over Bluetooth. Lastclick picks it up on its own.",
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .mt(px(8.))
                        .child(
                            self.button("check", "Check again", Btn::Primary)
                                .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.refresh(cx))),
                        )
                        .child(
                            self.button("report", "Report an unsupported mouse…", Btn::Normal)
                                .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.analyze(cx))),
                        ),
                )
                .children(note)
                .into_any_element();
        }
        let has_fc = self.fc().len() > 1;
        div().child(self.hero()).child(if has_fc { self.forecast(cx) } else { self.so_far() }).child(self.stats()).into_any_element()
    }

    fn hero(&self) -> Div {
        let p = self.pal();
        let s = &self.view.snap;
        let set = &s.settings;
        let level = s.level.unwrap_or(0);
        let asleep = s.status != Status::Reading;
        let fc = self.fc();
        let has_fc = fc.len() > 1;
        let empty = has_fc.then(|| crossing(fc, 0.0)).flatten();
        let low_at = has_fc.then(|| crossing(fc, set.low as f64)).flatten();
        let (title, sub, dot, pill): (String, String, Hsla, String) = if s.charging {
            let rate = s.rates.as_ref().and_then(|r| r.charge);
            (
                match rate {
                    _ if level >= 100 => "Fully charged".into(),
                    Some(r) => format!("Charging · full in {}", dur((100 - level) as f64 / r)),
                    None => "Charging".into(),
                },
                match (empty, rate) {
                    (Some(e), _) => format!("Then lasts until ~{} at your usual pace.", self.when_h(e)),
                    (None, Some(_)) => String::new(),
                    (None, None) => "Lastclick is timing this charge.".into(),
                },
                p.charge,
                if s.connection == Some(Connection::Cable) { "Charging over USB".into() } else { "Charging".into() },
            )
        } else if asleep {
            let where_ = s
                .read_at
                .map(|t| {
                    if self.clock.day_start(t) == self.clock.day_start(s.now) {
                        format!(" at {}", hm(t, &*self.clock))
                    } else {
                        format!(" {}", when(t, s.now, &*self.clock))
                    }
                })
                .unwrap_or_default();
            (
                if s.status == Status::Starting { "Checking your mouse…".into() } else { "Mouse is asleep".into() },
                format!("Last reading {level}%{where_}. Move the mouse to wake it, then refresh."),
                p.text_3,
                if has_fc { "Forecast uses the last reading".into() } else { "Waiting for a reading".into() },
            )
        } else if let Some(l) = &s.learning {
            (
                "Learning your usage".into(),
                format!("The forecast appears after about a day of normal use. {} logged so far.", dur(l.hours)),
                p.text_3,
                "Collecting readings".into(),
            )
        } else if level <= set.low {
            (
                "Charge soon".into(),
                match empty {
                    Some(e) => format!("Empty in about {}, around {}.", dur(e), self.when_h(e)),
                    None => "Plug in when you can.".into(),
                },
                if level <= set.critical { p.crit } else { p.warn },
                format!("Below your {}% alert", set.low),
            )
        } else {
            let rate = match &s.rates {
                Some(r) if r.active > 0.0 => format!("{:.1}% per hour of use", r.active),
                Some(r) => format!("{:.0}% per day", r.wall * 24.0),
                None => String::new(),
            };
            (
                match empty {
                    Some(e) => format!("Lasts until ~{}", self.when_h(e)),
                    None => "Lasts more than 14 days".into(),
                },
                format!(
                    "{}{}",
                    empty.map_or("At your usual pace".into(), |e| format!("{} at your usual pace", dur(e))),
                    low_at.map(|t| format!(" · {}% alert ~{}", set.low, self.when_h(t))).unwrap_or_default()
                ),
                p.good,
                rate,
            )
        };
        let ring_color = if asleep { p.text_3 } else { p.level(level, s.charging, set.low, set.critical) };
        let ring = div()
            .id("ring")
            .role(Role::Image)
            .aria_label(SharedString::from(format!("Battery {level}%{}", if s.charging { ", charging" } else { "" })))
            .relative()
            .flex_none()
            .size(px(104.))
            .when(asleep, |d| d.opacity(0.55))
            .child(charts::ring(level, ring_color, p.line_2, 104.))
            .child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .flex()
                        .items_start()
                        .child(div().text_size(px(30.)).line_height(px(32.)).font_weight(FontWeight::SEMIBOLD).child(level.to_string()))
                        .child(div().text_size(px(15.)).mt(px(3.)).text_color(p.text_2).child("%"))
                        .when(s.charging, |d| d.child(div().mt(px(4.)).ml(px(1.)).child(charts::bolt_glyph(p.charge, 12.)))),
                ),
            );
        div().flex().items_center().gap(px(16.)).child(ring).child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .items_start()
                .child(div().text_size(px(18.)).line_height(px(23.)).font_weight(FontWeight::SEMIBOLD).mb(px(4.)).child(title))
                .when(!sub.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(p.text_2).child(sub)))
                .when(!pill.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .mt(px(8.))
                            .h(px(24.))
                            .px(px(10.))
                            .rounded(px(12.))
                            .bg(p.sunken)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_2)
                            .child(div().size(px(8.)).rounded(px(4.)).bg(dot))
                            .child(pill),
                    )
                }),
        )
    }

    fn so_far(&self) -> Div {
        let p = self.pal();
        let hist = self.hist();
        let known = hist.iter().position(|q| q.v.is_some());
        let back = known.map_or(8, |k| (hist.len() - 1 - k).clamp(8, 48));
        let past = hist[hist.len().saturating_sub(back + 1)..].to_vec();
        let now = self.view.snap.now;
        let chart = LevelChart {
            x0: -(back as f64),
            x1: 0.0,
            past,
            future: vec![],
            low: self.view.snap.settings.low,
            scrub: None,
            ticks: ticks(-(back as f64), 0.0, now, &*self.clock),
            bounds: None,
        };
        div().mt(px(20.)).child(self.section("So far", None)).child(chart.render(&p)).when(self.view.snap.learning.is_some(), |d| {
            d.child(
                div()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .child("Keep Lastclick running; it reads quietly in the background and the forecast unlocks after about a day."),
            )
        })
    }

    fn set_scrub_from(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let b = self.chart.get();
        let w: f32 = b.size.width.into();
        if w <= 0.0 {
            return;
        }
        let fr = (f32::from(x - b.origin.x) / w).clamp(0.0, 1.0);
        let f = (-48.0 + fr * 120.0).round().clamp(0.0, 72.0) as u32;
        if f != self.scrub {
            self.scrub = f;
            cx.notify();
        }
    }

    fn forecast(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.pal();
        let s = &self.view.snap;
        let now = s.now;
        let low = s.settings.low;
        let fc = self.fc();
        let f = self.scrub;
        let t = cap(&when(now + f as i64 * 3600, now, &*self.clock));
        let point = fc.get(f as usize).filter(|q| q.v > 0.0).cloned();
        let verdict = match &point {
            None => "Charge before then.".to_string(),
            Some(q) if q.ch => "Still charging.".into(),
            Some(q) if q.lo > low as f64 => format!("Lasts, with room above your {low}% alert."),
            Some(q) if q.v > low as f64 => format!("Close to your {low}% alert. A top-up first is safer."),
            Some(_) => format!("Below your {low}% alert by then. Charge before."),
        };
        let value_text = match &point {
            None => format!("{t}: likely empty. {verdict}"),
            Some(q) => format!("{t}: about {:.0}% (likely {:.0}–{:.0}%). {verdict}", q.v, q.lo, q.hi),
        };
        let hist = self.hist();
        let chart = LevelChart {
            x0: -48.0,
            x1: 72.0,
            past: hist[hist.len().saturating_sub(49)..].to_vec(),
            future: fc.iter().filter(|q| q.f <= 72).cloned().collect(),
            low,
            scrub: Some(f),
            ticks: ticks(-48.0, 72.0, now, &*self.clock),
            bounds: Some(self.chart.clone()),
        };
        let mut chips = div().flex().flex_wrap().gap(px(6.)).mb(px(8.));
        for (i, (h, label)) in next_nights(now, &*self.clock).into_iter().enumerate() {
            let on = f == h;
            chips = chips.child(
                div()
                    .id(("night", i))
                    .role(Role::Button)
                    .aria_label(SharedString::from(label.clone()))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .tab_index(0)
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(if on { gpui::transparent_black() } else { p.line_2 })
                    .when(on, |d| d.bg(p.accent_soft))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on { p.accent } else { p.text_2 })
                    .cursor_pointer()
                    .hover(move |d| d.text_color(if on { p.accent } else { p.text }))
                    .focus_visible(move |d| d.border_2().border_color(p.accent))
                    .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| {
                        me.scrub = h;
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        let slider = div()
            .id("forecast")
            .role(Role::Slider)
            .aria_label("Forecast time, hours from now")
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(72.0)
            .aria_numeric_value(f as f64)
            .aria_value(SharedString::from(value_text))
            .tab_index(0)
            .rounded(px(10.))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .focus_visible(move |d| d.border_2().border_color(p.accent))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|me, e: &MouseDownEvent, _, cx| {
                    me.dragging = true;
                    me.set_scrub_from(e.position.x, cx);
                }),
            )
            .on_mouse_move(cx.listener(|me, e: &MouseMoveEvent, _, cx| {
                if me.dragging && e.pressed_button == Some(MouseButton::Left) {
                    me.set_scrub_from(e.position.x, cx);
                } else {
                    me.dragging = false;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|me, _, _, _| me.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|me, _, _, _| me.dragging = false))
            .on_key_down(cx.listener(|me, e: &KeyDownEvent, _, cx| {
                let step = if e.keystroke.modifiers.shift { 6 } else { 1 };
                let f = me.scrub as i64;
                let next = match e.keystroke.key.as_str() {
                    "right" | "up" => f + step,
                    "left" | "down" => f - step,
                    "pageup" => f + 12,
                    "pagedown" => f - 12,
                    "home" => 0,
                    "end" => 72,
                    _ => return,
                };
                cx.stop_propagation();
                me.scrub = next.clamp(0, 72) as u32;
                cx.notify();
            }))
            .child(chart.render(&p));
        let readout = match point {
            None => rich(&[(&t, None, true), (": likely empty", None, false)]),
            Some(q) => rich(&[
                (&t, None, true),
                (": about ", None, false),
                (&format!("{:.0}%", q.v), None, true),
                (&format!(" (likely {:.0}–{:.0}%)", q.lo, q.hi), Some(p.text_2), false),
            ]),
        };
        div()
            .mt(px(20.))
            .child(self.section("Will it last?", Some("Drag the chart or use arrow keys".into())))
            .child(chips)
            .child(slider)
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .min_h(px(38.))
                    .child(readout)
                    .child(div().text_size(px(12.)).text_color(p.text_2).child(verdict)),
            )
    }

    fn stats(&self) -> Div {
        let p = self.pal();
        let s = &self.view.snap;
        let last_charge = if s.charging {
            "Now".to_string()
        } else {
            match s.last_charge {
                None => "Not yet".into(),
                Some(t) if (self.clock.day_start(t) - self.clock.day_start(s.now)).abs() <= 86_400 => cap(&when(t, s.now, &*self.clock)),
                Some(t) => cap(&day_name(t, s.now, &*self.clock)),
            }
        };
        let drain = match &s.rates {
            Some(r) if r.active > 0.0 => format!("{:.1}% /h", r.active),
            _ => "–".into(),
        };
        let cell = |i: usize, k: &str, v: String| {
            div()
                .flex_1()
                .min_w(px(0.))
                .when(i > 0, |d| d.border_l_1().border_color(p.line).pl(px(12.)))
                .child(div().text_size(px(12.)).text_color(p.text_2).child(k.to_string()))
                .child(div().mt(px(2.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(v))
        };
        div()
            .flex()
            .mt(px(16.))
            .pt(px(12.))
            .border_t_1()
            .border_color(p.line)
            .child(cell(0, "Used today", dur(s.used_today_hours)))
            .child(cell(1, "Drain in use", drain))
            .child(cell(2, "Last charge", last_charge))
    }

    // ---- History ---------------------------------------------------------------------------

    fn history_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal();
        let s = &self.view.snap;
        let hours = RANGES[self.range].1;
        let now = s.now;
        let hist = self.hist();
        let chart = LevelChart {
            x0: -(hours as f64),
            x1: 0.0,
            past: hist[hist.len().saturating_sub(hours as usize + 1)..].to_vec(),
            future: vec![],
            low: s.settings.low,
            scrub: None,
            ticks: ticks(-(hours as f64), 0.0, now, &*self.clock),
            bounds: None,
        };
        let from = now - hours as i64 * 3600;
        let charges: Vec<_> = s.charges.iter().filter(|c| c.end >= from).rev().take(5).cloned().collect();
        let opts: Vec<(usize, String)> = RANGES.iter().enumerate().map(|(i, r)| (i, r.0.to_string())).collect();
        let seg = self.seg(cx, "range", "Range", &opts, self.range, |me, v, cx| {
            me.range = v;
            cx.notify();
        });
        let mut list = div().flex().flex_col();
        for c in &charges {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .size(px(28.))
                            .flex_none()
                            .rounded(px(8.))
                            .bg(p.sunken)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(charts::bolt_glyph(p.charge, 14.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(format!("{}% → {}%", c.from, c.to)))
                            .child(div().text_size(px(12.)).text_color(p.text_2).child(cap(&when(c.start, now, &*self.clock)))),
                    )
                    .child(div().text_size(px(12.)).text_color(p.text_2).child(if c.ongoing {
                        "Charging".into()
                    } else {
                        dur((c.end - c.start) as f64 / 3600.0)
                    })),
            );
        }
        let hint = if charges.is_empty() { "None in this range".to_string() } else { format!("{} in this range", charges.len()) };
        div()
            .child(seg)
            .child(div().mt(px(12.)).child(chart.render(&p)))
            .child(self.legend(&[
                (p.accent, false, "Battery".into()),
                (p.charge.opacity(0.5), false, "Charging".into()),
                (p.warn, true, format!("{}% alert", s.settings.low)),
            ]))
            .child(div().mt(px(20.)).child(self.section("Charges", Some(hint))).child(list))
            .into_any_element()
    }

    // ---- Health ----------------------------------------------------------------------------

    fn health_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.pal();
        let s = &self.view.snap;
        let h = &s.health;
        let body = match (h.pct, h.baseline, h.recent) {
            (Some(pct), Some(base), Some(recent)) => {
                let trend = if recent < base - 0.5 {
                    "down from"
                } else if recent > base + 0.5 {
                    "up from"
                } else {
                    "the same as"
                };
                let t80 = match h.t80 {
                    Some(t) => month_year(t, &*self.clock),
                    None if pct <= 80 => "Reached".into(),
                    None => "Not in sight".into(),
                };
                let l = &s.lifetime;
                let fact = |k: &str, v: String| {
                    div()
                        .w(relative_half())
                        .pb(px(12.))
                        .child(div().text_size(px(12.)).text_color(p.text_2).child(k.to_string()))
                        .child(div().mt(px(2.)).font_weight(FontWeight::SEMIBOLD).child(v))
                };
                let first = format!("First {}", h.cycles.len().min(5));
                div()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().text_size(px(40.)).line_height(px(44.)).font_weight(FontWeight::SEMIBOLD).child(format!("{pct}%")))
                            .child(
                                div()
                                    .h(px(20.))
                                    .px(px(8.))
                                    .rounded(px(10.))
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(p.accent_soft)
                                    .text_color(p.accent)
                                    .child("Estimate"),
                            ),
                    )
                    .child(div().mt(px(8.)).text_size(px(13.)).text_color(p.text_2).child(rich(&[
                        ("A full charge now lasts about ", None, false),
                        (&format!("{recent:.0}\u{a0}h"), Some(p.text), true),
                        (&format!(" of use, {trend} "), None, false),
                        (&format!("{base:.0}\u{a0}h"), Some(p.text), true),
                        (" when tracking began.", None, false),
                    ])))
                    .child(div().mt(px(12.)).child(charts::bars(&h.cycles, base, &p, first)))
                    .child(self.legend(&[
                        (p.accent, false, "Hours of use per charge".into()),
                        (p.text_2, true, format!("Your first {} charges", h.cycles.len().min(5))),
                    ]))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .mt(px(16.))
                            .child(fact("Charges", l.charges.to_string()))
                            .child(fact("Tracked since", l.since.map_or("–".into(), |t| date(t, &*self.clock))))
                            .child(fact("Total use", format!("{} h", thousands(l.use_hours.round() as u64))))
                            .child(fact("80% health around", t80)),
                    )
            }
            _ => {
                let got = h.cycles.len();
                let share = (got as f32 / h.needed.max(1) as f32).min(1.0);
                div()
                    .pt(px(8.))
                    .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).mb(px(6.)).child("Not enough charges yet"))
                    .child(div().text_size(px(13.)).text_color(p.text_2).child(format!(
                        "Health compares how long full charges last. It needs {} complete discharges; {got} recorded so far.",
                        h.needed
                    )))
                    .child(
                        div()
                            .id("meter")
                            .role(Role::ProgressIndicator)
                            .aria_label("Discharges recorded")
                            .aria_numeric_value(got as f64)
                            .aria_max_numeric_value(h.needed as f64)
                            .mt(px(12.))
                            .h(px(8.))
                            .rounded(px(4.))
                            .bg(p.sunken)
                            .overflow_hidden()
                            .child(div().h_full().w(gpui::relative(share)).rounded(px(4.)).bg(p.accent)),
                    )
            }
        };
        let open = self.how_open;
        let how = div()
            .mt(px(16.))
            .pt(px(4.))
            .border_t_1()
            .border_color(p.line)
            .child(
                div()
                    .id("how")
                    .role(Role::Button)
                    .aria_label("How health is measured")
                    .aria_expanded(open)
                    .tab_index(0)
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(move |d| d.text_color(p.accent))
                    .focus_visible(move |d| d.border_2().border_color(p.accent))
                    .on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                        me.how_open = !me.how_open;
                        cx.notify();
                    }))
                    .child(div().text_color(p.text_2).child(if open { "▾" } else { "▸" }))
                    .child("How health is measured"),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .text_color(p.text_2)
                        .child(
                            "SteelSeries mice report only a battery percentage and whether they are charging. There is no voltage, \
                             capacity or cycle count to read. Lastclick times every discharge in hours the mouse is awake, scales \
                             partial discharges to a full charge, and compares your latest five charges with your first five.",
                        )
                        .child(
                            "RGB lighting, polling rate and cable use all move the number, so treat it as a trend, not a lab measurement.",
                        ),
                )
            });
        div().child(body).child(how).into_any_element()
    }

    // ---- Settings --------------------------------------------------------------------------

    fn group(&self, title: &str) -> Div {
        let p = self.pal();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pb(px(16.))
            .mb(px(16.))
            .border_b_1()
            .border_color(p.line)
            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text_2).mb(px(4.)).child(title.to_uppercase()))
    }

    fn field(&self, label: &str, help: Option<String>, control: impl IntoElement) -> Div {
        let p = self.pal();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .py(px(6.))
            .child(div().text_size(px(13.)).child(label.to_string()))
            .child(control)
            .when_some(help, |d, h| d.child(div().text_size(px(12.)).text_color(p.text_2).child(h)))
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let s = &self.view.snap;
        let set = &s.settings;
        let key = format!(
            "{:?}|{}|{}|{}|{:?}|{}|{:?}|{}",
            set.tray_style, set.color_by_level, set.low, set.critical, s.level, s.charging, s.status, self.view.light
        );
        if self.preview_key.as_deref() == Some(&key) {
            return;
        }
        self.preview_key = Some(key);
        let style = set.tray_style;
        self.call(
            cx,
            move |b| b.tray_preview(style),
            |me, pngs, _| me.preview = pngs.into_iter().map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b))).collect(),
        );
    }

    fn settings_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.refresh_preview(cx);
        let p = self.pal();
        let s = self.view.snap.clone();
        let set = s.settings.clone();

        let low_help = {
            let fc = self.fc();
            if s.status == Status::None || fc.len() < 2 {
                "You get one alert when the battery crosses this level.".to_string()
            } else if !s.charging && s.level.unwrap_or(100) <= set.low {
                "Already below this level now.".into()
            } else {
                match crossing(fc, set.low as f64) {
                    Some(t) => format!("At your usual pace: around {}.", self.when_h(t)),
                    None => "Not within the next 14 days.".into(),
                }
            }
        };
        let pct = |v: &[u8]| v.iter().map(|&x| (x, format!("{x}"))).collect::<Vec<_>>();
        let low_seg = self.seg(cx, "low", "Low battery alert", &pct(&[10, 15, 20, 25, 30, 40, 50]), set.low, |me, v, cx| {
            me.save(cx, |s| {
                s.low = v;
                if s.critical >= v {
                    s.critical = v.saturating_sub(5).max(5);
                }
            })
        });
        let crit_options: Vec<u8> = [5, 10, 15, 20, 25].into_iter().filter(|&c| c < set.low).collect();
        let crit_seg =
            self.seg(cx, "crit", "Critical alert", &pct(&crit_options), set.critical, |me, v, cx| me.save(cx, |s| s.critical = v));

        let mut notifications = self
            .group("Notifications")
            .child(self.field("Low battery alert, %", Some(low_help), low_seg))
            .child(self.field("Critical alert, %", Some("Repeats every 30 min until you plug in.".into()), crit_seg))
            .child(self.switch(
                cx,
                "evening",
                "Evening forecast reminder",
                Some("Warns you the evening before if tomorrow’s usual use would drop below your low alert.".into()),
                set.evening_reminder,
                |me, on, cx| me.save(cx, |s| s.evening_reminder = on),
            ));
        if set.evening_reminder {
            let hours: Vec<(u8, String)> = [19, 20, 21, 22].iter().map(|&h| (h, format!("{h}:00"))).collect();
            let seg = self.seg(cx, "hour", "Remind at", &hours, set.reminder_hour, |me, v, cx| me.save(cx, |s| s.reminder_hour = v));
            notifications = notifications.child(div().pl(px(12.)).child(self.field("Remind at", None, seg)));
        }
        notifications = notifications
            .child(self.switch(
                cx,
                "full",
                "Fully charged",
                Some("Tells you when it is safe to unplug.".into()),
                set.notify_full,
                |me, on, cx| me.save(cx, |s| s.notify_full = on),
            ))
            .child(self.switch(
                cx,
                "fullscreen",
                "Hold during full-screen games",
                Some("Delivered when you leave the game. Windows Do not disturb is always respected.".into()),
                set.hold_fullscreen,
                |me, on, cx| me.save(cx, |s| s.hold_fullscreen = on),
            ))
            .child(self.switch(cx, "sound", "Play a sound", None, set.sound, |me, on, cx| me.save(cx, |s| s.sound = on)))
            .child(
                div().pt(px(6.)).flex().child(
                    self.button("test", "Send a test notification", Btn::Normal)
                        .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.call(cx, |b| b.test_notification(), |_, _, _| {}))),
                ),
            );

        let styles = [(TrayStyle::Mouse, "Mouse".to_string()), (TrayStyle::Number, "Number".into()), (TrayStyle::Ring, "Ring".into())];
        let style_seg = self.seg(cx, "style", "Tray icon style", &styles, set.tray_style, |me, v, cx| me.save(cx, |s| s.tray_style = v));
        let scale = window.scale_factor();
        let mut preview = div().flex().items_center().gap(px(10.)).mt(px(4.));
        for (i, image) in self.preview.iter().enumerate() {
            let size = [16.0, 20.0, 24.0, 32.0][i.min(3)] / scale;
            preview = preview.child(
                div()
                    .size(px(40.))
                    .rounded(px(8.))
                    .bg(p.taskbar)
                    .border_1()
                    .border_color(p.line)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img(image.clone()).w(px(size)).h(px(size))),
            );
        }
        preview = preview.child(div().text_size(px(12.)).text_color(p.text_3).child("100 · 125 · 150 · 200%"));
        let tray = self
            .group("Tray icon")
            .child(self.field("Style", None, div().flex().flex_col().gap(px(8.)).child(style_seg).child(preview)))
            .child(self.switch(
                cx,
                "color",
                "Color by level",
                Some("Green, amber below your low alert, red at critical.".into()),
                set.color_by_level,
                |me, on, cx| me.save(cx, |s| s.color_by_level = on),
            ));

        let polls: Vec<(u32, String)> =
            [(1, "1 min"), (5, "5 min"), (10, "10 min"), (30, "30 min"), (60, "1 h")].iter().map(|&(v, l)| (v, l.to_string())).collect();
        let poll_seg =
            self.seg(cx, "poll", "Check the battery every", &polls, set.poll_minutes, |me, v, cx| me.save(cx, |s| s.poll_minutes = v));
        let looks: Vec<(u32, String)> = [7, 14, 30].iter().map(|&d| (d, format!("{d} days"))).collect();
        let look_seg =
            self.seg(cx, "lookback", "Learn from the last", &looks, set.lookback_days, |me, v, cx| me.save(cx, |s| s.lookback_days = v));
        let readings = self
            .group("Readings and forecast")
            .child(self.field("Check the battery every", Some("Forecasts stay hourly at any interval.".into()), poll_seg))
            .child(self.field("Learn from the last", None, look_seg))
            .child(self.switch(
                cx,
                "rhythm",
                "Follow my daily rhythm",
                Some("Forecasts by the hours you usually use the mouse, not a straight line.".into()),
                set.follow_rhythm,
                |me, on, cx| me.save(cx, |s| s.follow_rhythm = on),
            ));

        let auto = s.autostart.clone();
        let start_help = if auto.blocked {
            "Turned off in Windows Settings › Apps › Startup. Turn Lastclick on there."
        } else if auto.enabled {
            "Adds Lastclick to your startup apps. No administrator rights needed."
        } else {
            "Lastclick runs only when you open it."
        };
        let startup = self
            .group("Startup")
            .child(self.switch(
                cx,
                "autostart",
                "Start with Windows",
                Some(start_help.into()),
                auto.enabled && !auto.blocked,
                |me, on, cx| {
                    me.call(
                        cx,
                        move |b| b.set_autostart(on),
                        |me, r, _| match r {
                            Ok(v) => {
                                me.view = v;
                                me.start_note = None;
                            }
                            Err(e) => me.start_note = Note::err(e),
                        },
                    )
                },
            ))
            .when(auto.blocked, |d| {
                d.child(
                    div().flex().child(
                        self.button("startup-apps", "Open Startup apps", Btn::Normal)
                            .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.call(cx, |b| b.open_startup_settings(), |_, _, _| {}))),
                    ),
                )
            })
            .children(self.note(&self.start_note))
            .child(self.switch(
                cx,
                "tray-start",
                "Start in the tray",
                Some("No window at sign-in, just the icon.".into()),
                set.start_in_tray,
                |me, on, cx| me.save(cx, |s| s.start_in_tray = on),
            ));

        let days = s.lifetime.since.map_or(0, |t| ((s.now - t) as f64 / 86_400.0).round().max(1.0) as i64);
        let reset_row = if self.confirm_reset {
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    self.button(
                        "reset-yes",
                        if days == 1 { "Delete 1 day of history".to_string() } else { format!("Delete {days} days of history") },
                        Btn::Danger,
                    )
                    .on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                        me.call(
                            cx,
                            |b| b.reset_history(),
                            |me, r, _| match r {
                                Ok(v) => {
                                    me.view = v;
                                    me.confirm_reset = false;
                                    me.data_note = Note::ok("History deleted. Lastclick starts learning again.");
                                }
                                Err(e) => me.data_note = Note::err(e),
                            },
                        )
                    })),
                )
                .child(self.button("reset-no", "Cancel", Btn::Normal).on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                    me.confirm_reset = false;
                    cx.notify();
                })))
        } else {
            div().flex().child(self.button("reset", "Reset history…", Btn::Danger).on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                me.confirm_reset = true;
                cx.notify();
            })))
        };
        let data = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text_2).child("DATA"))
            .child(div().text_size(px(12.)).text_color(p.text_2).child("History stays on this PC. Nothing is uploaded."))
            .child(div().flex().flex_wrap().gap(px(8.)).child(self.button("export", "Export history (CSV)", Btn::Normal).on_click(
                cx.listener(|me, _: &ClickEvent, _, cx| {
                    me.call(
                        cx,
                        |b| b.export_history(),
                        |me, r, _| {
                            me.data_note = match r {
                                Ok(x) => {
                                    Note::ok(format!("Saved {} readings to {} in Downloads.", thousands(x.rows as u64), file_name(&x.path)))
                                }
                                Err(e) => Note::err(e),
                            }
                        },
                    )
                }),
            )))
            .child(reset_row)
            .children(self.note(&self.data_note))
            .child(
                div().flex().child(
                    self.button("analyze", "Analyze or report a mouse…", Btn::Normal)
                        .on_click(cx.listener(|me, _: &ClickEvent, _, cx| me.analyze(cx))),
                ),
            )
            .children(self.note(&self.analyze_note))
            .child(
                div()
                    .pt(px(4.))
                    .text_size(px(12.))
                    .text_color(p.text_3)
                    .child(format!("Lastclick {} · based on steel-mouse by Emre Yurtseven (MIT)", env!("CARGO_PKG_VERSION"))),
            );

        div().child(notifications).child(tray).child(readings).child(startup).child(data).into_any_element()
    }
}

#[derive(Clone, Copy)]
enum Btn {
    Primary,
    Normal,
    Danger,
}

/// Text with emphasized parts: `parts` are (text, color, bold); `None` color keeps the inherited one.
fn rich(parts: &[(&str, Option<Hsla>, bool)]) -> gpui::StyledText {
    let mut text = String::new();
    let mut runs = Vec::new();
    for (t, color, bold) in parts {
        let start = text.len();
        text.push_str(t);
        if color.is_some() || *bold {
            let style = gpui::HighlightStyle { color: *color, font_weight: bold.then_some(FontWeight::SEMIBOLD), ..Default::default() };
            runs.push((start..text.len(), style));
        }
    }
    gpui::StyledText::new(text).with_highlights(runs)
}

fn relative_half() -> gpui::DefiniteLength {
    gpui::relative(0.5)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Render for Flyout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal();
        let body = match self.current() {
            Tab::Now => self.now_tab(cx),
            Tab::History => self.history_tab(cx),
            Tab::Health => self.health_tab(cx),
            Tab::Settings => self.settings_tab(window, cx),
        };
        let footer = self.footer(cx);
        div()
            .id("flyout")
            .key_context("Flyout")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &FocusNext, w, cx| w.focus_next(cx)))
            .on_action(cx.listener(|_, _: &FocusPrev, w, cx| w.focus_prev(cx)))
            .on_action(cx.listener(|me, _: &Close, _, _| me.close()))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .border_1()
            .border_color(p.line_2)
            .text_color(p.text)
            .font_family(FONT)
            .text_size(px(14.))
            .child(self.header(cx))
            .child(self.tab_strip(cx))
            .child(div().id("panel").role(Role::TabPanel).flex_1().min_h(px(0.)).overflow_y_scroll().p(px(16.)).child(body))
            .children(footer)
    }
}

/// Global key bindings for the flyout.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        gpui::KeyBinding::new("tab", FocusNext, Some("Flyout")),
        gpui::KeyBinding::new("shift-tab", FocusPrev, Some("Flyout")),
        gpui::KeyBinding::new("escape", Close, Some("Flyout")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(1234), "1,234");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(file_name(r"C:\Users\me\Downloads\x.csv"), "x.csv");
        assert_eq!(file_name("/tmp/y.json"), "y.json");
        assert_eq!(Tab::parse("settings"), Tab::Settings);
        assert_eq!(Tab::parse("anything"), Tab::Now);
    }
}
