//! BOX² gfx — a small physically based renderer (soft shadows, studio reflections, AO, depth of
//! field, bloom) that draws under an egui interface. OpenGL 3.3, no external assets.
mod art;
mod chrome;
mod kit;
pub use chrome::{chrome_ink, chrome_visible, BUTTONS};
pub use kit::*;
mod shaders;
pub use art::{caption, fit, poster, atlas, glyph, tag, Art, Ink};
use eframe::glow::{self, HasContext};
use glam::{Mat4, Vec3};
use std::sync::{Arc, Mutex};
pub use egui;
pub use eframe;
pub use glam;
pub use image;
pub use suite;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Box,
    Cyl,
    /// torus around Y: half.x = outer radius, r = tube radius
    Ring,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Inst {
    m: [[f32; 4]; 3],
    half: [f32; 4],
    color: [f32; 4],
    mat: [f32; 4],
}

/// Surface: colour + how light behaves on it. `kind` selects a procedural texture.
#[derive(Clone, Copy)]
pub struct Mat {
    pub rgb: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    pub emis: f32,
    pub kind: u32,
}
impl Mat {
    pub fn new(hex: u32, rough: f32, metal: f32) -> Mat {
        Mat { rgb: [((hex >> 16) & 255) as f32 / 255., ((hex >> 8) & 255) as f32 / 255., (hex & 255) as f32 / 255.], rough, metal, emis: 0., kind: 0 }
    }
    pub fn kind(mut self, k: u32) -> Mat {
        self.kind = k;
        self
    }
    pub fn tex(mut self, k: u32, layer: u32) -> Mat {
        self.kind = k + layer * 100;
        self
    }
    pub fn emis(mut self, e: f32) -> Mat {
        self.emis = e;
        self
    }
    pub fn mix(mut self, o: Mat, t: f32) -> Mat {
        for i in 0..3 {
            self.rgb[i] += (o.rgb[i] - self.rgb[i]) * t;
        }
        self.emis += (o.emis - self.emis) * t;
        self
    }
}
pub const BRUSHED: u32 = 1;
pub const VINYL: u32 = 2;
pub const WALNUT: u32 = 3;
pub const MODEL: u32 = 4;
pub const FACE: u32 = 5;
pub const LABEL: u32 = 6;
pub const FELT: u32 = 7;
pub const PLASTER: u32 = 8;
pub const KNURL: u32 = 9;
pub const MIRROR: u32 = 10;
/// like FACE / LABEL, for `tag` prints wider than tall
pub const WIDE: u32 = 12;
/// a character of the `atlas` held in layer 0 (`.tex(GLYPH, glyph(c))`): upper half, lower half, whole on top
pub const GLYPH_HI: u32 = 14;
pub const GLYPH_LO: u32 = 15;
pub const GLYPH_TOP: u32 = 16;
pub const WIDE_TOP: u32 = 13;
pub const WIDE_INK: u32 = 17;
/// hot coffee: crema, slow swirl
pub const COFFEE: u32 = 18;
/// Building whose windows light up at night; `.tex(SERVER, night * 10)`.
pub const SERVER: u32 = 19;

#[derive(Clone)]
pub struct Look {
    pub sun_dir: Vec3,
    pub sun: [f32; 3],
    pub sky_top: [f32; 3],
    pub sky_bot: [f32; 3],
    pub bg: [f32; 3],
    pub softbox: f32,
    pub exposure: f32,
    pub bloom: f32,
    pub dof: f32,
    pub vignette: f32,
    pub ao: f32,
    /// radius of the visible world (shadow map coverage)
    pub extent: f32,
    /// floor fades into the background at this distance (0 = off)
    pub fade: f32,
    /// focus distance (default: the camera target)
    pub focus: Option<f32>,
    /// slow leaf shadows moving across the sunlight, 0..1
    pub leaves: f32,
}
impl Default for Look {
    fn default() -> Self {
        Look { sun_dir: Vec3::new(-0.5, 1.0, 0.45), sun: [3.2, 3.0, 2.8], sky_top: [0.9, 0.95, 1.0], sky_bot: [0.35, 0.34, 0.33], bg: [0.8, 0.8, 0.8], softbox: 1.0, exposure: 0.85, bloom: 0.25, dof: 0.0, vignette: 0.5, ao: 0.5, extent: 8.0, fade: 0.0, focus: None, leaves: 0.0 }
    }
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub fov: f32,
    /// shifts the picture sideways (in half-screens) to leave room for a panel
    pub shift: f32,
}
impl Camera {
    pub fn eye(&self) -> Vec3 {
        self.target + Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos()) * self.dist
    }
    pub fn view(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye(), self.target, Vec3::Y)
    }
    fn planes(&self) -> (f32, f32) {
        ((self.dist * 0.05).max(0.05), self.dist * 6.0 + 40.0)
    }
    pub fn proj(&self, aspect: f32) -> Mat4 {
        let (n, f) = self.planes();
        Mat4::from_translation(Vec3::new(self.shift, 0., 0.)) * Mat4::perspective_rh_gl(self.fov, aspect, n, f)
    }
    /// Critically damped move toward another camera.
    pub fn approach(&mut self, to: &Camera, dt: f32, speed: f32) -> bool {
        let k = 1.0 - (-dt * speed).exp();
        self.target += (to.target - self.target) * k;
        self.yaw += (to.yaw - self.yaw) * k;
        self.pitch += (to.pitch - self.pitch) * k;
        self.dist += (to.dist - self.dist) * k;
        self.shift += (to.shift - self.shift) * k;
        (to.target - self.target).length() + (to.yaw - self.yaw).abs() + (to.pitch - self.pitch).abs() + (to.dist - self.dist).abs() > 0.002
    }
    /// World ray under a point of the viewport.
    pub fn ray(&self, rect: egui::Rect, p: egui::Pos2) -> (Vec3, Vec3) {
        let ndc = Vec3::new((p.x - rect.left()) / rect.width() * 2. - 1., 1. - (p.y - rect.top()) / rect.height() * 2., 0.);
        let inv = (self.proj(rect.aspect_ratio()) * self.view()).inverse();
        let a = inv.project_point3(Vec3::new(ndc.x, ndc.y, -1.));
        let b = inv.project_point3(Vec3::new(ndc.x, ndc.y, 0.9));
        (a, (b - a).normalize())
    }
    pub fn project(&self, rect: egui::Rect, w: Vec3) -> Option<egui::Pos2> {
        let c = self.proj(rect.aspect_ratio()) * self.view() * w.extend(1.);
        if c.w <= 0.05 {
            return None;
        }
        Some(egui::pos2(rect.left() + (c.x / c.w * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - c.y / c.w * 0.5) * rect.height()))
    }
}

pub fn ray_box(o: Vec3, d: Vec3, center: Vec3, half: Vec3) -> Option<f32> {
    let inv = d.recip();
    let (a, b) = ((center - half - o) * inv, (center + half - o) * inv);
    let (n, f) = (a.min(b).max_element(), a.max(b).min_element());
    (f >= n.max(0.)).then_some(n)
}

/// One frame of 3D objects.
#[derive(Clone, Default)]
pub struct Scene {
    boxes: Vec<Inst>,
    cyls: Vec<Inst>,
    rings: Vec<Inst>,
    lights: Vec<([f32; 4], [f32; 3])>,
}
impl Scene {
    /// Small lamp (no shadow). `size` softens its reflection. At most 8.
    pub fn light(&mut self, p: Vec3, col: [f32; 3], size: f32) {
        if self.lights.len() < 8 {
            self.lights.push(([p.x, p.y, p.z, size], col));
        }
    }
    /// `half` = half size, `r` = bevel radius.
    pub fn add(&mut self, s: Shape, m: Mat4, half: Vec3, r: f32, mat: Mat) {
        let t = m.transpose().to_cols_array_2d();
        let i = Inst { m: [t[0], t[1], t[2]], half: [half.x, half.y, half.z, r], color: [mat.rgb[0], mat.rgb[1], mat.rgb[2], 1.], mat: [mat.rough, mat.metal, mat.emis, mat.kind as f32] };
        match s {
            Shape::Box => self.boxes.push(i),
            Shape::Cyl => self.cyls.push(i),
            Shape::Ring => self.rings.push(i),
        }
    }
    pub fn cube(&mut self, c: Vec3, half: Vec3, r: f32, mat: Mat) {
        self.add(Shape::Box, Mat4::from_translation(c), half, r, mat);
    }
    pub fn cyl(&mut self, c: Vec3, radius: f32, half_h: f32, r: f32, mat: Mat) {
        self.add(Shape::Cyl, Mat4::from_translation(c), Vec3::new(radius, half_h, radius), r, mat);
    }
    pub fn sphere(&mut self, c: Vec3, r: f32, mat: Mat) {
        self.cyl(c, r, r, r, mat);
    }
    /// Flat ring (torus) with its axis along `m`'s Y.
    pub fn ring(&mut self, m: Mat4, radius: f32, tube: f32, mat: Mat) {
        self.add(Shape::Ring, m, Vec3::new(radius, tube, radius), tube, mat);
    }
    /// Rod between two points.
    pub fn rod(&mut self, a: Vec3, b: Vec3, radius: f32, mat: Mat) {
        let d = b - a;
        let q = glam::Quat::from_rotation_arc(Vec3::Y, d.normalize());
        self.add(Shape::Cyl, Mat4::from_rotation_translation(q, (a + b) * 0.5), Vec3::new(radius, d.length() * 0.5, radius), radius * 0.6, mat);
    }
}

struct Mesh {
    vao: glow::VertexArray,
    inst: glow::Buffer,
    count: i32,
}
struct Targets {
    w: i32,
    h: i32,
    ms: glow::Framebuffer,
    ms_c: glow::Renderbuffer,
    ms_d: glow::Renderbuffer,
    fb: glow::Framebuffer,
    color: glow::Texture,
    depth: glow::Texture,
    ao_fb: glow::Framebuffer,
    ao: glow::Texture,
}
struct Gl {
    main: glow::Program,
    dep: glow::Program,
    ao: glow::Program,
    post: glow::Program,
    empty: glow::VertexArray,
    boxm: Mesh,
    cylm: Mesh,
    ringm: Mesh,
    sh_fb: glow::Framebuffer,
    sh_cmp: glow::Texture,
    sh_samp: glow::Sampler,
    tex: glow::Texture,
    t: Option<Targets>,
}
const SM: i32 = 2048;
pub const LAYERS: i32 = 64;
pub const TEX_W: u32 = 512;
pub const TEX_H: u32 = 768;

unsafe fn program(gl: &glow::Context, vs: &str, fs: &str) -> glow::Program {
    let p = gl.create_program().unwrap();
    for (k, s) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
        let sh = gl.create_shader(k).unwrap();
        gl.shader_source(sh, &format!("{}{}", shaders::COMMON, s));
        gl.compile_shader(sh);
        assert!(gl.get_shader_compile_status(sh), "shader: {}", gl.get_shader_info_log(sh));
        gl.attach_shader(p, sh);
    }
    gl.link_program(p);
    assert!(gl.get_program_link_status(p), "link: {}", gl.get_program_info_log(p));
    p
}

unsafe fn mesh(gl: &glow::Context, v: &[[f32; 6]], idx: &[u32]) -> Mesh {
    let vao = gl.create_vertex_array().unwrap();
    gl.bind_vertex_array(Some(vao));
    let vb = gl.create_buffer().unwrap();
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vb));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(v), glow::STATIC_DRAW);
    for i in 0..2 {
        gl.enable_vertex_attrib_array(i);
        gl.vertex_attrib_pointer_f32(i, 3, glow::FLOAT, false, 24, i as i32 * 12);
    }
    let ib = gl.create_buffer().unwrap();
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ib));
    gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytemuck::cast_slice(idx), glow::STATIC_DRAW);
    let inst = gl.create_buffer().unwrap();
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(inst));
    for i in 0..6u32 {
        gl.enable_vertex_attrib_array(2 + i);
        gl.vertex_attrib_pointer_f32(2 + i, 4, glow::FLOAT, false, std::mem::size_of::<Inst>() as i32, i as i32 * 16);
        gl.vertex_attrib_divisor(2 + i, 1);
    }
    Mesh { vao, inst, count: idx.len() as i32 }
}

/// Rounded box: 8 corner octants stitched together (a cube-sphere pulled apart at the middle).
fn box_mesh() -> (Vec<[f32; 6]>, Vec<u32>) {
    let n = 5; // bevel segments
    let mut coords = vec![];
    for i in 0..=n {
        coords.push((-1.0f32, -(((1.0 - i as f32 / n as f32) * std::f32::consts::FRAC_PI_4).tan())));
    }
    for i in 0..=n {
        coords.push((1.0, ((i as f32 / n as f32) * std::f32::consts::FRAC_PI_4).tan()));
    }
    let (mut v, mut ix) = (vec![], vec![]);
    for f in 0..6 {
        let s = if f % 2 == 0 { 1.0 } else { -1.0 };
        let b = v.len() as u32;
        let m = coords.len() as u32;
        for &(cv, tv) in &coords {
            for &(cu, tu) in &coords {
                let (c, d) = match f / 2 {
                    0 => (Vec3::new(s, cu, cv * s), Vec3::new(s, tu, tv * s)),
                    1 => (Vec3::new(cv * s, s, cu), Vec3::new(tv * s, s, tu)),
                    _ => (Vec3::new(cu, cv * s, s), Vec3::new(tu, tv * s, s)),
                };
                let nn = d.normalize();
                v.push([c.x, c.y, c.z, nn.x, nn.y, nn.z]);
            }
        }
        for y in 0..m - 1 {
            for x in 0..m - 1 {
                let a = b + y * m + x;
                ix.extend_from_slice(&[a, a + 1, a + m + 1, a, a + m + 1, a + m]);
            }
        }
    }
    (v, ix)
}
/// Bevelled cylinder (also spheres and rods).
fn cyl_mesh() -> (Vec<[f32; 6]>, Vec<u32>) {
    let (seg, n) = (96u32, 6);
    let mut prof: Vec<(f32, f32, f32, f32)> = vec![(0., 1., 0., 1.)]; // corner r, corner y, normal r, normal y
    for i in 0..=n {
        let a = std::f32::consts::FRAC_PI_2 * (1. - i as f32 / n as f32);
        prof.push((1., 1., a.cos(), a.sin()));
    }
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 * (i as f32 / n as f32);
        prof.push((1., -1., a.cos(), a.sin()));
    }
    prof.push((0., -1., 0., -1.));
    let (mut v, mut ix) = (vec![], vec![]);
    for &(cr, cy, nr, ny) in &prof {
        for s in 0..=seg {
            let a = s as f32 / seg as f32 * std::f32::consts::TAU;
            v.push([a.cos() * cr, cy, a.sin() * cr, a.cos() * nr, ny, a.sin() * nr]);
        }
    }
    let m = seg + 1;
    for y in 0..prof.len() as u32 - 1 {
        for x in 0..seg {
            let a = y * m + x;
            ix.extend_from_slice(&[a, a + 1, a + m + 1, a, a + m + 1, a + m]);
        }
    }
    (v, ix)
}

fn ring_mesh() -> (Vec<[f32; 6]>, Vec<u32>) {
    let (seg, n) = (96u32, 12u32);
    let (mut v, mut ix) = (vec![], vec![]);
    for y in 0..=n {
        let b = y as f32 / n as f32 * std::f32::consts::TAU;
        for s in 0..=seg {
            let a = s as f32 / seg as f32 * std::f32::consts::TAU;
            v.push([a.cos(), 0., a.sin(), a.cos() * b.cos(), b.sin(), a.sin() * b.cos()]);
        }
    }
    let m = seg + 1;
    for y in 0..n {
        for x in 0..seg {
            let a = y * m + x;
            ix.extend_from_slice(&[a, a + 1, a + m + 1, a, a + m + 1, a + m]);
        }
    }
    (v, ix)
}

unsafe fn tex2d(gl: &glow::Context, fmt: u32, f: u32, ty: u32, w: i32, h: i32, filter: u32) -> glow::Texture {
    let t = gl.create_texture().unwrap();
    gl.bind_texture(glow::TEXTURE_2D, Some(t));
    gl.tex_image_2d(glow::TEXTURE_2D, 0, fmt as i32, w, h, 0, f, ty, glow::PixelUnpackData::Slice(None));
    for (k, v) in [(glow::TEXTURE_MIN_FILTER, filter), (glow::TEXTURE_MAG_FILTER, if filter == glow::NEAREST { glow::NEAREST } else { glow::LINEAR }), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
        gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
    }
    t
}

impl Gl {
    unsafe fn new(gl: &glow::Context) -> Gl {
        let (v, i) = box_mesh();
        let boxm = mesh(gl, &v, &i);
        let (v, i) = cyl_mesh();
        let cylm = mesh(gl, &v, &i);
        let (v, i) = ring_mesh();
        let ringm = mesh(gl, &v, &i);
        gl.bind_vertex_array(None);
        let sh_cmp = tex2d(gl, glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, SM, SM, glow::NEAREST);
        let sh_samp = gl.create_sampler().unwrap();
        gl.sampler_parameter_i32(sh_samp, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
        gl.sampler_parameter_i32(sh_samp, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
        gl.sampler_parameter_i32(sh_samp, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.sampler_parameter_i32(sh_samp, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        let sh_fb = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(sh_fb));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(sh_cmp), 0);
        gl.draw_buffer(glow::NONE);
        gl.read_buffer(glow::NONE);
        let tex = gl.create_texture().unwrap();
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(tex));
        gl.tex_image_3d(glow::TEXTURE_2D_ARRAY, 0, glow::RGBA8 as i32, TEX_W as i32, TEX_H as i32, LAYERS, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        if gl.supported_extensions().contains("GL_EXT_texture_filter_anisotropic") {
            gl.tex_parameter_f32(glow::TEXTURE_2D_ARRAY, 0x84FE, 8.);
        }
        gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        Gl {
            main: program(gl, shaders::VS, shaders::FS),
            dep: program(gl, shaders::VS, shaders::FS_DEPTH),
            ao: program(gl, shaders::VS_QUAD, shaders::FS_AO),
            post: program(gl, shaders::VS_QUAD, shaders::FS_POST),
            empty: gl.create_vertex_array().unwrap(),
            boxm, cylm, ringm, sh_fb, sh_cmp, sh_samp, tex, t: None,
        }
    }

    unsafe fn resize(&mut self, gl: &glow::Context, w: i32, h: i32) {
        if self.t.as_ref().map(|t| t.w == w && t.h == h).unwrap_or(false) {
            return;
        }
        if let Some(t) = self.t.take() {
            for f in [t.ms, t.fb, t.ao_fb] {
                gl.delete_framebuffer(f);
            }
            for r in [t.ms_c, t.ms_d] {
                gl.delete_renderbuffer(r);
            }
            for x in [t.color, t.depth, t.ao] {
                gl.delete_texture(x);
            }
        }
        let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).min(4);
        let rb = |f: u32| {
            let r = gl.create_renderbuffer().unwrap();
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(r));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, f, w, h);
            r
        };
        let (ms_c, ms_d) = (rb(glow::RGBA16F), rb(glow::DEPTH_COMPONENT24));
        let ms = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ms));
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(ms_c));
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(ms_d));
        let color = tex2d(gl, glow::RGBA16F, glow::RGBA, glow::HALF_FLOAT, w, h, glow::LINEAR_MIPMAP_LINEAR);
        let depth = tex2d(gl, glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, w, h, glow::NEAREST);
        let fb = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fb));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color), 0);
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth), 0);
        let ao = tex2d(gl, glow::R8, glow::RED, glow::UNSIGNED_BYTE, (w / 2).max(1), (h / 2).max(1), glow::LINEAR);
        let ao_fb = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ao_fb));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(ao), 0);
        self.t = Some(Targets { w, h, ms, ms_c, ms_d, fb, color, depth, ao_fb, ao });
    }

    unsafe fn draw(&self, gl: &glow::Context, s: &Scene) {
        for (m, i) in [(&self.boxm, &s.boxes), (&self.cylm, &s.cyls), (&self.ringm, &s.rings)] {
            if !i.is_empty() {
                gl.bind_vertex_array(Some(m.vao));
                gl.draw_elements_instanced(glow::TRIANGLES, m.count, glow::UNSIGNED_INT, 0, i.len() as i32);
            }
        }
    }

    unsafe fn render(&mut self, gl: &glow::Context, out: Option<glow::Framebuffer>, vp: [i32; 4], s: &Scene, cam: &Camera, look: &Look, up: &mut Vec<(u32, image::RgbaImage)>, time: f32) {
        let (w, h) = (vp[2].max(8), vp[3].max(8));
        self.resize(gl, w, h);
        let t = self.t.as_ref().unwrap();
        gl.disable(glow::BLEND);
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::CULL_FACE);
        gl.disable(glow::FRAMEBUFFER_SRGB);
        gl.enable(glow::DEPTH_TEST);
        gl.depth_mask(true);
        gl.depth_func(glow::LEQUAL);
        gl.color_mask(true, true, true, true);
        if !up.is_empty() {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.tex));
            for (l, im) in up.drain(..) {
                gl.tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, 0, 0, 0, l as i32, TEX_W as i32, TEX_H as i32, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(im.as_raw())));
            }
            gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        }
        for (m, i) in [(&self.boxm, &s.boxes), (&self.cylm, &s.cyls), (&self.ringm, &s.rings)] {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(m.inst));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(i), glow::STREAM_DRAW);
        }
        let set4 = |p, n: &str, m: &Mat4| gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(p, n).as_ref(), false, &m.to_cols_array());
        let set3 = |p, n: &str, v: [f32; 3]| gl.uniform_3_f32(gl.get_uniform_location(p, n).as_ref(), v[0], v[1], v[2]);
        let set1 = |p, n: &str, v: f32| gl.uniform_1_f32(gl.get_uniform_location(p, n).as_ref(), v);
        let seti = |p, n: &str, v: i32| gl.uniform_1_i32(gl.get_uniform_location(p, n).as_ref(), v);
        // shadow
        let l = look.sun_dir.normalize();
        let e = look.extent;
        let c = cam.target * Vec3::new(1., 0., 1.);
        let lvp = Mat4::orthographic_rh_gl(-e, e, -e, e, 0.1, e * 6.) * Mat4::look_at_rh(c + l * e * 3., c, Vec3::Z);
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.sh_fb));
        gl.viewport(0, 0, SM, SM);
        gl.clear_depth_f32(1.);
        gl.clear(glow::DEPTH_BUFFER_BIT);
        gl.use_program(Some(self.dep));
        set4(self.dep, "vp", &lvp);
        self.draw(gl, s);
        // main
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.ms));
        gl.viewport(0, 0, w, h);
        let k = 1. / (1. + look.bg[0].max(look.bg[1]).max(look.bg[2]));
        gl.clear_color(look.bg[0] * k, look.bg[1] * k, look.bg[2] * k, 1.);
        gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        let p = self.main;
        gl.use_program(Some(p));
        let proj = cam.proj(w as f32 / h as f32);
        set4(p, "vp", &(proj * cam.view()));
        set4(p, "lvp", &lvp);
        set3(p, "eye", cam.eye().into());
        set3(p, "sun_dir", l.into());
        set3(p, "sun_col", look.sun);
        set3(p, "sky_top", look.sky_top);
        set3(p, "sky_bot", look.sky_bot);
        set3(p, "bg", look.bg);
        set1(p, "softbox", look.softbox);
        set1(p, "fade", look.fade);
        set1(p, "leaves", look.leaves);
        set1(p, "time", time);
        seti(p, "pl_n", s.lights.len() as i32);
        for (i, (a, b)) in s.lights.iter().enumerate() {
            gl.uniform_4_f32(gl.get_uniform_location(p, &format!("pl_pos[{i}]")).as_ref(), a[0], a[1], a[2], a[3]);
            set3(p, &format!("pl_col[{i}]"), *b);
        }
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.sh_cmp));
        gl.bind_sampler(0, Some(self.sh_samp));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.sh_cmp));
        gl.bind_sampler(1, None);
        gl.active_texture(glow::TEXTURE2);
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.tex));
        seti(p, "shadow", 0);
        seti(p, "shadow_raw", 1);
        seti(p, "tex", 2);
        self.draw(gl, s);
        gl.bind_sampler(0, None);
        // resolve
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.ms));
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(t.fb));
        gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
        gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::DEPTH_BUFFER_BIT, glow::NEAREST);
        gl.disable(glow::DEPTH_TEST);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(t.color));
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.bind_vertex_array(Some(self.empty));
        // ambient occlusion
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.ao_fb));
        gl.viewport(0, 0, (w / 2).max(1), (h / 2).max(1));
        gl.use_program(Some(self.ao));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(t.depth));
        seti(self.ao, "depth", 1);
        set4(self.ao, "ip", &proj.inverse());
        set1(self.ao, "radius", look.ao);
        gl.uniform_2_f32(gl.get_uniform_location(self.ao, "px").as_ref(), 1. / w as f32, 1. / h as f32);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        // grade
        gl.bind_framebuffer(glow::FRAMEBUFFER, out);
        gl.viewport(vp[0], vp[1], w, h);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(vp[0], vp[1], w, h);
        let p = self.post;
        gl.use_program(Some(p));
        gl.active_texture(glow::TEXTURE2);
        gl.bind_texture(glow::TEXTURE_2D, Some(t.ao));
        seti(p, "color", 0);
        seti(p, "depth", 1);
        seti(p, "ao", 2);
        gl.uniform_2_f32(gl.get_uniform_location(p, "px").as_ref(), 1. / w as f32, 1. / h as f32);
        let (n, f) = cam.planes();
        for (k, v) in [("focus", look.focus.unwrap_or(cam.dist)), ("dof", look.dof), ("nearp", n), ("farp", f), ("exposure", look.exposure), ("bloom", look.bloom), ("vig", look.vignette), ("seed", (time * 60.).floor() % 97.)] {
            set1(p, k, v);
        }
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.active_texture(glow::TEXTURE0);
    }
}

/// Owned by an app: draws a `Scene` into an egui rectangle.
#[derive(Clone, Default)]
pub struct Stage {
    gl: Arc<Mutex<Option<Gl>>>,
    uploads: Arc<Mutex<Vec<(u32, image::RgbaImage)>>>,
}
unsafe impl Send for Gl {}
impl Stage {
    /// Puts a picture in a texture layer (0..LAYERS), cropped to fill 2:3.
    pub fn set_texture(&self, layer: u32, im: &image::DynamicImage) {
        self.set_raw(layer, im.resize_to_fill(TEX_W, TEX_H, image::imageops::FilterType::Triangle).to_rgba8());
    }
    /// Already TEX_W x TEX_H.
    pub fn set_raw(&self, layer: u32, im: image::RgbaImage) {
        self.uploads.lock().unwrap().push((layer, im));
    }
    pub fn paint(&self, ui: &egui::Ui, rect: egui::Rect, scene: Scene, cam: Camera, look: Look) {
        let (g, u) = (self.gl.clone(), self.uploads.clone());
        let time = ui.input(|i| i.time) as f32;
        let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let v = info.viewport_in_pixels();
            let mut g = g.lock().unwrap();
            unsafe {
                let r = g.get_or_insert_with(|| Gl::new(gl));
                r.render(gl, painter.intermediate_fbo(), [v.left_px, v.from_bottom_px, v.width_px, v.height_px], &scene, &cam, &look, &mut u.lock().unwrap(), time);
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
    }
}

/// Keeps an animated scene moving, slower when another window has the focus.
pub fn animate(ctx: &egui::Context) {
    if ctx.input(|i| i.focused) {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(66));
    }
}

/// A plain message instead of a window that silently disappears.
fn fatal(title: &str, msg: &str) {
    eprintln!("{title}: {msg}");
    #[cfg(windows)]
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(h: *mut std::ffi::c_void, t: *const u16, c: *const u16, k: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        MessageBoxW(std::ptr::null_mut(), w(msg).as_ptr(), w(title).as_ptr(), 0x10);
    }
}

/// Window + fonts shared by every app; each app then does its own styling.
pub fn run<A: eframe::App + 'static>(title: &str, icon_png: &[u8], size: [f32; 2], make: impl FnOnce(&eframe::CreationContext) -> A + 'static) {
    run_with(title, icon_png, size, INTER, make)
}
/// Body, semibold, bold.
pub type Fonts = [&'static [u8]; 3];
const INTER: Fonts = [include_bytes!("../../../fonts/Inter-Medium.otf"), include_bytes!("../../../fonts/Inter-SemiBold.otf"), include_bytes!("../../../fonts/Inter-ExtraBold.otf")];
/// `fonts!("b612")` embeds one family from the shared fonts folder.
#[macro_export]
macro_rules! fonts {
    ($n:literal) => {
        [include_bytes!(concat!("../../../fonts/", $n, "-body.ttf")), include_bytes!(concat!("../../../fonts/", $n, "-semi.ttf")), include_bytes!(concat!("../../../fonts/", $n, "-bold.ttf"))]
    };
}
/// `start!()` opens every `main`: tells the suite which app and which version this is.
#[macro_export]
macro_rules! start {
    () => {
        $crate::suite::start(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
    };
}
pub fn run_with<A: eframe::App + 'static>(title: &str, icon_png: &[u8], size: [f32; 2], faces: Fonts, make: impl FnOnce(&eframe::CreationContext) -> A + 'static) {
    let mut vp = egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([960., 620.]).with_decorations(false);
    if let Ok(i) = image::load_from_memory(icon_png) {
        let i = i.thumbnail(128, 128).to_rgba8();
        vp = vp.with_icon(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    }
    let t = title.to_string();
    std::panic::set_hook(Box::new(move |i| {
        if std::thread::current().name() == Some("main") {
            fatal(&t, &format!("Something went wrong and {t} has to close.\n\nPlease send this to BOX² Studio:\n{i}"));
        }
    }));
    let opts = eframe::NativeOptions { viewport: vp, vsync: true, multisampling: 0, ..Default::default() };
    let r = eframe::run_native(title, opts, Box::new(move |cc| {
        fonts(&cc.egui_ctx, faces);
        chrome::soften(cc);
        Ok(Box::new(chrome::Framed(make(cc))))
    }));
    if let Err(e) = r {
        fatal(title, &format!("{title} needs a graphics card with OpenGL 3.3.\nUpdating your graphics driver usually fixes this.\n\n{e}"));
    }
}

/// Frame time for animations. GFX_FAST lets slow software rendering (tests) skip ahead.
pub fn frame_dt(ctx: &egui::Context) -> f32 {
    static FAST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let cap = if *FAST.get_or_init(|| std::env::var_os("GFX_FAST").is_some()) { 0.6 } else { 0.05 };
    ctx.input(|i| i.stable_dt).min(cap)
}

/// Clickable zone: (response, animated hover 0..1).
pub fn hit(ui: &egui::Ui, r: egui::Rect, key: impl std::hash::Hash) -> (egui::Response, f32) {
    let id = ui.id().with(key);
    let resp = ui.interact(r, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.14);
    (resp, t)
}
pub fn rgb(hex: u32) -> egui::Color32 {
    egui::Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Shortens text to a pixel width.
pub fn elide(p: &egui::Painter, s: &str, f: egui::FontId, w: f32) -> String {
    let width = |t: String| p.layout_no_wrap(t, f.clone(), egui::Color32::WHITE).size().x;
    if width(s.into()) <= w {
        return s.into();
    }
    let c: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, c.len());
    while lo < hi {
        let m = (lo + hi + 1) / 2;
        if width(c[..m].iter().collect::<String>() + "…") <= w { lo = m } else { hi = m - 1 }
    }
    c[..lo].iter().collect::<String>() + "…"
}

fn fonts(ctx: &egui::Context, faces: Fonts) {
    let mut f = egui::FontDefinitions::default();
    let mut tail: Vec<String> = vec!["inter".into()];
    f.font_data.insert("inter".into(), Arc::new(egui::FontData::from_static(INTER[0])));
    // file names can be in any script: borrow what Windows already has
    if let Some(w) = std::env::var_os("WINDIR") {
        for n in ["seguisym.ttf", "segoeui.ttf", "msgothic.ttc", "malgun.ttf", "simsun.ttc"] {
            if let Ok(b) = std::fs::read(std::path::Path::new(&w).join("Fonts").join(n)) {
                f.font_data.insert(n.into(), Arc::new(egui::FontData::from_owned(b)));
                tail.push(n.into());
            }
        }
    }
    for (n, d) in ["body", "semi", "bold"].into_iter().zip(faces) {
        f.font_data.insert(n.into(), Arc::new(egui::FontData::from_static(d)));
        let v = std::iter::once(n.to_string()).chain(tail.clone()).collect::<Vec<_>>();
        f.families.insert(egui::FontFamily::Name(n.into()), v.clone());
        if n == "body" {
            f.families.insert(egui::FontFamily::Proportional, v.clone());
            f.families.insert(egui::FontFamily::Monospace, v);
        }
    }
    ctx.set_fonts(f);
}
pub fn semi(s: f32) -> egui::FontId {
    egui::FontId::new(s, egui::FontFamily::Name("semi".into()))
}
pub fn bold(s: f32) -> egui::FontId {
    egui::FontId::new(s, egui::FontFamily::Name("bold".into()))
}
pub fn body(s: f32) -> egui::FontId {
    egui::FontId::proportional(s)
}
