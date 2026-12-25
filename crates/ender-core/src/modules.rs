//! Paquete de cliente: módulos por instancia, activables por separado.
//! Cada módulo se cubre con el primer mod del catálogo que exista para esa versión y loader.
use crate::compat::resolve::{self, Goal};
use crate::content::{self, Content, Kind, modrinth};
use crate::instance::Instance;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct Module {
    pub id: String,
    pub icon: String,
    pub es: [String; 2],
    pub en: [String; 2],
    pub projects: Vec<String>,
}
pub fn catalog() -> Vec<Module> {
    serde_json::from_str(include_str!("../data/modules.json")).unwrap_or_default()
}
#[derive(Clone, Debug)]
pub struct State {
    pub module: Module,
    pub file: String,
    pub on: bool,
    /// Mod que lo cubre.
    pub by: String,
}
pub fn states(ctx: &Ctx, i: &Instance) -> Vec<State> {
    let c = Content::load(ctx, i);
    let rows = content::rows(ctx, i, Kind::Mod, &i.mods_dir(ctx));
    catalog()
        .into_iter()
        .map(|module| {
            let r = rows.iter().find(|r| c.get(Kind::Mod, &r.file).is_some_and(|x| x.module.split(',').any(|m| m == module.id)));
            State {
                file: r.map(|r| r.file.clone()).unwrap_or_default(),
                on: r.is_some_and(|r| r.enabled),
                by: r.map(|r| r.item.title.clone()).unwrap_or_default(),
                module,
            }
        })
        .collect()
}
pub async fn set(ctx: &Ctx, i: &Instance, id: &str, on: bool, p: &Progress) -> Result<()> {
    let st = states(ctx, i).into_iter().find(|s| s.module.id == id).ok_or_else(|| Error::Invalid(id.into()))?;
    if !st.file.is_empty() {
        // Un mod puede cubrir varios módulos: solo se apaga cuando no queda ninguno.
        return content::set_enabled(ctx, i, Kind::Mod, &st.file, on).map(|_| ());
    }
    if !on {
        return Ok(());
    }
    let name = if crate::lang::english() { &st.module.en[0] } else { &st.module.es[0] };
    p.stage(t!("Buscando mod para {}", "Finding a mod for {}", name));
    for slug in &st.module.projects {
        p.check()?;
        let v = match modrinth::versions(ctx, slug, i.loader.kind.accepts(), &i.minecraft).await {
            Ok(v) => v,
            Err(Error::Http { status: 404, .. }) => continue,
            Err(e) => return Err(e),
        };
        let Some(first) = v.first() else { continue };
        // Si el usuario ya lo tenía, solo se marca.
        let mut c = Content::load(ctx, i);
        if let Some(x) =
            c.items.iter_mut().find(|x| x.kind == Kind::Mod && x.project == first.project_id && i.mods_dir(ctx).join(&x.file).exists())
        {
            x.module = if x.module.is_empty() { id.into() } else { format!("{},{id}", x.module) };
            return c.save(ctx, i);
        }
        let plan = resolve::plan(ctx, i, vec![Goal::Install { project: first.project_id.clone(), version: None }], p).await?;
        if plan.unresolved.is_empty() {
            return resolve::apply(ctx, i, &plan, id, p).await;
        }
    }
    Err(Error::user(
        t!("{} no está disponible para {} {}.", "{} isn't available for {} {}.", name, i.loader.kind.label(), i.minecraft),
        t!("Prueba con otra versión de Minecraft u otro loader.", "Try another Minecraft version or loader."),
    ))
}

/// Jars propios en `client-mods/`: se enlazan a la instancia con su interruptor.
pub fn own(ctx: &Ctx) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(ctx.paths.client_mods())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jar"))
        .collect();
    v.sort();
    v
}
pub fn own_on(ctx: &Ctx, i: &Instance, file: &str) -> bool {
    i.mods_dir(ctx).join(file).exists()
}
pub fn set_own(ctx: &Ctx, i: &Instance, file: &str, on: bool) -> Result<()> {
    let src = fsx::safe_join(&ctx.paths.client_mods(), file)?;
    let dst = fsx::safe_join(&i.mods_dir(ctx), file)?;
    if on {
        let info = crate::compat::jar::read_jar(&src)?;
        if info.mods(i.loader.kind).is_empty() {
            return Err(Error::user(
                t!("{} no es para {}.", "{} isn't for {}.", file, i.loader.kind.label()),
                t!("Actívalo en una instancia con su loader.", "Enable it in an instance with its loader."),
            ));
        }
        fsx::link_or_copy(&src, &dst)
    } else if dst.exists() {
        // El original sigue en client-mods/.
        std::fs::remove_file(&dst).map_err(|source| Error::Io { path: dst, source })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalog_is_valid() {
        let c = super::catalog();
        assert!(c.len() >= 8 && c.iter().all(|m| !m.projects.is_empty()));
    }
}
