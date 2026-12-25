//! Capturas de todas las instancias, con miniaturas en caché.
use crate::{Ctx, Error, Result, fsx, instance};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub path: PathBuf,
    pub instance: String,
    pub instance_name: String,
    pub when: u64,
}
pub fn list(ctx: &Ctx) -> Vec<Shot> {
    let mut v = vec![];
    for i in instance::list(ctx) {
        for e in std::fs::read_dir(i.game_dir(ctx).join("screenshots")).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "png") {
                let when = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                v.push(Shot { path, instance: i.id.clone(), instance_name: i.name.clone(), when });
            }
        }
    }
    v.sort_by_key(|s| std::cmp::Reverse(s.when));
    v
}
/// Miniatura recortada a w×h; se rehace si cambia la captura.
pub fn thumb(ctx: &Ctx, p: &Path, w: u32, h: u32) -> Result<PathBuf> {
    let m = std::fs::metadata(p).ok();
    let key = format!("{}|{:?}|{w}x{h}", p.display(), m.map(|m| (m.len(), m.modified().ok())));
    let f = ctx.paths.cache.join("thumbs").join(format!("{}.jpg", fsx::hash_bytes(key.as_bytes(), fsx::Algo::Sha1)));
    if !f.exists() {
        let im = image::open(p).map_err(|e| Error::parse(p.display().to_string(), e))?;
        save_jpg(&im.thumbnail_exact_fill(w, h), &f)?;
    }
    Ok(f)
}
trait Fill {
    fn thumbnail_exact_fill(&self, w: u32, h: u32) -> image::RgbImage;
}
impl Fill for image::DynamicImage {
    fn thumbnail_exact_fill(&self, w: u32, h: u32) -> image::RgbImage {
        self.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgb8()
    }
}
fn save_jpg(im: &image::RgbImage, f: &Path) -> Result<()> {
    let mut b = std::io::Cursor::new(vec![]);
    im.write_to(&mut b, image::ImageFormat::Jpeg).map_err(|e| Error::parse("JPEG", e))?;
    fsx::write_atomic(f, b.get_ref())
}
/// Copia una imagen como escena propia de la instancia (o global si `id` es vacío).
pub fn use_as_scene(ctx: &Ctx, id: &str, img: &Path) -> Result<()> {
    let im = image::open(img).map_err(|e| Error::parse(img.display().to_string(), e))?;
    let im = if im.width() > 1920 { im.resize(1920, 1080, image::imageops::FilterType::Triangle) } else { im };
    let to = if id.is_empty() { ctx.paths.data.join("scene.jpg") } else { ctx.paths.instances().join(id).join("scene.jpg") };
    save_jpg(&im.to_rgb8(), &to)?;
    if id.is_empty() {
        ctx.update_settings(|s| s.look.scene = "custom".into())?;
    } else {
        let mut i = instance::load(ctx, id)?;
        i.look.scene = "custom".into();
        i.save(ctx)?;
    }
    Ok(())
}
/// Icono remoto reducido al tamaño que se muestra.
pub async fn icon(ctx: &Ctx, url: &str, px: u32) -> Result<PathBuf> {
    let f = ctx.paths.cache.join("icons").join(format!("{}-{px}.png", fsx::hash_bytes(url.as_bytes(), fsx::Algo::Sha1)));
    if f.exists() {
        return Ok(f);
    }
    let b = ctx.http.bytes(url).await?;
    let to = f.clone();
    crate::blocking(move || {
        let im = image::load_from_memory(&b).map_err(|e| Error::parse("icono", e))?;
        let filter = if im.width() < px { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::Triangle };
        let mut o = std::io::Cursor::new(vec![]);
        image::DynamicImage::from(im.resize(px, px, filter).to_rgba8())
            .write_to(&mut o, image::ImageFormat::Png)
            .map_err(|e| Error::parse("PNG", e))?;
        fsx::write_atomic(&to, o.get_ref())
    })
    .await?;
    Ok(f)
}
/// Imagen grande (galería), con caché y tope de ancho.
pub async fn remote(ctx: &Ctx, url: &str, w: u32, h: u32) -> Result<PathBuf> {
    let f = ctx.paths.cache.join("icons").join(format!("{}-{w}x{h}.jpg", fsx::hash_bytes(url.as_bytes(), fsx::Algo::Sha1)));
    if !f.exists() {
        let b = ctx.http.bytes(url).await?;
        let to = f.clone();
        crate::blocking(move || {
            save_jpg(&image::load_from_memory(&b).map_err(|e| Error::parse("imagen", e))?.thumbnail_exact_fill(w, h), &to)
        })
        .await?;
    }
    Ok(f)
}
