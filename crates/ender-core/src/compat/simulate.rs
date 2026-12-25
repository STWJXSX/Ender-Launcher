//! "¿Puedo pasar a esta versión?" sin tocar nada.
use super::version::Check;
use crate::content::{self, Content, Kind, base, modrinth};
use crate::instance::{Instance, LoaderKind};
use crate::{Ctx, Progress, Result, t};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Missing,
    Doubt,
    Ready,
}
#[derive(Clone, Debug)]
pub struct Outcome {
    pub title: String,
    pub file: String,
    pub verdict: Verdict,
    pub note: String,
    pub version: Option<modrinth::Version>,
}

pub async fn simulate(ctx: &Ctx, i: &Instance, mc: &str, kind: LoaderKind) -> Result<Vec<Outcome>> {
    let _ = content::identify(ctx, i).await;
    let c = Content::load(ctx, i);
    let (cx, ix) = (ctx.clone(), i.clone());
    let scan = crate::blocking(move || Ok(content::scan_mods(&cx, &ix))).await?;
    let on: Vec<_> = scan.into_iter().filter(|s| !s.0.ends_with(".disabled")).collect();
    let hashes: Vec<_> = on.iter().map(|s| s.1.sha1.clone()).collect();
    let up = if hashes.is_empty() || kind == LoaderKind::Vanilla {
        Default::default()
    } else {
        modrinth::updates(ctx, &hashes, kind.accepts(), mc).await?
    };
    let mut out: Vec<Outcome> = on
        .into_iter()
        .map(|(file, x)| {
            let it = c.get(Kind::Mod, &file).cloned().unwrap_or_default();
            let meta = x.info.mods(kind).first();
            let title = Some(it.title.clone())
                .filter(|t| !t.is_empty())
                .or_else(|| x.info.first().map(|m| m.name.clone()))
                .unwrap_or_else(|| base(&file).into());
            let claims = meta.map(|m| {
                m.deps.iter().filter(|d| d.id == "minecraft").map(|d| d.req.check(mc)).fold(Check::Yes, |a, b| {
                    if a == Check::No || b == Check::No {
                        Check::No
                    } else if b == Check::Unknown {
                        b
                    } else {
                        a
                    }
                })
            });
            let (verdict, note, version) = match (up.get(&x.sha1), claims) {
                (Some(v), _) if v.id == it.version_id => {
                    (Verdict::Ready, t!("La versión que tienes ya sirve", "Your current version already works"), None)
                }
                (Some(v), _) if v.is_pre() => {
                    (Verdict::Doubt, t!("Solo hay una preliminar: {}", "Only a pre-release: {}", v.version_number), Some(v.clone()))
                }
                (Some(v), _) => (Verdict::Ready, v.version_number.clone(), Some(v.clone())),
                (None, _) if kind == LoaderKind::Vanilla => {
                    (Verdict::Missing, t!("Vanilla no carga mods", "Vanilla doesn't load mods"), None)
                }
                (None, Some(Check::Yes)) if it.project.is_empty() => (
                    Verdict::Doubt,
                    t!("No está en Modrinth, pero el jar dice que admite {}", "Not on Modrinth, but the jar claims to support {}", mc),
                    None,
                ),
                (None, Some(Check::Unknown)) => (Verdict::Doubt, t!("No se puede comprobar", "Can't be checked"), None),
                _ => (Verdict::Missing, t!("Sin versión para {} {}", "No version for {} {}", kind.label(), mc), None),
            };
            Outcome { title, file, verdict, note, version }
        })
        .collect();
    out.sort_by(|a, b| a.verdict.cmp(&b.verdict).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
    Ok(out)
}

/// Cambia la versión o el loader. Los mods sin versión se desactivan; "Deshacer" lo recupera todo.
pub async fn migrate(ctx: &Ctx, id: &str, mc: &str, kind: LoaderKind, lv: &str, p: &Progress) -> Result<()> {
    let i = crate::instance::load(ctx, id)?;
    p.stage(t!("Comprobando los mods", "Checking the mods"));
    let res = if i.loader.kind == LoaderKind::Vanilla { vec![] } else { simulate(ctx, &i, mc, kind).await? };
    // Todo descargado antes de tocar la instancia.
    p.stage(t!("Descargando mods", "Downloading mods"));
    for v in res.iter().filter_map(|r| r.version.as_ref()) {
        content::store(ctx, v, p).await?;
    }
    crate::loaders::ensure(ctx, kind, mc, lv, p, false).await?;
    p.check()?;
    let point = content::snapshot(ctx, &i)?;
    let r = async {
        let mut n = i.clone();
        n.minecraft = mc.into();
        n.loader = crate::instance::Loader { kind, version: lv.into() };
        n.save(ctx)?;
        let mut plan = super::resolve::Plan::default();
        let c = Content::load(ctx, &i);
        for o in res {
            let it = c.get(Kind::Mod, &o.file).cloned().unwrap_or_default();
            match (o.version, o.verdict) {
                (Some(version), _) => plan.steps.push(super::resolve::Step {
                    version,
                    title: o.title,
                    icon: it.icon_url,
                    old_file: o.file,
                    old_version: it.version,
                    auto: it.auto,
                }),
                (None, Verdict::Missing) => plan.disable.push(o.file),
                _ => {}
            }
        }
        super::resolve::apply(ctx, &n, &plan, "", p).await
    }
    .await;
    if let Err(e) = r {
        i.save(ctx)?;
        content::restore(ctx, &i, &point)?;
        return Err(e);
    }
    // apply() deja su propio punto, ya con la versión nueva: sobra.
    if let Some(l) = content::last_snapshot(ctx, &i).filter(|l| *l != point) {
        let _ = std::fs::remove_dir_all(l);
    }
    Ok(())
}
