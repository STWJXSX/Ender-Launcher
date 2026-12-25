//! Textos del núcleo en los dos idiomas. Los de la interfaz viven en los `.po`.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(code: &str) {
    ENGLISH.store(resolve(code) == "en", Ordering::Relaxed);
}
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
/// "auto" sigue al sistema; todo lo que no sea español pasa a inglés.
pub fn resolve(code: &str) -> &'static str {
    match code {
        "es" => "es",
        "en" => "en",
        _ => {
            let sys = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
            match sys {
                Some(v) if !v.starts_with("es") => "en",
                _ => "es",
            }
        }
    }
}

/// `t!("español", "english", args…)`
#[macro_export]
macro_rules! t {
    ($es:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::english() { format!($en $(, $a)*) } else { format!($es $(, $a)*) }
    };
}
