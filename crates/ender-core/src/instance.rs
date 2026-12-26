//! Instancias: una carpeta con su `instance.toml` y su `minecraft/`.
use crate::{Ctx, Error, Result, fsx, t};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    NeoForge,
    Forge,
}
impl LoaderKind {
    pub const ALL: [LoaderKind; 5] = [Self::Vanilla, Self::Fabric, Self::Quilt, Self::NeoForge, Self::Forge];
    pub fn id(self) -> &'static str {
        ["vanilla", "fabric", "quilt", "neoforge", "forge"][self as usize]
    }
    pub fn label(self) -> &'static str {
        ["Vanilla", "Fabric", "Quilt", "NeoForge", "Forge"][self as usize]
    }
    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|k| k.id() == s.to_lowercase()).unwrap_or_default()
    }
    /// Loaders de Modrinth que sirven aquí: Quilt también carga mods de Fabric.
    pub fn accepts(self) -> &'static [&'static str] {
        match self {
            Self::Vanilla => &[],
            Self::Fabric => &["fabric"],
            Self::Quilt => &["quilt", "fabric"],
            Self::NeoForge => &["neoforge"],
            Self::Forge => &["forge"],
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Instance {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub minecraft: String,
    pub group: String,
    /// Ranura 1-9; 0 = ninguna.
    pub slot: u32,
    pub created: u64,
    pub last_played: u64,
    pub playtime_seconds: u64,
    /// Perfil fijo; vacío = el activo.
    pub profile: String,
    pub loader: Loader,
    pub overrides: Overrides,
    pub look: InstanceLook,
    pub pack: Option<Pack>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Loader {
    pub kind: LoaderKind,
    pub version: String,
}
/// Solo lo que difiere del ajuste global.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Overrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub java_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jvm_args: Option<String>,
    /// auto | g1 | zgc
    #[serde(skip_serializing_if = "String::is_empty")]
    pub gc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wrapper: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pre_launch: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub post_exit: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gamemode: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mangohud: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub discrete_gpu: bool,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Window {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct InstanceLook {
    pub scene: String,
    pub accent: String,
    /// Icono incluido; "custom" usa `icon.png`.
    pub icon: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pack {
    pub source: String,
    pub project: String,
    pub version: String,
    pub version_name: String,
}

impl Instance {
    pub fn dir(&self, ctx: &Ctx) -> PathBuf {
        ctx.paths.instances().join(&self.id)
    }
    pub fn game_dir(&self, ctx: &Ctx) -> PathBuf {
        self.dir(ctx).join("minecraft")
    }
    pub fn mods_dir(&self, ctx: &Ctx) -> PathBuf {
        self.game_dir(ctx).join("mods")
    }
    pub fn save(&self, ctx: &Ctx) -> Result<()> {
        save_at(&self.dir(ctx), self)
    }
    pub fn loader_line(&self) -> String {
        if self.loader.kind == LoaderKind::Vanilla {
            "Vanilla".into()
        } else {
            format!("{} {}", self.loader.kind.label(), self.loader.version)
        }
    }
    pub fn worlds(&self, ctx: &Ctx) -> usize {
        std::fs::read_dir(self.game_dir(ctx).join("saves"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("level.dat").exists())
            .count()
    }
}
pub fn save_at(dir: &Path, i: &Instance) -> Result<()> {
    let s = toml::to_string_pretty(i).map_err(|e| Error::parse("instance.toml", e))?;
    fsx::write_atomic(&dir.join("instance.toml"), s.as_bytes())
}
pub fn load_at(dir: &Path) -> Result<Instance> {
    let mut i: Instance = toml::from_str(&fsx::read_text(&dir.join("instance.toml"))?).map_err(|e| Error::parse("instance.toml", e))?;
    // El id es la carpeta: así una copia manual nunca apunta a la original.
    i.id = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(i)
}
pub fn list(ctx: &Ctx) -> Vec<Instance> {
    let mut v: Vec<_> = std::fs::read_dir(ctx.paths.instances())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("instance.toml").exists())
        .filter_map(|e| load_at(&e.path()).inspect_err(|x| tracing::warn!("instancia ilegible {:?}: {x}", e.path())).ok())
        .collect();
    v.sort_by_key(|i| i.name.to_lowercase());
    v
}
pub fn load(ctx: &Ctx, id: &str) -> Result<Instance> {
    load_at(&ctx.paths.instances().join(fsx::safe_name(id)))
}

fn free_id(ctx: &Ctx, name: &str) -> String {
    let base = fsx::slug(name);
    (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| !ctx.paths.instances().join(id).exists())
        .unwrap_or(base)
}
fn free_slot(ctx: &Ctx) -> u32 {
    let used: Vec<_> = list(ctx).iter().map(|i| i.slot).collect();
    (1..=9).find(|s| !used.contains(s)).unwrap_or(0)
}
pub fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 60 {
        return Err(Error::user(
            t!("Falta el nombre.", "The name is missing."),
            t!("Escribe uno de hasta 60 caracteres.", "Type one up to 60 characters long."),
        ));
    }
    Ok(())
}

pub fn create(ctx: &Ctx, mut i: Instance) -> Result<Instance> {
    check_name(&i.name)?;
    i.schema = 1;
    i.name = i.name.trim().into();
    i.id = free_id(ctx, &i.name);
    i.created = fsx::now();
    i.slot = free_slot(ctx);
    if i.look.icon.is_empty() {
        i.look.icon = "grass".into();
    }
    for d in ["mods", "resourcepacks", "shaderpacks", "saves", "screenshots"] {
        fsx::mkdirs(&i.game_dir(ctx).join(d))?;
    }
    i.save(ctx)?;
    Ok(i)
}
pub fn clone(ctx: &Ctx, id: &str, name: &str, worlds: bool) -> Result<Instance> {
    let src = load(ctx, id)?;
    check_name(name)?;
    let mut i = src.clone();
    i.name = name.trim().into();
    i.id = free_id(ctx, name);
    (i.created, i.last_played, i.playtime_seconds, i.slot) = (fsx::now(), 0, 0, free_slot(ctx));
    let to = i.dir(ctx);
    let r = fsx::copy_tree(&src.dir(ctx), &to, &|p| {
        p.starts_with("backups")
            || p.starts_with("restore")
            || p == Path::new("run.json")
            || p == Path::new("last-exit.json")
            || p.starts_with("minecraft/logs")
            || p.starts_with("minecraft/crash-reports")
            || (!worlds && p.starts_with("minecraft/saves"))
    })
    .and_then(|()| i.save(ctx));
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&to);
        return Err(e);
    }
    Ok(i)
}
pub fn delete(ctx: &Ctx, id: &str) -> Result<()> {
    let i = load(ctx, id)?;
    if crate::watch::running(ctx, id).is_some() {
        return Err(Error::user(
            t!("{} está en ejecución.", "{} is running.", i.name),
            t!("Cierra el juego antes de borrarla.", "Close the game before deleting it."),
        ));
    }
    fsx::trash(&i.dir(ctx))
}
/// Pone la instancia en una ranura e intercambia con quien la tuviera.
pub fn set_slot(ctx: &Ctx, id: &str, slot: u32) -> Result<()> {
    let mut me = load(ctx, id)?;
    for mut o in list(ctx) {
        if o.id != id && slot != 0 && o.slot == slot {
            o.slot = me.slot;
            o.save(ctx)?;
        }
    }
    me.slot = slot;
    me.save(ctx)
}
pub fn set_icon(ctx: &Ctx, id: &str, img: &Path) -> Result<()> {
    let mut i = load(ctx, id)?;
    let im = image::open(img).map_err(|e| Error::parse(img.display().to_string(), e))?;
    let im = im.resize_to_fill(
        96,
        96,
        if im.width() < 96 { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::Triangle },
    );
    let mut b = std::io::Cursor::new(vec![]);
    im.write_to(&mut b, image::ImageFormat::Png).map_err(|e| Error::parse("PNG", e))?;
    fsx::write_atomic(&i.dir(ctx).join("icon.png"), b.get_ref())?;
    i.look.icon = "custom".into();
    i.save(ctx)
}

/// Acceso directo que abre `ender://launch/<id>`.
pub fn shortcut(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    let i = load(ctx, id)?;
    let exe = crate::paths::exe()?;
    let u = directories::UserDirs::new();
    let desk = u
        .as_ref()
        .and_then(|u| u.desktop_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| Error::Invalid(t!("No se encuentra el escritorio.", "Can't find the desktop folder.")))?;
    if cfg!(windows) {
        let f = desk.join(format!("{}.url", fsx::safe_name(&i.name)));
        fsx::write_atomic(
            &f,
            format!("[InternetShortcut]\r\nURL=ender://launch/{id}\r\nIconFile={}\r\nIconIndex=0\r\n", exe.display()).as_bytes(),
        )?;
        return Ok(f);
    }
    let f = desk.join(format!("{}.desktop", fsx::safe_name(&i.name)));
    let name = i.name.replace(['\n', '\\'], " ");
    let exe = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    fsx::write_atomic(
        &f,
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{exe}\" --launch {id}\nIcon=ender-launcher\nCategories=Game;\n")
            .as_bytes(),
    )?;
    #[cfg(unix)]
    {
        use crate::error::IoCtx;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).at(&f)?;
    }
    Ok(f)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn ctx() -> (tempfile::TempDir, Ctx) {
        let d = tempfile::tempdir().unwrap();
        let c = crate::Core::open(crate::paths::Paths::under(d.path())).unwrap();
        (d, c)
    }
    #[test]
    fn lifecycle() {
        let (_d, c) = ctx();
        let a = create(&c, Instance { name: "Mundo Uno".into(), minecraft: "26.4.1".into(), ..Default::default() }).unwrap();
        let b = create(&c, Instance { name: "Mundo Uno".into(), minecraft: "1.8.9".into(), ..Default::default() }).unwrap();
        assert_eq!((a.id.as_str(), b.id.as_str(), a.slot, b.slot), ("mundo-uno", "mundo-uno-2", 1, 2));
        set_slot(&c, &b.id, 1).unwrap();
        assert_eq!(load(&c, &a.id).unwrap().slot, 2);
        fsx::write_atomic(&a.game_dir(&c).join("saves/w/level.dat"), b"x").unwrap();
        let k = clone(&c, &a.id, "Copia", false).unwrap();
        assert_eq!((k.worlds(&c), a.worlds(&c)), (0, 1));
        assert_eq!(list(&c).len(), 3);
    }
}
