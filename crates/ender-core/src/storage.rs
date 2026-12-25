//! Espacio en disco y limpieza de lo que ninguna instancia usa.
use crate::{Ctx, Result, content::Content, fsx, instance, meta};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// (categoría, bytes)
pub fn usage(ctx: &Ctx) -> Vec<(&'static str, u64)> {
    let p = &ctx.paths;
    vec![
        ("instances", fsx::dir_size(&p.instances())),
        ("versions", fsx::dir_size(&p.meta()) + fsx::dir_size(&p.libraries())),
        ("assets", fsx::dir_size(&p.assets())),
        ("java", fsx::dir_size(&p.java())),
        ("store", fsx::dir_size(&p.store())),
        ("cache", fsx::dir_size(&p.cache)),
    ]
}
fn used_versions(ctx: &Ctx) -> HashSet<String> {
    let mut out = HashSet::new();
    for i in instance::list(ctx) {
        let id = crate::launch::version_id(ctx, &i);
        if let Some(parent) = meta::load_local(ctx, &id).ok().and_then(|v| v.inherits_from) {
            out.insert(fsx::safe_name(&parent));
        }
        out.insert(fsx::safe_name(&i.minecraft));
        out.insert(fsx::safe_name(&id));
    }
    out
}
/// Todo lo que sobra, con su tamaño. No toca instancias, mundos ni Java.
pub fn unused(ctx: &Ctx) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    let used = used_versions(ctx);
    for e in std::fs::read_dir(ctx.paths.meta().join("versions")).into_iter().flatten().flatten() {
        if !used.contains(&*e.file_name().to_string_lossy()) {
            out.push((e.path(), fsx::dir_size(&e.path())));
        }
    }
    // Un mod del almacén sobra si su contenido no está en ninguna instancia.
    let kept: HashSet<u64> = instance::list(ctx)
        .iter()
        .flat_map(|i| Content::load(ctx, i).items.into_iter().map(|x| i.game_dir(ctx).join(x.kind.dir()).join(x.file)).collect::<Vec<_>>())
        .flat_map(|p| [p.clone(), PathBuf::from(format!("{}.disabled", p.display()))])
        .filter_map(|p| p.metadata().ok().map(|m| m.len()))
        .collect();
    for f in fsx::walk(&ctx.paths.store()) {
        let size = f.metadata().map_or(0, |m| m.len());
        if !kept.contains(&size) {
            out.push((f, size));
        }
    }
    for d in ["icons", "thumbs", "http"] {
        let d = ctx.paths.cache.join(d);
        let s = fsx::dir_size(&d);
        if s > 0 {
            out.push((d, s));
        }
    }
    out
}
fn wipe(p: &Path) -> bool {
    if p.is_dir() { std::fs::remove_dir_all(p).is_ok() } else { std::fs::remove_file(p).is_ok() }
}
/// Bytes liberados.
pub fn clean(ctx: &Ctx) -> Result<u64> {
    let freed = unused(ctx).into_iter().filter(|(p, _)| wipe(p)).map(|x| x.1).sum();
    fsx::mkdirs(&ctx.paths.cache.join("http"))?;
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleans_only_the_unused() {
        let (_t, ctx) = instance::tests::ctx();
        let i = instance::create(&ctx, instance::Instance { name: "A".into(), minecraft: "1.21.1".into(), ..Default::default() }).unwrap();
        for v in ["1.21.1", "1.8.9"] {
            fsx::write_atomic(&ctx.paths.version_jar(v), b"jar").unwrap();
        }
        fsx::write_atomic(&i.game_dir(&ctx).join("saves/M/level.dat"), b"x").unwrap();
        fsx::write_atomic(&ctx.paths.store().join("ab/abcd"), b"suelto").unwrap();
        assert_eq!(clean(&ctx).unwrap(), 9);
        assert!(ctx.paths.version_jar("1.21.1").exists() && !ctx.paths.version_jar("1.8.9").exists());
        assert!(i.game_dir(&ctx).join("saves/M/level.dat").exists());
        assert!(!ctx.paths.store().join("ab/abcd").exists());
    }
}
