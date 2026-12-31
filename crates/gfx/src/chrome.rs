//! No Windows title bar: the scene goes to the very edge of the window. This wraps every app and
//! adds what the bar used to do: move, resize, minimise, maximise, close. The dots open what the
//! whole suite shares: updates, the studio.
use eframe::App;
use egui::{Color32, CursorIcon, Pos2, Rect, ResizeDirection as D, Sense, Stroke, Vec2, ViewportCommand as V};
use crate::kit::{button, fade, link, rect, Btn, Skin};
use crate::{body, suite};
use egui::Align2;
use suite::update as up;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

static SHOWN: AtomicBool = AtomicBool::new(true);
static INK: AtomicU32 = AtomicU32::new(0xFFFFFF);
/// Width taken by the four buttons, top right. Height is about 40.
pub const BUTTONS: f32 = 166.;

/// Hides the buttons and the move/resize zones (screen capture overlay).
pub fn chrome_visible(on: bool) {
    SHOWN.store(on, Relaxed);
}
/// Colour of the window buttons, to match what is drawn under them.
pub fn chrome_ink(rgb: u32) {
    INK.store(rgb, Relaxed);
}

pub struct Framed<A>(pub A);
impl<A: App> App for Framed<A> {
    fn update(&mut self, ctx: &egui::Context, f: &mut eframe::Frame) {
        self.0.update(ctx, f);
        if SHOWN.load(Relaxed) {
            frame(ctx);
        }
    }
    fn on_exit(&mut self, g: Option<&eframe::glow::Context>) {
        self.0.on_exit(g);
    }
}

fn frame(ctx: &egui::Context) {
    let full = ctx.screen_rect();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let ink = crate::rgb(INK.load(Relaxed));
    let zone = Rect::from_min_size(Pos2::new(full.right() - BUTTONS, full.top()), Vec2::new(BUTTONS, 40.));
    egui::Area::new("chrome".into()).order(egui::Order::Foreground).fixed_pos(zone.min).constrain(false).default_size(zone.size()).show(ctx, |ui| {
        ui.set_min_size(zone.size());
        let p = ui.painter().clone();
        for i in 0..4 {
            let c = Pos2::new(zone.left() + 24. + i as f32 * 38., zone.top() + 22.);
            let r = Rect::from_center_size(c, Vec2::new(36., 32.));
            let resp = ui.interact(r, ui.id().with(i), Sense::click());
            let t = ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.12);
            let red = Color32::from_rgb(226, 52, 48);
            p.rect_filled(r.shrink(1.), 8., if i == 3 { red.gamma_multiply(t) } else { ink.gamma_multiply(0.14 * t) });
            let st = Stroke::new(1.4, if i == 3 { ink.lerp_to_gamma(Color32::WHITE, t) } else { ink.gamma_multiply(0.75 + 0.25 * t) });
            let k = 4.6;
            match i {
                0 => {
                    for x in [-5., 0., 5.] {
                        p.circle_filled(c + Vec2::X * x, 1.5, st.color);
                    }
                    if matches!(up::state(), up::State::Ready(_)) {
                        p.circle_filled(c + Vec2::new(10., -9.), 3.2, Color32::from_rgb(150, 130, 255));
                    }
                }
                1 => {
                    p.line_segment([c - Vec2::X * k, c + Vec2::X * k], st);
                }
                2 if max => {
                    p.rect_stroke(Rect::from_center_size(c + Vec2::new(-1.2, 1.2), Vec2::splat(7.6)), 1.5, st, egui::StrokeKind::Middle);
                    p.line(vec![c + Vec2::new(-1.6, -4.6), c + Vec2::new(4.6, -4.6), c + Vec2::new(4.6, 1.6)], st);
                }
                2 => {
                    p.rect_stroke(Rect::from_center_size(c, Vec2::splat(9.)), 1.5, st, egui::StrokeKind::Middle);
                }
                _ => {
                    p.line_segment([c - Vec2::splat(k), c + Vec2::splat(k)], st);
                    p.line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], st);
                }
            }
            if resp.clicked() {
                match i {
                    0 => ctx.data_mut(|d| d.insert_temp(menu_id(), !d.get_temp::<bool>(menu_id()).unwrap_or(false))),
                    1 => ctx.send_viewport_cmd(V::Minimized(true)),
                    2 => ctx.send_viewport_cmd(V::Maximized(!max)),
                    _ => ctx.send_viewport_cmd(V::Close),
                }
            }
        }
    });
    let skin = skin(ink);
    if ctx.data(|d| d.get_temp::<bool>(menu_id()).unwrap_or(false)) {
        menu(ctx, full, &skin);
    }
    notice(ctx, full, &skin);
    let Some(m) = ctx.pointer_latest_pos() else { return };
    // --- edges resize the window
    if !max {
        let e = 6.;
        let (l, r, t, b) = (m.x < full.left() + e, m.x > full.right() - e, m.y < full.top() + e, m.y > full.bottom() - e);
        let d = match (l, r, t, b) {
            (true, _, true, _) => Some((D::NorthWest, CursorIcon::ResizeNwSe)),
            (_, true, true, _) => Some((D::NorthEast, CursorIcon::ResizeNeSw)),
            (true, _, _, true) => Some((D::SouthWest, CursorIcon::ResizeNeSw)),
            (_, true, _, true) => Some((D::SouthEast, CursorIcon::ResizeNwSe)),
            (true, ..) => Some((D::West, CursorIcon::ResizeHorizontal)),
            (_, true, ..) => Some((D::East, CursorIcon::ResizeHorizontal)),
            (_, _, true, _) => Some((D::North, CursorIcon::ResizeVertical)),
            (_, _, _, true) => Some((D::South, CursorIcon::ResizeVertical)),
            _ => None,
        };
        if let (Some((d, c)), true) = (d, full.contains(m)) {
            ctx.set_cursor_icon(c);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(V::BeginResize(d));
                return;
            }
        }
    }
    // --- the empty part of the top strip moves it
    let small = |id: egui::Id| ctx.read_response(id).is_some_and(|r| r.rect.height() < 160.);
    let (press, dbl, start) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.button_double_clicked(egui::PointerButton::Primary), i.pointer.is_decidedly_dragging() && i.pointer.primary_down()));
    let top = |p: Pos2| p.y < full.top() + 64. && !zone.contains(p);
    // (ids are copied out first: asking egui about them while it lends the snapshot would lock up)
    let ids: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.drag_started.iter().chain(s.dragged.iter()).chain(s.hovered.iter()).copied().collect());
    let busy = ids.into_iter().any(small);
    let moving = egui::Id::new("chrome-moving");
    if start && press.is_some_and(top) && !busy {
        if !ctx.data(|d| d.get_temp::<bool>(moving).unwrap_or(false)) {
            ctx.data_mut(|d| d.insert_temp(moving, true));
            ctx.send_viewport_cmd(V::StartDrag);
        }
    } else if !start {
        ctx.data_mut(|d| d.insert_temp(moving, false));
    }
    if dbl && top(m) && !busy {
        ctx.send_viewport_cmd(V::Maximized(!max));
    }
}

fn menu_id() -> egui::Id {
    egui::Id::new("chrome-menu")
}
/// Dark buttons mean a light app, and the other way round.
fn skin(ink: Color32) -> Skin {
    let light = ink.r() as u32 + ink.g() as u32 + ink.b() as u32 <= 380;
    let (ink, paper) = if light { (Color32::from_rgb(28, 26, 34), Color32::from_rgb(250, 249, 251)) } else { (Color32::from_rgb(240, 239, 245), Color32::from_rgb(27, 27, 33)) };
    Skin { ink, soft: ink.gamma_multiply(0.66), paper, accent: if light { Color32::from_rgb(86, 64, 214) } else { Color32::from_rgb(168, 152, 255) }, on_accent: if light { Color32::WHITE } else { Color32::from_rgb(20, 16, 40) }, danger: Color32::from_rgb(214, 58, 54), radius: 8. }
}
fn panel(p: &egui::Painter, r: Rect, s: &Skin) {
    p.add(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(90) }.as_shape(r, 12.));
    p.rect(r, 12., s.paper, Stroke::new(1., fade(s.ink, 0.12)), egui::StrokeKind::Inside);
}
fn switch(ui: &egui::Ui, r: Rect, label: &str, on: bool, s: &Skin) -> bool {
    let (resp, h) = crate::hit(ui, r, ("switch", label));
    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.14);
    let p = ui.painter();
    p.text(r.left_center(), Align2::LEFT_CENTER, label, body(14.), s.ink);
    let k = Rect::from_min_size(Pos2::new(r.right() - 36., r.center().y - 10.), Vec2::new(36., 20.));
    p.rect_filled(k, 10., fade(s.ink, 0.2 + 0.08 * h).lerp_to_gamma(s.accent, t));
    p.circle_filled(Pos2::new(k.left() + 10. + 16. * t, k.center().y), 7., Color32::WHITE);
    resp.clicked()
}
fn menu(ctx: &egui::Context, full: Rect, s: &Skin) {
    let mut pf = suite::prefs();
    let old = pf;
    let r = Rect::from_min_size(Pos2::new(full.right() - 292., full.top() + 46.), Vec2::new(280., 144.));
    egui::Area::new("chrome-menu".into()).order(egui::Order::Tooltip).fixed_pos(r.min).constrain(false).default_size(r.size()).show(ctx, |ui| {
        ui.set_min_size(r.size());
        ui.interact(r, ui.id().with("back"), Sense::click_and_drag());
        panel(ui.painter(), r, s);
        let (x, w) = (r.left() + 18., r.width() - 36.);
        let mut y = r.top() + 16.;
        if switch(ui, rect(x, y, w, 26.), "Look for updates every day", pf.updates, s) {
            pf.updates = !pf.updates;
        }
        y += 36.;
        if let Some(me) = suite::me() {
            let (txt, can) = match up::state() {
                up::State::Looking => ("Looking…".to_string(), false),
                up::State::Latest => ("This is the latest version.".to_string(), false),
                up::State::Ready(n) => (format!("{} is ready.", n.version), false),
                up::State::Getting(_) => ("Updating…".into(), false),
                _ => (format!("{} {}", up::title(me.app), me.version), true),
            };
            ui.painter().text(Pos2::new(x, y + 8.), Align2::LEFT_CENTER, txt, body(13.), s.soft);
            if can && link(ui, Pos2::new(x + w - 70., y), "Look now", false, s).0 {
                up::check(true);
            }
        }
        y += 28.;
        ui.painter().line_segment([Pos2::new(x, y), Pos2::new(x + w, y)], Stroke::new(1., fade(s.ink, 0.1)));
        if link(ui, Pos2::new(x, y + 16.), "Support BOX² Studio", false, s).0 {
            sys::open_url(sys::SUPPORT_URL);
        }
    });
    if pf != old {
        suite::set_prefs(pf);
    }
    let away = ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.contains(p) && !(p.y < full.top() + 42. && p.x > full.right() - BUTTONS)));
    if away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.insert_temp(menu_id(), false));
        if up::state() == up::State::Latest {
            up::dismiss();
        }
    }
}
/// One line at the bottom: a new version, or a word from the studio. Never opens by itself twice.
fn notice(ctx: &egui::Context, full: Rect, s: &Skin) {
    let st = up::state();
    let (title, sub, go, later) = match (&st, suite::me()) {
        (up::State::Ready(r), Some(me)) => (format!("{} {} is ready", up::title(me.app), r.version), r.notes.clone(), "Update", "Later"),
        (up::State::Getting(_), _) => (format!("Updating… {:.0} %", up::progress() * 100.), String::new(), "", ""),
        (up::State::Done(_), _) => ("Updated".into(), "Restart to use the new version.".into(), "Restart", "Later"),
        (up::State::Failed(e), _) => ("No update".into(), e.clone(), "", "Close"),
        _ => match up::news() {
            Some(m) => ("BOX² Studio".into(), m.text, "", "Got it"),
            // the check runs on another thread: look again now and then
            None => return ctx.request_repaint_after(std::time::Duration::from_secs(2)),
        },
    };
    let w = 520f32.min(full.width() - 40.);
    let g = ctx.fonts(|f| f.layout(sub.chars().take(400).collect(), body(13.5), s.soft, w - 250.));
    let h = if sub.is_empty() { 60. } else { 54. + g.size().y };
    let t = ctx.animate_bool_with_time(egui::Id::new("notice-in"), true, 0.28);
    let r = Rect::from_min_size(Pos2::new(full.center().x - w / 2., full.bottom() - 24. - h + (1. - t) * (1. - t) * 40.), Vec2::new(w, h));
    egui::Area::new("chrome-notice".into()).order(egui::Order::Tooltip).fixed_pos(r.min).constrain(false).default_size(r.size()).show(ctx, |ui| {
        ui.set_min_size(r.size());
        ui.interact(r, ui.id().with("back"), Sense::click_and_drag());
        panel(ui.painter(), r, s);
        ui.painter().text(r.min + Vec2::new(20., if sub.is_empty() { 20. } else { 16. }), Align2::LEFT_TOP, title, crate::semi(15.), s.ink);
        ui.painter().galley(r.min + Vec2::new(20., 38.), g, s.soft);
        let y = r.center().y - 19.;
        if !go.is_empty() && button(ui, rect(r.right() - 112., y, 94., 38.), go, Btn::Main, s) {
            if let up::State::Done(exe) = &st {
                up::restart(exe);
                ctx.send_viewport_cmd(V::Close);
            } else {
                up::install();
            }
        }
        let x = r.right() - if go.is_empty() { 100. } else { 204. };
        if !later.is_empty() && button(ui, rect(x, y, 82., 38.), later, Btn::Ghost, s) {
            if st == up::State::Idle { up::news_read() } else { up::dismiss() }
        }
        if let up::State::Getting(_) = st {
            ui.painter().rect_filled(rect(r.left() + 20., r.bottom() - 14., (w - 40.) * up::progress(), 3.), 1.5, s.accent);
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    });
}

/// Windows 11: round corners, no grey outline.
#[cfg(windows)]
pub fn soften(cc: &eframe::CreationContext) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(h: isize, a: u32, v: *const u32, n: u32) -> i32;
    }
    if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
        for (a, v) in [(33u32, 2u32), (34, 0xFFFF_FFFE)] {
            unsafe { DwmSetWindowAttribute(h.hwnd.get(), a, &v, 4) };
        }
    }
}
#[cfg(not(windows))]
pub fn soften(_cc: &eframe::CreationContext) {}
