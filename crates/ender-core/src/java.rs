//! Runtimes de Java: los de Mojang, Adoptium como alternativa y los del sistema.
use crate::error::IoCtx;
use crate::meta::JavaVersion;
use crate::net::Download;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ALL: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

#[derive(Deserialize)]
struct Runtime {
    manifest: Src,
}
#[derive(Deserialize, Clone)]
struct Src {
    url: String,
    sha1: Option<String>,
    size: Option<u64>,
}
#[derive(Deserialize)]
struct Files {
    files: BTreeMap<String, Entry>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Entry {
    Directory,
    File {
        downloads: Raw,
        #[serde(default)]
        executable: bool,
    },
    Link {
        target: String,
    },
}
#[derive(Deserialize)]
struct Raw {
    raw: Src,
}

fn exe() -> &'static str {
    if cfg!(windows) { "bin/javaw.exe" } else { "bin/java" }
}
pub fn component_for(major: u32) -> &'static str {
    match major {
        ..=8 => "jre-legacy",
        9..=16 => "java-runtime-alpha",
        17 => "java-runtime-gamma",
        18..=21 => "java-runtime-delta",
        _ => "java-runtime-epsilon",
    }
}

pub async fn ensure(ctx: &Ctx, want: &JavaVersion, p: &Progress, deep: bool) -> Result<PathBuf> {
    let dir = ctx.paths.java().join(fsx::safe_name(&want.component));
    let bin = dir.join(exe());
    if !deep && dir.join(".ok").exists() && bin.exists() {
        return Ok(bin);
    }
    p.stage(t!("Descargando Java {}", "Downloading Java {}", want.major_version));
    let os = if cfg!(windows) { "windows-x64" } else { "linux" };
    let all: BTreeMap<String, BTreeMap<String, Vec<Runtime>>> = ctx.http.json(ALL, Duration::from_secs(3600)).await?;
    match all.get(os).and_then(|m| m.get(&want.component)).and_then(|v| v.first()) {
        Some(r) => mojang(ctx, &dir, &r.manifest, p, deep).await?,
        None => adoptium(ctx, &dir, want.major_version, p).await?,
    }
    fsx::write_atomic(&dir.join(".ok"), b"")?;
    if bin.exists() {
        Ok(bin)
    } else {
        Err(Error::user(
            t!("Java {} quedó incompleto.", "Java {} is incomplete.", want.major_version),
            t!("Pulsa Reparar en la pestaña Versión.", "Press Repair in the Version tab."),
        ))
    }
}

async fn mojang(ctx: &Ctx, dir: &Path, m: &Src, p: &Progress, deep: bool) -> Result<()> {
    let files: Files = serde_json::from_slice(&ctx.http.cached(&m.url, Duration::from_secs(86400)).await?)?;
    let mut list = vec![];
    let mut links = vec![];
    for (rel, e) in files.files {
        let to = fsx::safe_join(dir, &rel);
        match e {
            Entry::Directory => fsx::mkdirs(&dir.join(rel))?,
            Entry::File { downloads: Raw { raw }, executable } => {
                let mut d = Download::new(raw.url, to?).sha1(raw.sha1).size(raw.size);
                d.executable = executable;
                list.push(d);
            }
            Entry::Link { target } => links.push((dir.join(&rel), target)),
        }
    }
    ctx.http.fetch_all(list, ctx.settings().downloads.parallel as usize, p, deep).await?;
    for (at, target) in links {
        // El destino tiene que quedarse dentro del runtime.
        let depth = at.strip_prefix(dir).map_or(0, |r| r.components().count() as i32 - 1);
        let mut lvl = depth;
        let ok = !target.starts_with('/')
            && target.split('/').all(|c| {
                lvl += if c == ".." { -1 } else { 1 };
                lvl >= 0
            });
        if ok {
            #[cfg(unix)]
            {
                fsx::mkparent(&at)?;
                let _ = std::fs::remove_file(&at);
                std::os::unix::fs::symlink(&target, &at).at(&at)?;
            }
        }
    }
    Ok(())
}

async fn adoptium(ctx: &Ctx, dir: &Path, major: u32, p: &Progress) -> Result<()> {
    let os = if cfg!(windows) { "windows" } else { "linux" };
    let v: serde_json::Value = ctx
        .http
        .json(
            &format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type=jre&os={os}"),
            Duration::from_secs(3600),
        )
        .await?;
    let pkg = &v[0]["binary"]["package"];
    let (Some(url), Some(sum)) = (pkg["link"].as_str(), pkg["checksum"].as_str()) else {
        return Err(Error::user(
            t!("No hay Java {} para descargar.", "There is no Java {} to download.", major),
            t!("Instálalo y elígelo en Ajustes, Java.", "Install it and pick it in Settings, Java."),
        ));
    };
    let file = ctx.paths.cache.join(crate::net::file_name_of(url));
    let mut d = Download::new(url, &file).size(pkg["size"].as_u64());
    d.hash = Some((fsx::Algo::Sha256, sum.into()));
    ctx.http.fetch_all(vec![d], 1, p, true).await?;
    p.stage(t!("Extrayendo Java {}", "Unpacking Java {}", major));
    let dir = dir.to_path_buf();
    crate::blocking(move || {
        let strip = |n: &str| n.split_once('/').map(|x| x.1.to_string()).filter(|s| !s.is_empty());
        if file.extension().is_some_and(|e| e == "zip") {
            fsx::unzip(&file, &dir, strip)?;
        } else {
            // Formato .tar.gz: el tar del sistema quita la carpeta raíz y respeta permisos.
            fsx::mkdirs(&dir)?;
            let st = std::process::Command::new("tar")
                .arg("-xzf")
                .arg(&file)
                .arg("--strip-components=1")
                .arg("-C")
                .arg(&dir)
                .status()
                .at("tar")?;
            if !st.success() {
                return Err(Error::Invalid(t!("No se pudo extraer Java.", "Couldn't unpack Java.")));
            }
        }
        std::fs::remove_file(&file).at(&file)
    })
    .await
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub version: String,
    pub major: u32,
    pub vendor: String,
}
/// Pregunta al propio ejecutable qué versión es.
pub fn probe(path: &Path) -> Option<Found> {
    // javaw no escribe en consola: se interroga a su java hermano.
    let ask = if path.file_name()?.eq_ignore_ascii_case("javaw.exe") { path.with_file_name("java.exe") } else { path.into() };
    let o = crate::launch::quiet(std::process::Command::new(ask).args(["-XshowSettings:properties", "-version"])).output().ok()?;
    let text = String::from_utf8_lossy(&o.stderr).into_owned();
    let get = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k)?.trim().strip_prefix('=').map(|v| v.trim().to_string()));
    let version = get("java.version")?;
    Some(Found { path: path.into(), major: major_of(&version)?, version, vendor: get("java.vendor").unwrap_or_default() })
}
pub fn major_of(v: &str) -> Option<u32> {
    let mut p = v.split(|c: char| !c.is_ascii_digit());
    let a: u32 = p.next()?.parse().ok()?;
    if a == 1 { p.next()?.parse().ok() } else { Some(a) }
}
pub fn detect(ctx: &Ctx) -> Vec<Found> {
    let mut dirs: Vec<PathBuf> = vec![];
    let mut subdirs = |d: PathBuf| dirs.extend(std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()));
    subdirs(ctx.paths.java());
    if cfg!(windows) {
        for v in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(b) = std::env::var_os(v) {
                for n in ["Java", "Eclipse Adoptium", "Zulu", "Microsoft"] {
                    subdirs(Path::new(&b).join(n));
                }
            }
        }
    } else {
        subdirs("/usr/lib/jvm".into());
    }
    dirs.extend(std::env::var_os("JAVA_HOME").map(PathBuf::from));
    let mut seen = std::collections::HashSet::new();
    dirs.into_iter()
        .map(|d| d.join(exe()))
        .filter(|b| b.exists() && seen.insert(b.canonicalize().unwrap_or_else(|_| b.clone())))
        .filter_map(|b| probe(&b))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn majors() {
        for (v, m) in [("1.8.0_412", 8), ("21.0.13.1", 21), ("17", 17), ("25-ea", 25)] {
            assert_eq!(super::major_of(v), Some(m));
        }
    }
}
