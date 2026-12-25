//! Ajustes globales, versionados y con migraciones.
use crate::paths::Paths;
use crate::{Error, Result, fsx};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SCHEMA: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    /// auto | es | en
    pub language: String,
    pub onboarded: bool,
    /// close | minimize | keep
    pub on_play: String,
    /// reopen | nothing
    pub on_exit: String,
    pub start_page: String,
    pub selected_instance: String,
    pub notifications: bool,
    pub look: Look,
    pub game: Game,
    pub downloads: Downloads,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Look {
    pub theme: String,
    pub accent: String,
    pub scene: String,
    pub scene_dim: f32,
    /// comfortable | compact
    pub density: String,
    pub nav_icons_only: bool,
    pub nav_right: bool,
    pub nav_order: Vec<String>,
    pub nav_hidden: Vec<String>,
    pub show_hotbar: bool,
    pub show_news: bool,
    pub show_playtime: bool,
    pub animation: bool,
    /// auto | on | off
    pub reduce_motion: String,
    /// 0 = automática; si no, 100, 125, 150 o 200
    pub scale: u32,
    pub reading_font: bool,
    pub system_titlebar: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Game {
    /// 0 = automática
    pub memory_mb: u32,
    pub java_path: String,
    pub jvm_args: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub show_snapshots: bool,
    pub show_old: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Downloads {
    pub parallel: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema: SCHEMA,
            language: "auto".into(),
            onboarded: false,
            on_play: "close".into(),
            on_exit: "reopen".into(),
            start_page: "play".into(),
            selected_instance: String::new(),
            notifications: true,
            look: Look::default(),
            game: Game::default(),
            downloads: Downloads::default(),
        }
    }
}
pub const PAGES: [&str; 7] = ["play", "instances", "explore", "skins", "servers", "shots", "settings"];
impl Default for Look {
    fn default() -> Self {
        Look {
            theme: "end".into(),
            accent: String::new(),
            scene: String::new(),
            scene_dim: 0.0,
            density: "comfortable".into(),
            nav_icons_only: false,
            nav_right: false,
            nav_order: PAGES.map(String::from).to_vec(),
            nav_hidden: vec![],
            show_hotbar: true,
            show_news: true,
            show_playtime: true,
            animation: true,
            reduce_motion: "auto".into(),
            scale: 0,
            reading_font: false,
            system_titlebar: false,
        }
    }
}
impl Default for Game {
    fn default() -> Self {
        Game { memory_mb: 0, java_path: String::new(), jvm_args: String::new(), width: 0, height: 0, fullscreen: false, show_snapshots: false, show_old: false }
    }
}
impl Default for Downloads {
    fn default() -> Self {
        Downloads { parallel: 16 }
    }
}

/// Lleva una tabla antigua hasta el esquema actual.
pub fn migrate(mut t: toml::Table) -> toml::Table {
    let v = t.get("schema").and_then(|v| v.as_integer()).unwrap_or(1);
    if v < 2 {
        // El esquema 1 guardaba el tema en la raíz.
        if let Some(theme) = t.remove("theme") {
            let look = t.entry("look").or_insert_with(|| toml::Value::Table(Default::default()));
            if let Some(l) = look.as_table_mut() {
                l.entry("theme").or_insert(theme);
            }
        }
    }
    t.insert("schema".into(), i64::from(SCHEMA).into());
    t
}

impl Settings {
    pub fn file(p: &Paths) -> std::path::PathBuf {
        p.config.join("settings.toml")
    }
    pub fn load(p: &Paths) -> Result<Self> {
        Self::load_file(&Self::file(p))
    }
    pub fn load_file(f: &Path) -> Result<Self> {
        if !f.exists() {
            return Ok(Self::default());
        }
        let text = fsx::read_text(f)?;
        let parsed = Self::parse(&text);
        match parsed {
            Ok((s, migrated)) => {
                if migrated {
                    fsx::write_atomic(&f.with_extension("toml.old"), text.as_bytes())?;
                    fsx::write_atomic(f, toml::to_string_pretty(&s).unwrap_or_default().as_bytes())?;
                }
                Ok(s)
            }
            Err(e) => {
                // Un fichero roto no impide abrir: se aparta y se empieza de cero.
                tracing::warn!("ajustes ilegibles: {e}");
                fsx::write_atomic(&f.with_extension("toml.broken"), text.as_bytes())?;
                Ok(Self::default())
            }
        }
    }
    pub fn parse(text: &str) -> Result<(Self, bool)> {
        let t: toml::Table = text.parse().map_err(|e| Error::parse("settings.toml", e))?;
        let old = t.get("schema").and_then(|v| v.as_integer()) != Some(i64::from(SCHEMA));
        let mut s: Settings = migrate(t).try_into().map_err(|e| Error::parse("settings.toml", e))?;
        s.normalize();
        Ok((s, old))
    }
    fn normalize(&mut self) {
        self.downloads.parallel = self.downloads.parallel.clamp(1, 32);
        self.look.nav_order.retain(|p| PAGES.contains(&p.as_str()));
        for p in PAGES {
            if !self.look.nav_order.iter().any(|x| x == p) {
                self.look.nav_order.push(p.into());
            }
        }
        self.look.nav_hidden.retain(|p| p != "play" && p != "settings");
    }
    /// Cambia un ajuste por su ruta (`look.theme`), respetando el tipo que ya tiene.
    pub fn set(&mut self, key: &str, val: &str) -> Result<()> {
        let bad = || Error::Invalid(format!("{key} = {val}"));
        let mut t = toml::Table::try_from(&*self).map_err(|e| Error::parse("settings", e))?;
        let (dir, leaf) = key.split_once('.').map_or((None, key), |(a, b)| (Some(a), b));
        let at = match dir {
            Some(d) => t.get_mut(d).and_then(toml::Value::as_table_mut).ok_or_else(bad)?,
            None => &mut t,
        };
        let v = at.get_mut(leaf).ok_or_else(bad)?;
        *v = match v {
            toml::Value::Boolean(_) => toml::Value::Boolean(val == "true"),
            toml::Value::Integer(_) => toml::Value::Integer(val.trim().parse::<f64>().map_err(|_| bad())?.clamp(0.0, 1e6) as i64),
            toml::Value::Float(_) => toml::Value::Float(val.trim().parse().map_err(|_| bad())?),
            toml::Value::String(_) => toml::Value::String(val.into()),
            _ => return Err(bad()),
        };
        *self = t.try_into().map_err(|e| Error::parse("settings", e))?;
        Ok(())
    }
    /// Ajustes y temas propios en un solo fichero. No contiene cuentas ni rutas de datos.
    pub fn export(ctx: &crate::Ctx, to: &Path) -> Result<()> {
        let mut t = toml::Table::try_from(ctx.settings()).map_err(|e| Error::parse("settings", e))?;
        t.remove("selected_instance");
        let mut themes = toml::Table::new();
        for th in crate::theme::list(ctx).iter().filter(|t| !t.is_builtin()) {
            themes.insert(th.id.clone(), toml::Value::String(th.to_toml()));
        }
        t.insert("themes".into(), themes.into());
        crate::fsx::write_atomic(to, t.to_string().as_bytes())
    }
    pub fn import(ctx: &crate::Ctx, from: &Path) -> Result<()> {
        let mut t: toml::Table = crate::fsx::read_text(from)?.parse().map_err(|e| Error::parse(from.display().to_string(), e))?;
        let themes = t.remove("themes");
        let (mut s, _) = Self::parse(&t.to_string())?;
        for (id, v) in themes.as_ref().and_then(toml::Value::as_table).into_iter().flatten() {
            if let Some(v) = v.as_str() {
                crate::theme::Theme::parse(&crate::fsx::slug(id), v, None)?.save(ctx)?;
            }
        }
        let now = ctx.settings();
        (s.onboarded, s.selected_instance) = (now.onboarded, now.selected_instance);
        ctx.update_settings(|x| *x = s).map(|_| ())
    }
    pub fn save(&self, p: &Paths) -> Result<()> {
        self.save_file(&Self::file(p))
    }
    pub fn save_file(&self, f: &Path) -> Result<()> {
        let s = toml::to_string_pretty(self).map_err(|e| Error::parse("settings.toml", e))?;
        fsx::write_atomic(f, s.as_bytes())
    }
}

pub fn total_ram_mb() -> u32 {
    // Si el sistema no lo dice, se supone un equipo modesto.
    sysinfo::System::new().map_or(8192, |mut s| {
        s.refresh_memory();
        (s.total_memory() / 1_048_576) as u32
    })
}
/// Un cuarto de la RAM, entre 2 y 8 GB.
pub fn auto_memory_mb() -> u32 {
    (total_ram_mb() / 4).clamp(2048, 8192) / 256 * 256
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrates_v1() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.toml");
        std::fs::write(&f, "schema = 1\ntheme = \"nether\"\nlanguage = \"en\"\n").unwrap();
        let s = Settings::load_file(&f).unwrap();
        assert_eq!((s.look.theme.as_str(), s.language.as_str(), s.schema), ("nether", "en", SCHEMA));
        assert!(d.path().join("settings.toml.old").exists());
        assert_eq!(Settings::load_file(&f).unwrap(), s);
    }
    #[test]
    fn broken_file_is_kept_aside() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.toml");
        std::fs::write(&f, "esto no es toml").unwrap();
        assert_eq!(Settings::load_file(&f).unwrap(), Settings::default());
        assert!(d.path().join("settings.toml.broken").exists());
    }
    #[test]
    fn set_by_key_and_bundle() {
        let mut s = Settings::default();
        s.set("look.nav_right", "true").unwrap();
        s.set("look.scene_dim", "0.35").unwrap();
        s.set("game.memory_mb", "4096").unwrap();
        s.set("on_play", "keep").unwrap();
        assert!(s.look.nav_right && s.game.memory_mb == 4096 && s.on_play == "keep" && (s.look.scene_dim - 0.35).abs() < 1e-6);
        assert!(s.set("look.nada", "1").is_err() && s.set("game.memory_mb", "x").is_err());
        let (t, ctx) = crate::instance::tests::ctx();
        ctx.update_settings(|s| s.look.theme = "nether".into()).unwrap();
        let mut th = crate::theme::Theme::builtin("end").unwrap();
        (th.id, th.name) = ("mio".into(), "Mío".into());
        th.save(&ctx).unwrap();
        let f = t.path().join("copia.toml");
        Settings::export(&ctx, &f).unwrap();
        let (_t2, other) = crate::instance::tests::ctx();
        Settings::import(&other, &f).unwrap();
        assert_eq!(other.settings().look.theme, "nether");
        assert_eq!(crate::theme::load(&other, "mio").name, "Mío");
    }
}
