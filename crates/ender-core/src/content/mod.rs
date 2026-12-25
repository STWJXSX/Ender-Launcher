//! Qué hay instalado en cada instancia y de dónde salió.
pub mod modrinth;

use crate::compat::jar::{self, Indexed};
use crate::compat::{Entry, Env};
use crate::error::IoCtx;
use crate::instance::{Instance, LoaderKind};
use crate::net::Download;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use modrinth::Version;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Mod,
    ResourcePack,
    Shader,
    DataPack,
}
impl Kind {
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Mod => "mods",
            Kind::ResourcePack => "resourcepacks",
            Kind::Shader => "shaderpacks",
            Kind::DataPack => "datapacks",
        }
    }
    pub fn modrinth(self) -> &'static str {
        ["mod", "resourcepack", "shader", "datapack"][self as usize]
    }
    pub fn parse(s: &str) -> Self {
        [Kind::Mod, Kind::ResourcePack, Kind::Shader, Kind::DataPack].into_iter().find(|k| k.modrinth() == s).unwrap_or_default()
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub kind: Kind,
    /// Nombre sin `.disabled`.
    pub file: String,
    pub sha1: String,
    pub project: String,
    pub version_id: String,
    pub version: String,
    pub title: String,
    pub icon_url: String,
    pub locked: bool,
    /// Llegó como dependencia de otro.
    pub auto: bool,
    /// Módulo del launcher que lo trajo.
    pub module: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Content {
    pub schema: u32,
    pub items: Vec<Item>,
}
impl Content {
    fn path(ctx: &Ctx, i: &Instance) -> PathBuf {
        i.dir(ctx).join("content.json")
    }
    pub fn load(ctx: &Ctx, i: &Instance) -> Self {
        fsx::read_json(&Self::path(ctx, i)).unwrap_or(Content { schema: 1, items: vec![] })
    }
    pub fn save(&self, ctx: &Ctx, i: &Instance) -> Result<()> {
        fsx::write_json(&Self::path(ctx, i), self)
    }
    pub fn get(&self, kind: Kind, file: &str) -> Option<&Item> {
        let f = base(file);
        self.items.iter().find(|x| x.kind == kind && x.file == f)
    }
    pub fn put(&mut self, it: Item) {
        self.items.retain(|x| !(x.kind == it.kind && x.file == it.file));
        self.items.push(it);
    }
    pub fn drop(&mut self, kind: Kind, file: &str) {
        let f = base(file).to_string();
        self.items.retain(|x| !(x.kind == kind && x.file == f));
    }
}
pub fn base(f: &str) -> &str {
    f.strip_suffix(".disabled").unwrap_or(f)
}

pub fn env(ctx: &Ctx, i: &Instance) -> Env {
    // Sin Java propio manda el que pide la versión; nunca será insuficiente.
    let custom = i.overrides.java_path.clone().unwrap_or_else(|| ctx.settings().game.java_path);
    let wanted = crate::meta::load_local(ctx, &i.minecraft).ok().map(|v| v.java().major_version);
    let java = if custom.is_empty() { None } else { crate::java::probe(Path::new(&custom)).map(|j| j.major) };
    Env {
        minecraft: i.minecraft.clone(),
        loader: i.loader.kind,
        loader_version: i.loader.version.clone(),
        java: java.or(wanted).unwrap_or(99),
        mixin_extras: mixin_extras(ctx, i),
    }
}
/// Fabric y Quilt llevan MixinExtras dentro del jar del loader: la versión está en su nombre.
fn mixin_extras(ctx: &Ctx, i: &Instance) -> String {
    let (group, name) = match i.loader.kind {
        crate::instance::LoaderKind::Fabric => ("net/fabricmc", "fabric-loader"),
        crate::instance::LoaderKind::Quilt => ("org/quiltmc", "quilt-loader"),
        _ => return String::new(),
    };
    let v = &i.loader.version;
    let jar = ctx.paths.libraries().join(group).join(name).join(v).join(format!("{name}-{v}.jar"));
    let Some(z) = std::fs::File::open(jar).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return String::new() };
    z.file_names()
        .filter_map(|n| n.ok())
        .find_map(|n| n.strip_prefix("META-INF/jars/mixinextras-fabric-")?.strip_suffix(".jar").map(String::from))
        .unwrap_or_default()
}
pub fn scan_mods(ctx: &Ctx, i: &Instance) -> Vec<(String, Indexed)> {
    jar::scan(&i.mods_dir(ctx), &ctx.paths.cache.join("mods-index").join(format!("{}.json", i.id)))
}
pub fn entries(scan: &[(String, Indexed)]) -> Vec<Entry> {
    scan.iter().map(|(f, x)| Entry { file: f.clone(), enabled: !f.ends_with(".disabled"), info: x.info.clone() }).collect()
}

/// Fila para la interfaz.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub item: Item,
    pub file: String,
    pub enabled: bool,
    pub size: u64,
}
pub fn rows(ctx: &Ctx, i: &Instance, kind: Kind, dir: &Path) -> Vec<Row> {
    let c = Content::load(ctx, i);
    let mut out = vec![];
    if kind == Kind::Mod {
        for (file, x) in scan_mods(ctx, i) {
            let mut item = c.get(kind, &file).cloned().unwrap_or_default();
            item.kind = kind;
            item.file = base(&file).into();
            item.sha1 = x.sha1;
            if let Some(m) = x.info.mods(i.loader.kind).first().or(x.info.first()) {
                if item.title.is_empty() {
                    item.title = m.name.clone();
                }
                if item.version.is_empty() {
                    item.version = m.version.clone();
                }
            }
            if item.title.is_empty() {
                item.title = item.file.clone();
            }
            out.push(Row { enabled: !file.ends_with(".disabled"), file, size: x.size, item });
        }
    } else {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.path().is_dir();
            if !(is_dir || base(&file).ends_with(".zip") || base(&file).ends_with(".jar")) {
                continue;
            }
            let mut item = c.get(kind, &file).cloned().unwrap_or_default();
            item.kind = kind;
            item.file = base(&file).into();
            if item.title.is_empty() {
                item.title = item.file.trim_end_matches(".zip").into();
            }
            out.push(Row {
                enabled: !file.ends_with(".disabled"),
                size: if is_dir { 0 } else { e.metadata().map_or(0, |m| m.len()) },
                file,
                item,
            });
        }
    }
    out.sort_by_key(|r| r.item.title.to_lowercase());
    out
}

/// Pone nombre, icono y origen a los ficheros que llegaron por otra vía.
pub async fn identify(ctx: &Ctx, i: &Instance) -> Result<bool> {
    let c = Content::load(ctx, i);
    let (cx, ix) = (ctx.clone(), i.clone());
    let files: Vec<(Kind, String, String)> = crate::blocking(move || {
        let mut v: Vec<_> = scan_mods(&cx, &ix).into_iter().map(|(f, x)| (Kind::Mod, base(&f).to_string(), x.sha1)).collect();
        for k in [Kind::ResourcePack, Kind::Shader] {
            for p in
                std::fs::read_dir(ix.game_dir(&cx).join(k.dir())).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file())
            {
                let f = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if c.get(k, &f).is_none() {
                    v.push((k, base(&f).into(), fsx::hash_file(&p, fsx::Algo::Sha1)?));
                }
            }
        }
        v.retain(|(k, f, h)| c.get(*k, f).is_none_or(|x| x.sha1 != *h && !h.is_empty()));
        Ok(v)
    })
    .await?;
    if files.is_empty() {
        return Ok(false);
    }
    let found = modrinth::identify(ctx, &files.iter().map(|f| f.2.clone()).collect::<Vec<_>>()).await?;
    let mut ids: Vec<_> = found.values().map(|v| v.project_id.clone()).collect();
    ids.sort();
    ids.dedup();
    let projects = if ids.is_empty() { vec![] } else { modrinth::projects(ctx, &ids).await? };
    let mut c = Content::load(ctx, i);
    for (kind, file, sha1) in files {
        // Los desconocidos también se apuntan, para no preguntar cada vez.
        let mut it = Item { kind, file, sha1: sha1.clone(), ..Default::default() };
        if let Some(v) = found.get(&sha1) {
            let p = projects.iter().find(|p| p.id == v.project_id);
            (it.project, it.version_id, it.version) = (v.project_id.clone(), v.id.clone(), v.version_number.clone());
            it.title = p.map(|p| p.title.clone()).unwrap_or_default();
            it.icon_url = p.and_then(|p| p.icon_url.clone()).unwrap_or_default();
        }
        c.put(it);
    }
    c.save(ctx, i)?;
    Ok(true)
}

pub fn dir_for(ctx: &Ctx, i: &Instance, kind: Kind, world: &str) -> Result<PathBuf> {
    Ok(if kind == Kind::DataPack {
        fsx::safe_join(&i.game_dir(ctx).join("saves"), world)?.join("datapacks")
    } else {
        i.game_dir(ctx).join(kind.dir())
    })
}
pub fn set_enabled(ctx: &Ctx, i: &Instance, kind: Kind, file: &str, on: bool) -> Result<String> {
    let d = i.game_dir(ctx).join(kind.dir());
    let to = if on { base(file).to_string() } else { format!("{}.disabled", base(file)) };
    if to != file {
        std::fs::rename(d.join(file), d.join(&to)).at(d.join(file))?;
    }
    Ok(to)
}
pub fn remove(ctx: &Ctx, i: &Instance, kind: Kind, dir: &Path, files: &[String]) -> Result<()> {
    let mut c = Content::load(ctx, i);
    for f in files {
        fsx::trash(&fsx::safe_join(dir, f)?)?;
        c.drop(kind, f);
    }
    c.save(ctx, i)
}
/// Dependencias instaladas solas que se quedan sin nadie que las use.
pub fn orphans(ctx: &Ctx, i: &Instance, removing: &[String]) -> Vec<String> {
    let c = Content::load(ctx, i);
    let k = i.loader.kind;
    let mut left: Vec<Entry> = entries(&scan_mods(ctx, i)).into_iter().filter(|e| !removing.contains(&e.file)).collect();
    let mut out = vec![];
    loop {
        let unused = left.iter().position(|e| {
            c.get(Kind::Mod, &e.file).is_some_and(|x| x.auto)
                && !left.iter().any(|o| {
                    o.file != e.file
                        && o.info.all(k).iter().any(|m| {
                            m.deps.iter().any(|d| {
                                matches!(d.kind, jar::DepKind::Required | jar::DepKind::Recommends)
                                    && e.info.provided(k).iter().any(|p| p.0 == d.id)
                            })
                        })
                })
        });
        match unused {
            Some(n) => out.push(left.remove(n).file),
            None => return out,
        }
    }
}

/// Guarda el fichero en el almacén común y devuelve su ruta.
pub async fn store(ctx: &Ctx, v: &Version, p: &Progress) -> Result<PathBuf> {
    let f = v.file()?;
    let h = &f.hashes.sha512;
    if h.len() != 128 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Hash(f.filename.clone()));
    }
    let path = ctx.paths.store().join(&h[..2]).join(h);
    let d = Download::new(&f.url, &path).sha512(h).size(Some(f.size));
    if !d.present() {
        p.set_total(p.get().1 + f.size);
        ctx.http.download(&d, p).await?;
    }
    Ok(path)
}
/// Recursos, shaders y datapacks: sin dependencias que resolver.
#[allow(clippy::too_many_arguments)]
pub async fn install_simple(
    ctx: &Ctx,
    i: &Instance,
    kind: Kind,
    world: &str,
    v: &Version,
    title: &str,
    icon: &str,
    p: &Progress,
) -> Result<()> {
    let src = store(ctx, v, p).await?;
    let f = v.file()?;
    let name = fsx::safe_name(&f.filename);
    let dir = dir_for(ctx, i, kind, world)?;
    let mut c = Content::load(ctx, i);
    let old: Vec<_> =
        c.items.iter().filter(|x| x.kind == kind && x.project == v.project_id && x.file != name).map(|x| x.file.clone()).collect();
    fsx::link_or_copy(&src, &dir.join(&name))?;
    for o in old {
        if kind != Kind::DataPack {
            let _ = std::fs::remove_file(dir.join(&o));
            c.drop(kind, &o);
        }
    }
    c.put(Item {
        kind,
        file: name,
        sha1: f.hashes.sha1.clone(),
        project: v.project_id.clone(),
        version_id: v.id.clone(),
        version: v.version_number.clone(),
        title: title.into(),
        icon_url: icon.into(),
        ..Default::default()
    });
    c.save(ctx, i)
}

/// Copia ficheros sueltos a la instancia y decide qué son mirando dentro.
pub fn import_files(ctx: &Ctx, i: &Instance, files: &[PathBuf]) -> Result<usize> {
    let mut n = 0;
    for f in files {
        let name = fsx::safe_name(&f.file_name().unwrap_or_default().to_string_lossy());
        let kind = if name.ends_with(".jar") {
            Kind::Mod
        } else if name.ends_with(".zip") {
            let z = zip::ZipArchive::new(std::fs::File::open(f).at(f)?)?;
            if z.file_names().any(|n| n.is_ok_and(|n| n.starts_with("shaders/"))) { Kind::Shader } else { Kind::ResourcePack }
        } else {
            continue;
        };
        fsx::mkparent(&i.game_dir(ctx).join(kind.dir()).join(&name))?;
        std::fs::copy(f, i.game_dir(ctx).join(kind.dir()).join(&name)).at(f)?;
        n += 1;
    }
    if n == 0 {
        return Err(Error::user(
            t!("Ahí no hay nada que instalar.", "There's nothing to install there."),
            t!("Arrastra ficheros .jar o .zip.", "Drop .jar or .zip files."),
        ));
    }
    Ok(n)
}

// ---- Puntos de restauración ----

fn restore_dir(ctx: &Ctx, i: &Instance) -> PathBuf {
    i.dir(ctx).join("restore")
}
pub fn snapshot(ctx: &Ctx, i: &Instance) -> Result<PathBuf> {
    let root = restore_dir(ctx, i);
    let d = root.join(format!("{}-{}", fsx::stamp(), std::fs::read_dir(&root).map_or(0, |d| d.count())));
    fsx::mkdirs(&d.join("mods"))?;
    for f in std::fs::read_dir(i.mods_dir(ctx)).into_iter().flatten().flatten().filter(|e| e.path().is_file()) {
        fsx::link_or_copy(&f.path(), &d.join("mods").join(f.file_name()))?;
    }
    for f in ["content.json", "instance.toml"] {
        let src = i.dir(ctx).join(f);
        if src.exists() {
            std::fs::copy(&src, d.join(f)).at(&src)?;
        }
    }
    // Se guardan los cinco últimos.
    let mut all: Vec<_> = std::fs::read_dir(&root).at(&root)?.flatten().map(|e| e.path()).collect();
    all.sort();
    for old in all.iter().rev().skip(5) {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(d)
}
pub fn last_snapshot(ctx: &Ctx, i: &Instance) -> Option<PathBuf> {
    std::fs::read_dir(restore_dir(ctx, i)).ok()?.flatten().map(|e| e.path()).max()
}
pub fn restore(ctx: &Ctx, i: &Instance, from: &Path) -> Result<()> {
    let mods = i.mods_dir(ctx);
    let tmp = i.game_dir(ctx).join("mods.old");
    let _ = std::fs::remove_dir_all(&tmp);
    if mods.exists() {
        std::fs::rename(&mods, &tmp).at(&mods)?;
    }
    fsx::mkdirs(&mods)?;
    let r = (|| {
        for f in std::fs::read_dir(from.join("mods")).at(from)?.flatten() {
            fsx::link_or_copy(&f.path(), &mods.join(f.file_name()))?;
        }
        // Las subcarpetas de mods/ no entran en el punto: se conservan.
        for f in std::fs::read_dir(&tmp).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
            std::fs::rename(f.path(), mods.join(f.file_name())).at(f.path())?;
        }
        let c = from.join("content.json");
        if c.exists() { fsx::write_atomic(&i.dir(ctx).join("content.json"), &fsx::read(&c)?) } else { Ok(()) }
    })();
    match r {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&tmp);
            // La versión y el loader vuelven con sus mods.
            if let Ok(old) = toml::from_str::<Instance>(&fsx::read_text(&from.join("instance.toml")).unwrap_or_default()) {
                let mut now = crate::instance::load(ctx, &i.id)?;
                (now.minecraft, now.loader) = (old.minecraft, old.loader);
                now.save(ctx)?;
            }
            std::fs::remove_dir_all(from).at(from)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&mods);
            let _ = std::fs::rename(&tmp, &mods);
            Err(e)
        }
    }
}

/// Lista de mods como Markdown o texto.
pub fn export_list(ctx: &Ctx, i: &Instance, md: bool) -> String {
    let mut s = if md {
        format!("# {}\n\nMinecraft {} · {}\n\n", i.name, i.minecraft, i.loader_line())
    } else {
        format!("{} ({}, {})\n\n", i.name, i.minecraft, i.loader_line())
    };
    for r in rows(ctx, i, Kind::Mod, &i.mods_dir(ctx)).into_iter().filter(|r| r.enabled) {
        s += &match (md, r.item.project.is_empty()) {
            (true, false) => format!("- [{}](https://modrinth.com/mod/{}) {}\n", r.item.title, r.item.project, r.item.version),
            (true, true) => format!("- {} {}\n", r.item.title, r.item.version),
            _ => format!("{} {}\n", r.item.title, r.item.version),
        };
    }
    s
}

#[derive(Clone, Debug)]
pub struct Update {
    pub kind: Kind,
    pub file: String,
    pub version: Version,
}
/// Actualizaciones disponibles, sin contar los bloqueados.
pub async fn check_updates(ctx: &Ctx, i: &Instance) -> Result<Vec<Update>> {
    let c = Content::load(ctx, i);
    let mut out = vec![];
    for (kind, loaders) in
        [(Kind::Mod, i.loader.kind.accepts().to_vec()), (Kind::ResourcePack, vec!["minecraft"]), (Kind::Shader, vec!["iris", "optifine"])]
    {
        let items: Vec<_> = c
            .items
            .iter()
            .filter(|x| x.kind == kind && !x.locked && !x.project.is_empty() && i.game_dir(ctx).join(kind.dir()).join(&x.file).exists())
            .collect();
        if items.is_empty() || (kind == Kind::Mod && i.loader.kind == LoaderKind::Vanilla) {
            continue;
        }
        let up = modrinth::updates(ctx, &items.iter().map(|x| x.sha1.clone()).collect::<Vec<_>>(), &loaders, &i.minecraft).await?;
        for x in items {
            // No se propone pasar de una versión estable a una beta.
            if let Some(v) = up.get(&x.sha1)
                && v.id != x.version_id
                && v.project_id == x.project
                && (!v.is_pre()
                    || Version { version_type: "release".into(), version_number: x.version.clone(), ..Default::default() }.is_pre())
            {
                out.push(Update { kind, file: x.file.clone(), version: v.clone() });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_restore() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(&c, Instance { name: "a".into(), minecraft: "1.21.1".into(), ..Default::default() }).unwrap();
        let m = i.mods_dir(&c);
        std::fs::write(m.join("a.jar"), "uno").unwrap();
        let s = snapshot(&c, &i).unwrap();
        std::fs::remove_file(m.join("a.jar")).unwrap();
        std::fs::write(m.join("b.jar"), "dos").unwrap();
        restore(&c, &i, &s).unwrap();
        assert!(m.join("a.jar").exists() && !m.join("b.jar").exists());
        assert!(last_snapshot(&c, &i).is_none());
    }
    #[test]
    fn toggle() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(&c, Instance { name: "a".into(), ..Default::default() }).unwrap();
        std::fs::write(i.mods_dir(&c).join("a.jar"), "x").unwrap();
        let f = set_enabled(&c, &i, Kind::Mod, "a.jar", false).unwrap();
        assert_eq!(f, "a.jar.disabled");
        assert_eq!(set_enabled(&c, &i, Kind::Mod, &f, true).unwrap(), "a.jar");
    }
}
