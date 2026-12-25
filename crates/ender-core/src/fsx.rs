//! Disco: escrituras atómicas, enlaces, hashes, nombres seguros y ZIP con límites.
use crate::error::IoCtx;
use crate::{Error, Result, t};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

pub fn read(p: &Path) -> Result<Vec<u8>> {
    fs::read(p).at(p)
}
pub fn read_text(p: &Path) -> Result<String> {
    Ok(String::from_utf8_lossy(&read(p)?).into_owned())
}
pub fn mkdirs(p: &Path) -> Result<()> {
    fs::create_dir_all(p).at(p)
}
pub fn mkparent(p: &Path) -> Result<()> {
    p.parent().map_or(Ok(()), mkdirs)
}

/// Temporal en la misma carpeta, fsync y renombrar.
pub fn write_atomic(p: &Path, data: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    mkparent(p)?;
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let tmp = p.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let r = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, p)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r.at(p)
}
pub fn write_json<T: serde::Serialize>(p: &Path, v: &T) -> Result<()> {
    write_atomic(p, &serde_json::to_vec_pretty(v)?)
}
pub fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    serde_json::from_slice(&read(p)?).map_err(|e| Error::parse(p.display().to_string(), e))
}

/// Enlace duro y, si no se puede (otro disco), copia. Reemplaza el destino.
pub fn link_or_copy(src: &Path, dst: &Path) -> Result<()> {
    mkparent(dst)?;
    if dst.symlink_metadata().is_ok() {
        fs::remove_file(dst).at(dst)?;
    }
    if fs::hard_link(src, dst).is_err() {
        fs::copy(src, dst).at(dst)?;
    }
    Ok(())
}

pub fn copy_tree(src: &Path, dst: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<()> {
    fn go(root: &Path, src: &Path, dst: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<()> {
        mkdirs(dst)?;
        for e in fs::read_dir(src).at(src)? {
            let e = e.at(src)?;
            let from = e.path();
            if skip(from.strip_prefix(root).unwrap_or(&from)) {
                continue;
            }
            let ty = e.file_type().at(&from)?;
            let to = dst.join(e.file_name());
            if ty.is_dir() {
                go(root, &from, &to, skip)?;
            } else if ty.is_file() {
                fs::copy(&from, &to).at(&to)?;
            }
        }
        Ok(())
    }
    go(src, src, dst, skip)
}

pub fn walk(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => out.push(e.path()),
                _ => {}
            }
        }
    }
    out.sort();
    out
}
pub fn dir_size(root: &Path) -> u64 {
    walk(root).iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum()
}

pub fn trash(p: &Path) -> Result<()> {
    if !p.exists() {
        return Ok(());
    }
    trash::delete(p).map_err(|e| {
        Error::user(
            t!("No se pudo mover {} a la papelera.", "Couldn't move {} to the trash.", p.display()),
            t!("No se ha borrado nada. Detalle: {}", "Nothing was deleted. Detail: {}", e),
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Algo {
    Sha1,
    Sha256,
    Sha512,
}
pub fn hash_reader(mut r: impl Read, algo: Algo) -> std::io::Result<String> {
    use sha1::Digest;
    fn run<D: Digest>(r: &mut impl Read) -> std::io::Result<String> {
        let mut h = D::new();
        let mut buf = vec![0u8; 128 * 1024];
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                return Ok(hex(&h.finalize()));
            }
            h.update(&buf[..n]);
        }
    }
    match algo {
        Algo::Sha1 => run::<sha1::Sha1>(&mut r),
        Algo::Sha256 => run::<sha2::Sha256>(&mut r),
        Algo::Sha512 => run::<sha2::Sha512>(&mut r),
    }
}
pub fn hash_file(p: &Path, algo: Algo) -> Result<String> {
    hash_reader(fs::File::open(p).at(p)?, algo).at(p)
}
pub fn hash_bytes(b: &[u8], algo: Algo) -> String {
    hash_reader(b, algo).unwrap_or_default()
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn human(b: u64) -> String {
    let (v, u) = match b {
        0..=1023 => return format!("{b} B"),
        1024..=1_048_575 => (b as f64 / 1024.0, "KB"),
        1_048_576..=1_073_741_823 => (b as f64 / 1_048_576.0, "MB"),
        _ => (b as f64 / 1_073_741_824.0, "GB"),
    };
    let s = if v >= 100.0 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}") };
    if crate::lang::english() { s } else { s.replace('.', ",") }
}

/// Nombre de fichero válido en los dos sistemas.
pub fn safe_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']).trim_start_matches('.');
    let mut s: String = s.chars().take(150).collect();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved || s.is_empty() {
        s.insert(0, '_');
    }
    s
}
/// Identificador de carpeta: minúsculas, cifras y guiones.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c)
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-')
        }
    }
    let out = out.trim_matches('-').chars().take(48).collect::<String>();
    if out.is_empty() { "instancia".into() } else { safe_name(&out) }
}

/// Une una ruta remota a `root` y rechaza todo lo que pudiera salir de ella.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf> {
    let bad = || {
        Error::user(
            t!("El paquete contiene una ruta peligrosa: {}", "The package contains a dangerous path: {}", rel),
            t!("No se ha extraído. Descárgalo de una fuente de confianza.", "It was not extracted. Download it from a trusted source."),
        )
    };
    let rel_n = rel.replace('\\', "/");
    if rel_n.starts_with('/') || rel_n.contains(':') || rel_n.contains('\0') {
        return Err(bad());
    }
    let mut out = root.to_path_buf();
    for c in Path::new(&rel_n).components() {
        match c {
            Component::Normal(n) => {
                let n = n.to_string_lossy();
                if cfg!(windows) && safe_name(&n) != n {
                    return Err(bad());
                }
                out.push(&*n);
                if out.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(bad());
                }
            }
            Component::CurDir => {}
            _ => return Err(bad()),
        }
    }
    if out == root { Err(bad()) } else { Ok(out) }
}

pub const MAX_UNZIP: u64 = 8 << 30;

/// Extrae las entradas que `map` acepte (devuelve la ruta relativa de destino).
pub fn unzip(zip: &Path, root: &Path, map: impl Fn(&str) -> Option<String>) -> Result<Vec<PathBuf>> {
    let mut a = zip::ZipArchive::new(std::io::BufReader::new(fs::File::open(zip).at(zip)?))?;
    let mut left = MAX_UNZIP;
    let mut out = vec![];
    // Primero se validan todas las rutas: o se extrae todo o nada.
    let mut plan = vec![];
    for i in 0..a.len() {
        let f = a.by_index_raw(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name()?.into_owned();
        if let Some(rel) = map(&name) {
            if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
                return Err(Error::user(
                    t!("El paquete contiene un enlace simbólico: {}", "The package contains a symbolic link: {}", name),
                    t!("No se ha extraído por seguridad.", "It was not extracted, for safety."),
                ));
            }
            plan.push((i, safe_join(root, &rel)?));
        }
    }
    for (i, to) in plan {
        let f = a.by_index(i)?;
        mkparent(&to)?;
        if to.symlink_metadata().is_ok() {
            fs::remove_file(&to).at(&to)?;
        }
        let mut w = fs::File::create(&to).at(&to)?;
        let n = std::io::copy(&mut f.take(left + 1), &mut w).at(&to)?;
        if n > left {
            return Err(Error::user(
                t!("El paquete ocupa demasiado al descomprimirse.", "The package is too large once unpacked."),
                t!("El límite es {}.", "The limit is {}.", human(MAX_UNZIP)),
            ));
        }
        left -= n;
        out.push(to);
    }
    Ok(out)
}

pub fn zip_dir(root: &Path, prefix: &str, w: &mut zip::ZipWriter<fs::File>, skip: &dyn Fn(&Path) -> bool) -> Result<()> {
    let opt = zip::write::SimpleFileOptions::default().large_file(true);
    for p in walk(root) {
        let rel = p.strip_prefix(root).unwrap_or(&p);
        if skip(rel) {
            continue;
        }
        let name = format!("{prefix}{}", rel.to_string_lossy().replace('\\', "/"));
        w.start_file(name, opt)?;
        std::io::copy(&mut fs::File::open(&p).at(&p)?, w).at(&p)?;
    }
    Ok(())
}

pub fn free_space(p: &Path) -> Option<u64> {
    let mut p = p.to_path_buf();
    while !p.exists() {
        p = p.parent()?.to_path_buf();
    }
    let p = p.canonicalize().ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks.iter().filter(|d| p.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space())
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// (año, mes, día, hora, minuto, segundo) en UTC.
pub fn civil(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, if mp < 10 { mp + 3 } else { mp - 9 } as u32);
    let s = (secs % 86400) as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d, s / 3600, s / 60 % 60, s % 60)
}
/// El mismo instante, contado en la hora local del equipo.
pub fn local(secs: u64) -> u64 {
    let off = chrono::DateTime::from_timestamp(secs as i64, 0).map_or(0, |t| t.with_timezone(&chrono::Local).offset().local_minus_utc());
    secs.saturating_add_signed(off.into())
}
pub fn stamp() -> String {
    let (y, m, d, h, mi, s) = civil(local(now()));
    format!("{y:04}-{m:02}-{d:02}_{h:02}-{mi:02}-{s:02}")
}
pub fn ago(then: u64) -> String {
    if then == 0 {
        return t!("sin jugar", "never played");
    }
    let days = (local(now()) / 86400).saturating_sub(local(then) / 86400);
    match days {
        0 => t!("hoy", "today"),
        1 => t!("ayer", "yesterday"),
        2..=30 => t!("hace {} días", "{} days ago", days),
        31..=59 => t!("hace 1 mes", "1 month ago"),
        60..=364 => t!("hace {} meses", "{} months ago", days / 30),
        365..=729 => t!("hace 1 año", "1 year ago"),
        _ => t!("hace {} años", "{} years ago", days / 365),
    }
}
pub fn playtime(s: u64) -> String {
    match s {
        0..=59 => "0 min".into(),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("a:b/c. "), "a_b_c");
        assert_eq!(safe_name("../x"), "_x");
        assert_eq!(slug("Mi Año Ñu!"), "mi-ano-nu");
        assert_eq!(civil(1_798_156_800), (2026, 12, 25, 0, 0, 0));
    }
    #[test]
    fn joins() {
        let r = Path::new("/base");
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:\\x", "..\\x", "", "."] {
            assert!(safe_join(r, bad).is_err(), "{bad}");
        }
        assert_eq!(safe_join(r, "mods/a.jar").unwrap(), Path::new("/base/mods/a.jar"));
    }
}
