//! Builds the button-icon library, `input_icons_truekeys.gfx`, from the pictures in `assets/`.
//!
//! A Rust port of TrueKeys' `tools/build_icon_library.py` (MIT), so the library is built with the
//! program instead of being a file beside the game. Nothing in it comes from the game's own icon
//! library: from the game it only takes what icons are looked up by (the class names
//! `platform_xbsx.input_icons.Main_Button_<N>`, the icon numbers and the 64x64 size). The movie is
//! written from the public SWF / Scaleform GFx format, the scripts from Adobe's AVM2 overview.
//! The pictures are Kenney's "Input Prompts" (CC0) and TrueKeys' own keycaps.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const PKG: &str = "platform_xbsx.input_icons";
/// The game's icon size in pixels.
const ICON: i32 = 64;
const KEYCAP_BASE: u32 = 1000;

/// The pad icons: game icon number to Kenney "Xbox Series" picture.
const PAD: [(u32, &str); 20] = [
    (4, "xbox_dpad_up"),
    (5, "xbox_dpad_down"),
    (6, "xbox_dpad_left"),
    (7, "xbox_dpad_right"),
    (8, "xbox_dpad"),
    (9, "xbox_dpad_all"),
    (10, "xbox_dpad_horizontal"),
    (11, "xbox_dpad_vertical"),
    (16, "xbox_stick_l_press"),
    (25, "xbox_stick_r_press"),
    (30, "xbox_button_a"),
    (31, "xbox_button_b"),
    (32, "xbox_button_x"),
    (33, "xbox_button_y"),
    (34, "xbox_lb"),
    (35, "xbox_lt"),
    (36, "xbox_rb"),
    (37, "xbox_rt"),
    (38, "xbox_button_menu"),
    (39, "xbox_button_view"),
];
/// The stick icons, drawn for keyboard and mouse (`assets/keycaps/sticks/<N>.png`).
const STICKS: [u32; 18] = [12, 13, 14, 15, 17, 18, 19, 20, 58, 21, 22, 23, 24, 26, 27, 28, 29, 59];

// --- Pictures -----------------------------------------------------------------------------------

#[derive(Clone)]
struct Image {
    w: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

impl Image {
    fn new(w: i32, h: i32) -> Image {
        Image { w, h, px: vec![[0; 4]; (w * h) as usize] }
    }

    fn open(path: &Path) -> Image {
        println!("cargo:rerun-if-changed={}", path.display());
        let file = std::io::BufReader::new(fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())));
        let mut dec = png::Decoder::new(file);
        dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = dec.read_info().expect("png header");
        let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
        let info = reader.next_frame(&mut buf).expect("png data");
        let data = &buf[..info.buffer_size()];
        let px = match info.color_type {
            png::ColorType::Rgba => data.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect(),
            png::ColorType::GrayscaleAlpha => data.chunks_exact(2).map(|c| [c[0], c[0], c[0], c[1]]).collect(),
            other => panic!("{}: unexpected colour type {other:?}", path.display()),
        };
        Image { w: info.width as i32, h: info.height as i32, px }
    }

    fn at(&self, x: i32, y: i32) -> [u8; 4] {
        self.px[(y * self.w + x) as usize]
    }

    fn set(&mut self, x: i32, y: i32, v: [u8; 4]) {
        self.px[(y * self.w + x) as usize] = v;
    }

    /// The box of the visible pixels: (x0, y0, x1, y1), x1 and y1 outside.
    fn bbox(&self) -> Option<(i32, i32, i32, i32)> {
        let mut b: Option<(i32, i32, i32, i32)> = None;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.at(x, y)[3] > 0 {
                    let c = b.unwrap_or((x, y, x + 1, y + 1));
                    b = Some((c.0.min(x), c.1.min(y), c.2.max(x + 1), c.3.max(y + 1)));
                }
            }
        }
        b
    }

    fn crop(&self, b: (i32, i32, i32, i32)) -> Image {
        let mut out = Image::new(b.2 - b.0, b.3 - b.1);
        for y in 0..out.h {
            for x in 0..out.w {
                out.set(x, y, self.at(b.0 + x, b.1 + y));
            }
        }
        out
    }

    /// `src` drawn over this picture at (dx, dy).
    fn over(&mut self, src: &Image, dx: i32, dy: i32) {
        for y in 0..src.h {
            for x in 0..src.w {
                let (tx, ty) = (x + dx, y + dy);
                if tx < 0 || ty < 0 || tx >= self.w || ty >= self.h {
                    continue;
                }
                let (s, d) = (src.at(x, y), self.at(tx, ty));
                let (sa, da) = (s[3] as f32 / 255.0, d[3] as f32 / 255.0);
                let a = sa + da * (1.0 - sa);
                if a <= 0.0 {
                    continue;
                }
                let mix = |i: usize| ((s[i] as f32 * sa + d[i] as f32 * da * (1.0 - sa)) / a).round() as u8;
                self.set(tx, ty, [mix(0), mix(1), mix(2), (a * 255.0).round() as u8]);
            }
        }
    }

    /// Lanczos (3 lobes), with premultiplied alpha.
    fn resize(&self, w: i32, h: i32) -> Image {
        let pre: Vec<[f32; 4]> = self
            .px
            .iter()
            .map(|p| {
                let a = p[3] as f32 / 255.0;
                [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
            })
            .collect();
        // Across, then down.
        let kx = kernel(self.w, w);
        let mut mid = vec![[0f32; 4]; (w * self.h) as usize];
        for y in 0..self.h {
            for (x, (from, weights)) in kx.iter().enumerate() {
                let out = &mut mid[(y * w) as usize + x];
                for (i, k) in weights.iter().enumerate() {
                    let p = pre[(y * self.w) as usize + from + i];
                    for c in 0..4 {
                        out[c] += p[c] * k;
                    }
                }
            }
        }
        let ky = kernel(self.h, h);
        let mut out = Image::new(w, h);
        for (y, (from, weights)) in ky.iter().enumerate() {
            for x in 0..w {
                let mut v = [0f32; 4];
                for (i, k) in weights.iter().enumerate() {
                    let p = mid[((from + i) as i32 * w + x) as usize];
                    for c in 0..4 {
                        v[c] += p[c] * k;
                    }
                }
                let a = v[3].clamp(0.0, 255.0);
                let un = |c: f32| if a > 0.0 { (c * 255.0 / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
                out.set(x, y as i32, [un(v[0]), un(v[1]), un(v[2]), a.round() as u8]);
            }
        }
        out
    }
}

/// For each output pixel: the first source pixel and the weights from there.
fn kernel(from: i32, to: i32) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f32 / to as f32;
    let stretch = scale.max(1.0);
    let support = 3.0 * stretch;
    let sinc = |x: f32| if x == 0.0 { 1.0 } else { (x * std::f32::consts::PI).sin() / (x * std::f32::consts::PI) };
    (0..to)
        .map(|i| {
            let centre = (i as f32 + 0.5) * scale;
            let lo = ((centre - support).floor() as i32).max(0);
            let hi = ((centre + support).ceil() as i32).min(from);
            let mut w: Vec<f32> = (lo..hi)
                .map(|j| {
                    let x = (j as f32 + 0.5 - centre) / stretch;
                    if x.abs() < 3.0 { sinc(x) * sinc(x / 3.0) } else { 0.0 }
                })
                .collect();
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            (lo as usize, w)
        })
        .collect()
}

/// Kenney's labels are see-through: fills what the outside cannot reach with dark ink.
fn solid(im: &Image) -> Image {
    let (w, h) = (im.w, im.h);
    let mut mask: Vec<u8> = im.px.iter().map(|p| if p[3] > 40 { 255 } else { 0 }).collect();
    let mut open = vec![(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    while let Some((x, y)) = open.pop() {
        if x < 0 || y < 0 || x >= w || y >= h || mask[(y * w + x) as usize] != 0 {
            continue;
        }
        mask[(y * w + x) as usize] = 128;
        open.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
    let mut out = Image::new(w, h);
    for (o, m) in out.px.iter_mut().zip(&mask) {
        if *m == 0 {
            *o = [24, 24, 28, 255];
        }
    }
    out.over(im, 0, 0);
    out
}

/// The picture's content scaled up (at most to fit) and centred, as the keycaps are.
fn bigger(im: &Image) -> Image {
    let Some(b) = im.bbox() else { return im.clone() };
    let part = im.crop(b);
    let f = 1.2f32.min((im.w - 2) as f32 / part.w as f32).min((im.h - 2) as f32 / part.h as f32);
    let part = part.resize(((part.w as f32 * f).round() as i32).max(1), ((part.h as f32 * f).round() as i32).max(1));
    let mut out = Image::new(im.w, im.h);
    out.over(&part, (im.w - part.w) / 2, (im.h - part.h) / 2);
    out
}

/// Pictures of one mouse, each with one part lit red, as one mouse with all of them lit.
fn lit(first: &Image, second: &Image) -> Image {
    let mut out = first.clone();
    for y in 0..out.h.min(second.h) {
        for x in 0..out.w.min(second.w) {
            let [r, g, _, a] = second.at(x, y);
            if a > 0 && r > 150 && g < 120 {
                out.set(x, y, second.at(x, y));
            }
        }
    }
    out
}

/// Two pictures side by side in one icon (a key and the mouse part used with it).
fn pair(left: &Image, right: &Image) -> Image {
    let left = left.crop(left.bbox().expect("empty picture"));
    let right = right.crop(right.bbox().expect("empty picture"));
    let to_h = |im: &Image, h: i32| im.resize(((im.w as f32 * h as f32 / im.h as f32).round() as i32).max(1), h);
    let (mut a, mut b) = (to_h(&left, 40), to_h(&right, 46));
    if a.w + 1 + b.w > ICON - 2 {
        let f = (ICON - 2) as f32 / (a.w + 1 + b.w) as f32;
        a = to_h(&left, (40.0 * f).round() as i32);
        b = to_h(&right, (46.0 * f).round() as i32);
    }
    let mut out = Image::new(ICON, ICON);
    let x = (ICON - (a.w + 1 + b.w)) / 2;
    out.over(&a, x, (ICON - a.h) / 2);
    out.over(&b, x + a.w + 1, (ICON - b.h) / 2);
    out
}

fn fit(im: Image) -> Image {
    if (im.w, im.h) == (ICON, ICON) { im } else { im.resize(ICON, ICON) }
}

/// Keycap names in `glyphs.bin` order (the program numbers keycaps the same way).
fn glyph_order(dir: &Path) -> Vec<String> {
    let path = dir.join("glyphs.bin");
    println!("cargo:rerun-if-changed={}", path.display());
    let b = fs::read(&path).expect("glyphs.bin");
    assert_eq!(&b[..4], b"KGLY", "glyphs.bin: not a keycap set");
    let count = u16::from_le_bytes([b[4], b[5]]) as usize;
    let size = u16::from_le_bytes([b[6], b[7]]) as usize;
    (0..count)
        .map(|i| {
            let at = 8 + i * (16 + size * size * 4);
            let name: Vec<u8> = b[at..at + 16].iter().copied().take_while(|&c| c != 0).collect();
            String::from_utf8(name).expect("keycap name")
        })
        .collect()
}

/// (icon number, picture) for every icon of the library, by number.
fn pictures(assets: &Path) -> Vec<(u32, Image)> {
    let keycaps = assets.join("keycaps");
    let xbox = assets.join("kenney").join("Xbox Series");
    let keyboard = assets.join("kenney").join("Keyboard & Mouse");
    let kb = |name: &str| Image::open(&keyboard.join(format!("{name}.png")));
    let mut out: Vec<(u32, Image)> = Vec::new();
    for (n, name) in PAD {
        out.push((n, fit(bigger(&solid(&Image::open(&xbox.join(format!("{name}.png"))))))));
    }
    for n in STICKS {
        out.push((n, fit(Image::open(&keycaps.join("sticks").join(format!("{n}.png"))))));
    }
    // Prompts that stand for more than one key: the wheel, right button + wheel, W + wheel.
    out.push((2000, fit(bigger(&solid(&kb("mouse_scroll_vertical"))))));
    out.push((2001, fit(bigger(&solid(&lit(&kb("mouse_right"), &kb("mouse_scroll")))))));
    out.push((2002, fit(pair(&Image::open(&keycaps.join("W.png")), &kb("mouse_scroll_vertical")))));
    for (i, name) in glyph_order(&keycaps).iter().enumerate() {
        out.push((KEYCAP_BASE + i as u32, fit(Image::open(&keycaps.join(format!("{name}.png"))))));
    }
    out.sort_by_key(|e| e.0);
    out
}

// --- SWF / GFX tags -----------------------------------------------------------------------------

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u8,
    n: u32,
}

impl Bits {
    fn ub(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.acc = (self.acc << 1) | ((v >> i) & 1) as u8;
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc);
                self.acc = 0;
                self.n = 0;
            }
        }
    }
    fn sb(&mut self, v: i32, n: u32) {
        self.ub(v as u32 & (u32::MAX >> (32 - n)), n);
    }
    fn done(mut self) -> Vec<u8> {
        if self.n != 0 {
            self.out.push(self.acc << (8 - self.n));
        }
        self.out
    }
}

/// The bits a signed field needs for all of `values`.
fn sbits(values: &[i32]) -> u32 {
    let mut n = 1;
    for &v in values {
        while !(-(1i64 << (n - 1))..(1i64 << (n - 1))).contains(&(v as i64)) {
            n += 1;
        }
    }
    n
}

fn rect(x0: i32, x1: i32, y0: i32, y1: i32) -> Vec<u8> {
    let mut w = Bits::default();
    let n = sbits(&[x0, x1, y0, y1]);
    w.ub(n, 5);
    for v in [x0, x1, y0, y1] {
        w.sb(v, n);
    }
    w.done()
}

fn matrix(scale: Option<i32>) -> Vec<u8> {
    let mut w = Bits::default();
    match scale {
        None => w.ub(0, 1),
        Some(s) => {
            let v = s * 65536;
            let n = sbits(&[v]);
            w.ub(1, 1);
            w.ub(n, 5);
            w.sb(v, n);
            w.sb(v, n);
        }
    }
    w.ub(0, 1); // no rotation
    w.ub(0, 5); // no translation
    w.done()
}

fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 6);
    if body.len() < 0x3f && ![36, 20, 21, 35].contains(&code) {
        out.extend(((code << 6) | body.len() as u16).to_le_bytes());
    } else {
        out.extend(((code << 6) | 0x3f).to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
    }
    out.extend(body);
    out
}

fn cstr(s: &str) -> Vec<u8> {
    let mut v = s.as_bytes().to_vec();
    v.push(0);
    v
}

/// DefineBitsLossless2: premultiplied ARGB, zlib.
fn bitmap(id: u16, img: &Image) -> Vec<u8> {
    let mut px = Vec::with_capacity(img.px.len() * 4);
    for &[r, g, b, a] in &img.px {
        let m = |c: u8| (c as u32 * a as u32 / 255) as u8;
        px.extend([a, m(r), m(g), m(b)]);
    }
    let mut body = id.to_le_bytes().to_vec();
    body.push(5);
    body.extend((img.w as u16).to_le_bytes());
    body.extend((img.h as u16).to_le_bytes());
    body.extend(miniz_oxide::deflate::compress_to_vec_zlib(&px, 9));
    tag(36, &body)
}

/// The visible pixels as closed pixel-edge loops, the inside always on an edge's right, so one
/// fill style draws exactly the picture.
fn outline(img: &Image) -> Vec<Vec<(i32, i32)>> {
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < img.w && y < img.h && img.at(x, y)[3] > 0;
    // Start point (y, x) to the end points of the unit edges from it.
    let mut next: BTreeMap<(i32, i32), Vec<(i32, i32)>> = BTreeMap::new();
    let mut edge = |a: (i32, i32), b: (i32, i32)| next.entry((a.1, a.0)).or_default().push(b);
    for y in 0..img.h {
        for x in 0..img.w {
            if !inside(x, y) {
                continue;
            }
            if !inside(x, y - 1) {
                edge((x, y), (x + 1, y));
            }
            if !inside(x + 1, y) {
                edge((x + 1, y), (x + 1, y + 1));
            }
            if !inside(x, y + 1) {
                edge((x + 1, y + 1), (x, y + 1));
            }
            if !inside(x - 1, y) {
                edge((x, y + 1), (x, y));
            }
        }
    }
    let mut loops = Vec::new();
    while let Some(&(sy, sx)) = next.keys().next() {
        let start = (sx, sy);
        let mut points = vec![start];
        let mut at = start;
        loop {
            let outs = next.get_mut(&(at.1, at.0)).expect("open outline");
            let b = outs.pop().expect("open outline");
            if outs.is_empty() {
                next.remove(&(at.1, at.0));
            }
            at = b;
            if at == start {
                break;
            }
            points.push(at);
        }
        // Straight runs merged: the corners only.
        let n = points.len();
        let corners = (0..n)
            .filter(|&i| {
                let (a, p, b) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
                (a.0 - p.0, a.1 - p.1) != (p.0 - b.0, p.1 - b.1)
            })
            .map(|i| points[i])
            .collect();
        loops.push(corners);
    }
    loops
}

/// DefineShape3: the picture's outline filled with bitmap `bitmap`, one pixel = 20 twips.
fn shape(id: u16, bitmap: u16, img: &Image) -> Vec<u8> {
    let mut body = id.to_le_bytes().to_vec();
    body.extend(rect(0, img.w * 20, 0, img.h * 20));
    body.extend([1, 0x41]); // one fill: clipped bitmap
    body.extend(bitmap.to_le_bytes());
    body.extend(matrix(Some(20)));
    body.push(0); // no line styles
    let mut w = Bits::default();
    w.ub(1, 4);
    w.ub(0, 4);
    let mut first = true;
    for points in outline(img) {
        let (x0, y0) = points[0];
        // Style change: move to the start (and pick fill style 1 the first time).
        w.ub(0, 1);
        w.ub(if first { 0b00101 } else { 0b00001 }, 5);
        let n = sbits(&[x0 * 20, y0 * 20]);
        w.ub(n, 5);
        w.sb(x0 * 20, n);
        w.sb(y0 * 20, n);
        if first {
            w.ub(1, 1);
            first = false;
        }
        let (mut px, mut py) = (x0, y0);
        for &(x, y) in points[1..].iter().chain(std::iter::once(&points[0])) {
            let (dx, dy) = ((x - px) * 20, (y - py) * 20);
            w.ub(1, 1);
            w.ub(1, 1); // straight edge
            let n = sbits(&[dx, dy]).max(2);
            w.ub(n - 2, 4);
            w.ub(0, 1); // horizontal or vertical
            if dx != 0 {
                w.ub(0, 1);
                w.sb(dx, n);
            } else {
                w.ub(1, 1);
                w.sb(dy, n);
            }
            (px, py) = (x, y);
        }
    }
    w.ub(0, 1);
    w.ub(0, 5);
    body.extend(w.done());
    tag(32, &body)
}

fn sprite(id: u16, shape: u16) -> Vec<u8> {
    let mut place = vec![0x06u8];
    place.extend(1u16.to_le_bytes());
    place.extend(shape.to_le_bytes());
    place.extend(matrix(None));
    let mut body = id.to_le_bytes().to_vec();
    body.extend(1u16.to_le_bytes());
    body.extend(tag(26, &place));
    body.extend(tag(1, &[]));
    body.extend(tag(0, &[]));
    tag(39, &body)
}

/// Scaleform's ExporterInfo tag: version 4.1, no flags.
fn exporter_info(name: &str) -> Vec<u8> {
    let mut body = 0x0401u16.to_le_bytes().to_vec();
    body.extend(0u32.to_le_bytes());
    body.extend(0x0Eu16.to_le_bytes());
    body.push(0);
    body.push(name.len() as u8);
    body.extend(name.as_bytes());
    body.push(0);
    tag(1000, &body)
}

// --- AVM2 (ABC) ---------------------------------------------------------------------------------

fn u30(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// The 1-based index of `e` in a constant pool, adding it if new.
fn pooled<T: PartialEq>(pool: &mut Vec<T>, e: T) -> usize {
    if let Some(i) = pool.iter().position(|x| *x == e) {
        return i + 1;
    }
    pool.push(e);
    pool.len()
}

struct Body {
    stack: usize,
    init_scope: usize,
    max_scope: usize,
    code: Vec<u8>,
}

/// A minimal ABC file: constant pools, methods, classes and scripts.
#[derive(Default)]
struct Abc {
    strings: Vec<String>,
    namespaces: Vec<usize>,
    multinames: Vec<(usize, usize)>,
    bodies: Vec<Body>,
    /// (name, super, instance initialiser)
    instances: Vec<(usize, usize, usize)>,
    /// (class initialiser, [(name, slot, type)])
    classes: Vec<(usize, Vec<(usize, usize, usize)>)>,
    /// (script initialiser, name, class index)
    scripts: Vec<(usize, usize, usize)>,
}

impl Abc {
    /// `pkg.Name` (or `Name`) as a QName.
    fn qname(&mut self, full: &str) -> usize {
        let (package, name) = full.rsplit_once('.').unwrap_or(("", full));
        let package = pooled(&mut self.strings, package.to_owned());
        let ns = pooled(&mut self.namespaces, package);
        let name = pooled(&mut self.strings, name.to_owned());
        pooled(&mut self.multinames, (ns, name))
    }

    fn method(&mut self, code: Vec<u8>, stack: usize, init_scope: usize, max_scope: usize) -> usize {
        self.bodies.push(Body { stack, init_scope, max_scope, code });
        self.bodies.len() - 1
    }

    /// Class `full` extending the last of `chain` (every ancestor from Object down), with a
    /// public static `Class` constant per entry of `statics`.
    fn define(&mut self, full: &str, chain: &[&str], statics: &[(String, String)]) {
        let d = chain.len();
        let name = self.qname(full);
        let sup = self.qname(chain[d - 1]);
        // super(); return
        let iinit = self.method(vec![0xD0, 0x30, 0xD0, 0x49, 0x00, 0x47], 1, d + 3, d + 4);
        let mut code = vec![0xD0, 0x30];
        let mut traits = Vec::new();
        for (slot, (static_name, held)) in statics.iter().enumerate() {
            let mn = self.qname(static_name);
            code.push(0x5E);
            u30(&mut code, mn);
            code.push(0x60);
            let held = self.qname(held);
            u30(&mut code, held);
            code.push(0x68);
            u30(&mut code, mn);
            let class = self.qname("Class");
            traits.push((mn, slot + 1, class));
        }
        code.push(0x47);
        let cinit = self.method(code, if statics.is_empty() { 1 } else { 2 }, d + 2, d + 3);
        let index = self.instances.len();
        self.instances.push((name, sup, iinit));
        self.classes.push((cinit, traits));
        // The script that creates the class: its ancestors' scope chain, newclass, publish.
        let mut s = vec![0xD0, 0x30, 0x65, 0x00];
        for c in chain {
            s.push(0x60);
            let c = self.qname(c);
            u30(&mut s, c);
            s.push(0x30);
        }
        s.push(0x60);
        u30(&mut s, sup);
        s.push(0x58);
        u30(&mut s, index);
        s.extend(std::iter::repeat_n(0x1D, d));
        s.push(0x68);
        u30(&mut s, name);
        s.push(0x47);
        let init = self.method(s, 2, 1, d + 2);
        self.scripts.push((init, name, index));
    }

    fn bytes(&self) -> Vec<u8> {
        let mut o = Vec::new();
        o.extend(16u16.to_le_bytes());
        o.extend(46u16.to_le_bytes());
        o.extend([0, 0, 0]); // no ints, uints, doubles
        u30(&mut o, self.strings.len() + 1);
        for s in &self.strings {
            u30(&mut o, s.len());
            o.extend(s.as_bytes());
        }
        u30(&mut o, self.namespaces.len() + 1);
        for &s in &self.namespaces {
            o.push(0x16); // package namespace
            u30(&mut o, s);
        }
        o.push(0); // no namespace sets
        u30(&mut o, self.multinames.len() + 1);
        for &(ns, name) in &self.multinames {
            o.push(0x07); // QName
            u30(&mut o, ns);
            u30(&mut o, name);
        }
        u30(&mut o, self.bodies.len());
        for _ in &self.bodies {
            o.extend([0, 0, 0, 0]); // no params, any type, no name, no flags
        }
        o.push(0); // no metadata
        u30(&mut o, self.instances.len());
        for &(name, sup, iinit) in &self.instances {
            u30(&mut o, name);
            u30(&mut o, sup);
            o.extend([0x01, 0]); // sealed, no interfaces
            u30(&mut o, iinit);
            o.push(0);
        }
        for (cinit, traits) in &self.classes {
            u30(&mut o, *cinit);
            u30(&mut o, traits.len());
            for &(mn, slot, class) in traits {
                u30(&mut o, mn);
                o.push(6); // const
                u30(&mut o, slot);
                u30(&mut o, class);
                o.push(0);
            }
        }
        u30(&mut o, self.scripts.len());
        for &(init, name, index) in &self.scripts {
            u30(&mut o, init);
            o.push(1);
            u30(&mut o, name);
            o.extend([4, 0]); // class trait, slot 0
            u30(&mut o, index);
        }
        u30(&mut o, self.bodies.len());
        for (m, b) in self.bodies.iter().enumerate() {
            u30(&mut o, m);
            u30(&mut o, b.stack);
            u30(&mut o, 1);
            u30(&mut o, b.init_scope);
            u30(&mut o, b.max_scope);
            u30(&mut o, b.code.len());
            o.extend(&b.code);
            o.extend([0, 0]); // no exceptions, no traits
        }
        o
    }
}

const SPRITE_CHAIN: [&str; 6] = [
    "Object",
    "flash.events.EventDispatcher",
    "flash.display.DisplayObject",
    "flash.display.InteractiveObject",
    "flash.display.DisplayObjectContainer",
    "flash.display.Sprite",
];

fn scripts(numbers: &[u32]) -> Vec<u8> {
    let mut a = Abc::default();
    a.define("mx.core.SpriteAsset", &SPRITE_CHAIN, &[]);
    let mut chain = SPRITE_CHAIN.to_vec();
    chain.push("mx.core.SpriteAsset");
    for n in numbers {
        a.define(&format!("{PKG}.Main_Button_{n}"), &chain, &[]);
    }
    // Every icon number the game's own library has, in order.
    let mut game: Vec<u32> = PAD.iter().map(|p| p.0).chain(STICKS).collect();
    game.sort_unstable();
    let statics: Vec<(String, String)> =
        game.iter().map(|n| (format!("Button_{n}"), format!("{PKG}.Main_Button_{n}"))).collect();
    a.define(&format!("{PKG}.Main"), &SPRITE_CHAIN, &statics);
    a.bytes()
}

// --- The movie ----------------------------------------------------------------------------------

fn movie(pictures: &[(u32, Image)]) -> Vec<u8> {
    let mut body = exporter_info("input_icons");
    body.extend(tag(69, &0x09u32.to_le_bytes())); // FileAttributes: AS3, network
    body.extend(tag(9, &[0; 3])); // black background
    body.extend(tag(43, &cstr(&format!("{}_Main", PKG.replace('.', "_")))));
    let mut links: Vec<(u16, String)> = Vec::new();
    let mut id = 1u16;
    for (n, img) in pictures {
        body.extend(bitmap(id, img));
        body.extend(shape(id + 1, id, img));
        body.extend(sprite(id + 2, id + 1));
        links.push((id + 2, format!("{PKG}.Main_Button_{n}")));
        id += 3;
    }
    let table = |entries: &[(u16, String)]| {
        let mut t = (entries.len() as u16).to_le_bytes().to_vec();
        for (id, name) in entries {
            t.extend(id.to_le_bytes());
            t.extend(cstr(name));
        }
        t
    };
    body.extend(tag(56, &table(&links))); // exports
    let numbers: Vec<u32> = pictures.iter().map(|p| p.0).collect();
    let mut abc = 1u32.to_le_bytes().to_vec();
    abc.extend(cstr("frame1"));
    abc.extend(scripts(&numbers));
    body.extend(tag(82, &abc));
    links.push((0, format!("{PKG}.Main")));
    body.extend(tag(76, &table(&links))); // symbol classes
    body.extend(tag(1, &[]));
    body.extend(tag(0, &[]));
    let mut data = b"GFX".to_vec();
    data.push(42);
    data.extend([0; 4]);
    data.extend(rect(0, 1920 * 20, 0, 1080 * 20)); // stage
    data.extend((30u16 << 8).to_le_bytes()); // 30 fps
    data.extend(1u16.to_le_bytes()); // 1 frame
    data.extend(body);
    let len = data.len() as u32;
    data[4..8].copy_from_slice(&len.to_le_bytes());
    data
}

/// Every icon on one sheet, for looking at (stays in the build folder).
fn sheet(pictures: &[(u32, Image)], path: &Path) {
    let rows = pictures.len().div_ceil(16) as i32;
    let mut sheet = Image::new(16 * 68, rows * 68);
    sheet.px.fill([60, 62, 70, 255]);
    for (i, (_, img)) in pictures.iter().enumerate() {
        sheet.over(img, (i as i32 % 16) * 68 + 2, (i as i32 / 16) * 68 + 2);
    }
    let file = std::io::BufWriter::new(fs::File::create(path).expect("sheet"));
    let mut enc = png::Encoder::new(file, sheet.w as u32, sheet.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let flat: Vec<u8> = sheet.px.iter().flatten().copied().collect();
    enc.write_header().and_then(|mut w| w.write_image_data(&flat)).expect("sheet");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let pictures = pictures(&manifest.join("assets"));
    fs::write(out.join("input_icons_truekeys.gfx"), movie(&pictures)).expect("library");
    sheet(&pictures, &out.join("input_icons_truekeys.png"));
}
