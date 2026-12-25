//! Explorar Modrinth con el filtro de la instancia de destino.
use crate::app::{Ui, choice, list, s};
use crate::edit::{item_icon, version_row};
use crate::g;
use crate::img::{Lazy, Src};
use ender_core::compat::resolve::Goal;
use ender_core::content::modrinth::{self, PAGE, Project, Query, Version};
use ender_core::content::{self, Content, Kind};
use ender_core::instance::{Instance, LoaderKind};
use ender_core::{Error, packs, t, worlds};
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
pub struct Explore {
    cats: Vec<modrinth::Category>,
    on: BTreeSet<String>,
    have: HashSet<String>,
    /// Descarta respuestas de búsquedas ya superadas.
    asked: u32,
    opened: u32,
    offset: usize,
    project: Option<Project>,
    versions: Vec<Version>,
    typing: slint::Timer,
    pub loaded: bool,
}
#[derive(Clone)]
pub struct Hit {
    h: modrinth::Hit,
    have: bool,
}
fn count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => t!("{} mil", "{}K", n / 1_000),
        _ => format!("{} M", format!("{:.1}", n as f64 / 1e6).replace('.', if ender_core::lang::english() { "." } else { "," })),
    }
}
pub fn model(u: &Rc<Ui>) -> Rc<Lazy<Hit, g::Hit>> {
    Lazy::new(u, |x: &Hit, img| g::Hit {
        id: s(&x.h.project_id),
        title: s(&x.h.title),
        by: s(&x.h.author),
        text: s(x.h.description.replace('\n', " ")),
        downloads: s(count(x.h.downloads)),
        date: s(x.h.date_modified.get(..10).unwrap_or_default()),
        icon: img(&item_icon(x.h.icon_url.as_deref().unwrap_or_default())),
        have: x.have,
    })
}
/// Markdown a bloques de texto. El HTML se descarta: nada remoto se interpreta.
pub fn blocks(md: &str) -> Vec<(i32, String)> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut out: Vec<(i32, String)> = vec![];
    let (mut kind, mut text) = (0, String::new());
    let mut flush = |kind: i32, text: &mut String| {
        let t = text.trim();
        if !t.is_empty() {
            out.push((kind, t.to_string()));
        }
        text.clear();
    };
    for e in Parser::new_ext(md, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        match e {
            Event::Start(Tag::Heading { .. }) => {
                flush(kind, &mut text);
                kind = 1;
            }
            Event::Start(Tag::Item) => {
                flush(kind, &mut text);
                kind = 3;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                flush(kind, &mut text);
                kind = 4;
            }
            Event::End(TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock) => {
                flush(kind, &mut text);
                kind = 0;
            }
            Event::End(TagEnd::Paragraph | TagEnd::TableRow | TagEnd::TableHead) => flush(kind, &mut text),
            Event::End(TagEnd::TableCell) => text.push_str("   "),
            Event::Start(Tag::Image { .. }) => {}
            Event::Text(t) | Event::Code(t) => text.push_str(&t),
            Event::SoftBreak => text.push(' '),
            Event::HardBreak => text.push('\n'),
            _ => {}
        }
    }
    flush(kind, &mut text);
    out
}

impl Ui {
    pub fn push_targets(self: &Rc<Self>) {
        let h = self.home.borrow();
        let v: Vec<g::Choice> =
            h.insts.iter().map(|i| choice(&i.id, &i.name, format!("{} {}", i.minecraft, i.loader.kind.label()))).collect();
        drop(h);
        let e = self.exg();
        if !v.iter().any(|c| c.id == e.get_target()) {
            e.set_target(s(self.selected().map(|i| i.id).unwrap_or_default()));
        }
        let l = self.libg();
        if !v.iter().any(|c| c.id == l.get_servers_of()) {
            l.set_servers_of(s(self.selected().map(|i| i.id).unwrap_or_default()));
        }
        l.set_insts(list(v.clone()));
        e.set_targets(list(v));
    }
    pub fn target(&self) -> Option<Instance> {
        self.inst(&self.exg().get_target())
    }
    /// Al entrar en Explorar por primera vez o desde una instancia.
    pub fn explore(self: &Rc<Self>, target: &str, kind: &str) {
        let e = self.exg();
        let changed = (!target.is_empty() && e.get_target() != target) || (!kind.is_empty() && e.get_kind() != kind);
        if !target.is_empty() {
            e.set_target(target.into());
        }
        if !kind.is_empty() && kind != "client" {
            e.set_kind(kind.into());
        }
        e.set_open("".into());
        self.app().set_page("explore".into());
        if changed || !self.ex.borrow().loaded {
            self.ex.borrow_mut().on.clear();
            self.ex_kind();
        }
        self.mark_have();
    }
    pub fn ex_kind(self: &Rc<Self>) {
        self.ex.borrow_mut().on.clear();
        self.push_cats();
        self.push_worlds_choice();
        self.search(0);
        if self.ex.borrow().cats.is_empty() {
            let u = self.clone();
            self.go(async move {
                let ctx = u.ctx.clone();
                if let Ok(c) = u.bg(async move { modrinth::categories(&ctx).await }).await {
                    u.ex.borrow_mut().cats = c;
                    u.push_cats();
                }
            });
        }
    }
    pub fn push_worlds_choice(self: &Rc<Self>) {
        let e = self.exg();
        if e.get_kind() != "datapack" {
            return;
        }
        let v = self.target().map(|i| worlds::list(&self.ctx, &i)).unwrap_or_default();
        let now = self.world_now();
        let pick = v.iter().find(|w| w.dir == now).or(v.first()).map(|w| w.dir.clone()).unwrap_or_default();
        e.set_world(s(pick));
        e.set_worlds(list(v.iter().map(|w| choice(&w.dir, &w.name, "")).collect()));
    }
    fn push_cats(&self) {
        let kind = self.exg().get_kind().to_string();
        let ex = self.ex.borrow();
        // Modrinth cuelga los datapacks de las categorías de mods.
        let want = if kind == "datapack" { "mod" } else { &kind };
        let mut v: Vec<g::Cat> = ex
            .cats
            .iter()
            .filter(|c| c.project_type == want && c.header == "categories")
            .map(|c| g::Cat { id: s(&c.name), label: s(cat_name(&c.name)), on: ex.on.contains(&c.name) })
            .collect();
        v.sort_by_key(|c| c.label.to_lowercase());
        self.exg().set_cats(list(v));
    }
    pub fn ex_cat(self: &Rc<Self>, id: &str) {
        let mut ex = self.ex.borrow_mut();
        if !ex.on.remove(id) {
            ex.on.insert(id.into());
        }
        drop(ex);
        self.push_cats();
        self.search(0);
    }
    pub fn ex_type(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.ex.borrow().typing.start(slint::TimerMode::SingleShot, Duration::from_millis(300), move || {
            if let Some(u) = w.upgrade() {
                u.search(0);
            }
        });
    }
    pub fn ex_more(self: &Rc<Self>) {
        let n = self.ex.borrow().offset + PAGE;
        self.search(n);
    }
    pub fn search(self: &Rc<Self>, offset: usize) {
        let e = self.exg();
        let kind = e.get_kind().to_string();
        let i = self.target();
        let loaders = match (&i, kind.as_str()) {
            (Some(i), "mod") if i.loader.kind != LoaderKind::Vanilla => i.loader.kind.accepts().iter().map(|l| l.to_string()).collect(),
            _ => vec![],
        };
        let q = Query {
            text: e.get_query().trim().into(),
            minecraft: if kind == "modpack" { String::new() } else { i.map(|i| i.minecraft).unwrap_or_default() },
            kind,
            loaders,
            categories: self.ex.borrow().on.iter().cloned().collect(),
            sort: e.get_sort().into(),
            offset,
        };
        let n = {
            let mut ex = self.ex.borrow_mut();
            ex.asked += 1;
            ex.loaded = true;
            ex.asked
        };
        e.set_busy(true);
        e.set_error("".into());
        if offset == 0 {
            self.m().hits.set(vec![]);
            e.set_total("".into());
        }
        let u = self.clone();
        self.go(async move {
            let ctx = u.ctx.clone();
            let r = u.bg(async move { modrinth::search(&ctx, &q).await }).await;
            if u.ex.borrow().asked != n {
                return;
            }
            let e = u.exg();
            e.set_busy(false);
            match r {
                Ok(r) => {
                    let got = r.hits.len();
                    let have = u.ex.borrow().have.clone();
                    let v = r.hits.into_iter().map(|h| Hit { have: have.contains(&h.project_id), h }).collect();
                    u.ex.borrow_mut().offset = offset;
                    if offset == 0 {
                        u.m().hits.set(v)
                    } else {
                        u.m().hits.extend(v)
                    }
                    e.set_more((offset + got) < r.total_hits as usize && got > 0);
                    e.set_total(s(if r.total_hits == 1 {
                        t!("1 resultado", "1 result")
                    } else {
                        t!("{} resultados", "{} results", r.total_hits)
                    }));
                }
                Err(x) => {
                    let (a, b) = x.explain();
                    e.set_error(s(format!("{a} {b}")));
                    e.set_more(false);
                }
            }
        });
    }
    /// Marca lo que la instancia de destino ya tiene.
    pub fn mark_have(self: &Rc<Self>) {
        let have: HashSet<String> = if self.exg().get_kind() == "modpack" {
            self.home.borrow().insts.iter().filter_map(|i| i.pack.as_ref().map(|p| p.project.clone())).collect()
        } else {
            self.target()
                .map(|i| {
                    let g = i.game_dir(&self.ctx);
                    Content::load(&self.ctx, &i)
                        .items
                        .into_iter()
                        .filter(|x| {
                            x.kind == Kind::DataPack
                                || g.join(x.kind.dir()).join(&x.file).exists()
                                || g.join(x.kind.dir()).join(format!("{}.disabled", x.file)).exists()
                        })
                        .map(|x| x.project)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.m().hits.update(|h| {
            let on = have.contains(&h.h.project_id);
            std::mem::replace(&mut h.have, on) != on
        });
        self.exg().set_have(have.contains(self.exg().get_open().as_str()));
        self.ex.borrow_mut().have = have;
    }

    pub fn ex_open(self: &Rc<Self>, id: &str) {
        let e = self.exg();
        self.app().set_page("explore".into());
        e.set_open(id.into());
        e.set_tab("about".into());
        e.set_detail_busy(true);
        e.set_title("".into());
        e.set_text("".into());
        e.set_stats("".into());
        e.set_icon(Default::default());
        e.set_body(list(vec![]));
        e.set_links(list(vec![]));
        e.set_versions(list(vec![]));
        e.set_deps(list(vec![]));
        self.m().gallery.set(vec![]);
        self.mark_have();
        let n = {
            let mut ex = self.ex.borrow_mut();
            ex.opened += 1;
            ex.opened
        };
        let (u, id, i, kind) = (self.clone(), id.to_string(), self.target(), e.get_kind().to_string());
        self.go(async move {
            let ctx = u.ctx.clone();
            let r = u
                .bg(async move {
                    let p = modrinth::project(&ctx, &id).await?;
                    let (l, mc): (Vec<&str>, String) = match i {
                        Some(i) if p.project_type == "mod" && kind == "mod" => (i.loader.kind.accepts().to_vec(), i.minecraft),
                        Some(i) if p.project_type != "modpack" => (vec![], i.minecraft),
                        _ => (vec![], String::new()),
                    };
                    let v = modrinth::versions(&ctx, &p.id, &l, &mc).await?;
                    let ids: Vec<(String, String)> = v
                        .first()
                        .map(|v| {
                            v.dependencies.iter().filter_map(|d| d.project_id.clone().map(|p| (p, d.dependency_type.clone()))).collect()
                        })
                        .unwrap_or_default();
                    let names = if ids.is_empty() {
                        vec![]
                    } else {
                        modrinth::projects(&ctx, &ids.iter().map(|x| x.0.clone()).collect::<Vec<_>>()).await.unwrap_or_default()
                    };
                    let deps: Vec<(String, String, String)> =
                        ids.into_iter().filter_map(|(id, k)| names.iter().find(|n| n.id == id).map(|n| (id, n.title.clone(), k))).collect();
                    Ok::<_, Error>((p, v, deps))
                })
                .await;
            if u.ex.borrow().opened != n {
                return;
            }
            let e = u.exg();
            e.set_detail_busy(false);
            let Some((p, v, deps)) = u.ok(r) else {
                e.set_open("".into());
                return;
            };
            e.set_title(s(&p.title));
            e.set_text(s(&p.description));
            e.set_stats(s([
                t!("{} descargas", "{} downloads", count(p.downloads)),
                t!("actualizado {}", "updated {}", p.updated.get(..10).unwrap_or_default()),
                p.license.id.clone(),
            ]
            .join(" · ")));
            e.set_body(list(blocks(&p.body).into_iter().map(|(kind, x)| g::Doc { kind, text: s(x) }).collect()));
            let mut links = vec![choice(format!("https://modrinth.com/{}/{}", p.project_type, p.slug), "Modrinth", "")];
            for (l, n) in [
                (&p.source_url, t!("Código", "Source")),
                (&p.issues_url, t!("Fallos", "Issues")),
                (&p.wiki_url, t!("Guía", "Wiki")),
                (&p.discord_url, "Discord".into()),
            ] {
                if let Some(l) = l.as_ref().filter(|l| l.starts_with("https://")) {
                    links.push(choice(l, n, ""));
                }
            }
            e.set_links(list(links));
            let have: HashSet<String> =
                u.target().map(|i| Content::load(&u.ctx, &i).items.into_iter().map(|x| x.version_id).collect()).unwrap_or_default();
            e.set_versions(list(v.iter().map(|x| version_row(x, have.contains(&x.id))).collect()));
            e.set_deps(list(
                deps.into_iter()
                    .map(|(id, t, k)| {
                        let kind = match k.as_str() {
                            "required" => t!("Obligatoria", "Required"),
                            "optional" => t!("Opcional", "Optional"),
                            "incompatible" => t!("Incompatible", "Incompatible"),
                            _ => t!("Incluida", "Included"),
                        };
                        g::Dep { id: s(id), title: s(t), kind: s(kind) }
                    })
                    .collect(),
            ));
            u.m().gallery.set(p.gallery.iter().take(12).map(|g| Src::Remote(g.url.clone(), 568, 320)).collect());
            let w = Rc::downgrade(&u);
            let icon = item_icon(p.icon_url.as_deref().unwrap_or_default());
            let again = icon.clone();
            e.set_icon(u.image(&icon, move || {
                if let Some(u) = w.upgrade() {
                    let i = u.image(&again, || {});
                    u.exg().set_icon(i);
                }
            }));
            let mut ex = u.ex.borrow_mut();
            (ex.project, ex.versions) = (Some(p), v);
        });
    }
    pub fn ex_install(self: &Rc<Self>, id: &str, version: &str) {
        let e = self.exg();
        let kind = e.get_kind().to_string();
        let version = Some(version.to_string()).filter(|v| !v.is_empty());
        if kind == "modpack" {
            let id = id.to_string();
            self.task(
                &format!("pack:{id}"),
                t!("Instalar modpack", "Install modpack"),
                move |ctx, p| {
                    let (id, version) = (id.clone(), version.clone());
                    Box::pin(async move {
                        p.stage(t!("Buscando la versión", "Finding the version"));
                        let v = match version {
                            Some(v) => modrinth::version(&ctx, &v).await?,
                            None => {
                                let all = modrinth::versions(&ctx, &id, &[], "").await?;
                                all.iter().find(|v| !v.is_pre()).or(all.first()).cloned().ok_or_else(|| {
                                    Error::user(t!("Este modpack no tiene versiones.", "This modpack has no versions."), "")
                                })?
                            }
                        };
                        let icon = modrinth::project(&ctx, &id).await?.icon_url.unwrap_or_default();
                        packs::install_modrinth(&ctx, &v, &icon, &p).await.map(|i| i.id)
                    })
                },
                |u, id| u.created(&id, true),
            );
            return;
        }
        let Some(i) = self.target() else {
            self.toast_do(
                2,
                t!("Primero hace falta una instancia.", "You need an instance first."),
                "",
                &t!("Crear", "Create"),
                "create.open",
            );
            return;
        };
        if kind == "mod" {
            if i.loader.kind == LoaderKind::Vanilla {
                self.toast(
                    2,
                    t!("{} es vanilla y no carga mods.", "{} is vanilla and doesn't load mods.", i.name),
                    t!(
                        "Elige otra instancia o ponle un loader en Editar, Versión.",
                        "Pick another instance or give it a loader in Edit, Version."
                    ),
                );
                return;
            }
            self.plan_for(i, vec![Goal::Install { project: id.into(), version }], false);
            return;
        }
        let k = Kind::parse(&kind);
        let world = e.get_world().to_string();
        if k == Kind::DataPack && world.is_empty() {
            self.toast(
                2,
                t!("Los datapacks van dentro de un mundo.", "Data packs live inside a world."),
                t!("{} aún no tiene ninguno.", "{} doesn't have one yet.", i.name),
            );
            return;
        }
        let (id, j) = (id.to_string(), i.clone());
        self.task(
            &format!("get:{}:{id}", i.id),
            t!("Instalar en {}", "Install in {}", i.name),
            move |ctx, p| {
                let (id, i, world, version) = (id.clone(), j.clone(), world.clone(), version.clone());
                Box::pin(async move {
                    p.stage(t!("Buscando la versión", "Finding the version"));
                    let l: &[&str] = if k == Kind::DataPack { &["datapack"] } else { &[] };
                    let v = match version {
                        Some(v) => modrinth::version(&ctx, &v).await?,
                        None => modrinth::versions(&ctx, &id, l, &i.minecraft).await?.into_iter().next().ok_or_else(|| {
                            Error::user(
                                t!("No hay versión para Minecraft {}.", "There's no version for Minecraft {}.", i.minecraft),
                                t!("Prueba con otro.", "Try another one."),
                            )
                        })?,
                    };
                    let pr = modrinth::project(&ctx, &id).await?;
                    content::install_simple(&ctx, &i, k, &world, &v, &pr.title, pr.icon_url.as_deref().unwrap_or_default(), &p).await?;
                    Ok(pr.title)
                })
            },
            move |u, title| {
                u.toast(0, t!("{} instalado.", "{} installed.", title), "");
                u.mark_have();
                if u.app().get_page() == "edit" {
                    u.load_tab();
                }
                if k == Kind::Shader {
                    u.offer_iris(&i);
                }
            },
        );
    }
    /// Los shaders necesitan Iris (u Oculus): se ofrece si falta.
    fn offer_iris(self: &Rc<Self>, i: &Instance) {
        let mods = content::rows(&self.ctx, i, Kind::Mod, &i.mods_dir(&self.ctx));
        if mods.iter().any(|m| m.enabled && ["iris", "oculus", "optifine"].iter().any(|n| m.file.to_lowercase().contains(n))) {
            return;
        }
        if i.loader.kind == LoaderKind::Vanilla {
            self.toast(
                2,
                t!("Vanilla no carga shaders.", "Vanilla doesn't load shaders."),
                t!(
                    "Ponle Fabric a la instancia en Editar, Versión, e instala Iris.",
                    "Give the instance Fabric in Edit, Version, and install Iris."
                ),
            );
            return;
        }
        let project = if i.loader.kind == LoaderKind::Forge { "oculus" } else { "iris" };
        let name = if project == "iris" { "Iris" } else { "Oculus" };
        let i = i.clone();
        self.confirm(
            t!("Falta {}", "{} is missing", name),
            t!("Sin {} los shaders no se cargan.", "Shaders don't load without {}.", name),
            vec![],
            &t!("Instalar {}", "Install {}", name),
            false,
            move |u| u.plan_for(i, vec![Goal::Install { project: project.into(), version: None }], false),
        );
    }
}
fn cat_name(id: &str) -> String {
    let es = match id {
        "adventure" => "Aventura",
        "atmosphere" => "Atmósfera",
        "audio" => "Audio",
        "blocks" => "Bloques",
        "bloom" => "Resplandor",
        "cartoon" => "Dibujo animado",
        "challenging" => "Desafío",
        "colored-lighting" => "Luz de color",
        "combat" => "Combate",
        "core-shaders" => "Shaders del juego",
        "cursed" => "Raro",
        "decoration" => "Decoración",
        "economy" => "Economía",
        "entities" => "Criaturas",
        "environment" => "Entorno",
        "equipment" => "Equipamiento",
        "fantasy" => "Fantasía",
        "foliage" => "Vegetación",
        "fonts" => "Fuentes",
        "food" => "Comida",
        "game-mechanics" => "Mecánicas",
        "gui" => "Interfaz",
        "items" => "Objetos",
        "kitchen-sink" => "De todo",
        "library" => "Librería",
        "lightweight" => "Ligero",
        "locale" => "Idioma",
        "magic" => "Magia",
        "management" => "Gestión",
        "minigame" => "Minijuego",
        "mobs" => "Monstruos",
        "modded" => "Para mods",
        "models" => "Modelos",
        "multiplayer" => "Multijugador",
        "optimization" => "Optimización",
        "path-tracing" => "Trazado de rutas",
        "pbr" => "PBR",
        "quests" => "Misiones",
        "realistic" => "Realista",
        "reflections" => "Reflejos",
        "semi-realistic" => "Semirrealista",
        "shadows" => "Sombras",
        "simplistic" => "Sencillo",
        "social" => "Social",
        "storage" => "Almacenaje",
        "technology" => "Tecnología",
        "themed" => "Temático",
        "transportation" => "Transporte",
        "tweaks" => "Retoques",
        "utility" => "Utilidad",
        "vanilla-like" => "Tipo vanilla",
        "worldgen" => "Mundos",
        _ => "",
    };
    if es.is_empty() || ender_core::lang::english() {
        let mut c = id.replace('-', " ").chars().collect::<Vec<_>>();
        if let Some(f) = c.first_mut() {
            *f = f.to_ascii_uppercase();
        }
        return c.into_iter().collect();
    }
    es.into()
}
#[cfg(test)]
mod tests {
    #[test]
    fn markdown_without_html() {
        let b = super::blocks(
            "# Título\n\nHola **mundo** <script>x()</script> [enlace](https://a)\n\n- uno\n- dos\n\n```\ncódigo\n```\n<img src=x onerror=y>",
        );
        assert_eq!(b[0], (1, "Título".into()));
        assert!(b[1].1.starts_with("Hola mundo") && b[1].1.ends_with("enlace"));
        assert_eq!(b[2..4], [(3, "uno".into()), (3, "dos".into())]);
        assert_eq!(b[4], (4, "código".into()));
        assert!(!b.iter().any(|x| x.1.contains('<')));
    }
}
