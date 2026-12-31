//! Interface pieces. Each app brings its own `Skin`, typeface and layout.
use crate::{body, bold, elide, hit, semi};
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Clone, Copy)]
pub struct Skin {
    pub ink: Color32,
    pub soft: Color32,
    pub paper: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub radius: f32,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Main,
    Ghost,
    Danger,
    Off,
}
pub fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0., 1.))
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
}
pub fn button(ui: &Ui, r: Rect, label: &str, k: Btn, s: &Skin) -> bool {
    let (resp, t) = hit(ui, r, ("btn", label, r.min.x as i32 / 4, r.min.y as i32 / 4));
    let p = ui.painter();
    let t = if k == Btn::Off { 0. } else { t };
    let r = if resp.is_pointer_button_down_on() && k != Btn::Off { r.shrink(1.) } else { r };
    let (bg, fg, st) = match k {
        Btn::Main => (s.accent.lerp_to_gamma(s.ink, t * 0.22), s.on_accent, Stroke::NONE),
        Btn::Danger => (s.danger.lerp_to_gamma(Color32::BLACK, t * 0.2), Color32::WHITE, Stroke::NONE),
        Btn::Ghost => (fade(s.ink, 0.05 + 0.08 * t), s.ink, Stroke::new(1., fade(s.ink, 0.22 + 0.4 * t))),
        Btn::Off => (fade(s.ink, 0.04), fade(s.ink, 0.35), Stroke::new(1., fade(s.ink, 0.1))),
    };
    p.rect(r, s.radius, bg, st, StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, label, semi((r.height() * 0.36).clamp(13., 20.)), fg);
    resp.clicked() && k != Btn::Off
}
/// Text link. Returns (clicked, right edge).
pub fn link(ui: &Ui, at: Pos2, label: &str, on: bool, s: &Skin) -> (bool, f32) {
    let p = ui.painter();
    let g = p.layout_no_wrap(label.into(), semi(14.), s.ink);
    let r = Rect::from_min_size(at, g.size());
    let (resp, t) = hit(ui, r.expand(6.), ("link", label, at.x as i32 / 4, at.y as i32 / 4));
    p.text(at, Align2::LEFT_TOP, label, semi(14.), if on { s.ink } else { s.soft.lerp_to_gamma(s.ink, t) });
    if on {
        p.rect_filled(rect(r.left(), r.bottom() + 4., r.width(), 2.), 0., s.accent);
    }
    (resp.clicked(), r.right())
}
pub fn field(ui: &mut Ui, r: Rect, v: &mut String, hint: &str, size: f32, s: &Skin) -> egui::Response {
    let te = ui.put(r, egui::TextEdit::singleline(v).id_salt(("field", hint)).frame(false).font(semi(size)).text_color(s.ink).hint_text(egui::RichText::new(hint).color(fade(s.soft, 0.75)).font(semi(size))).margin(Vec2::ZERO).vertical_align(egui::Align::Center));
    let y = r.bottom() + 3.;
    ui.painter().line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(if te.has_focus() { 2. } else { 1. }, if te.has_focus() { s.accent } else { fade(s.ink, 0.3) }));
    te
}
/// Checkbox drawn at the left centre of `at`. Returns clicked.
pub fn tick(ui: &Ui, at: Pos2, on: bool, key: impl std::hash::Hash, s: &Skin) -> bool {
    let r = Rect::from_center_size(at, Vec2::splat(18.));
    let (resp, t) = hit(ui, r.expand(4.), ("tick", key));
    let p = ui.painter();
    p.rect(r, s.radius.min(5.), if on { s.accent } else { fade(s.ink, 0.04 + t * 0.08) }, Stroke::new(1.3, if on { s.accent } else { fade(s.ink, 0.45) }), StrokeKind::Inside);
    if on {
        p.line(vec![at + Vec2::new(-4., 0.), at + Vec2::new(-1.2, 3.), at + Vec2::new(4.5, -3.5)], Stroke::new(2., s.on_accent));
    }
    resp.clicked()
}
/// Virtual list. `draw(ui, row, index, hover)`; returns the clicked row and whether it was a double click.
pub fn list(ui: &mut Ui, key: &str, area: Rect, rh: f32, n: usize, s: &Skin, mut draw: impl FnMut(&mut Ui, Rect, usize, f32)) -> Option<(usize, bool)> {
    let mut out = None;
    let light = s.paper.r() as u32 + s.paper.g() as u32 + s.paper.b() as u32 > 380;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area).id_salt(key), |ui| {
        ui.style_mut().visuals = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
        ui.spacing_mut().item_spacing.y = 0.;
        egui::ScrollArea::vertical().id_salt(key).auto_shrink([false, false]).show_rows(ui, rh, n, |ui, range| {
            for i in range {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 10., rh), Sense::click());
                let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
                draw(ui, r, i, h);
                if resp.double_clicked() {
                    out = Some((i, true));
                } else if resp.clicked() {
                    out = Some((i, false));
                }
                resp.on_hover_cursor(CursorIcon::PointingHand);
            }
        });
    });
    out
}
/// Modal question. Some(true) = go, Some(false) = cancelled.
pub fn confirm(ui: &mut Ui, full: Rect, title: &str, msg: &str, ok: &str, danger: bool, s: &Skin) -> Option<bool> {
    ui.interact(full, ui.id().with("veil"), Sense::click_and_drag());
    let p = ui.painter().clone();
    p.rect_filled(full, 0., Color32::from_black_alpha(150));
    let g = p.layout(msg.into(), body(15.), s.soft, 424.);
    let r = Rect::from_center_size(full.center(), Vec2::new(480., g.size().y + 158.));
    p.rect(r, s.radius * 1.4, s.paper, Stroke::new(1., fade(s.ink, 0.15)), StrokeKind::Inside);
    p.text(r.min + Vec2::new(28., 24.), Align2::LEFT_TOP, elide(&p, title, bold(21.), 424.), bold(21.), s.ink);
    p.galley(r.min + Vec2::new(28., 60.), g, s.soft);
    let w = p.layout_no_wrap(ok.into(), semi(15.), s.ink).size().x + 40.;
    let y = r.bottom() - 64.;
    if button(ui, rect(r.right() - 28. - w, y, w, 40.), ok, if danger { Btn::Danger } else { Btn::Main }, s) {
        return Some(true);
    }
    if button(ui, rect(r.right() - 36. - w - 90., y, 90., 40.), "Cancel", Btn::Ghost, s) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return Some(false);
    }
    None
}
#[derive(Default)]
pub struct Toast(Option<(String, f64)>);
impl Toast {
    pub fn say(&mut self, ui: &egui::Context, m: impl Into<String>) {
        self.0 = Some((m.into(), ui.input(|i| i.time)));
    }
    pub fn show(&self, ui: &Ui, full: Rect, s: &Skin) {
        if let Some((m, t)) = &self.0 {
            let a = 5. - (ui.input(|i| i.time) - t) as f32;
            if a > 0. {
                let p = ui.painter();
                let g = p.layout(m.clone(), semi(14.), s.paper, 640.);
                let r = Rect::from_center_size(Pos2::new(full.center().x, full.bottom() - 40. - g.size().y / 2.), g.size() + Vec2::new(36., 22.));
                p.rect_filled(r, s.radius, fade(s.ink, a * 2.));
                p.galley(r.min + Vec2::new(18., 11.), g, s.paper);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }
}
/// Background work: `start` it, then `poll` every frame.
pub struct Job<T> {
    tx: Sender<T>,
    rx: Receiver<T>,
    pub busy: bool,
}
impl<T: Send + 'static> Default for Job<T> {
    fn default() -> Self {
        let (tx, rx) = channel();
        Job { tx, rx, busy: false }
    }
}
impl<T: Send + 'static> Job<T> {
    pub fn start(&mut self, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, c) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            tx.send(f()).ok();
            c.request_repaint();
        });
    }
    pub fn poll(&mut self) -> Option<T> {
        let r = self.rx.try_recv().ok();
        if r.is_some() {
            self.busy = false;
        }
        r
    }
}
/// Exponential smoothing factor for this frame.
pub fn ease(dt: f32, k: f32) -> f32 {
    1. - (-dt * k).exp()
}
/// Vertical or horizontal shade so text stays readable over the scene.
pub fn shade(ui: &Ui, r: Rect, a: Color32, b: Color32, horizontal: bool) {
    let mut m = egui::Mesh::default();
    let c = if horizontal { [a, b, a, b] } else { [a, a, b, b] };
    for (p, c) in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].into_iter().zip(c) {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    ui.painter().add(m);
}
/// The studio signature, a small link.
pub fn studio(ui: &Ui, right_bottom: Pos2, s: &Skin) -> bool {
    let r = Rect::from_min_max(right_bottom - Vec2::new(120., 18.), right_bottom);
    let (resp, t) = hit(ui, r, "studio");
    ui.painter().text(right_bottom, Align2::RIGHT_BOTTOM, "By BOX² Studio", body(12.5), s.soft.lerp_to_gamma(s.ink, t));
    resp.clicked()
}
/// Deterministic noise in 0..1.
pub fn rnd(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E3779B9) ^ 0x5bd1e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85ebca6b);
    x ^= x >> 13;
    (x % 100_003) as f32 / 100_003.
}
