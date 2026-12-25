use crate::error::IoCtx;
use crate::{Result, fsx};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

/// Ejecutable que hay que volver a llamar. Dentro de un AppImage es el propio AppImage: la ruta interna
/// deja de existir cuando se desmonta.
pub fn exe() -> crate::Result<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).map_or_else(|| std::env::current_exe().at("exe"), Ok)
}
impl Paths {
    pub fn under(root: &Path) -> Self {
        Paths { data: root.into(), config: root.join("config"), cache: root.join("cache") }
    }
    /// ENDER_DATA_DIR, modo portátil o carpetas del sistema, por ese orden.
    pub fn detect() -> Self {
        if let Some(d) = std::env::var_os("ENDER_DATA_DIR").filter(|d| !d.is_empty()) {
            return Self::under(Path::new(&d));
        }
        if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent)
            && dir.join("portable.txt").exists()
        {
            return Self::under(&dir.join("data"));
        }
        let mut p = Self::system();
        // La carpeta de datos se puede mover: la nueva ruta queda apuntada en los ajustes.
        if let Ok(s) = std::fs::read_to_string(p.config.join("data-location.txt"))
            && Path::new(s.trim()).is_absolute()
        {
            p.data = PathBuf::from(s.trim());
        }
        p
    }
    fn system() -> Self {
        let b = directories::BaseDirs::new();
        let home = b.as_ref().map_or_else(|| PathBuf::from("."), |b| b.home_dir().to_path_buf());
        if cfg!(windows) {
            let roam = b.as_ref().map_or_else(|| home.clone(), |b| b.data_dir().to_path_buf()).join("EnderLauncher");
            let local = b.as_ref().map_or(home, |b| b.data_local_dir().to_path_buf()).join("EnderLauncher");
            Paths { config: roam.join("config"), data: roam, cache: local.join("cache") }
        } else {
            let of = |f: fn(&directories::BaseDirs) -> &Path, d: &str| {
                b.as_ref().map_or_else(|| home.join(d), |b| f(b).to_path_buf()).join(crate::APP)
            };
            Paths {
                data: of(|b| b.data_dir(), ".local/share"),
                config: of(|b| b.config_dir(), ".config"),
                cache: of(|b| b.cache_dir(), ".cache"),
            }
        }
    }
    pub fn create(&self) -> Result<()> {
        for d in [
            &self.config,
            &self.cache,
            &self.meta(),
            &self.libraries(),
            &self.assets(),
            &self.java(),
            &self.store(),
            &self.themes(),
            &self.instances(),
            &self.skins(),
            &self.client_mods(),
        ] {
            fsx::mkdirs(d)?;
        }
        Ok(())
    }
    pub fn meta(&self) -> PathBuf {
        self.data.join("meta")
    }
    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.meta().join("versions").join(fsx::safe_name(id))
    }
    pub fn version_json(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{}.json", fsx::safe_name(id)))
    }
    pub fn version_jar(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{}.jar", fsx::safe_name(id)))
    }
    pub fn libraries(&self) -> PathBuf {
        self.data.join("libraries")
    }
    pub fn assets(&self) -> PathBuf {
        self.data.join("assets")
    }
    pub fn java(&self) -> PathBuf {
        self.data.join("java")
    }
    pub fn store(&self) -> PathBuf {
        self.data.join("store")
    }
    pub fn themes(&self) -> PathBuf {
        self.data.join("themes")
    }
    pub fn instances(&self) -> PathBuf {
        self.data.join("instances")
    }
    pub fn skins(&self) -> PathBuf {
        self.data.join("skins")
    }
    pub fn client_mods(&self) -> PathBuf {
        self.data.join("client-mods")
    }
    pub fn accounts(&self) -> PathBuf {
        self.data.join("accounts.json")
    }

    /// Copia los datos a otra carpeta y apunta la nueva ruta. La antigua queda intacta.
    pub fn move_data(&self, to: &Path) -> Result<()> {
        if to.starts_with(&self.data) || std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
            return Err(crate::Error::user(
                crate::t!("Esa carpeta no sirve.", "That folder won't work."),
                crate::t!("Elige una carpeta vacía fuera de la actual.", "Choose an empty folder outside the current one."),
            ));
        }
        std::fs::create_dir_all(to).at(to)?;
        fsx::copy_tree(&self.data, to, &|_| false)?;
        fsx::write_atomic(&self.config.join("data-location.txt"), to.to_string_lossy().as_bytes())
    }
}
