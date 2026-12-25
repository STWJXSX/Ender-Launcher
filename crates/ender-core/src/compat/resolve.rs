//! Resolutor: convierte "quiero esto" en un plan que se aplica entero o no se aplica.
use super::jar::{DepKind, JarInfo, read_jar};
use super::version::Check;
use super::{Entry, Env, Fix, Level, Problem, diagnose, known_name};
use crate::content::{self, Content, Item, Kind, base, modrinth};
use crate::instance::Instance;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use modrinth::Version;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum Goal {
    Install {
        project: String,
        version: Option<String>,
    },
    /// Actualizar o cambiar un fichero concreto a otra versión de su proyecto.
    Switch {
        file: String,
        version: Option<String>,
    },
    Fix(Fix),
    /// Resolver todo lo que se pueda.
    FixAll,
}
#[derive(Clone, Debug)]
pub struct Step {
    pub version: Version,
    pub title: String,
    pub icon: String,
    pub old_file: String,
    pub old_version: String,
    pub auto: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub enable: Vec<String>,
    pub disable: Vec<String>,
    pub use_managed_java: bool,
    /// Lo que no se ha podido resolver, explicado.
    pub unresolved: Vec<String>,
}
impl Plan {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.enable.is_empty() && self.disable.is_empty() && !self.use_managed_java
    }
    pub fn size(&self) -> u64 {
        self.steps.iter().filter_map(|s| s.version.file().ok()).map(|f| f.size).sum()
    }
    pub fn lines(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .steps
            .iter()
            .map(|s| {
                if s.old_file.is_empty() {
                    t!("Se instalará {} {}", "{} {} will be installed", s.title, s.version.version_number)
                } else {
                    t!("{}: de {} a {}", "{}: from {} to {}", s.title, s.old_version, s.version.version_number)
                }
            })
            .collect();
        v.extend(self.enable.iter().map(|f| t!("Se activará {}", "{} will be enabled", f)));
        v.extend(self.disable.iter().map(|f| t!("Se desactivará {}", "{} will be disabled", f)));
        if self.use_managed_java {
            v.push(t!("Se usará el Java que pide Minecraft", "The Java Minecraft asks for will be used"));
        }
        v
    }
}

struct Node {
    file: String,
    enabled: bool,
    info: JarInfo,
    project: String,
    version_id: String,
    old: Option<(String, String)>,
    new: Option<(Version, bool)>,
}
struct Solver<'a> {
    ctx: &'a Ctx,
    p: &'a Progress,
    env: Env,
    nodes: Vec<Node>,
    jars: HashMap<String, JarInfo>,
    /// (proyecto, versión) ya probados: corta los ciclos.
    tried: HashSet<(String, String)>,
    plan: Plan,
}

/// Dependencias cuyo id de mod no coincide con el nombre del proyecto.
fn known_project(id: &str) -> Option<&'static str> {
    Some(match id {
        "fabric" | "fabric-api" => "P7dR8mSH",
        i if i.starts_with("fabric-") && i.contains("-v") => "P7dR8mSH",
        "fabric-language-kotlin" => "Ha28R6CL",
        "cloth-config" | "cloth-config2" | "cloth_config" => "9s6osm5g",
        "yet_another_config_lib_v3" | "yet-another-config-lib" => "1eAoo2KR",
        "architectury" => "lhGA9TYQ",
        "modmenu" => "mOgUt4GM",
        "iris" => "YL57xq9U",
        "sodium" => "AANobbMI",
        "quilted_fabric_api" | "qsl" => "qvIfYCYJ",
        "kotlinforforge" => "ordsPcFz",
        _ => return None,
    })
}

impl Solver<'_> {
    fn entries(&self) -> Vec<Entry> {
        self.nodes.iter().map(|n| Entry { file: n.file.clone(), enabled: n.enabled, info: n.info.clone() }).collect()
    }
    async fn jar(&mut self, v: &Version) -> Result<JarInfo> {
        self.p.check()?;
        if let Some(j) = self.jars.get(&v.id) {
            return Ok(j.clone());
        }
        let path = content::store(self.ctx, v, self.p).await?;
        let j = crate::blocking(move || read_jar(&path)).await?;
        self.jars.insert(v.id.clone(), j.clone());
        Ok(j)
    }
    async fn versions(&self, project: &str) -> Result<Vec<Version>> {
        let mut v = modrinth::versions(self.ctx, project, self.env.loader.accepts(), &self.env.minecraft).await?;
        // Estables primero; dentro de cada grupo, las más nuevas.
        v.sort_by_key(Version::is_pre);
        Ok(v)
    }
    /// ¿Encaja este jar con lo que hay? `own`: exigir también lo que el propio jar pide.
    fn fits(&self, j: &JarInfo, skip: Option<usize>, own: bool) -> bool {
        let k = self.env.loader;
        if j.mods(k).is_empty() {
            return j.metas.is_empty() && !j.unreadable;
        }
        let mine = j.provided(k);
        let others: Vec<_> = self.nodes.iter().enumerate().filter(|(n, x)| Some(*n) != skip && x.enabled).map(|(_, x)| x).collect();
        for o in &others {
            for m in o.info.mods(k) {
                for d in &m.deps {
                    for (_, v) in mine.iter().filter(|p| p.0 == d.id) {
                        let c = d.req.check(v);
                        if (d.kind == DepKind::Required
                            && c == Check::No
                            && !others.iter().any(|x| x.info.provided(k).iter().any(|p| p.0 == d.id && d.req.check(p.1) != Check::No)))
                            || (d.kind == DepKind::Breaks && c == Check::Yes)
                        {
                            return false;
                        }
                    }
                }
            }
        }
        let built = self.env.builtin();
        for m in j.mods(k) {
            for d in &m.deps {
                let mut there = built.iter().filter(|b| b.0 == d.id).map(|b| d.req.check(&b.1)).peekable();
                if there.peek().is_some()
                    && ((d.kind == DepKind::Required && there.all(|c| c == Check::No))
                        || (d.kind == DepKind::Breaks && there.next() == Some(Check::Yes)))
                {
                    return false;
                }
                if own {
                    let there: Vec<_> = others.iter().flat_map(|o| o.info.provided(k)).filter(|p| p.0 == d.id).collect();
                    let bad = match d.kind {
                        DepKind::Required => !there.is_empty() && there.iter().all(|p| d.req.check(p.1) == Check::No),
                        DepKind::Breaks => there.iter().any(|p| d.req.check(p.1) == Check::Yes),
                        _ => false,
                    };
                    if bad {
                        return false;
                    }
                }
            }
        }
        true
    }
    /// La más nueva que cumpla todo; si no la hay, una que al menos no rompa a los demás.
    async fn choose(&mut self, project: &str, skip: Option<usize>, need: Option<&str>, relaxed: bool) -> Result<Option<Version>> {
        let list = self.versions(project).await?;
        for own in [true, false] {
            if !own && !relaxed {
                break;
            }
            for v in list.iter().take(12) {
                if self.tried.contains(&(project.into(), v.id.clone())) {
                    continue;
                }
                let j = self.jar(v).await?;
                let gives = need.is_none_or(|id| j.provided(self.env.loader).iter().any(|p| p.0 == id));
                if !gives && need.is_some() {
                    // El proyecto no trae ese mod: no merece la pena bajar más versiones.
                    if !j.metas.is_empty() && v.id == list[0].id {
                        return Ok(None);
                    }
                    continue;
                }
                if self.fits(&j, skip, own) {
                    return Ok(Some(v.clone()));
                }
            }
        }
        Ok(None)
    }
    async fn put(&mut self, v: Version, replace: Option<usize>, auto: bool) -> Result<()> {
        self.tried.insert((v.project_id.clone(), v.id.clone()));
        let info = self.jar(&v).await?;
        let file = fsx::safe_name(&v.file()?.filename);
        let old = replace.map(|n| self.nodes.remove(n));
        let auto = old.as_ref().and_then(|o| o.new.as_ref().map(|n| n.1)).unwrap_or(auto);
        let old = old.and_then(|o| o.old.or_else(|| o.new.is_none().then(|| (o.file.clone(), o.version_id.clone()))));
        self.nodes.push(Node {
            file,
            enabled: true,
            info,
            project: v.project_id.clone(),
            version_id: v.id.clone(),
            old,
            new: Some((v, auto)),
        });
        Ok(())
    }
    fn find(&self, file: &str) -> Option<usize> {
        self.nodes.iter().position(|n| base(&n.file) == base(file))
    }
    async fn project_for(&mut self, id: &str, wanted_by: &str) -> Result<Option<String>> {
        if let Some(p) = known_project(id) {
            return Ok(Some(p.into()));
        }
        // Primero lo que declara la web para ese mod; después, el propio id como nombre.
        let mut cand: Vec<String> = vec![];
        if let Some(n) = self.find(wanted_by) {
            let v = match &self.nodes[n].new {
                Some((v, _)) => Some(v.clone()),
                None if !self.nodes[n].version_id.is_empty() => modrinth::version(self.ctx, &self.nodes[n].version_id.clone()).await.ok(),
                None => None,
            };
            cand.extend(
                v.into_iter().flat_map(|v| v.dependencies).filter(|d| d.dependency_type != "incompatible").filter_map(|d| d.project_id),
            );
        }
        cand.extend([id.to_string(), id.replace('_', "-")]);
        cand.dedup();
        for c in cand {
            let Ok(list) = self.versions(&c).await else { continue };
            if let Some(v) = list.first() {
                let j = self.jar(v).await?;
                if j.provided(self.env.loader).iter().any(|p| p.0 == id) {
                    return Ok(Some(v.project_id.clone()));
                }
            }
        }
        Ok(None)
    }
    /// Dependencias que declara la web y el jar no menciona.
    async fn web_deps(&mut self) -> Result<()> {
        let mut done = HashSet::new();
        loop {
            let next = self
                .nodes
                .iter()
                .filter_map(|n| n.new.as_ref())
                .flat_map(|(v, _)| &v.dependencies)
                .filter(|d| d.dependency_type == "required")
                .filter_map(|d| d.project_id.clone())
                .find(|p| !done.contains(p) && !self.nodes.iter().any(|n| n.project == *p));
            let Some(project) = next else { return Ok(()) };
            done.insert(project.clone());
            let list = self.versions(&project).await?;
            let Some(first) = list.first() else { continue };
            let j = self.jar(first).await?;
            let k = self.env.loader;
            let here = j.mods(k).iter().any(|m| self.nodes.iter().any(|n| n.enabled && n.info.provided(k).iter().any(|p| p.0 == m.id)));
            if !here && let Some(v) = self.choose(&project, None, None, true).await? {
                self.put(v, None, true).await?;
            }
        }
    }

    async fn apply_fix(&mut self, fix: &Fix) -> Result<bool> {
        match fix {
            Fix::None => Ok(false),
            Fix::Enable(f) => {
                let Some(n) = self.find(f) else { return Ok(false) };
                self.nodes[n].enabled = true;
                self.plan.enable.push(f.clone());
                Ok(true)
            }
            Fix::Disable(f) => self.disable(f),
            Fix::KeepNewest { drop, .. } => {
                let mut any = false;
                for f in drop {
                    any |= self.disable(f)?;
                }
                Ok(any)
            }
            Fix::UseManagedJava => {
                let wanted = crate::meta::load_local(self.ctx, &self.env.minecraft).map_or(99, |v| v.java().major_version);
                let better = !self.plan.use_managed_java && self.env.java != wanted;
                self.plan.use_managed_java |= better;
                self.env.java = wanted;
                Ok(better)
            }
            Fix::Install { id, wanted_by } => {
                let Some(p) = self.project_for(id, wanted_by).await? else { return Ok(false) };
                // Puede estar ya, pero en una versión que no trae ese id.
                let at = self.nodes.iter().position(|n| n.project == p && n.enabled);
                match self.choose(&p, at, Some(id), true).await? {
                    Some(v) => self.put(v, at, true).await.map(|()| true),
                    None => Ok(false),
                }
            }
            Fix::Replace(f) => {
                let Some(n) = self.find(f).filter(|n| !self.nodes[*n].project.is_empty()) else { return Ok(false) };
                let p = self.nodes[n].project.clone();
                self.tried.insert((p.clone(), self.nodes[n].version_id.clone()));
                match self.choose(&p, Some(n), None, true).await? {
                    Some(v) => self.put(v, Some(n), false).await.map(|()| true),
                    None => Ok(false),
                }
            }
            Fix::ChangeDep { file, id, wanted_by } => {
                for (f, need) in [(file, Some(id.as_str())), (wanted_by, None)] {
                    let Some(n) = self.find(f).filter(|n| !self.nodes[*n].project.is_empty()) else { continue };
                    let p = self.nodes[n].project.clone();
                    self.tried.insert((p.clone(), self.nodes[n].version_id.clone()));
                    if let Some(v) = self.choose(&p, Some(n), need, false).await? {
                        return self.put(v, Some(n), false).await.map(|()| true);
                    }
                }
                Ok(false)
            }
            Fix::Separate { a, b } => {
                for f in [a, b] {
                    let Some(n) = self.find(f).filter(|n| !self.nodes[*n].project.is_empty()) else { continue };
                    let p = self.nodes[n].project.clone();
                    self.tried.insert((p.clone(), self.nodes[n].version_id.clone()));
                    if let Some(v) = self.choose(&p, Some(n), None, false).await? {
                        return self.put(v, Some(n), false).await.map(|()| true);
                    }
                }
                Ok(false)
            }
        }
    }
    fn disable(&mut self, f: &str) -> Result<bool> {
        let Some(n) = self.find(f).filter(|n| self.nodes[*n].enabled) else { return Ok(false) };
        self.nodes[n].enabled = false;
        self.plan.disable.push(f.into());
        Ok(true)
    }
    /// Arregla errores nuevos (o todos) hasta que no quede ninguno que se pueda.
    async fn settle(&mut self, ignore: &[Problem]) -> Result<()> {
        let mut dead: Vec<Fix> = vec![];
        for _ in 0..48 {
            self.p.check()?;
            let errs: Vec<Problem> =
                diagnose(&self.entries(), &self.env).into_iter().filter(|p| p.level == Level::Error && !ignore.contains(p)).collect();
            let Some(e) = errs.iter().find(|e| !dead.contains(&e.fix)) else {
                self.plan.unresolved = errs.iter().map(|e| format!("{} {}", e.title, e.detail)).collect();
                return Ok(());
            };
            if !self.apply_fix(&e.fix).await? {
                dead.push(e.fix.clone());
            }
        }
        Err(Error::user(
            t!("No se encuentra una combinación que funcione.", "No working combination was found."),
            t!("Prueba a actualizar los mods de uno en uno.", "Try updating the mods one at a time."),
        ))
    }
}

pub async fn plan(ctx: &Ctx, i: &Instance, goals: Vec<Goal>, p: &Progress) -> Result<Plan> {
    p.stage(t!("Comprobando compatibilidad", "Checking compatibility"));
    if i.loader.kind == crate::instance::LoaderKind::Vanilla {
        return Err(Error::user(
            t!("Vanilla no carga mods.", "Vanilla doesn't load mods."),
            t!("Elige un loader en la pestaña Versión.", "Pick a loader in the Version tab."),
        ));
    }
    // Sin origen conocido no se puede cambiar de versión. Sin red se sigue con lo que hay.
    let _ = content::identify(ctx, i).await;
    let c = Content::load(ctx, i);
    let (cx, ix) = (ctx.clone(), i.clone());
    let (scan, env) = crate::blocking(move || Ok((content::scan_mods(&cx, &ix), content::env(&cx, &ix)))).await?;
    let nodes = scan
        .into_iter()
        .map(|(file, x)| {
            let it = c.get(Kind::Mod, &file).cloned().unwrap_or_default();
            // Los bloqueados no se tocan: sin proyecto el resolutor no los cambia.
            Node {
                enabled: !file.ends_with(".disabled"),
                info: x.info,
                project: if it.locked { String::new() } else { it.project },
                version_id: it.version_id,
                file,
                old: None,
                new: None,
            }
        })
        .collect();
    let mut s = Solver { ctx, p, env, nodes, jars: HashMap::new(), tried: HashSet::new(), plan: Plan::default() };
    let before = diagnose(&s.entries(), &s.env);
    let mut all = false;
    for g in goals {
        match g {
            Goal::FixAll => all = true,
            Goal::Fix(f) => {
                if !s.apply_fix(&f).await? {
                    let why = before.iter().find(|p| p.fix == f).map(|p| format!("{} {}", p.title, p.detail)).unwrap_or_default();
                    s.plan.unresolved.push(match &f {
                        Fix::Install { id, .. } => t!(
                            "No hay ninguna versión de {} en Modrinth para {} {}.",
                            "Modrinth has no version of {} for {} {}.",
                            known_name(id),
                            i.loader.kind.label(),
                            i.minecraft
                        ),
                        _ => t!("No hay otra versión que encaje. {}", "No other version fits. {}", why),
                    });
                    return Ok(s.plan);
                }
            }
            Goal::Install { project, version } => {
                let at = s.nodes.iter().position(|n| n.project == project);
                let v = match version {
                    Some(id) => Some(modrinth::version(ctx, &id).await?),
                    None => s.choose(&project, at, None, true).await?,
                };
                match v {
                    Some(v) => s.put(v, at, false).await?,
                    None => {
                        return Err(Error::user(
                            t!("No hay versión para {} {}.", "No version for {} {}.", i.loader.kind.label(), i.minecraft),
                            t!("Elige otra instancia o cambia su versión.", "Pick another instance or change its version."),
                        ));
                    }
                }
            }
            Goal::Switch { file, version } => {
                let Some(n) = s.find(&file) else { continue };
                let project = s.nodes[n].project.clone();
                let v = match version {
                    Some(id) => Some(modrinth::version(ctx, &id).await?),
                    None => s.choose(&project, Some(n), None, true).await?,
                };
                if let Some(v) = v.filter(|v| v.id != s.nodes[n].version_id) {
                    s.put(v, Some(n), false).await?;
                }
            }
        }
    }
    s.web_deps().await?;
    // Los errores que ya estaban no bloquean una instalación que no los causa.
    s.settle(if all { &[] } else { &before }).await?;
    s.web_deps().await?;

    let mut ids: Vec<String> = s.nodes.iter().filter_map(|n| n.new.as_ref()).map(|(v, _)| v.project_id.clone()).collect();
    ids.dedup();
    let projects = if ids.is_empty() { vec![] } else { modrinth::projects(ctx, &ids).await.unwrap_or_default() };
    let mut plan = s.plan;
    for n in s.nodes {
        let Some((version, auto)) = n.new else { continue };
        let (old_file, old_id) = n.old.unwrap_or_default();
        if !old_id.is_empty() && old_id == version.id {
            continue;
        }
        let pr = projects.iter().find(|p| p.id == version.project_id);
        let old_version =
            c.get(Kind::Mod, &old_file).map(|x| x.version.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| base(&old_file).into());
        plan.steps.push(Step {
            title: pr.map(|p| p.title.clone()).or_else(|| n.info.first().map(|m| m.name.clone())).unwrap_or(n.file),
            icon: pr.and_then(|p| p.icon_url.clone()).unwrap_or_default(),
            version,
            old_file,
            old_version,
            auto,
        });
    }
    // Lo pedido va delante de lo que arrastra.
    plan.steps.sort_by_key(|s| s.auto);
    plan.disable.retain(|f| !plan.enable.contains(f));
    Ok(plan)
}

/// Aplica el plan entero. Si algo falla, `mods/` vuelve a como estaba.
pub async fn apply(ctx: &Ctx, i: &Instance, plan: &Plan, module: &str, p: &Progress) -> Result<()> {
    if plan.is_empty() {
        return Ok(());
    }
    p.stage(t!("Descargando mods", "Downloading mods"));
    let mut staged: Vec<(PathBuf, &Step)> = vec![];
    for s in &plan.steps {
        staged.push((content::store(ctx, &s.version, p).await?, s));
    }
    p.check()?;
    p.stage(t!("Instalando", "Installing"));
    let point = content::snapshot(ctx, i)?;
    let r = (|| -> Result<()> {
        let dir = i.mods_dir(ctx);
        let mut c = Content::load(ctx, i);
        for (src, s) in &staged {
            let f = s.version.file()?;
            let name = fsx::safe_name(&f.filename);
            let prev = c.get(Kind::Mod, &s.old_file).cloned();
            if !s.old_file.is_empty() {
                let o = fsx::safe_join(&dir, &s.old_file)?;
                std::fs::remove_file(&o).map_err(|source| Error::Io { path: o, source })?;
                c.drop(Kind::Mod, &s.old_file);
            }
            fsx::link_or_copy(src, &dir.join(&name))?;
            c.put(Item {
                kind: Kind::Mod,
                file: name,
                sha1: f.hashes.sha1.clone(),
                project: s.version.project_id.clone(),
                version_id: s.version.id.clone(),
                version: s.version.version_number.clone(),
                title: s.title.clone(),
                icon_url: s.icon.clone(),
                locked: false,
                auto: prev.as_ref().map_or(s.auto, |p| p.auto),
                module: prev.map(|p| p.module).unwrap_or_else(|| if s.auto { String::new() } else { module.into() }),
            });
        }
        for f in &plan.enable {
            content::set_enabled(ctx, i, Kind::Mod, f, true)?;
        }
        for f in &plan.disable {
            content::set_enabled(ctx, i, Kind::Mod, f, false)?;
        }
        if plan.use_managed_java {
            let mut x = crate::instance::load(ctx, &i.id)?;
            x.overrides.java_path = Some(String::new());
            x.save(ctx)?;
        }
        c.save(ctx, i)
    })();
    if let Err(e) = r {
        content::restore(ctx, i, &point)?;
        return Err(e);
    }
    Ok(())
}
