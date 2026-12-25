//! Toda la lógica del launcher, sin interfaz.
pub mod auth;
pub mod bisect;
pub mod compat;
pub mod config;
pub mod content;
pub mod crash;
pub mod error;
pub mod fsx;
pub mod instance;
pub mod java;
pub mod lang;
pub mod launch;
pub mod loaders;
pub mod meta;
pub mod modules;
pub mod net;
pub mod news;
pub mod packs;
pub mod paths;
pub mod progress;
pub mod servers;
pub mod shots;
pub mod skin;
pub mod storage;
pub mod theme;
pub mod watch;
pub mod worlds;

pub use error::{Error, Result};
pub use progress::Progress;

use std::sync::{Arc, RwLock};

pub const APP: &str = "ender-launcher";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Contexto compartido: rutas, red y ajustes.
pub struct Core {
    pub paths: paths::Paths,
    pub http: net::Http,
    pub settings: RwLock<config::Settings>,
}
pub type Ctx = Arc<Core>;

impl Core {
    pub fn open(paths: paths::Paths) -> Result<Ctx> {
        paths.create()?;
        let settings = config::Settings::load(&paths)?;
        lang::set(&settings.language);
        Ok(Arc::new(Core { http: net::Http::new(paths.cache.join("http"))?, paths, settings: RwLock::new(settings) }))
    }
    pub fn settings(&self) -> config::Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn update_settings(&self, f: impl FnOnce(&mut config::Settings)) -> Result<config::Settings> {
        let copy = {
            let mut s = self.settings.write().unwrap_or_else(|e| e.into_inner());
            f(&mut s);
            s.clone()
        };
        copy.save(&self.paths)?;
        Ok(copy)
    }
}

/// Ejecuta trabajo de CPU o disco fuera de los hilos de E/S.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Invalid(e.to_string()))?
}
