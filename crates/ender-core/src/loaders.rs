//! Fabric, Quilt, NeoForge y Forge.
use crate::error::IoCtx;
use crate::instance::LoaderKind;
use crate::net::Download;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

const HOUR: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq)]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
}

/// `21.1.268` → 1.21.1; `26.4.1.5-beta` → 26.4.1; `26.4.0.3` → 26.4.
pub fn neoforge_mc(v: &str) -> Option<String> {
    if v.contains('+') {
        return None;
    }
    let p: Vec<u32> = v.split('-').next()?.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    match p[..] {
        [a, 0, _] if a < 26 => Some(format!("1.{a}")),
        [a, b, _] if a < 26 => Some(format!("1.{a}.{b}")),
        [a, b, 0, _] => Some(format!("{a}.{b}")),
        [a, b, c, _] => Some(format!("{a}.{b}.{c}")),
        _ => None,
    }
}
fn is_pre(v: &str) -> bool {
    let v = v.to_lowercase();
    ["alpha", "beta", "-rc", "-pre"].iter().any(|x| v.contains(x))
}
/// Antes de 1.6 el instalador de Forge no existía con este formato.
fn forge_supported(mc: &str) -> bool {
    let mut p = mc.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    match (p.next(), p.next()) {
        (Some(1), Some(m)) => m >= 6,
        (Some(m), _) => m >= 26,
        _ => false,
    }
}

/// Versiones para un Minecraft, de más nueva a más antigua.
pub async fn versions(ctx: &Ctx, kind: LoaderKind, mc: &str) -> Result<Vec<LoaderVersion>> {
    let mk = |v: String, stable| LoaderVersion { version: v, stable };
    Ok(match kind {
        LoaderKind::Vanilla => vec![],
        LoaderKind::Fabric | LoaderKind::Quilt => {
            #[derive(Deserialize)]
            struct E {
                loader: L,
            }
            #[derive(Deserialize)]
            struct L {
                version: String,
                stable: Option<bool>,
            }
            let base = if kind == LoaderKind::Fabric { "https://meta.fabricmc.net/v2" } else { "https://meta.quiltmc.org/v3" };
            let r: Result<Vec<E>> = ctx.http.json(&format!("{base}/versions/loader/{}", crate::net::url_encode(mc)), HOUR).await;
            match r {
                Ok(v) => {
                    let mut v: Vec<_> = v
                        .into_iter()
                        .map(|e| mk(e.loader.version.clone(), e.loader.stable.unwrap_or(true) && !is_pre(&e.loader.version)))
                        .collect();
                    // Quilt no las devuelve en orden.
                    v.sort_by(|a, b| crate::compat::version::newest(&b.version, &a.version));
                    v
                }
                // Quilt responde 404 si no conoce esa versión.
                Err(Error::Http { status: 400 | 404, .. }) => vec![],
                Err(e) => return Err(e),
            }
        }
        LoaderKind::NeoForge => {
            #[derive(Deserialize)]
            struct V {
                versions: Vec<String>,
            }
            let v: V = ctx.http.json("https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge", HOUR).await?;
            v.versions.into_iter().rev().filter(|v| neoforge_mc(v).as_deref() == Some(mc)).map(|v| mk(v.clone(), !is_pre(&v))).collect()
        }
        LoaderKind::Forge => {
            if !forge_supported(mc) {
                return Ok(vec![]);
            }
            #[derive(Deserialize)]
            struct P {
                promos: BTreeMap<String, String>,
            }
            let m: BTreeMap<String, Vec<String>> =
                ctx.http.json("https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json", HOUR).await?;
            let p: P = ctx.http.json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json", HOUR).await?;
            let rec = p.promos.get(&format!("{mc}-recommended"));
            // La recomendada, si existe, es la única que se marca como estable.
            m.get(mc)
                .into_iter()
                .flatten()
                .rev()
                .filter_map(|full| full.strip_prefix(&format!("{mc}-")).map(String::from))
                .map(|v| mk(v.clone(), rec.is_none_or(|r| v == *r || v.starts_with(&format!("{r}-")))))
                .collect()
        }
    })
}
pub fn default_version(v: &[LoaderVersion]) -> Option<&LoaderVersion> {
    v.iter().find(|v| v.stable).or(v.first())
}
/// Loaders disponibles para un Minecraft; los que no responden se omiten.
pub async fn available(ctx: &Ctx, mc: &str) -> Vec<(LoaderKind, Vec<LoaderVersion>)> {
    let f = |k| async move { (k, versions(ctx, k, mc).await.unwrap_or_default()) };
    let (a, b, c, d) = tokio::join!(f(LoaderKind::Fabric), f(LoaderKind::Quilt), f(LoaderKind::NeoForge), f(LoaderKind::Forge));
    [(LoaderKind::Vanilla, vec![])].into_iter().chain([a, b, c, d].into_iter().filter(|x| !x.1.is_empty())).collect()
}

/// Deja instalado el JSON del loader y devuelve el id de versión con el que arrancar.
pub async fn ensure(ctx: &Ctx, kind: LoaderKind, mc: &str, lv: &str, p: &Progress, deep: bool) -> Result<String> {
    crate::meta::ensure_vanilla(ctx, mc).await?;
    if kind == LoaderKind::Vanilla {
        return Ok(mc.into());
    }
    let mark = ctx.paths.meta().join("loaders").join(format!("{}-{}-{}.txt", kind.id(), fsx::safe_name(mc), fsx::safe_name(lv)));
    if !deep
        && let Ok(id) = std::fs::read_to_string(&mark)
        && ctx.paths.version_json(&id).exists()
    {
        return Ok(id);
    }
    p.stage(t!("Instalando {} {}", "Installing {} {}", kind.label(), lv));
    let id = match kind {
        LoaderKind::Fabric | LoaderKind::Quilt => {
            let base = if kind == LoaderKind::Fabric { "https://meta.fabricmc.net/v2" } else { "https://meta.quiltmc.org/v3" };
            let b = ctx
                .http
                .bytes(&format!("{base}/versions/loader/{}/{}/profile/json", crate::net::url_encode(mc), crate::net::url_encode(lv)))
                .await?;
            let id = format!("{}-loader-{lv}-{mc}", kind.id());
            save_json(ctx, &id, mc, serde_json::from_slice(&b)?)?;
            id
        }
        LoaderKind::NeoForge => {
            installer(
                ctx,
                kind,
                mc,
                lv,
                &format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{lv}/neoforge-{lv}-installer.jar"),
                p,
            )
            .await?
        }
        LoaderKind::Forge => {
            installer(
                ctx,
                kind,
                mc,
                lv,
                &format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{lv}/forge-{mc}-{lv}-installer.jar"),
                p,
            )
            .await?
        }
        LoaderKind::Vanilla => unreachable!(),
    };
    fsx::write_atomic(&mark, id.as_bytes())?;
    Ok(id)
}
fn save_json(ctx: &Ctx, id: &str, mc: &str, mut v: serde_json::Value) -> Result<()> {
    v["id"] = id.into();
    if v["inheritsFrom"].is_null() && v["downloads"]["client"].is_null() {
        v["inheritsFrom"] = mc.into();
    }
    fsx::write_json(&ctx.paths.version_json(id), &v)
}

async fn installer(ctx: &Ctx, kind: LoaderKind, mc: &str, lv: &str, url: &str, p: &Progress) -> Result<String> {
    let work = ctx.paths.cache.join("install").join(format!("{}-{}", kind.id(), fsx::safe_name(lv)));
    let _ = std::fs::remove_dir_all(&work);
    fsx::mkdirs(&work)?;
    let r = installer_in(ctx, kind, mc, lv, url, &work, p).await;
    let _ = std::fs::remove_dir_all(&work);
    r
}
async fn installer_in(ctx: &Ctx, kind: LoaderKind, mc: &str, lv: &str, url: &str, work: &Path, p: &Progress) -> Result<String> {
    let jar = work.join("installer.jar");
    // El hash se publica junto al jar.
    let sha =
        ctx.http.bytes(&format!("{url}.sha1")).await.ok().map(|b| String::from_utf8_lossy(&b).trim().to_string()).filter(|s| s.len() == 40);
    ctx.http.download(&Download::new(url, &jar).sha1(sha), p).await?;
    let id = format!("{}-{}-{}", kind.id(), mc, lv);

    let profile: serde_json::Value = {
        let j = jar.clone();
        crate::blocking(move || {
            let mut z = zip::ZipArchive::new(std::fs::File::open(&j).at(&j)?)?;
            Ok(serde_json::from_reader(z.by_name("install_profile.json")?)?)
        })
        .await?
    };
    // Formato viejo: el JSON va dentro y la librería universal, en la raíz del jar.
    if let Some(info) = profile.get("versionInfo") {
        let coord = profile["install"]["path"].as_str().unwrap_or_default();
        let file = profile["install"]["filePath"].as_str().unwrap_or_default().to_string();
        let to = ctx.paths.libraries().join(crate::meta::maven_path(coord).ok_or_else(|| Error::parse("install_profile.json", coord))?);
        crate::blocking(move || {
            let mut z = zip::ZipArchive::new(std::fs::File::open(&jar).at(&jar)?)?;
            let mut b = vec![];
            std::io::Read::read_to_end(&mut z.by_name(&file)?, &mut b).at(&to)?;
            fsx::write_atomic(&to, &b)
        })
        .await?;
        save_json(ctx, &id, mc, info.clone())?;
        return Ok(id);
    }

    let vanilla = crate::meta::load_local(ctx, mc)?;
    let java = crate::java::ensure(ctx, &vanilla.java(), p, false).await?;
    crate::launch::ensure_client(ctx, &vanilla, p).await?;
    fsx::write_atomic(&work.join("launcher_profiles.json"), br#"{"profiles":{}}"#)?;
    let vdir = work.join("versions").join(mc);
    fsx::link_or_copy(&ctx.paths.version_jar(mc), &vdir.join(format!("{mc}.jar")))?;
    fsx::link_or_copy(&ctx.paths.version_json(mc), &vdir.join(format!("{mc}.json")))?;
    p.stage(t!("Preparando {} {} (puede tardar un minuto)", "Setting up {} {} (may take a minute)", kind.label(), lv));
    let flag = if kind == LoaderKind::NeoForge { "--install-client" } else { "--installClient" };
    let java = if cfg!(windows) { java.with_file_name("java.exe") } else { java };
    let run = async |jar: &Path| {
        let mut c = tokio::process::Command::new(&java);
        c.arg("-Djava.awt.headless=true")
            .arg("-jar")
            .arg(jar)
            .arg(flag)
            .arg(work)
            .current_dir(work)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null());
        #[cfg(windows)]
        c.creation_flags(0x0800_0000);
        let out = p.guard(async { c.output().await.at("java") }).await?;
        Ok::<_, Error>((out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
    };
    let (mut ok, mut log) = run(&jar).await?;
    if !ok && log.contains("invalid outputs") {
        tracing::warn!("{}: la zlib del sistema comprime distinto; se repite sin comparar jars recomprimidos", kind.label());
        let (from, to) = (jar.clone(), work.join("installer-patched.jar"));
        let patched = to.clone();
        crate::blocking(move || drop_output_hashes(&from, &to)).await?;
        (ok, log) = run(&patched).await?;
    }
    if !ok {
        tracing::error!("instalador de {}: {log}", kind.label());
        let tail = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
        return Err(Error::user(
            t!("El instalador de {} falló.", "The {} installer failed.", kind.label()),
            t!("Prueba otra versión del loader. Última línea: {}", "Try another loader version. Last line: {}", tail),
        ));
    }
    let made = std::fs::read_dir(work.join("versions"))
        .at(work)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n != mc && work.join("versions").join(n).join(format!("{n}.json")).exists())
        .ok_or_else(|| Error::Invalid(t!("El instalador no creó ninguna versión.", "The installer didn't create any version.")))?;
    let json: serde_json::Value = fsx::read_json(&work.join("versions").join(&made).join(format!("{made}.json")))?;
    let (from, to) = (work.join("libraries"), ctx.paths.libraries());
    crate::blocking(move || {
        for f in fsx::walk(&from) {
            let dst = to.join(f.strip_prefix(&from).unwrap_or(&f));
            if !dst.exists() || dst.metadata().ok().map(|m| m.len()) != f.metadata().ok().map(|m| m.len()) {
                fsx::link_or_copy(&f, &dst)?;
            }
        }
        Ok(())
    })
    .await?;
    save_json(ctx, &made, mc, json)?;
    Ok(made)
}

/// Los procesadores comparan el hash de jars que acaban de comprimir ellos mismos. Con zlib-ng
/// (Fedora, CachyOS…) el contenido es idéntico pero los bytes no, y el instalador aborta.
/// Se copia el instalador, ya verificado, sin esas comparaciones.
fn drop_output_hashes(from: &Path, to: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(from).at(from)?)?;
    let mut w = zip::ZipWriter::new(std::fs::File::create(to).at(to)?);
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        let name = f.name()?.into_owned();
        if name == "install_profile.json" {
            drop(f);
            let mut v: serde_json::Value = serde_json::from_reader(z.by_index(i)?)?;
            for p in v["processors"].as_array_mut().into_iter().flatten().filter_map(|p| p.as_object_mut()) {
                p.remove("outputs");
            }
            w.start_file(name, zip::write::SimpleFileOptions::default())?;
            std::io::Write::write_all(&mut w, &serde_json::to_vec(&v)?).at(to)?;
        } else if !(name.starts_with("META-INF/") && [".SF", ".RSA", ".DSA"].iter().any(|e| name.ends_with(e))) {
            w.raw_copy_file(f)?;
        }
    }
    w.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neoforge_versions() {
        for (v, mc) in [
            ("21.1.268", Some("1.21.1")),
            ("21.0.10-beta", Some("1.21")),
            ("20.4.80", Some("1.20.4")),
            ("26.4.1.5-beta", Some("26.4.1")),
            ("26.4.0.34-beta", Some("26.4")),
            ("0.25w14craftmine.3-beta", None),
        ] {
            assert_eq!(neoforge_mc(v).as_deref(), mc, "{v}");
        }
    }
    #[test]
    fn default_skips_betas() {
        let v = |s: &str| LoaderVersion { version: s.into(), stable: !is_pre(s) };
        assert_eq!(default_version(&[v("0.31.0-beta.9"), v("0.30.0")]).unwrap().version, "0.30.0");
        assert_eq!(default_version(&[v("26.4.1.5-beta")]).unwrap().version, "26.4.1.5-beta");
    }
}
