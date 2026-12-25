//! "Buscar el mod culpable": mitades, respetando dependencias, y al final todo como estaba.
use crate::compat::Entry;
use crate::compat::jar::DepKind;
use crate::content::{self, Kind, base};
use crate::instance::Instance;
use crate::{Ctx, Error, Result, fsx, t};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct State {
    pub original: Vec<String>,
    pub suspects: Vec<String>,
    pub testing: Vec<String>,
    pub round: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Test(State),
    /// Uno, o varios que no se pueden separar.
    Culprit(Vec<String>),
}
fn file(ctx: &Ctx, i: &Instance) -> std::path::PathBuf {
    i.dir(ctx).join("bisect.json")
}
pub fn current(ctx: &Ctx, i: &Instance) -> Option<State> {
    fsx::read_json(&file(ctx, i)).ok()
}
/// `set` más todo lo que necesita para cargar.
fn closure(all: &[Entry], set: &[String], i: &Instance) -> BTreeSet<String> {
    let k = i.loader.kind;
    let mut out: BTreeSet<String> = set.iter().cloned().collect();
    let mut todo: Vec<String> = set.to_vec();
    while let Some(f) = todo.pop() {
        let Some(e) = all.iter().find(|e| base(&e.file) == f) else { continue };
        for d in e.info.mods(k).iter().flat_map(|m| &m.deps).filter(|d| d.kind == DepKind::Required) {
            for p in all.iter().filter(|p| p.info.provided(k).iter().any(|x| x.0 == d.id)) {
                if out.insert(base(&p.file).into()) {
                    todo.push(base(&p.file).into());
                }
            }
        }
    }
    out
}
/// Elige qué probar: la mitad cuyo cierre deje fuera a algún sospechoso.
fn pick(all: &[Entry], suspects: &[String], i: &Instance) -> Option<BTreeSet<String>> {
    let h = suspects.len() / 2;
    let halves = [&suspects[..h], &suspects[h..]];
    let singles = suspects.iter().map(std::slice::from_ref);
    halves
        .into_iter()
        .chain(singles)
        .filter(|s| !s.is_empty())
        .map(|s| closure(all, s, i))
        .find(|c| suspects.iter().any(|s| !c.contains(s)))
}
fn apply(ctx: &Ctx, i: &Instance, on: &dyn Fn(&str) -> bool, only: &[String]) -> Result<()> {
    for (f, _) in content::scan_mods(ctx, i) {
        if only.iter().any(|o| o == base(&f)) {
            content::set_enabled(ctx, i, Kind::Mod, &f, on(base(&f)))?;
        }
    }
    Ok(())
}
pub fn start(ctx: &Ctx, i: &Instance) -> Result<Next> {
    let original: Vec<String> = content::scan_mods(ctx, i).into_iter().map(|s| s.0).filter(|f| !f.ends_with(".disabled")).collect();
    if original.len() < 2 {
        return Err(Error::user(
            t!("Hacen falta al menos dos mods activos.", "At least two enabled mods are needed."),
            t!("Con uno solo, desactívalo y prueba.", "With just one, disable it and try."),
        ));
    }
    step(ctx, i, State { suspects: original.clone(), original, testing: vec![], round: 0 })
}
pub fn answer(ctx: &Ctx, i: &Instance, failed: bool) -> Result<Next> {
    let mut s = current(ctx, i).ok_or_else(|| Error::Invalid(t!("No hay ninguna búsqueda en marcha.", "No search is running.")))?;
    s.suspects.retain(|f| s.testing.contains(f) == failed);
    step(ctx, i, s)
}
fn step(ctx: &Ctx, i: &Instance, mut s: State) -> Result<Next> {
    let all = content::entries(&content::scan_mods(ctx, i));
    let next = if s.suspects.len() > 1 { pick(&all, &s.suspects, i) } else { None };
    match next {
        Some(set) => {
            s.testing = set.into_iter().collect();
            s.round += 1;
            fsx::write_json(&file(ctx, i), &s)?;
            apply(ctx, i, &|f| s.testing.iter().any(|t| t == f), &s.original)?;
            Ok(Next::Test(s))
        }
        None => {
            let c = s.suspects.clone();
            stop(ctx, i)?;
            Ok(Next::Culprit(c))
        }
    }
}
/// Restaura el estado original.
pub fn stop(ctx: &Ctx, i: &Instance) -> Result<()> {
    if let Some(s) = current(ctx, i) {
        apply(ctx, i, &|_| true, &s.original)?;
        let _ = std::fs::remove_file(file(ctx, i));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::jar::tests::jar;
    use crate::instance::{Loader, LoaderKind};
    #[test]
    fn finds_it_and_restores() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(
            &c,
            Instance { name: "a".into(), loader: Loader { kind: LoaderKind::Fabric, version: "1".into() }, ..Default::default() },
        )
        .unwrap();
        for n in 0..9 {
            // Todos los pares dependen de m1.
            let dep = if n % 2 == 0 { r#","depends":{"m1":"*"}"# } else { "" };
            std::fs::write(
                i.mods_dir(&c).join(format!("m{n}.jar")),
                jar(&[("fabric.mod.json", format!(r#"{{"id":"m{n}","version":"1"{dep}}}"#).as_bytes())]),
            )
            .unwrap();
        }
        for bad in ["m6.jar", "m1.jar", "m3.jar"] {
            let mut n = start(&c, &i).unwrap();
            let mut rounds = 0;
            let who = loop {
                match n {
                    Next::Culprit(w) => break w,
                    Next::Test(s) => {
                        if s.testing.iter().any(|t| ["m0.jar", "m2.jar"].contains(&t.as_str())) {
                            assert!(i.mods_dir(&c).join("m1.jar").exists());
                        }
                        rounds += 1;
                        assert!(rounds < 12);
                        n = answer(&c, &i, s.testing.iter().any(|t| t == bad)).unwrap();
                    }
                }
            };
            assert_eq!(who, [bad]);
            assert_eq!(content::scan_mods(&c, &i).iter().filter(|f| !f.0.ends_with(".disabled")).count(), 9);
        }
    }
}
