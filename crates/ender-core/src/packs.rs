//! Modpacks: `.mrpack`, instancias de Prism/MultiMC y carpetas `.minecraft`.
use crate::content::{self, Content, Item, Kind, modrinth};
use crate::error::IoCtx;
use crate::instance::{self, Instance, Loader, LoaderKind, Pack};
use crate::net::Download;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format_version: u32,
    pub game: String,
    pub version_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub files: Vec<PackFile>,
    pub dependencies: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackFile {
    pub path: String,
    pub hashes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    pub downloads: Vec<String>,
    #[serde(default)]
    pub file_size: u64,
}
impl Index {
    fn loader(&self) -> Loader {
        for (k, kind) in [
            ("fabric-loader", LoaderKind::Fabric),
            ("quilt-loader", LoaderKind::Quilt),
            ("neoforge", LoaderKind::NeoForge),
            ("forge", LoaderKind::Forge),
        ] {
            if let Some(v) = self.dependencies.get(k) {
                return Loader { kind, version: v.clone() };
            }
        }
        Loader::default()
    }
    fn client_files(&self) -> impl Iterator<Item = &PackFile> {
        self.files.iter().filter(|f| f.env.as_ref().and_then(|e| e.get("client")).is_none_or(|c| c != "unsupported"))
    }
}
pub fn read_index(p: &Path) -> Result<Index> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).at(p)?)?;
    let mut b = vec![];
    z.by_name("modrinth.index.json")
        .map_err(|_| {
            Error::user(
                t!("Ese fichero no es un modpack de Modrinth.", "That file isn't a Modrinth modpack."),
                t!("Elige un .mrpack.", "Pick a .mrpack file."),
            )
        })?
        .take(32 << 20)
        .read_to_end(&mut b)
        .at(p)?;
    let i: Index = serde_json::from_slice(&b).map_err(|e| Error::parse("modrinth.index.json", e))?;
    if i.format_version != 1 || i.game != "minecraft" || !i.dependencies.contains_key("minecraft") {
        return Err(Error::user(
            t!("Formato de modpack no admitido.", "Unsupported modpack format."),
            t!("Actualiza el launcher.", "Update the launcher."),
        ));
    }
    Ok(i)
}
fn override_name(n: &str) -> Option<String> {
    n.strip_prefix("overrides/").or_else(|| n.strip_prefix("client-overrides/")).filter(|r| !r.is_empty()).map(String::from)
}

/// Qué puso el modpack y con qué hash: así una actualización distingue lo tuyo de lo suyo.
type Manifest = BTreeMap<String, String>;
fn manifest_path(ctx: &Ctx, i: &Instance) -> PathBuf {
    i.dir(ctx).join("pack-files.json")
}

async fn fill(ctx: &Ctx, i: &Instance, file: &Path, idx: &Index, keep: &(dyn Fn(&str) -> bool + Sync), p: &Progress) -> Result<()> {
    let root = i.game_dir(ctx);
    // Todas las rutas se comprueban antes de bajar nada.
    let mut list = vec![];
    let mut man = Manifest::new();
    for f in idx.client_files() {
        let to = fsx::safe_join(&root, &f.path)?;
        let url = f.downloads.iter().find(|u| u.starts_with("https://")).ok_or_else(|| {
            Error::user(
                t!("{} no se puede descargar por HTTPS.", "{} can't be downloaded over HTTPS.", f.path),
                t!("El modpack está mal hecho. Avisa a su autor.", "The modpack is broken. Tell its author."),
            )
        })?;
        man.insert(f.path.clone(), f.hashes.get("sha1").cloned().unwrap_or_default());
        if keep(&f.path) {
            continue;
        }
        let mut d = Download::new(url, to).size(Some(f.file_size)).sha1(f.hashes.get("sha1").cloned());
        if let Some(h) = f.hashes.get("sha512") {
            d = d.sha512(h);
        }
        list.push(d);
    }
    p.stage(t!("Descargando {}", "Downloading {}", idx.name));
    ctx.http.fetch_all(list, ctx.settings().downloads.parallel as usize, p, true).await?;
    p.stage(t!("Aplicando la configuración", "Applying the configuration"));
    let files = fsx::unzip(file, &root, |n| override_name(n).filter(|r| !keep(r)))?;
    for f in files {
        let rel = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        man.insert(rel, fsx::hash_file(&f, fsx::Algo::Sha1)?);
    }
    fsx::write_json(&manifest_path(ctx, i), &man)
}

pub async fn import_mrpack(ctx: &Ctx, file: &Path, pack: Option<Pack>, p: &Progress) -> Result<Instance> {
    p.stage(t!("Leyendo el modpack", "Reading the modpack"));
    let idx = read_index(file)?;
    let pack = pack.unwrap_or(Pack { source: "file".into(), version_name: idx.version_id.clone(), ..Default::default() });
    let name: String = idx.name.chars().take(60).collect();
    let i = instance::create(
        ctx,
        Instance {
            name,
            minecraft: idx.dependencies["minecraft"].clone(),
            loader: idx.loader(),
            pack: Some(pack),
            look: instance::InstanceLook { icon: "chest".into(), ..Default::default() },
            ..Default::default()
        },
    )?;
    if let Err(e) = fill(ctx, &i, file, &idx, &|_| false, p).await {
        let _ = std::fs::remove_dir_all(i.dir(ctx));
        return Err(e);
    }
    let _ = content::identify(ctx, &i).await;
    Ok(i)
}
pub async fn install_modrinth(ctx: &Ctx, v: &modrinth::Version, icon: &str, p: &Progress) -> Result<Instance> {
    p.stage(t!("Descargando el modpack", "Downloading the modpack"));
    let f = content::store(ctx, v, p).await?;
    let i = import_mrpack(ctx, &f, Some(pack_of(v)), p).await?;
    if !icon.is_empty()
        && let Ok(png) = crate::shots::icon(ctx, icon, 96).await
    {
        let _ = instance::set_icon(ctx, &i.id, &png);
    }
    instance::load(ctx, &i.id)
}
fn pack_of(v: &modrinth::Version) -> Pack {
    Pack { source: "modrinth".into(), project: v.project_id.clone(), version: v.id.clone(), version_name: v.version_number.clone() }
}

/// Cambios que traería una versión nueva del modpack.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Los cambiaste tú: se quedan como están.
    pub kept: Vec<String>,
    pub minecraft: String,
    pub loader: String,
}
fn diff(ctx: &Ctx, i: &Instance, idx: &Index) -> PackDiff {
    let old: Manifest = fsx::read_json(&manifest_path(ctx, i)).unwrap_or_default();
    let root = i.game_dir(ctx);
    let new: Vec<_> = idx.client_files().map(|f| f.path.clone()).collect();
    let short = |p: &String| p.rsplit('/').next().unwrap_or(p).to_string();
    let kept = old
        .iter()
        .filter(|(p, h)| !p.starts_with("mods/") && !h.is_empty() && fsx::hash_file(&root.join(p), fsx::Algo::Sha1).is_ok_and(|x| x != **h))
        .map(|x| x.0.clone())
        .collect();
    let l = idx.loader();
    PackDiff {
        added: new.iter().filter(|p| !old.contains_key(*p)).map(short).collect(),
        removed: old.keys().filter(|p| p.starts_with("mods/") && !new.contains(p)).map(short).collect(),
        kept,
        minecraft: idx.dependencies["minecraft"].clone(),
        loader: format!("{} {}", l.kind.label(), l.version),
    }
}
pub async fn preview_update(ctx: &Ctx, i: &Instance, v: &modrinth::Version, p: &Progress) -> Result<PackDiff> {
    let f = content::store(ctx, v, p).await?;
    Ok(diff(ctx, i, &read_index(&f)?))
}
pub async fn update(ctx: &Ctx, i: &Instance, v: &modrinth::Version, p: &Progress) -> Result<()> {
    let f = content::store(ctx, v, p).await?;
    let idx = read_index(&f)?;
    let d = diff(ctx, i, &idx);
    let old: Manifest = fsx::read_json(&manifest_path(ctx, i)).unwrap_or_default();
    let point = content::snapshot(ctx, i)?;
    let root = i.game_dir(ctx);
    let r = async {
        let new: Vec<_> = idx.client_files().map(|f| f.path.clone()).collect();
        for path in old.keys().filter(|p| p.starts_with("mods/") && !new.contains(p)) {
            for f in [root.join(path), root.join(format!("{path}.disabled"))] {
                let _ = std::fs::remove_file(f);
            }
        }
        // Mundos y opciones del usuario nunca se pisan.
        let keep = |p: &str| {
            d.kept.iter().any(|k| k == p)
                || p.starts_with("saves/")
                || (root.join(p).exists() && (p == "options.txt" || p == "servers.dat"))
                || root.join(format!("{p}.disabled")).exists()
        };
        fill(ctx, i, &f, &idx, &keep, p).await?;
        let mut n = instance::load(ctx, &i.id)?;
        n.minecraft = d.minecraft.clone();
        n.loader = idx.loader();
        n.pack = Some(pack_of(v));
        n.save(ctx)
    }
    .await;
    if let Err(e) = r {
        content::restore(ctx, i, &point)?;
        return Err(e);
    }
    let _ = content::identify(ctx, i).await;
    Ok(())
}

pub async fn export_mrpack(ctx: &Ctx, i: &Instance, version: &str, worlds: bool, to: &Path, p: &Progress) -> Result<()> {
    p.stage(t!("Exportando {}", "Exporting {}", i.name));
    let _ = content::identify(ctx, i).await;
    let c = Content::load(ctx, i);
    let root = i.game_dir(ctx);
    let mut files = vec![];
    let mut linked = vec![];
    for it in c.items.iter().filter(|x| !x.version_id.is_empty() && x.kind != Kind::DataPack) {
        let path = format!("{}/{}", it.kind.dir(), it.file);
        if !root.join(&path).exists() {
            continue; // los desactivados no se exportan
        }
        let v = modrinth::version(ctx, &it.version_id).await?;
        if let Some(f) = v.files.iter().find(|f| f.hashes.sha1 == it.sha1) {
            files.push(PackFile {
                path: path.clone(),
                hashes: BTreeMap::from([("sha1".into(), f.hashes.sha1.clone()), ("sha512".into(), f.hashes.sha512.clone())]),
                env: None,
                downloads: vec![f.url.clone()],
                file_size: f.size,
            });
            linked.push(path);
        }
    }
    let mut deps = BTreeMap::from([("minecraft".to_string(), i.minecraft.clone())]);
    if i.loader.kind != LoaderKind::Vanilla {
        let k = match i.loader.kind {
            LoaderKind::Fabric => "fabric-loader",
            LoaderKind::Quilt => "quilt-loader",
            k => k.id(),
        };
        deps.insert(k.into(), i.loader.version.clone());
    }
    let idx = Index {
        format_version: 1,
        game: "minecraft".into(),
        version_id: version.into(),
        name: i.name.clone(),
        summary: None,
        files,
        dependencies: deps,
    };
    let (to, root) = (to.to_path_buf(), root);
    crate::blocking(move || {
        let tmp = to.with_extension("mrpack.part");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp).at(&tmp)?);
        z.start_file("modrinth.index.json", zip::write::SimpleFileOptions::default())?;
        z.write_all(&serde_json::to_vec_pretty(&idx)?).at(&tmp)?;
        fsx::zip_dir(&root, "overrides/", &mut z, &|rel| {
            let s = rel.to_string_lossy().replace('\\', "/");
            let top = s.split('/').next().unwrap_or("");
            let ok = matches!(
                top,
                "mods"
                    | "config"
                    | "resourcepacks"
                    | "shaderpacks"
                    | "options.txt"
                    | "servers.dat"
                    | "kubejs"
                    | "defaultconfigs"
                    | "scripts"
            ) || (worlds && top == "saves");
            !ok || s.ends_with(".disabled") || linked.contains(&s)
        })?;
        z.finish()?.sync_all().at(&tmp)?;
        std::fs::rename(&tmp, &to).at(&to)
    })
    .await
}

// ---- Prism, MultiMC y .minecraft ----

#[derive(Clone, Debug, PartialEq)]
pub struct Foreign {
    /// prism | minecraft
    pub kind: String,
    pub name: String,
    pub path: PathBuf,
    pub minecraft: String,
    pub loader: Loader,
}
fn prism(dir: &Path) -> Option<Foreign> {
    let v: serde_json::Value = fsx::read_json(&dir.join("mmc-pack.json")).ok()?;
    let cfg = fsx::read_text(&dir.join("instance.cfg")).unwrap_or_default();
    let name = cfg
        .lines()
        .find_map(|l| l.strip_prefix("name="))
        .map(|n| n.trim().trim_matches('"').to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned());
    let get = |uid: &str| v["components"].as_array()?.iter().find(|c| c["uid"] == uid)?["version"].as_str().map(String::from);
    let loader = [
        ("net.fabricmc.fabric-loader", LoaderKind::Fabric),
        ("org.quiltmc.quilt-loader", LoaderKind::Quilt),
        ("net.neoforged", LoaderKind::NeoForge),
        ("net.minecraftforge", LoaderKind::Forge),
    ]
    .into_iter()
    .find_map(|(u, kind)| get(u).map(|version| Loader { kind, version }))
    .unwrap_or_default();
    Some(Foreign { kind: "prism".into(), name, path: dir.into(), minecraft: get("net.minecraft")?, loader })
}
/// `fabric-loader-0.20.1-1.21.1`, `neoforge-21.1.268`, `1.20.1-forge-47.4.0`…
pub fn parse_version_id(id: &str) -> Option<(String, Loader)> {
    let mk = |mc: &str, kind, v: &str| Some((mc.to_string(), Loader { kind, version: v.into() }));
    for (pre, kind) in [("fabric-loader-", LoaderKind::Fabric), ("quilt-loader-", LoaderKind::Quilt)] {
        if let Some(r) = id.strip_prefix(pre) {
            // El loader puede llevar guiones (0.31.0-beta.9): la versión de MC empieza tras el último que encaje.
            let cut =
                r.match_indices('-').map(|m| m.0).find(|n| !["beta", "alpha", "rc", "pre"].iter().any(|p| r[n + 1..].starts_with(p)))?;
            return mk(&r[cut + 1..], kind, &r[..cut]);
        }
    }
    if let Some(v) = id.strip_prefix("neoforge-") {
        return mk(&crate::loaders::neoforge_mc(v)?, LoaderKind::NeoForge, v);
    }
    if let Some((mc, v)) = id.split_once("-forge-").or_else(|| id.split_once("-forge")) {
        return mk(mc, LoaderKind::Forge, v.strip_prefix(&format!("{mc}-")).unwrap_or(v));
    }
    id.starts_with(|c: char| c.is_ascii_digit()).then(|| (id.to_string(), Loader::default()))
}
fn dot_minecraft(dir: &Path) -> Option<Foreign> {
    let v: serde_json::Value = fsx::read_json(&dir.join("launcher_profiles.json")).ok()?;
    let mut ps: Vec<_> = v["profiles"].as_object()?.values().collect();
    ps.sort_by_key(|p| std::cmp::Reverse(p["lastUsed"].as_str().unwrap_or("").to_string()));
    let latest = || {
        // "latest-release": la versión de Mojang más nueva que haya en disco.
        let mut v: Vec<_> = std::fs::read_dir(dir.join("versions"))
            .ok()?
            .flatten()
            .filter_map(|e| {
                parse_version_id(&e.file_name().to_string_lossy()).map(|x| (e.metadata().ok().and_then(|m| m.modified().ok()), x))
            })
            .filter(|x| x.1.1.kind == LoaderKind::Vanilla)
            .collect();
        v.sort_by_key(|x| x.0);
        v.pop().map(|x| x.1)
    };
    let (minecraft, loader) = ps.iter().find_map(|p| parse_version_id(p["lastVersionId"].as_str()?)).or_else(latest)?;
    Some(Foreign { kind: "minecraft".into(), name: "Minecraft".into(), path: dir.into(), minecraft, loader })
}
/// Instancias de otros launchers en sus carpetas habituales. Solo lee.
pub fn detect() -> Vec<Foreign> {
    let Some(b) = directories::BaseDirs::new() else { return vec![] };
    let (home, data) = (b.home_dir(), b.data_dir());
    let mut out = vec![];
    let dot = if cfg!(windows) { data.join(".minecraft") } else { home.join(".minecraft") };
    out.extend(dot_minecraft(&dot));
    for d in [data.join("PrismLauncher"), data.join("multimc"), home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher")] {
        let mut v: Vec<_> =
            std::fs::read_dir(d.join("instances")).into_iter().flatten().flatten().filter_map(|e| prism(&e.path())).collect();
        v.sort_by_key(|f| f.name.to_lowercase());
        out.extend(v);
    }
    out
}
pub fn read_foreign(dir: &Path) -> Result<Foreign> {
    prism(dir).or_else(|| dot_minecraft(dir)).ok_or_else(|| {
        Error::user(
            t!("Esa carpeta no es una instancia conocida.", "That folder isn't a known instance."),
            t!("Elige una de Prism o MultiMC, o una carpeta .minecraft.", "Pick one from Prism or MultiMC, or a .minecraft folder."),
        )
    })
}
/// Copia, nunca mueve ni enlaza. `all` = también mods y configuración.
pub async fn import_foreign(ctx: &Ctx, f: &Foreign, all: bool, p: &Progress) -> Result<Instance> {
    p.stage(t!("Copiando {}", "Copying {}", f.name));
    let src = if f.kind == "prism" {
        ["minecraft", ".minecraft"].iter().map(|d| f.path.join(d)).find(|d| d.is_dir()).unwrap_or(f.path.join(".minecraft"))
    } else {
        f.path.clone()
    };
    let mut dirs = vec!["saves", "resourcepacks", "shaderpacks", "screenshots", "options.txt", "servers.dat"];
    if all {
        dirs.extend(["mods", "config", "defaultconfigs", "kubejs", "scripts"]);
    }
    let (s2, d2) = (src.clone(), dirs.clone());
    let need = crate::blocking(move || {
        Ok(d2
            .iter()
            .map(|d| s2.join(d))
            .map(|d| if d.is_dir() { fsx::dir_size(&d) } else { d.metadata().map_or(0, |m| m.len()) })
            .sum::<u64>())
    })
    .await?;
    if let Some(free) = fsx::free_space(&ctx.paths.data)
        && free < need + (256 << 20)
    {
        return Err(Error::NoSpace { need: need + (256 << 20), free });
    }
    p.set_total(need);
    let i = instance::create(
        ctx,
        Instance { name: f.name.clone(), minecraft: f.minecraft.clone(), loader: f.loader.clone(), ..Default::default() },
    )?;
    let (to, pr, dir) = (i.game_dir(ctx), p.clone(), i.dir(ctx));
    let r = crate::blocking(move || {
        for d in dirs {
            let from = src.join(d);
            let files = if from.is_dir() {
                fsx::walk(&from)
            } else if from.is_file() {
                vec![from]
            } else {
                vec![]
            };
            for x in files {
                pr.check()?;
                let t = to.join(x.strip_prefix(&src).unwrap_or(&x));
                fsx::mkparent(&t)?;
                pr.add(std::fs::copy(&x, &t).at(&x)?);
            }
        }
        Ok(())
    })
    .await;
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(dir);
        return Err(e);
    }
    let _ = content::identify(ctx, &i).await;
    Ok(i)
}
pub fn item_for(kind: Kind, file: &str) -> Item {
    Item { kind, file: file.into(), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pack(files: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
        let idx = format!(
            r#"{{"formatVersion":1,"game":"minecraft","versionId":"1","name":"P","files":[{files}],"dependencies":{{"minecraft":"1.21.1","fabric-loader":"0.20.1"}}}}"#
        );
        let mut v: Vec<(&str, &[u8])> = vec![("modrinth.index.json", idx.as_bytes())];
        v.extend(extra);
        crate::compat::jar::tests::jar(&v)
    }
    async fn import(b: Vec<u8>) -> (tempfile::TempDir, Ctx, Result<Instance>) {
        let (d, c) = instance::tests::ctx();
        let f = d.path().join("p.mrpack");
        std::fs::write(&f, b).unwrap();
        let r = import_mrpack(&c, &f, None, &Progress::default()).await;
        (d, c, r)
    }
    #[tokio::test]
    async fn malicious_paths_leave_nothing() {
        for b in [
            pack("", &[("overrides/../../../malo.txt", b"x")]),
            pack("", &[("overrides/bien.txt", b"x"), ("overrides//etc/malo", b"x")]),
            pack(r#"{"path":"../../malo.jar","hashes":{},"downloads":["https://x/y"],"fileSize":1}"#, &[]),
            pack(r#"{"path":"C:/malo.jar","hashes":{},"downloads":["https://x/y"],"fileSize":1}"#, &[]),
            pack(r#"{"path":"mods/a.jar","hashes":{},"downloads":["http://x/y"],"fileSize":1}"#, &[]),
        ] {
            let (d, c, r) = import(b).await;
            assert!(r.is_err());
            assert!(instance::list(&c).is_empty());
            assert!(!fsx::walk(d.path()).iter().any(|p| p.to_string_lossy().contains("malo")));
        }
    }
    #[tokio::test]
    async fn good_pack_with_overrides_and_server_files() {
        let f = r#"{"path":"mods/s.jar","hashes":{},"env":{"client":"unsupported","server":"required"},"downloads":["https://x.invalid/y"],"fileSize":1}"#;
        let (_d, c, r) = import(pack(f, &[("overrides/config/a.toml", b"1"), ("client-overrides/config/a.toml", b"2")])).await;
        let i = r.unwrap();
        assert_eq!(std::fs::read(i.game_dir(&c).join("config/a.toml")).unwrap(), b"2");
        assert_eq!((i.minecraft.as_str(), i.loader.kind), ("1.21.1", LoaderKind::Fabric));
    }
    #[test]
    fn version_ids() {
        for (id, mc, k, v) in [
            ("fabric-loader-0.20.1-1.21.1", "1.21.1", LoaderKind::Fabric, "0.20.1"),
            ("quilt-loader-0.31.0-beta.9-26.4.1", "26.4.1", LoaderKind::Quilt, "0.31.0-beta.9"),
            ("neoforge-21.1.268", "1.21.1", LoaderKind::NeoForge, "21.1.268"),
            ("1.20.1-forge-47.4.0", "1.20.1", LoaderKind::Forge, "47.4.0"),
            ("26.4.1", "26.4.1", LoaderKind::Vanilla, ""),
        ] {
            let (a, l) = parse_version_id(id).unwrap();
            assert_eq!((a.as_str(), l.kind, l.version.as_str()), (mc, k, v), "{id}");
        }
        assert!(parse_version_id("latest-release").is_none());
    }
}
