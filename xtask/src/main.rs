//! `cargo xtask <orden>`: art · i18n · dist
mod glyphs;
mod i18n;
mod scenes;
mod textures;

use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};

pub type Img = RgbaImage;
pub fn hex(s: &str) -> Rgba<u8> {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).expect("color");
    Rgba([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255])
}
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("raíz").into()
}
pub fn put(im: &mut Img, x: i32, y: i32, c: Rgba<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < im.width() && (y as u32) < im.height() {
        im.put_pixel(x as u32, y as u32, c);
    }
}
pub fn rect(im: &mut Img, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgba<u8>) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            put(im, x, y, c);
        }
    }
}
/// Azar con semilla fija: el arte sale idéntico en cada ejecución.
pub struct Rng(u64);
impl Rng {
    pub fn new(s: u64) -> Self {
        Rng(s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn roll(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u32
    }
    pub fn below(&mut self, n: i32) -> i32 {
        (self.roll() % n.max(1) as u32) as i32
    }
    pub fn chance(&mut self, p: f32) -> bool {
        (self.roll() % 10_000) as f32 / 10_000.0 < p
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as i32) as usize]
    }
}
pub fn scale(im: &Img, k: u32) -> Img {
    image::imageops::resize(im, im.width() * k, im.height() * k, image::imageops::FilterType::Nearest)
}

fn art() {
    let out = root().join("crates/ender-launcher/ui/art");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("block")).expect("carpeta");
    std::fs::create_dir_all(out.join("ui")).expect("carpeta");
    let save = |im: &Img, n: &str| im.save(out.join(n)).expect(n);
    let (big, small) = (textures::logo32(), textures::logo16());
    save(&big, "logo.png");
    save(&small, "logo-16.png");
    for (n, im) in textures::blocks() {
        save(&im, &format!("block/{n}.png"));
    }
    for (n, im) in glyphs::all() {
        save(&im, &format!("ui/{n}.png"));
    }
    for (n, base, spark) in scenes::all() {
        save(&base, &format!("scene-{n}.png"));
        save(&spark, &format!("scene-{n}-spark.png"));
    }
    textures::skin().save(root().join("crates/ender-core/data/default-skin.png")).expect("skin");
    // Iconos del sistema: siempre a escala entera desde la versión que toca.
    let ic = root().join("packaging/icons");
    std::fs::create_dir_all(&ic).expect("carpeta");
    let sizes = [
        (16, scale(&small, 1)),
        (32, scale(&big, 1)),
        (48, scale(&small, 3)),
        (64, scale(&big, 2)),
        (128, scale(&big, 4)),
        (256, scale(&big, 8)),
        (512, scale(&big, 16)),
    ];
    for (s, im) in &sizes {
        im.save(ic.join(format!("{s}.png"))).expect("icono");
    }
    std::fs::write(ic.join("ender-launcher.ico"), ico(&sizes[..6].iter().map(|s| &s.1).collect::<Vec<_>>())).expect("ico");
    println!("arte en {}", out.display());
}
/// ICO con entradas PNG.
fn ico(list: &[&Img]) -> Vec<u8> {
    let png: Vec<Vec<u8>> = list
        .iter()
        .map(|i| {
            let mut b = std::io::Cursor::new(vec![]);
            i.write_to(&mut b, image::ImageFormat::Png).expect("png");
            b.into_inner()
        })
        .collect();
    let mut o = vec![0, 0, 1, 0, list.len() as u8, 0];
    let mut at = 6 + 16 * list.len();
    for (i, p) in list.iter().zip(&png) {
        let d = if i.width() >= 256 { 0 } else { i.width() as u8 };
        o.extend([d, d, 0, 0, 1, 0, 32, 0]);
        o.extend((p.len() as u32).to_le_bytes());
        o.extend((at as u32).to_le_bytes());
        at += p.len();
    }
    png.into_iter().for_each(|p| o.extend(p));
    o
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("art") => art(),
        Some("i18n") => {
            i18n::run(false);
        }
        _ => {
            eprintln!("uso: cargo xtask art | i18n");
            std::process::exit(2);
        }
    }
}
