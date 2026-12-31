#![cfg_attr(windows, windows_subsystem = "windows")]
//! Clipply — BOX² Studio. Everything you copied, on the cards of a desk-top rotary file.
mod clip;
mod store;

use gfx::egui::{self, Align2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Vec2};
use gfx::glam::{Mat4, Vec3};
use gfx::*;
use std::sync::{Arc, Mutex};
use store::{Content, Store};

const APP: &str = "Clipply";
const FACE: Fonts = fonts!("work-sans");
const TYPE: &[u8] = include_bytes!("../../../fonts/courier-prime-semi.ttf");
const S: Skin = Skin { ink: Color32::from_rgb(8, 30, 52), soft: Color32::from_rgb(22, 66, 104), paper: Color32::from_rgb(240, 248, 255), accent: Color32::from_rgb(8, 30, 52), on_accent: Color32::WHITE, danger: Color32::from_rgb(200, 44, 40), radius: 8. };
/// width of the list
const COL: f32 = 340.;
const LIMITS: [usize; 4] = [50, 200, 500, 1000];
const CARD: Vec3 = Vec3::new(1.95, 1.18, 0.008);

struct Card {
    id: u64,
    text: String,
    meta: String,
    image: bool,
    pinned: bool,
    chars: usize,
}
struct App {
    stage: Stage,
    art: Art,
    st: Arc<Mutex<Store>>,
    /// clipboard number of our own last copy, so it is not taken for a new one
    ours: Arc<Mutex<u32>>,
    ver: Arc<std::sync::atomic::AtomicU64>,
    seen: u64,
    cards: Vec<Card>,
    pos: f32,
    want: usize,
    acc: f32,
    knob: f32,
    q: String,
    kind: i32,
    cam: Camera,
    off: Vec2,
    toast: Toast,
    ask: bool,
    opts: bool,
    auto: bool,
    hide: bool,
    #[cfg(windows)]
    _keys: Option<global_hotkey::GlobalHotKeyManager>,
    key_ok: bool,
}
fn wrap(t: &str, w: usize, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in t.lines().map(|l| l.trim_end().replace('\t', "    ")).filter(|l| !l.trim().is_empty()) {
        let mut cur = String::new();
        for word in l.split_inclusive(' ') {
            for ch in word.chars().collect::<Vec<_>>().chunks(w) {
                if cur.chars().count() + ch.len() > w {
                    out.push(std::mem::take(&mut cur));
                }
                cur.extend(ch);
            }
        }
        out.push(cur);
        if out.len() > lines {
            break;
        }
    }
    if out.len() > lines {
        out.truncate(lines);
        if let Some(l) = out.last_mut() {
            let k: String = l.chars().take(w - 1).collect();
            *l = k + "…";
        }
    }
    out
}
impl App {
    fn new(ctx: &egui::Context) -> App {
        let st = Arc::new(Mutex::new(Store::load(sys::data_dir(APP))));
        #[cfg(not(windows))]
        {
            // off Windows (tests only): invented clips
            let mut s = st.lock().unwrap();
            if s.items.is_empty() {
                for t in ["Example: 12 Harbour Street, 3rd floor, door code on request", "https://example.com/a-page-worth-keeping", "fn main() {\n    println!(\"hello\");\n}", "Shopping list\n- coffee\n- oranges\n- light bulbs\n- tape", "Example quote: the best tool is the one you forget you are using.", "Order number EX-2026-0042", "Meeting moved to Thursday, 14:30. Bring the prototype and the two spare cables, we will test both versions before lunch."] {
                    s.add(Content::Text(t.into()));
                }
                let id = s.items[3].id;
                s.toggle_pin(id);
            }
        }
        let ours = Arc::new(Mutex::new(0u32));
        let ver = Arc::new(std::sync::atomic::AtomicU64::new(1));
        // the watcher has its own thread: it keeps working with the window closed
        {
            let (st, ours, ver, c) = (st.clone(), ours.clone(), ver.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut seq = 0u32;
                let mut first = true;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(450));
                    let (keep, paused) = {
                        let s = st.lock().unwrap();
                        (s.settings.keep_images, s.settings.paused)
                    };
                    if std::mem::take(&mut first) || paused {
                        seq = clip::sequence(); // copied before Clipply started, or during a pause: not even read
                        continue;
                    }
                    let got = {
                        let o = ours.lock().unwrap(); // held while we copy, so both never cross
                        if *o != 0 && *o == clip::sequence() {
                            seq = *o;
                        }
                        clip::read_clipboard(&mut seq, keep)
                    };
                    if let Some(x) = got {
                        st.lock().unwrap().add(x);
                        ver.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        c.request_repaint();
                    }
                }
            });
        }
        #[allow(unused_mut)]
        let mut key_ok = true;
        #[cfg(windows)]
        let keys = {
            use global_hotkey::hotkey::{Code, HotKey, Modifiers};
            use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
            let k = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyV);
            let m = global_hotkey::GlobalHotKeyManager::new().ok();
            key_ok = m.as_ref().is_some_and(|m| m.register(k).is_ok());
            std::thread::spawn(move || {
                while let Ok(e) = GlobalHotKeyEvent::receiver().recv() {
                    if e.id == k.id() && e.state == HotKeyState::Pressed {
                        sys::show_window(APP, true);
                    }
                }
            });
            m
        };
        ctx.set_visuals(egui::Visuals::light());
        App {
            stage: Stage::default(), art: Art::new(0), st, ours, ver, seen: 0, cards: vec![], pos: -1., want: 0, acc: 0., knob: 0., q: String::new(), kind: 0,
            cam: Camera { target: Vec3::new(0., 1.5, 0.), yaw: 0.8, pitch: 0.4, dist: 11., fov: 0.5, shift: 0. }, off: Vec2::ZERO, toast: Toast::default(), ask: false, opts: false, auto: sys::autostart("BOX2 Clipply"), hide: std::env::args().any(|a| a == "--background"),
            #[cfg(windows)]
            _keys: keys,
            key_ok,
        }
    }
    fn reload(&mut self) {
        let s = self.st.lock().unwrap();
        self.cards = s.filtered(&self.q, self.kind).into_iter().map(|i| {
            let (text, image, chars) = match &i.content {
                Content::Text(t) => (t.chars().take(900).collect::<String>(), false, t.chars().count()),
                Content::Image { width, height, .. } => (format!("Picture, {width} × {height}"), true, 0),
            };
            Card { id: i.id, text, meta: sys::format_time(i.time()), image, pinned: i.pinned, chars }
        }).collect();
        self.want = self.want.min(self.cards.len().saturating_sub(1));
    }
    fn change(&mut self, f: impl FnOnce(&mut Store)) {
        f(&mut self.st.lock().unwrap());
        self.reload();
    }
    fn copy(&mut self, ctx: &egui::Context, hide: bool) {
        let Some(c) = self.cards.get(self.want) else { return };
        let id = c.id;
        let ok = {
            let mut o = self.ours.lock().unwrap();
            let ok = clip::write_clipboard(&self.st.lock().unwrap(), id);
            *o = clip::sequence();
            ok
        };
        if ok {
            self.change(|s| s.bump(id));
            self.want = self.cards.iter().position(|c| c.id == id).unwrap_or(0);
            self.toast.say(ctx, "Copied. Paste it with Ctrl+V.");
            if hide {
                sys::show_window(APP, false);
            }
        } else {
            self.toast.say(ctx, "Windows would not take this one back.");
        }
    }
    fn rolodex(&mut self, ctx: &egui::Context, dt: f32, hov: bool) -> Scene {
        let before = self.pos;
        self.pos += (self.want as f32 - self.pos) * ease(dt, 9.);
        self.knob += (self.pos - before) * 0.5;
        let mut s = Scene::default();
        s.cube(Vec3::new(0., -1., 0.), Vec3::new(40., 1., 40.), 0.01, Mat::new(0x3FA9F0, 0.45, 0.).kind(PLASTER));
        let black = Mat::new(0x17191D, 0.32, 0.2);
        let chrome = Mat::new(0xE9ECEF, 0.09, 1.);
        let ax = Vec3::new(0., 1.02, 0.);
        // frame
        for e in [-1., 1.] {
            let x = e * 2.32;
            s.rod(Vec3::new(x, 0.07, -0.95), Vec3::new(x, 1.02, 0.), 0.055, chrome);
            s.rod(Vec3::new(x, 0.07, 0.95), Vec3::new(x, 1.02, 0.), 0.055, chrome);
            s.rod(Vec3::new(x, 0.07, -1.15), Vec3::new(x, 0.07, 1.15), 0.055, chrome);
            for z in [-1.1, 1.1] {
                s.cyl(Vec3::new(x, 0.05, z), 0.10, 0.05, 0.02, black);
            }
            let m = Mat4::from_translation(ax + Vec3::X * e * 2.62) * Mat4::from_rotation_x(self.knob) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
            s.add(Shape::Cyl, m, Vec3::new(0.34, 0.14, 0.34), 0.04, black);
            for i in 0..14 {
                s.add(Shape::Cyl, m * Mat4::from_rotation_y(i as f32 / 14. * std::f32::consts::TAU) * Mat4::from_translation(Vec3::X * 0.34), Vec3::new(0.035, 0.12, 0.035), 0.015, black);
            }
            s.add(Shape::Cyl, m, Vec3::new(0.13, 0.155, 0.13), 0.02, chrome);
        }
        for z in [-0.95, 0.95] {
            s.rod(Vec3::new(-2.32, 0.07, z), Vec3::new(2.32, 0.07, z), 0.045, chrome);
        }
        s.rod(ax - Vec3::X * 2.6, ax + Vec3::X * 2.6, 0.05, chrome);
        s.rod(ax - Vec3::X * 0.75, ax + Vec3::X * 0.75, 0.30, black);
        for x in [-0.75, 0.75] {
            s.add(Shape::Cyl, Mat4::from_translation(ax + Vec3::X * x) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(0.40, 0.03, 0.40), 0.015, chrome);
        }
        // cards: the current one stands, older ones lean back, passed ones have dropped to the front
        let n = self.cards.len();
        let base = self.pos.floor() as i64;
        for i in (base - 9).max(0)..(base + 26).min(n as i64) {
            let d = i as f32 - self.pos;
            let back = |d: f32| -0.20 - d.max(0.) * 0.085;
            let front = |d: f32| 1.95 + (-d - 1.).max(0.) * 0.075;
            let a = if d >= 0. { back(d) } else { let t = (-d).min(1.); let t = t * t * (3. - 2. * t); back(0.) + (front(d) - back(0.)) * t };
            let c = &self.cards[i as usize];
            let jit = (rnd(c.id as u32) - 0.5) * 0.02;
            let up = if d.abs() < 0.5 && hov { 0.05 } else { 0. };
            let m = Mat4::from_translation(ax) * Mat4::from_rotation_x(a) * Mat4::from_translation(Vec3::new(jit, 0.36 + CARD.y + up, 0.));
            let card = Mat::new(if c.pinned { 0xFFE08A } else { 0xFBF7EC }, 0.6, 0.);
            s.add(Shape::Box, m, CARD, 0.006, card);
            // index tab
            s.add(Shape::Box, m * Mat4::from_translation(Vec3::new(-1.35 + (i % 5) as f32 * 0.66, CARD.y + 0.07, 0.)), Vec3::new(0.27, 0.10, 0.007), 0.006, card);
            for x in [-0.42, 0.42] {
                s.add(Shape::Box, m * Mat4::from_translation(Vec3::new(x, -CARD.y - 0.03, 0.)), Vec3::new(0.09, 0.05, 0.007), 0.005, card);
            }
            if d > -1.5 && d < 5. {
                let (text, meta, img) = (c.text.clone(), c.meta.clone(), c.image.then(|| self.st.lock().unwrap().image_path(c.id)));
                let bg = if c.pinned { 0xFFE08A } else { 0xFBF7EC };
                let key = format!("{}{}", c.id, c.pinned);
                let l = self.art.layer(&self.stage, ctx, &key, move || {
                    if let Some(p) = img {
                        if let Ok(im) = image::open(p) {
                            // whole picture on the card, turned like every wide print
                            let (w, h) = (TEX_H, TEX_W);
                            let mut b = image::RgbaImage::from_pixel(w, h, image::Rgba([(bg >> 16) as u8, (bg >> 8) as u8, bg as u8, 255]));
                            let t = im.thumbnail(w - 60, h - 60).to_rgba8();
                            image::imageops::overlay(&mut b, &t, ((w - t.width()) / 2) as i64, ((h - t.height()) / 2) as i64);
                            return image::imageops::rotate90(&b);
                        }
                    }
                    let big = text.chars().count() < 90 && text.lines().count() < 4;
                    let (cols, rows, sz) = if big { (26, 5, 0.112) } else { (42, 9, 0.070) };
                    let v = wrap(&text, cols, rows);
                    let mut ink: Vec<Ink> = v.iter().enumerate().map(|(i, t)| Ink { t, x: 0.10, y: 0.24 + i as f32 * sz * 1.16, size: sz, rgb: 0x1B2430, align: 0 }).collect();
                    ink.push(Ink { t: &meta, x: 1.56, y: 0.10, size: 0.046, rgb: 0xB05A3C, align: 2 });
                    tag(TYPE, CARD.x / CARD.y, bg, &ink)
                });
                if let Some(l) = l {
                    s.add(Shape::Box, m * Mat4::from_translation(Vec3::Z * CARD.z), Vec3::new(CARD.x - 0.02, CARD.y - 0.02, 0.0012), 0.0004, Mat::new(0xFFFFFF, 0.6, 0.).tex(WIDE, l));
                    s.add(Shape::Box, m * Mat4::from_translation(Vec3::new(0., CARD.y - 0.30, CARD.z + 0.001)), Vec3::new(CARD.x - 0.02, 0.004, 0.001), 0.0004, Mat::new(0xD9684A, 0.6, 0.));
                }
            }
        }
        s
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if std::mem::take(&mut self.hide) {
            sys::show_window(APP, false);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !gfx::suite::update::leaving() && cfg!(windows) && !self.st.lock().unwrap().settings.paused {
            // closing only hides it, so copies keep being saved; Quit is in the options
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            sys::show_window(APP, false);
        }
        let v = self.ver.load(std::sync::atomic::Ordering::Relaxed);
        if v != self.seen {
            self.seen = v;
            self.want = 0;
            self.reload();
        }
        let dt = frame_dt(ctx);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(S.paper)).show(ctx, |ui| self.ui(ui, dt));
        animate(ctx);
    }
}
impl App {
    fn ui(&mut self, ui: &mut egui::Ui, dt: f32) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let view = ui.interact(full, ui.id().with("v"), Sense::click_and_drag());
        let n = self.cards.len();
        // wheel, drag or arrows turn the file
        if view.hovered() {
            self.acc -= ctx.input(|i| i.smooth_scroll_delta.y);
        }
        if view.dragged() {
            self.acc -= view.drag_delta().y * 1.4;
        }
        let k = (self.acc / 34.).trunc();
        self.acc -= k * 34.;
        let mut w = self.want as i64 + k as i64;
        for (key, d) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, 8), (Key::PageUp, -8)] {
            if ctx.input(|i| i.key_pressed(key)) {
                w += d;
            }
        }
        self.want = w.clamp(0, (n as i64 - 1).max(0)) as usize;
        let m = ctx.pointer_hover_pos().map(|p| (p - full.center()) / full.size()).unwrap_or(Vec2::ZERO);
        self.off += (m - self.off) * ease(dt, 3.);
        let goal = Camera { target: Vec3::new(0., 1.62, 0.2), yaw: -self.off.x * 0.22, pitch: 0.24 + self.off.y * 0.12, dist: 12.2, fov: 0.56, shift: 0.26 };
        self.cam.approach(&goal, dt, 3.);
        let on = view.hover_pos().is_some_and(|p| {
            let (o, d) = self.cam.ray(full, p);
            ray_box(o, d, Vec3::new(0., 2.5, -0.3), Vec3::new(1.95, 1.18, 0.25)).is_some()
        }) && n > 0;
        if on {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            if view.clicked() {
                self.copy(&ctx, false);
            }
        }
        let s = self.rolodex(&ctx, dt, on);
        let look = Look { sun_dir: Vec3::new(-0.6, 1.0, 0.75), sun: [3.0, 2.9, 2.75], sky_top: [0.80, 0.90, 1.0], sky_bot: [0.34, 0.46, 0.58], bg: [0.05, 0.36, 0.78], softbox: 1.0, exposure: 0.84, bloom: 0.2, dof: 0.12, vignette: 0.4, ao: 0.4, extent: 5.6, fade: 24., focus: None, leaves: 0. };
        self.stage.paint(ui, full, s, self.cam, look);
        let p = ui.painter().clone();
        let sky = Color32::from_rgb(98, 196, 240);
        p.rect_filled(Rect::from_min_max(Pos2::new(full.left(), full.bottom() - 112.), full.max), 0., sky);
        // left: everything you copied, newest first. The rotary file shows the one you point at.
        let col = Rect::from_min_max(full.min, Pos2::new(full.left() + COL, full.bottom()));
        ui.interact(col, ui.id().with("col"), Sense::click_and_drag());
        p.rect_filled(col, 0., S.paper);
        p.text(col.min + Vec2::new(28., 22.), Align2::LEFT_TOP, APP, bold(26.), S.ink);
        p.galley(col.min + Vec2::new(28., 58.), p.layout("Copy with Ctrl+C as usual: it is kept here. Click a line to copy it again.".into(), body(13.5), S.soft, COL - 56.), S.soft);
        if n > 0 {
            let cards = &self.cards;
            let want = self.want;
            let area = Rect::from_min_max(col.min + Vec2::new(16., 186.), Pos2::new(col.right() - 6., full.bottom() - 48.));
            let hitrow = list(ui, "copies", area, 54., n, &S, |ui, r, i, h| {
                let q = ui.painter();
                let c = &cards[i];
                if i == want || h > 0. {
                    q.rect_filled(r.shrink2(Vec2::new(0., 1.)), 8., if i == want { Color32::from_rgb(190, 226, 250) } else { fade(S.ink, 0.06 * h) });
                }
                if c.pinned {
                    q.rect_filled(rect(r.left() + 2., r.top() + 14., 3., 26.), 1.5, Color32::from_rgb(240, 180, 40));
                }
                let one: String = c.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
                q.text(r.min + Vec2::new(12., 9.), Align2::LEFT_TOP, elide(q, &one, semi(14.), r.width() - 26.), semi(14.), S.ink);
                q.text(r.min + Vec2::new(12., 29.), Align2::LEFT_TOP, &c.meta, body(12.), S.soft);
            });
            if let Some((i, _)) = hitrow {
                self.want = i;
                self.copy(&ctx, false);
            }
        }
        p.text(Pos2::new(col.left() + 28., full.bottom() - 34.), Align2::LEFT_TOP, format!("{} kept on this PC only", if n == 1 { "1 copy".into() } else { format!("{n} copies") }), body(12.5), S.soft);
        // top: search, kinds
        let r = field(ui, rect(col.left() + 28., full.top() + 110., COL - 56., 28.), &mut self.q, "Find something you copied", 16., &S);
        let mut redo = r.changed();
        let mut x = full.left() + 28.;
        for (i, t) in ["All", "Text", "Pictures", "Pinned"].iter().enumerate() {
            let (c, e) = link(ui, Pos2::new(x, full.top() + 154.), t, self.kind == i as i32, &S);
            if c {
                self.kind = i as i32;
                redo = true;
            }
            x = e + 16.;
        }
        if link(ui, Pos2::new(full.right() - 82. - BUTTONS, full.top() + 14.), "Options", self.opts, &S).0 {
            self.opts = !self.opts;
        }
        if redo {
            self.want = 0;
            self.reload();
        }
        if n == 0 {
            let c = full.center() + Vec2::new(COL / 2., -60.);
            p.text(c, Align2::CENTER_CENTER, if self.q.is_empty() { "Copy something" } else { "No card says that" }, bold(40.), S.ink);
            p.text(c + Vec2::Y * 40., Align2::CENTER_CENTER, if self.q.is_empty() { "It lands on a card here, and stays until you throw it away." } else { "Try fewer letters." }, body(17.), S.ink);
        } else {
            let c = &self.cards[self.want];
            let (id, pin) = (c.id, c.pinned);
            let y = full.bottom() - 86.;
            let cx = full.center().x + COL / 2. - 20.;
            if button(ui, rect(cx - 210., y, 170., 50.), "Copy it again", Btn::Main, &S) || ctx.input(|i| i.key_pressed(Key::Enter)) {
                let h = ctx.input(|i| i.key_pressed(Key::Enter));
                self.copy(&ctx, h);
            }
            if button(ui, rect(cx - 30., y, 110., 50.), if pin { "Unpin" } else { "Pin" }, Btn::Ghost, &S) {
                self.change(|s| s.toggle_pin(id));
                self.want = self.cards.iter().position(|c| c.id == id).unwrap_or(0);
            }
            if button(ui, rect(cx + 90., y, 120., 50.), "Throw away", Btn::Ghost, &S) || (!r.has_focus() && ctx.input(|i| i.key_pressed(Key::Delete))) {
                self.change(|s| s.remove(id));
            }
            if let Some(c) = self.cards.get(self.want) {
                p.text(Pos2::new(full.left() + COL + 28., y + 6.), Align2::LEFT_TOP, format!("Card {} of {}", self.want + 1, self.cards.len()), semi(16.), S.ink);
                if !c.image {
                    p.text(Pos2::new(full.left() + COL + 28., y + 28.), Align2::LEFT_TOP, format!("{} characters", sys::format_count(c.chars as u64)), body(13.5), S.ink);
                }
            }
        }
        p.text(Pos2::new(full.right() - 24., full.bottom() - 124.), Align2::RIGHT_BOTTOM, if self.key_ok { "Ctrl+Shift+V opens Clipply from anywhere" } else { "Ctrl+Shift+V is taken by another app" }, body(13.5), S.ink);
        if studio(ui, full.max - Vec2::new(24., 14.), &S) {
            sys::open_url(sys::SUPPORT_URL);
        }
        if self.opts {
            let b = Rect::from_min_size(Pos2::new(full.right() - 376., full.top() + 72.), Vec2::new(340., 262.));
            ui.interact(b, ui.id().with("o"), Sense::click());
            p.rect_filled(b, 12., S.paper);
            let mut s = self.st.lock().unwrap().settings.clone();
            let was = (s.keep_images, s.max_items, s.paused);
            let l = b.left() + 30.;
            for (i, (t, on)) in [("Keep pictures too", s.keep_images), ("Pause, save nothing", s.paused), ("Start with Windows", self.auto)].into_iter().enumerate() {
                let c = Pos2::new(l, b.top() + 34. + i as f32 * 36.);
                if tick(ui, c, on, ("o", i), &S) {
                    match i {
                        0 => s.keep_images = !on,
                        1 => s.paused = !on,
                        _ => {
                            self.auto = !on;
                            sys::set_autostart("BOX2 Clipply", self.auto);
                        }
                    }
                }
                p.text(c + Vec2::new(18., 0.), Align2::LEFT_CENTER, t, semi(15.), S.ink);
            }
            p.text(Pos2::new(l - 9., b.top() + 140.), Align2::LEFT_TOP, "Cards to keep", body(14.), S.soft);
            let mut x = l + 98.;
            for v in LIMITS {
                let (c, e) = link(ui, Pos2::new(x, b.top() + 140.), &v.to_string(), s.max_items == v, &S);
                if c {
                    s.max_items = v;
                }
                x = e + 16.;
            }
            if (s.keep_images, s.max_items, s.paused) != was {
                self.change(|st| {
                    st.settings = s;
                    st.trim();
                    st.save();
                });
            }
            if button(ui, rect(l - 9., b.bottom() - 62., 170., 40.), "Empty the file", Btn::Ghost, &S) {
                self.ask = true;
            }
            if button(ui, rect(l + 171., b.bottom() - 62., 90., 40.), "Quit", Btn::Ghost, &S) {
                std::process::exit(0);
            }
        }
        if self.ask {
            if let Some(go) = confirm(ui, full, "Throw away every card?", "Pinned cards stay. The others are deleted for good.", "Throw away", true, &S) {
                self.ask = false;
                if go {
                    self.change(|s| s.clear_unpinned());
                }
            }
        }
        self.toast.show(ui, Rect::from_min_max(full.min + Vec2::new(COL, 0.), full.max - Vec2::new(0., 96.)), &S);
    }
}
fn main() {
    gfx::start!();
    if !sys::first_copy(APP) {
        return;
    }
    chrome_ink(0x081E34);
    run_with(APP, include_bytes!("../logo.png"), [1280., 840.], FACE, |cc| App::new(&cc.egui_ctx));
}
