//! Skins: galería local, entrega al juego y vista 3D por software.
use crate::auth::Profile;
use crate::error::IoCtx;
use crate::instance::Instance;
use crate::{Ctx, Error, Result, fsx, t};
use image::RgbaImage;
use std::path::{Path, PathBuf};

pub const DEFAULT: &[u8] = include_bytes!("../data/default-skin.png");

pub fn decode(b: &[u8]) -> Result<RgbaImage> {
    let bad = || {
        Error::user(
            t!("Ese PNG no es una skin.", "That PNG isn't a skin."),
            t!("Tiene que medir 64×64 o 64×32.", "It must be 64×64 or 64×32."),
        )
    };
    let im = image::load_from_memory_with_format(b, image::ImageFormat::Png).map_err(|_| bad())?.to_rgba8();
    match im.dimensions() {
        (64, 64) => Ok(im),
        (64, 32) => Ok(upgrade(&im)),
        _ => Err(bad()),
    }
}
/// 64×32 → 64×64: las extremidades izquierdas son el reflejo de las derechas.
fn upgrade(im: &RgbaImage) -> RgbaImage {
    let mut o = RgbaImage::new(64, 64);
    image::imageops::replace(&mut o, im, 0, 0);
    for (sx, sy, dx, dy) in [(0, 16, 16, 48), (40, 16, 32, 48)] {
        // (u, v, ancho) de cada cara; las laterales se intercambian al reflejar.
        for (a, b, w, y, h) in [(4, 4, 4, 0, 4), (8, 8, 4, 0, 4), (0, 8, 4, 4, 12), (4, 4, 4, 4, 12), (8, 0, 4, 4, 12), (12, 12, 4, 4, 12)]
        {
            for yy in 0..h {
                for xx in 0..w {
                    let p = *im.get_pixel(sx + a + xx, sy + y + yy);
                    o.put_pixel(dx + b + (w - 1 - xx), dy + y + yy, p);
                }
            }
        }
    }
    o
}
/// Brazos finos: la columna 54 del brazo derecho queda transparente.
pub fn looks_slim(im: &RgbaImage) -> bool {
    im.height() == 64 && (20..32).all(|y| im.get_pixel(54, y)[3] == 0)
}
pub fn list(ctx: &Ctx) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(ctx.paths.skins())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".png") && !n.starts_with("capa-"))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
pub fn add(ctx: &Ctx, from: &Path) -> Result<String> {
    let b = fsx::read(from)?;
    decode(&b)?;
    let stem = fsx::safe_name(&from.file_stem().unwrap_or_default().to_string_lossy());
    let name = (1..)
        .map(|n| if n == 1 { format!("{stem}.png") } else { format!("{stem}-{n}.png") })
        .find(|n| !ctx.paths.skins().join(n).exists())
        .unwrap_or(stem);
    fsx::write_atomic(&ctx.paths.skins().join(&name), &b)?;
    Ok(name)
}
pub fn add_cape(ctx: &Ctx, from: &Path) -> Result<String> {
    let b = fsx::read(from)?;
    let im = image::load_from_memory_with_format(&b, image::ImageFormat::Png).map_err(|e| Error::parse("PNG", e))?;
    if im.width() != im.height() * 2 || im.width() < 64 {
        return Err(Error::user(
            t!("Ese PNG no es una capa.", "That PNG isn't a cape."),
            t!("Tiene que medir 64×32.", "It must be 64×32."),
        ));
    }
    let name = format!("capa-{}.png", fsx::safe_name(&from.file_stem().unwrap_or_default().to_string_lossy()));
    fsx::write_atomic(&ctx.paths.skins().join(&name), &b)?;
    Ok(name)
}
pub fn load(ctx: &Ctx, name: &str) -> RgbaImage {
    let own = if name.is_empty() {
        None
    } else {
        fsx::safe_join(&ctx.paths.skins(), name).and_then(|p| fsx::read(&p)).and_then(|b| decode(&b)).ok()
    };
    own.or_else(|| decode(DEFAULT).ok()).unwrap_or_else(|| RgbaImage::new(64, 64))
}
/// Cara de 8×8 con el gorro encima.
pub fn face(im: &RgbaImage) -> RgbaImage {
    let mut f = image::imageops::crop_imm(im, 8, 8, 8, 8).to_image();
    image::imageops::overlay(&mut f, &image::imageops::crop_imm(im, 40, 8, 8, 8).to_image(), 0, 0);
    f
}

/// Deja la skin donde CustomSkinLoader la lee, con la carpeta local por delante de internet.
pub fn deploy(ctx: &Ctx, i: &Instance, p: &Profile) -> Result<()> {
    // Desde la 15 el mod se presenta como «customskinloader-bootstrap».
    let has = crate::content::scan_mods(ctx, i)
        .iter()
        .any(|(f, x)| !f.ends_with(".disabled") && x.info.first().is_some_and(|m| m.id.to_lowercase().starts_with("customskinloader")));
    if !has {
        return Ok(());
    }
    let root = i.game_dir(ctx).join("CustomSkinLoader");
    for (dir, file) in [("skins", &p.skin), ("capes", &p.cape)] {
        let to = root.join("LocalSkin").join(dir).join(format!("{}.png", p.name));
        if file.is_empty() {
            let _ = std::fs::remove_file(to);
        } else {
            fsx::write_atomic(&to, &fsx::read(&fsx::safe_join(&ctx.paths.skins(), file)?)?)?;
        }
    }
    if p.skin.is_empty() && p.cape.is_empty() {
        return Ok(());
    }
    let cfg = root.join("CustomSkinLoader.json");
    let mut v: serde_json::Value = fsx::read_json(&cfg).unwrap_or_else(|_| serde_json::json!({ "loadlist": [{ "name": "Mojang", "type": "MojangAPI", "apiRoot": "https://api.mojang.com/", "sessionRoot": "https://sessionserver.mojang.com/" }] }));
    let local = serde_json::json!({
        "name": "LocalSkin", "type": "Legacy", "checkPNG": false,
        "skin": "LocalSkin/skins/{USERNAME}.png", "model": if p.slim { "slim" } else { "default" },
        "cape": "LocalSkin/capes/{USERNAME}.png", "elytra": "LocalSkin/elytras/{USERNAME}.png"
    });
    let mut l: Vec<serde_json::Value> = v["loadlist"].as_array().cloned().unwrap_or_default();
    l.retain(|e| e["name"] != "LocalSkin");
    l.insert(0, local);
    v["loadlist"] = l.into();
    fsx::write_json(&cfg, &v)
}

struct Cube {
    /// Centro, medidas en píxeles de textura y esquina de la textura.
    c: [f32; 3],
    s: [f32; 3],
    uv: [i32; 2],
    grow: f32,
}
fn cubes(slim: bool) -> Vec<Cube> {
    let aw = if slim { 3.0 } else { 4.0 };
    let ax = 4.0 + aw / 2.0;
    let parts = [
        ([0.0, 12.0, 0.0], [8.0, 8.0, 8.0], [0, 0], [32, 0], 0.5),
        ([0.0, 2.0, 0.0], [8.0, 12.0, 4.0], [16, 16], [16, 32], 0.25),
        ([-ax, 2.0, 0.0], [aw, 12.0, 4.0], [40, 16], [40, 32], 0.25),
        ([ax, 2.0, 0.0], [aw, 12.0, 4.0], [32, 48], [48, 48], 0.25),
        ([-2.0, -10.0, 0.0], [4.0, 12.0, 4.0], [0, 16], [0, 32], 0.25),
        ([2.0, -10.0, 0.0], [4.0, 12.0, 4.0], [16, 48], [0, 48], 0.25),
    ];
    parts.iter().flat_map(|(c, s, a, b, g)| [Cube { c: *c, s: *s, uv: *a, grow: 0.0 }, Cube { c: *c, s: *s, uv: *b, grow: *g }]).collect()
}
/// Vista 3D: cajas con textura, vecino más próximo y proyección ortográfica.
pub fn render(skin: &RgbaImage, cape: Option<&RgbaImage>, slim: bool, yaw: f32, pitch: f32, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    let mut depth = vec![f32::NEG_INFINITY; (w * h) as usize];
    let k = (h as f32 / 37.0).min(w as f32 / 20.0);
    let ((sy, cy), (sp, cp)) = (yaw.sin_cos(), pitch.sin_cos());
    // x a la derecha de quien mira, y arriba, z hacia quien mira.
    let rot = |p: [f32; 3]| {
        let (x, z) = (p[0] * cy + p[2] * sy, -p[0] * sy + p[2] * cy);
        [x, p[1] * cp - z * sp, p[1] * sp + z * cp]
    };
    let mut quad = |tex: &RgbaImage, o: [f32; 3], u: [f32; 3], v: [f32; 3], uv: [i32; 2], n: [i32; 2], light: f32| {
        // o: esquina superior izquierda; u, v: lados completos.
        let (o, u, v) = (rot(o), rot(u), rot(v));
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-4 {
            return;
        }
        let px = |p: [f32; 3]| (w as f32 / 2.0 + p[0] * k, h as f32 / 2.0 - p[1] * k);
        let cs =
            [o, [o[0] + u[0], o[1] + u[1], 0.0], [o[0] + v[0], o[1] + v[1], 0.0], [o[0] + u[0] + v[0], o[1] + u[1] + v[1], 0.0]].map(px);
        let lim = |f: fn(f32, f32) -> f32, i: usize| cs.iter().map(|c| if i == 0 { c.0 } else { c.1 }).reduce(f).unwrap_or(0.0);
        let (x0, x1) = (lim(f32::min, 0).floor().max(0.0) as u32, lim(f32::max, 0).ceil().clamp(0.0, w as f32) as u32);
        let (y0, y1) = (lim(f32::min, 1).floor().max(0.0) as u32, lim(f32::max, 1).ceil().clamp(0.0, h as f32) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = ((x as f32 + 0.5 - w as f32 / 2.0) / k - o[0], (h as f32 / 2.0 - y as f32 - 0.5) / k - o[1]);
                let (a, b) = ((dx * v[1] - dy * v[0]) / det, (u[0] * dy - u[1] * dx) / det);
                if !(0.0..1.0).contains(&a) || !(0.0..1.0).contains(&b) {
                    continue;
                }
                let z = o[2] + a * u[2] + b * v[2];
                let i = (y * w + x) as usize;
                if z <= depth[i] {
                    continue;
                }
                let (tx, ty) = (uv[0] + (a * n[0] as f32) as i32, uv[1] + (b * n[1] as f32) as i32);
                if tx < 0 || ty < 0 || tx >= tex.width() as i32 || ty >= tex.height() as i32 {
                    continue;
                }
                let c = tex.get_pixel(tx as u32, ty as u32);
                if c[3] < 128 {
                    continue;
                }
                depth[i] = z;
                out.put_pixel(
                    x,
                    y,
                    image::Rgba([(f32::from(c[0]) * light) as u8, (f32::from(c[1]) * light) as u8, (f32::from(c[2]) * light) as u8, 255]),
                );
            }
        }
    };
    let mut cube = |tex: &RgbaImage, q: &Cube| {
        let [w, h, d] = q.s.map(|x| x as i32);
        let s = q.s.map(|x| x / 2.0 + q.grow);
        let (l, r, t, b, f, k) = (q.c[0] - s[0], q.c[0] + s[0], q.c[1] + s[1], q.c[1] - s[1], q.c[2] + s[2], q.c[2] - s[2]);
        let (x, y, z) = (r - l, t - b, f - k);
        let [u, v] = q.uv;
        quad(tex, [l, t, f], [x, 0.0, 0.0], [0.0, -y, 0.0], [u + d, v + d], [w, h], 1.0);
        quad(tex, [r, t, k], [-x, 0.0, 0.0], [0.0, -y, 0.0], [u + 2 * d + w, v + d], [w, h], 0.8);
        quad(tex, [l, t, k], [0.0, 0.0, z], [0.0, -y, 0.0], [u, v + d], [d, h], 0.72);
        quad(tex, [r, t, f], [0.0, 0.0, -z], [0.0, -y, 0.0], [u + d + w, v + d], [d, h], 0.72);
        quad(tex, [l, t, k], [x, 0.0, 0.0], [0.0, 0.0, z], [u + d, v], [w, d], 1.0);
        quad(tex, [l, b, f], [x, 0.0, 0.0], [0.0, 0.0, -z], [u + d + w, v], [w, d], 0.55);
    };
    for q in cubes(slim) {
        cube(skin, &q);
    }
    if let Some(c) = cape {
        // La capa mira hacia atrás: se gira su textura cambiando delante por detrás.
        let c = if c.width() == 64 { c.clone() } else { image::imageops::resize(c, 64, 32, image::imageops::FilterType::Nearest) };
        let mut t = RgbaImage::new(64, 32);
        image::imageops::replace(&mut t, &image::imageops::crop_imm(&c, 12, 1, 10, 16).to_image(), 1, 1);
        image::imageops::replace(&mut t, &image::imageops::crop_imm(&c, 1, 1, 10, 16).to_image(), 12, 1);
        image::imageops::replace(&mut t, &image::imageops::crop_imm(&c, 0, 0, 1, 17).to_image(), 0, 0);
        cube(&t, &Cube { c: [0.0, 0.0, -2.8], s: [10.0, 16.0, 1.0], uv: [0, 0], grow: 0.0 });
    }
    out
}
pub fn path(ctx: &Ctx, name: &str) -> PathBuf {
    ctx.paths.skins().join(name)
}
pub fn export(ctx: &Ctx, name: &str, to: &Path) -> Result<()> {
    std::fs::copy(path(ctx, name), to).at(to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deploys_and_removes() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(
            &c,
            Instance {
                name: "a".into(),
                minecraft: "1.21.1".into(),
                loader: crate::instance::Loader { kind: crate::instance::LoaderKind::Fabric, version: "0.20.1".into() },
                ..Default::default()
            },
        )
        .unwrap();
        std::fs::create_dir_all(i.mods_dir(&c)).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(i.mods_dir(&c).join("csl.jar")).unwrap());
        z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, br#"{"schemaVersion":1,"id":"customskinloader-bootstrap","version":"15.2"}"#).unwrap();
        z.finish().unwrap();
        fsx::write_atomic(&c.paths.skins().join("s.png"), DEFAULT).unwrap();
        let mut p = Profile { name: "Ana".into(), skin: "s.png".into(), ..Default::default() };
        let f = i.game_dir(&c).join("CustomSkinLoader/LocalSkin/skins/Ana.png");
        deploy(&c, &i, &p).unwrap();
        assert!(f.exists() && i.game_dir(&c).join("CustomSkinLoader/CustomSkinLoader.json").exists());
        p.skin.clear();
        deploy(&c, &i, &p).unwrap();
        assert!(!f.exists());
    }
    #[test]
    fn sizes_and_render() {
        let png = |w, h| {
            let mut b = std::io::Cursor::new(vec![]);
            RgbaImage::from_pixel(w, h, image::Rgba([200, 50, 50, 255])).write_to(&mut b, image::ImageFormat::Png).unwrap();
            b.into_inner()
        };
        assert!(decode(&png(32, 32)).is_err() && decode(b"no").is_err());
        let s = decode(&png(64, 32)).unwrap();
        assert_eq!(s.dimensions(), (64, 64));
        assert_eq!(s.get_pixel(20, 52)[3], 255);
        let r = render(&s, None, false, 0.5, 0.2, 120, 220);
        let full = r.pixels().filter(|p| p[3] == 255).count();
        assert!(full > 5000 && full < 120 * 220, "{full}");
        assert_eq!(face(&s).dimensions(), (8, 8));
    }
}
