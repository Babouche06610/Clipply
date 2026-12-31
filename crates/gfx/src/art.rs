//! Printed matter: typographic covers for things without artwork, and a cache of texture layers.
use crate::{Stage, LAYERS, TEX_H, TEX_W};
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

fn hash(s: &str) -> u32 {
    s.bytes().fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619))
}
const PAIRS: [(u32, u32, u32); 8] = [
    (0xE4572E, 0xFFE8D6, 0x17171A),
    (0x1D3557, 0xF1FAEE, 0xE63946),
    (0xF2C14E, 0x1B1B1E, 0xD7263D),
    (0x2A6F57, 0xF4F1DE, 0xF2A541),
    (0x5B2A86, 0xF7EBFF, 0xFF9F45),
    (0xE9E3D5, 0x1C1C1C, 0x2F6BFF),
    (0x101418, 0xF5F5F5, 0x3DDC97),
    (0xB23A48, 0xFCECC9, 0x2B2D42),
];

/// A cover in the spirit of mid-century print: one flat colour, one shape, a big title.
/// `square` art is laid out as a square and stretched to the layer size.
pub fn poster(title: &str, sub: &str, square: bool) -> RgbaImage {
    let (w, h) = (TEX_W, if square { TEX_W } else { TEX_H });
    let k = hash(title);
    let (bg, fg, ac) = PAIRS[(k % 8) as usize];
    let px = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let (bg, fg, ac) = (px(bg), px(fg), px(ac));
    let mut im = RgbaImage::new(w, h);
    let shape = (k / 8) % 5;
    let (cx, cy, r) = (w as f32 * 0.62, h as f32 * 0.60, w as f32 * 0.42);
    for (x, y, p) in im.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 - cx, y as f32 - cy);
        let d = (fx * fx + fy * fy).sqrt();
        let aa = |v: f32| (0.5 - v).clamp(0., 1.);
        let a = match shape {
            0 => aa(d - r),
            1 => aa((d % 44.) - 22.) * aa(d - r * 1.5),
            2 => aa(d - r) * aa((fy + 1000.) % 36. - 24.),
            3 => aa((fx + fy).abs().max((fx - fy).abs()) - r * 1.1),
            _ => aa((d - r * 0.8).abs() - r * 0.22),
        };
        let mut c = [0.; 3];
        for i in 0..3 {
            c[i] = bg[i] + (ac[i] - bg[i]) * a;
        }
        *p = Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
    }
    let f = FontRef::try_from_slice(include_bytes!("../../../fonts/Inter-ExtraBold.otf")).unwrap();
    let words: Vec<&str> = title.split_whitespace().collect();
    let mut size = w as f32 * 0.19;
    let lines = loop {
        let s = f.as_scaled(PxScale::from(size));
        let ww = |t: &str| t.chars().map(|c| s.h_advance(f.glyph_id(c))).sum::<f32>();
        let mut l: Vec<String> = vec![];
        for x in &words {
            match l.last_mut() {
                Some(p) if ww(&format!("{p} {x}")) < w as f32 * 0.86 => {
                    p.push(' ');
                    p.push_str(x);
                }
                _ => l.push(x.to_string()),
            }
        }
        if (l.iter().all(|t| ww(t) < w as f32 * 0.88) && l.len() as f32 * size * 0.95 < h as f32 * 0.6) || size < 24. {
            break l;
        }
        size *= 0.92;
    };
    let mut text = |t: &str, x0: f32, base: f32, size: f32| {
        let s = f.as_scaled(PxScale::from(size));
        let mut x = x0;
        for c in t.chars() {
            let id = f.glyph_id(c);
            if let Some(o) = f.outline_glyph(id.with_scale_and_position(size, point(x, base))) {
                let b = o.px_bounds();
                o.draw(|gx, gy, a| {
                    let (px, py) = (gx as i32 + b.min.x as i32, gy as i32 + b.min.y as i32);
                    if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                        let p = im.get_pixel_mut(px as u32, py as u32);
                        for i in 0..3 {
                            p[i] = (p[i] as f32 + (fg[i] - p[i] as f32) * a.min(1.)) as u8;
                        }
                    }
                });
            }
            x += s.h_advance(id);
        }
    };
    let m = w as f32 * 0.07;
    for (i, l) in lines.iter().enumerate() {
        text(l, m, m + size * (0.75 + i as f32 * 0.92), size);
    }
    text(sub, m, h as f32 - m, w as f32 * 0.05);
    if square { image::imageops::resize(&im, TEX_W, TEX_H, image::imageops::FilterType::Triangle) } else { im }
}

/// Centred white text on nothing, one layer wide. Size is a fraction of the width.
pub fn caption(t: &str, size: f32) -> RgbaImage {
    let f = FontRef::try_from_slice(include_bytes!("../../../fonts/Inter-ExtraBold.otf")).unwrap();
    let (w, sz) = (TEX_W as f32, size * TEX_W as f32);
    let s = f.as_scaled(PxScale::from(sz));
    let ww = |t: &str| t.chars().map(|c| s.h_advance(f.glyph_id(c))).sum::<f32>();
    let mut lines: Vec<String> = vec![];
    for x in t.split_whitespace() {
        match lines.last_mut() {
            Some(p) if ww(&format!("{p} {x}")) < w * 0.86 => *p = format!("{p} {x}"),
            _ => lines.push(x.into()),
        }
    }
    lines.truncate(3);
    let mut im = RgbaImage::new(TEX_W, (sz * 1.25 * lines.len() as f32) as u32 + 8);
    for (i, l) in lines.iter().enumerate() {
        let mut x = (w - ww(l)) / 2.;
        for c in l.chars() {
            let id = f.glyph_id(c);
            if let Some(o) = f.outline_glyph(id.with_scale_and_position(sz, point(x, sz * (0.95 + 1.25 * i as f32)))) {
                let b = o.px_bounds();
                o.draw(|gx, gy, a| {
                    let (px, py) = (gx as i32 + b.min.x as i32, gy as i32 + b.min.y as i32);
                    if px >= 0 && py >= 0 && (px as u32) < im.width() && (py as u32) < im.height() {
                        im.put_pixel(px as u32, py as u32, Rgba([245, 245, 245, (a.min(1.) * 255.) as u8]));
                    }
                });
            }
            x += s.h_advance(id);
        }
    }
    im
}

/// Loads pictures in the background and hands out texture layers, recycling the least recent.
pub struct Art {
    map: HashMap<String, (u32, u64, bool)>,
    tick: u64,
    first: u32,
    tx: Sender<(String, RgbaImage)>,
    rx: Receiver<(String, RgbaImage)>,
}
impl Art {
    /// Layers below `first` stay free for the app.
    pub fn new(first: u32) -> Art {
        let (tx, rx) = channel();
        Art { map: HashMap::new(), tick: 0, first, tx, rx }
    }
    pub fn layer(&mut self, stage: &Stage, ctx: &egui::Context, key: &str, load: impl FnOnce() -> RgbaImage + Send + 'static) -> Option<u32> {
        self.tick += 1;
        while let Ok((k, im)) = self.rx.try_recv() {
            if let Some(e) = self.map.get_mut(&k) {
                e.2 = true;
                stage.set_raw(e.0, im);
            }
        }
        if let Some(e) = self.map.get_mut(key) {
            e.1 = self.tick;
            return e.2.then_some(e.0);
        }
        let l = if self.map.len() < LAYERS as usize - self.first as usize {
            self.first + self.map.len() as u32
        } else {
            // only recycle finished layers that were not used just now
            let (k, l) = self.map.iter().filter(|x| x.1 .2 && x.1 .1 + 200 < self.tick).min_by_key(|x| x.1 .1).map(|x| (x.0.clone(), x.1 .0))?;
            self.map.remove(&k);
            l
        };
        self.map.insert(key.into(), (l, self.tick, false));
        let (tx, k, c) = (self.tx.clone(), key.to_string(), ctx.clone());
        std::thread::spawn(move || {
            tx.send((k, load())).ok();
            c.request_repaint();
        });
        None
    }
}
/// Resizes any picture to a layer: cropped to 2:3, or cropped square then stretched.
pub fn fit(im: &image::DynamicImage, square: bool) -> RgbaImage {
    let f = image::imageops::FilterType::Triangle;
    if square {
        im.resize_to_fill(TEX_W, TEX_W, f).resize_exact(TEX_W, TEX_H, f).to_rgba8()
    } else {
        im.resize_to_fill(TEX_W, TEX_H, f).to_rgba8()
    }
}

/// One line printed on an object. x, y, size are fractions of the object's height.
pub struct Ink<'a> {
    pub t: &'a str,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub rgb: u32,
    /// 0 left, 1 centre, 2 right
    pub align: u8,
}
/// Prints text for a face of the given aspect (width / height). Lines that are too long are cut.
pub fn tag(face: &'static [u8], aspect: f32, bg: u32, lines: &[Ink]) -> RgbaImage {
    let c = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255];
    let (tw, th) = if aspect > 1. { (TEX_H, TEX_W) } else { (TEX_W, TEX_H) };
    let mut im = RgbaImage::from_pixel(tw, th, Rgba(c(bg)));
    let f = FontRef::try_from_slice(face).unwrap();
    let inter = FontRef::try_from_slice(include_bytes!("../../../fonts/Inter-Medium.otf")).unwrap();
    let (h, sx) = (th as f32, tw as f32 / (th as f32 * aspect));
    for l in lines {
        let sc = PxScale { x: l.size * h * sx, y: l.size * h };
        let pick = |ch: char| if f.glyph_id(ch).0 != 0 { &f } else { &inter };
        let adv = |ch: char| pick(ch).as_scaled(sc).h_advance(pick(ch).glyph_id(ch));
        let x0 = l.x * h * sx;
        let max = if l.align == 2 { x0 * 0.97 } else if l.align == 1 { tw as f32 * 0.94 } else { tw as f32 * 0.97 - x0 };
        let mut t: String = l.t.to_string();
        if t.chars().map(adv).sum::<f32>() > max {
            while !t.is_empty() && t.chars().map(adv).sum::<f32>() + adv('…') > max {
                t.pop();
            }
            t.push('…');
        }
        let w: f32 = t.chars().map(adv).sum();
        let mut x = x0 - w * l.align as f32 * 0.5;
        let col = c(l.rgb);
        for ch in t.chars() {
            let fo = pick(ch);
            if let Some(o) = fo.outline_glyph(fo.glyph_id(ch).with_scale_and_position(sc, point(x, l.y * h))) {
                let b = o.px_bounds();
                o.draw(|gx, gy, a| {
                    let (px, py) = (gx as i32 + b.min.x as i32, gy as i32 + b.min.y as i32);
                    if px >= 0 && py >= 0 && (px as u32) < tw && (py as u32) < th {
                        let p = im.get_pixel_mut(px as u32, py as u32);
                        for i in 0..3 {
                            p[i] = (p[i] as f32 + (col[i] as f32 - p[i] as f32) * a.min(1.)) as u8;
                        }
                    }
                });
            }
            x += adv(ch);
        }
    }
    if aspect > 1. { image::imageops::rotate90(&im) } else { im }
}

/// Index of a character in the atlas (ASCII and Latin-1); anything else shows as a middle dot.
pub fn glyph(c: char) -> u32 {
    match c as u32 {
        v @ 32..=126 => v - 32,
        v @ 160..=255 => v - 160 + 95,
        _ => 0xB7 - 160 + 95,
    }
}
/// 16 x 12 characters, white on black. Goes in layer 0.
pub fn atlas(face: &'static [u8], size: f32) -> RgbaImage {
    let f = FontRef::try_from_slice(face).unwrap();
    let mut im = RgbaImage::from_pixel(TEX_W, TEX_H, Rgba([0, 0, 0, 255]));
    for i in 0..191u32 {
        let c = char::from_u32(if i < 95 { i + 32 } else { i - 95 + 160 }).unwrap();
        let (cx, cy) = ((i % 16) as f32 * 32., (i / 16) as f32 * 64.);
        let id = f.glyph_id(c);
        let mut sz = size;
        let mut w = f.as_scaled(PxScale::from(sz)).h_advance(id);
        if w > 30. {
            sz *= 30. / w;
            w = 30.;
        }
        if let Some(o) = f.outline_glyph(id.with_scale_and_position(sz, point(cx + 16. - w / 2., cy + 32. + size * 0.33))) {
            let b = o.px_bounds();
            o.draw(|x, y, a| {
                let (px, py) = (x as i32 + b.min.x as i32, y as i32 + b.min.y as i32);
                if px >= cx as i32 && px < cx as i32 + 32 && py >= cy as i32 && py < cy as i32 + 64 {
                    let v = (a.min(1.) * 255.) as u8;
                    im.put_pixel(px as u32, py as u32, Rgba([v, v, v, 255]));
                }
            });
        }
    }
    im
}
