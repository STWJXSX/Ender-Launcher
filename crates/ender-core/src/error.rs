use crate::t;
use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sin conexión con {host}: {detail}")]
    Offline { host: String, detail: String },
    #[error("{url} respondió {status}")]
    Http { status: u16, url: String },
    #[error("hash incorrecto en {0}")]
    Hash(String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{what}: {detail}")]
    Parse { what: String, detail: String },
    #[error("faltan {need} bytes y hay {free}")]
    NoSpace { need: u64, free: u64 },
    #[error("cancelado")]
    Cancelled,
    #[error("{0}")]
    Invalid(String),
    /// Error ya redactado para el usuario: qué ha pasado y cómo salir.
    #[error("{what} {fix}")]
    User { what: String, fix: String },
}

impl Error {
    pub fn user(what: impl Into<String>, fix: impl Into<String>) -> Self {
        Error::User { what: what.into(), fix: fix.into() }
    }
    pub fn parse(what: impl Into<String>, e: impl std::fmt::Display) -> Self {
        Error::Parse { what: what.into(), detail: e.to_string() }
    }
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Error::Cancelled)
    }
    /// (qué ha pasado, por qué y qué hacer)
    pub fn explain(&self) -> (String, String) {
        match self {
            Error::Offline { host, .. } => (
                t!("No se puede conectar con {}.", "Can't reach {}.", host),
                t!(
                    "Comprueba tu conexión y reintenta. Lo que ya está instalado funciona sin red.",
                    "Check your connection and retry. Anything already installed works offline."
                ),
            ),
            Error::Http { status, url } => (
                t!("El servidor respondió con un error {}.", "The server answered with error {}.", status),
                t!("Reintenta en unos minutos. Dirección: {}", "Retry in a few minutes. Address: {}", url),
            ),
            Error::Hash(f) => (
                t!("{} llegó dañado.", "{} arrived corrupted.", f),
                t!("Se ha descartado el fichero. Reintenta la descarga.", "The file was discarded. Retry the download."),
            ),
            Error::Io { path, source } => (
                t!("No se puede usar {}.", "Can't use {}.", path.display()),
                match source.kind() {
                    std::io::ErrorKind::PermissionDenied => {
                        t!("Faltan permisos. Revisa el dueño de la carpeta.", "Permission denied. Check who owns the folder.")
                    }
                    std::io::ErrorKind::StorageFull => {
                        t!("El disco está lleno. Libera espacio y reintenta.", "The disk is full. Free some space and retry.")
                    }
                    std::io::ErrorKind::NotFound => t!(
                        "El fichero ya no existe. Pulsa Reparar en la pestaña Versión.",
                        "The file no longer exists. Press Repair in the Version tab."
                    ),
                    _ => source.to_string(),
                },
            ),
            Error::Parse { what, detail } => (t!("No se entiende {}.", "Can't read {}.", what), detail.clone()),
            Error::NoSpace { need, free } => (
                t!("No hay espacio en el disco.", "Not enough disk space."),
                t!(
                    "Hacen falta {} y quedan {}. Libera espacio y reintenta.",
                    "{} needed, {} left. Free some space and retry.",
                    crate::fsx::human(*need),
                    crate::fsx::human(*free)
                ),
            ),
            Error::Cancelled => (t!("Cancelado.", "Cancelled."), String::new()),
            Error::Invalid(m) => (m.clone(), String::new()),
            Error::User { what, fix } => (what.clone(), fix.clone()),
        }
    }
}

pub trait IoCtx<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T>;
}
impl<T> IoCtx<T> for std::io::Result<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T> {
        self.map_err(|source| Error::Io { path: path.into(), source })
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::parse("ZIP", e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::parse("JSON", e)
    }
}
