//! Mundos: `level.dat`, copias y restauración.
use crate::error::IoCtx;
use crate::instance::Instance;
use crate::{Ctx, Error, Result, fsx, t};
use fastnbt::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub dir: String,
    pub name: String,
    /// survival | creative | adventure | spectator | hardcore
    pub mode: String,
    pub version: String,
    pub last_played: u64,
    pub icon: Option<PathBuf>,
}
fn long(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Long(x)) => *x,
        Some(Value::Int(x)) => i64::from(*x),
        Some(Value::Byte(x)) => i64::from(*x),
        Some(Value::Short(x)) => i64::from(*x),
        _ => 0,
    }
}
fn read_level(p: &Path) -> Option<std::collections::HashMap<String, Value>> {
    let raw = std::fs::read(p).ok()?;
    let mut b = vec![];
    if flate2::read::GzDecoder::new(&raw[..]).take(64 << 20).read_to_end(&mut b).is_err() {
        b = raw;
    }
    match fastnbt::from_bytes::<std::collections::HashMap<String, Value>>(&b).ok()?.remove("Data")? {
        Value::Compound(c) => Some(c),
        _ => None,
    }
}
pub fn list(ctx: &Ctx, i: &Instance) -> Vec<World> {
    let mut v: Vec<World> = std::fs::read_dir(i.game_dir(ctx).join("saves"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("level.dat").exists())
        .map(|e| {
            let dir = e.file_name().to_string_lossy().into_owned();
            let icon = Some(e.path().join("icon.png")).filter(|p| p.exists());
            let Some(d) = read_level(&e.path().join("level.dat")) else {
                return World { name: dir.clone(), dir, mode: "?".into(), icon, ..Default::default() };
            };
            let txt = |v: Option<&Value>| if let Some(Value::String(s)) = v { s.clone() } else { String::new() };
            // Las versiones 26.x agrupan la dificultad; las anteriores tienen `hardcore` suelto.
            let hard = long(d.get("hardcore")) != 0
                || matches!(d.get("difficulty_settings"), Some(Value::Compound(c)) if long(c.get("hardcore")) != 0);
            let mode = if hard {
                "hardcore"
            } else {
                ["survival", "creative", "adventure", "spectator"].get(long(d.get("GameType")) as usize).copied().unwrap_or("survival")
            };
            let version = if let Some(Value::Compound(c)) = d.get("Version") { txt(c.get("Name")) } else { String::new() };
            let name = Some(txt(d.get("LevelName"))).filter(|n| !n.is_empty()).unwrap_or_else(|| dir.clone());
            World { dir, name, mode: mode.into(), version, last_played: (long(d.get("LastPlayed")).max(0) / 1000) as u64, icon }
        })
        .collect();
    v.sort_by_key(|w| std::cmp::Reverse(w.last_played));
    v
}
fn world_dir(ctx: &Ctx, i: &Instance, w: &str) -> Result<PathBuf> {
    fsx::safe_join(&i.game_dir(ctx).join("saves"), w)
}
fn guard(ctx: &Ctx, i: &Instance) -> Result<()> {
    if crate::watch::running(ctx, &i.id).is_some() {
        return Err(Error::user(
            t!("El juego está abierto.", "The game is open."),
            t!("Ciérralo antes de tocar sus mundos.", "Close it before touching its worlds."),
        ));
    }
    Ok(())
}
pub fn export(ctx: &Ctx, i: &Instance, w: &str, to: &Path) -> Result<()> {
    let d = world_dir(ctx, i, w)?;
    fsx::mkparent(to)?;
    let tmp = to.with_extension("zip.part");
    let r = (|| {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp).at(&tmp)?);
        fsx::zip_dir(&d, &format!("{w}/"), &mut z, &|p| p == Path::new("session.lock"))?;
        z.finish()?.sync_all().at(&tmp)?;
        std::fs::rename(&tmp, to).at(to)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}
pub fn backup(ctx: &Ctx, i: &Instance, w: &str) -> Result<PathBuf> {
    let to = i.dir(ctx).join("backups").join(format!("{}__{}.zip", fsx::safe_name(w), fsx::stamp()));
    export(ctx, i, w, &to)?;
    Ok(to)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub file: String,
    pub world: String,
    pub when: String,
    pub size: u64,
}
pub fn backups(ctx: &Ctx, i: &Instance) -> Vec<Backup> {
    let mut v: Vec<Backup> = std::fs::read_dir(i.dir(ctx).join("backups"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let (world, when) = file.strip_suffix(".zip")?.rsplit_once("__")?;
            let (d, h) = when.split_once('_')?;
            Some(Backup {
                world: world.into(),
                when: format!("{d} {}", h.get(..5)?.replace('-', ":")),
                size: e.metadata().ok()?.len(),
                file,
            })
        })
        .collect();
    v.sort_by(|a, b| b.when.cmp(&a.when));
    v
}
/// Restaura una copia. El mundo actual se guarda antes en otra.
pub fn restore(ctx: &Ctx, i: &Instance, file: &str) -> Result<()> {
    guard(ctx, i)?;
    import(ctx, i, &fsx::safe_join(&i.dir(ctx).join("backups"), file)?, true)
}
/// Importa un ZIP con un mundo dentro.
pub fn import(ctx: &Ctx, i: &Instance, zip: &Path, replace: bool) -> Result<()> {
    let saves = i.game_dir(ctx).join("saves");
    let tmp = i.dir(ctx).join("world.tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let r = (|| {
        let files = fsx::unzip(zip, &tmp, |n| Some(n.to_string()))?;
        let lvl =
            files.iter().filter(|p| p.file_name().is_some_and(|n| n == "level.dat")).min_by_key(|p| p.components().count()).ok_or_else(
                || {
                    Error::user(
                        t!("Ese ZIP no contiene un mundo.", "That ZIP has no world inside."),
                        t!("Tiene que llevar un level.dat.", "It must contain a level.dat."),
                    )
                },
            )?;
        let root = lvl.parent().unwrap_or(&tmp).to_path_buf();
        let name = if root == tmp {
            fsx::safe_name(&zip.file_stem().unwrap_or_default().to_string_lossy())
        } else {
            root.file_name().unwrap_or_default().to_string_lossy().into_owned()
        };
        let mut to = saves.join(&name);
        if to.exists() {
            if replace {
                backup(ctx, i, &name)?;
                std::fs::remove_dir_all(&to).at(&to)?;
            } else {
                to = (2..).map(|n| saves.join(format!("{name} ({n})"))).find(|p| !p.exists()).unwrap_or(to);
            }
        }
        fsx::mkdirs(&saves)?;
        std::fs::rename(&root, &to).at(&to)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}
pub fn delete(ctx: &Ctx, i: &Instance, w: &str) -> Result<()> {
    guard(ctx, i)?;
    fsx::trash(&world_dir(ctx, i, w)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    #[test]
    fn backup_restore_and_level() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(&c, Instance { name: "a".into(), ..Default::default() }).unwrap();
        let w = i.game_dir(&c).join("saves/Casa");
        let data = Value::Compound(HashMap::from([
            ("LevelName".into(), Value::String("Mi casa".into())),
            ("GameType".into(), Value::Int(1)),
            ("LastPlayed".into(), Value::Long(1_700_000_000_000)),
        ]));
        let nbt = fastnbt::to_bytes(&HashMap::from([("Data".to_string(), data)])).unwrap();
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &nbt).unwrap();
        fsx::write_atomic(&w.join("level.dat"), &gz.finish().unwrap()).unwrap();
        let l = list(&c, &i);
        assert_eq!((l[0].name.as_str(), l[0].mode.as_str(), l[0].last_played), ("Mi casa", "creative", 1_700_000_000));
        backup(&c, &i, "Casa").unwrap();
        std::fs::remove_dir_all(&w).unwrap();
        let b = backups(&c, &i);
        assert_eq!(b[0].world, "Casa");
        restore(&c, &i, &b[0].file).unwrap();
        assert!(w.join("level.dat").exists());
    }
}
