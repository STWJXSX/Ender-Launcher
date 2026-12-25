//! Editor de instancia: contenido con diagnóstico, mundos, ajustes propios, registros y versión.
use crate::app::{Pick, Ui, choice, list, s};
use crate::g;
use crate::home::{diagnose, loader_choices, matches};
use crate::img::{Lazy, Src};
use ender_core::compat::resolve::{self, Goal, Plan};
use ender_core::compat::simulate::{self, Outcome, Verdict};
use ender_core::compat::{Fix, Level, Problem};
use ender_core::content::modrinth::{self, Version};
use ender_core::content::{self, Content, Kind, Update};
use ender_core::instance::{self, Instance, LoaderKind};
use ender_core::loaders::LoaderVersion;
use ender_core::{Ctx, Error, Result, auth, config, crash, fsx, java, launch, loaders, modules, packs, shots, t, watch, worlds};
use slint::Model;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct Edit {
    pub inst: Option<Instance>,
    rows: Vec<content::Row>,
    picked: HashSet<String>,
    pub problems: Vec<Problem>,
    world: String,
    lines: Vec<crash::Line>,
    log_len: (std::path::PathBuf, u64),
    log_timer: slint::Timer,
    identified: HashSet<String>,
    loaders: Vec<(LoaderKind, Vec<LoaderVersion>)>,
    asked: u32,
    /// Qué hacer con la versión elegida en el diálogo de versiones.
    versions: Vec<Version>,
    versions_of: String,
    notify: Option<notify::RecommendedWatcher>,
    watched: std::path::PathBuf,
    debounce: slint::Timer,
}
#[derive(Clone)]
pub struct Row {
    pub row: content::Row,
    level: i32,
    note: String,
    update: String,
    picked: bool,
}
pub fn model(u: &Rc<Ui>) -> Rc<Lazy<Row, g::Item>> {
    Lazy::new(u, |r: &Row, img| {
        let i = &r.row.item;
        g::Item {
            file: s(&r.row.file),
            title: s(&i.title),
            version: s(if i.version.is_empty() { fsx::human(r.row.size) } else { format!("{} · {}", i.version, fsx::human(r.row.size)) }),
            icon: img(&item_icon(&i.icon_url)),
            on: r.row.enabled,
            locked: i.locked,
            auto: i.auto,
            level: r.level,
            note: s(&r.note),
            update: s(&r.update),
            picked: r.picked,
            known: !i.project.is_empty(),
        }
    })
}
pub fn item_icon(url: &str) -> Src {
    if url.is_empty() { Src::Block("craft".into()) } else { Src::Url(url.into(), 64) }
}
pub fn world_model(u: &Rc<Ui>) -> Rc<Lazy<worlds::World, g::World>> {
    Lazy::new(u, |w: &worlds::World, img| {
        let last = if w.last_played == 0 { String::new() } else { format!(" · {}", fsx::ago(w.last_played)) };
        g::World {
            dir: s(&w.dir),
            name: s(&w.name),
            line: s(format!("{} · {}{last}", mode_name(&w.mode), w.version)),
            icon: img(&w.icon.clone().map_or_else(|| Src::Block("grass".into()), |p| Src::File(p, 64))),
        }
    })
}
fn level(l: Level) -> i32 {
    match l {
        Level::Error => 1,
        Level::Warning => 2,
        Level::Info => 3,
    }
}
fn env_text(i: &Instance) -> String {
    i.overrides
        .env
        .iter()
        .map(|(k, v)| if v.contains(' ') { format!("\"{k}={v}\"") } else { format!("{k}={v}") })
        .collect::<Vec<_>>()
        .join(" ")
}
/// Aviso útil sobre la memoria elegida: (nivel, texto).
pub fn memory_note(mb: u32, mods: usize) -> (i32, String) {
    let total = config::total_ram_mb();
    if total > 0 && mb > total * 3 / 4 {
        (
            2,
            t!(
                "Es casi toda la memoria del equipo ({} GB). El sistema puede quedarse sin ella.",
                "That's almost all of this computer's memory ({} GB). The system may run out.",
                total.div_ceil(1024)
            ),
        )
    } else if mb > 12288 {
        (2, t!("Más de 12 GB suele dar más tirones, no menos.", "More than 12 GB usually causes more stutter, not less."))
    } else if mods > 100 && mb < 6144 {
        (2, t!("Con {} mods conviene llegar a 6 GB.", "With {} mods, 6 GB is a better choice.", mods))
    } else if mods > 0 && mb < 2048 {
        (2, t!("Con mods conviene al menos 2 GB.", "With mods, use at least 2 GB."))
    } else {
        (0, String::new())
    }
}
pub async fn java_choices(u: &Rc<Ui>, auto: String) -> Vec<g::Choice> {
    let v = u.disk(java::detect).await;
    let mut out = vec![choice("", auto, "")];
    out.extend(v.iter().map(|j| choice(j.path.to_string_lossy(), format!("Java {}", j.major), format!("{} {}", j.vendor, j.version))));
    out
}

fn mode_name(m: &str) -> String {
    match m {
        "survival" => t!("Supervivencia", "Survival"),
        "creative" => t!("Creativo", "Creative"),
        "adventure" => t!("Aventura", "Adventure"),
        "spectator" => t!("Espectador", "Spectator"),
        "hardcore" => t!("Extremo", "Hardcore"),
        _ => t!("Modo desconocido", "Unknown mode"),
    }
}
impl Ui {
    pub fn editing(&self) -> Option<Instance> {
        self.ed.borrow().inst.clone()
    }
    pub fn edit(self: &Rc<Self>, id: &str, tab: &str) {
        let Ok(i) = instance::load(&self.ctx, id) else {
            self.toast(1, t!("Esa instancia ya no existe.", "That instance no longer exists."), "");
            return;
        };
        let e = self.edg();
        let same = e.get_id() == id;
        {
            let mut ed = self.ed.borrow_mut();
            ed.inst = Some(i);
            if !same {
                ed.picked.clear();
                ed.rows.clear();
                ed.problems.clear();
                ed.world.clear();
            }
        }
        if !same {
            self.m().items.set(vec![]);
            e.set_query("".into());
            e.set_filter("all".into());
            e.set_kind("mod".into());
            e.set_problems(list(vec![]));
        }
        if !tab.is_empty() {
            e.set_tab(tab.into());
        } else if !same {
            e.set_tab("content".into());
        }
        self.push_edit();
        self.app().set_page("edit".into());
        self.load_tab();
    }
    pub fn load_tab(self: &Rc<Self>) {
        match self.edg().get_tab().as_str() {
            "worlds" => self.load_worlds(),
            "logs" => self.load_log(),
            "version" => self.version_open(),
            "perf" => {
                self.load_perf();
                self.load_items();
            }
            _ => self.load_items(),
        }
    }
    pub fn push_edit_head(self: &Rc<Self>) {
        let e = self.edg();
        let id = e.get_id();
        if id.is_empty() {
            return;
        }
        let Some(i) = self.inst(&id) else { return };
        self.ed.borrow_mut().inst = Some(i);
        self.push_edit();
    }
    pub fn push_edit(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let e = self.edg();
        let cfg = self.ctx.settings();
        let o = &i.overrides;
        e.set_id(s(&i.id));
        e.set_name(s(&i.name));
        e.set_line(s(format!("Minecraft {} · {}", i.minecraft, i.loader_line())));
        let w = Rc::downgrade(self);
        e.set_icon(self.image(&self.icon_src(&i), move || {
            if let Some(u) = w.upgrade() {
                u.push_edit();
            }
        }));
        e.set_vanilla(i.loader.kind == LoaderKind::Vanilla);
        e.set_running(self.home.borrow().running.contains(&i.id));
        e.set_group(s(&i.group));
        e.set_profile(s(&i.profile));
        let acc = auth::Accounts::load(&self.ctx);
        let mut p = vec![choice("", t!("El que esté en uso ({})", "Whichever is in use ({})", acc.active), "")];
        p.extend(acc.profiles.iter().map(|p| choice(&p.name, &p.name, "")));
        e.set_profiles(list(p));
        e.set_pack(s(i.pack.as_ref().filter(|p| !p.project.is_empty()).map_or(String::new(), |p| {
            t!(
                "Versión {}. Al actualizar se conservan tus mundos, tus opciones y los mods que añadiste.",
                "Version {}. Updating keeps your worlds, options and the mods you added.",
                p.version_name
            )
        })));
        let mem = launch::effective_memory(&self.ctx, &i);
        e.set_memory(mem as i32);
        e.set_memory_max(config::total_ram_mb().max(4096) as i32);
        e.set_memory_own(o.memory_mb.is_some());
        let mods = self.home.borrow().sums.get(&i.id).map_or(0, |s| s.mods);
        let (l, n) = memory_note(mem, mods);
        e.set_memory_level(l);
        e.set_memory_note(s(n));
        e.set_java(s(o.java_path.clone().unwrap_or_else(|| cfg.game.java_path.clone())));
        e.set_java_own(o.java_path.is_some());
        e.set_jvm(s(o.jvm_args.clone().unwrap_or_else(|| cfg.game.jvm_args.clone()).trim()));
        e.set_jvm_own(o.jvm_args.is_some());
        e.set_gc(s(if o.gc.is_empty() { "auto" } else { &o.gc }));
        let win = o.window.unwrap_or(instance::Window { width: cfg.game.width, height: cfg.game.height, fullscreen: cfg.game.fullscreen });
        e.set_width(win.width as i32);
        e.set_height(win.height as i32);
        e.set_fullscreen(win.fullscreen);
        e.set_window_own(o.window.is_some());
        e.set_env(s(env_text(&i)));
        e.set_wrapper(s(&o.wrapper));
        e.set_pre(s(&o.pre_launch));
        e.set_post(s(&o.post_exit));
        e.set_gamemode(o.gamemode);
        e.set_mangohud(o.mangohud);
        e.set_gpu(o.discrete_gpu);
        e.set_scene(s(&i.look.scene));
        e.set_accent(s(&i.look.accent));
        e.set_icon_id(s(&i.look.icon));
        e.set_mc(s(&i.minecraft));
        e.set_loader(s(i.loader.kind.id()));
        e.set_lv(s(&i.loader.version));
        e.set_can_undo(content::last_snapshot(&self.ctx, &i).is_some());
    }
    /// Cambia un valor propio de la instancia. Vacío = volver al general.
    pub fn iset(self: &Rc<Self>, key: &str, v: &str) {
        let id = self.edg().get_id().to_string();
        let r = self.iset_in(&id, key, v);
        if self.ok(r).is_none() {
            return;
        }
        let Ok(i) = instance::load(&self.ctx, &id) else { return };
        if let Some(x) = self.home.borrow_mut().insts.iter_mut().find(|x| x.id == id) {
            *x = i.clone();
        }
        self.ed.borrow_mut().inst = Some(i);
        self.push_edit();
        match key {
            "name" | "group" | "icon" => {
                self.push_instances();
                self.push_slots();
                self.push_sel();
                self.push_targets();
            }
            "scene" | "accent" => self.push_sel(),
            "java_path" => {
                self.load_perf();
                self.load_items();
            }
            _ => {}
        }
    }
    fn iset_in(&self, id: &str, key: &str, v: &str) -> Result<()> {
        let mut i = instance::load(&self.ctx, id)?;
        let o = &mut i.overrides;
        let own = |v: &str| (!v.is_empty()).then(|| v.to_string());
        match key {
            "name" => {
                // Mientras se escribe puede quedar vacío: no se guarda hasta que valga.
                if instance::check_name(v.trim()).is_err() {
                    return Ok(());
                }
                i.name = v.trim().into();
            }
            "group" => i.group = v.trim().into(),
            "icon" => i.look.icon = v.into(),
            "scene" => i.look.scene = v.into(),
            "accent" => {
                if !v.is_empty() && ender_core::theme::parse_hex(v).is_none() {
                    return Err(Error::user(
                        t!("«{}» no es un color.", "“{}” isn't a color.", v),
                        t!("Escríbelo como #e6e3a4.", "Write it like #e6e3a4."),
                    ));
                }
                i.look.accent = v.into();
            }
            "profile" => i.profile = v.into(),
            "memory_mb" => o.memory_mb = v.parse::<f32>().ok().map(|m| m as u32),
            "java_path" => o.java_path = if v == "auto" { Some(String::new()) } else { own(v) },
            "jvm_args" => o.jvm_args = own(v).map(|v| v.trim().into()),
            "gc" => o.gc = if v == "auto" { String::new() } else { v.into() },
            "window" => {
                let p: Vec<u32> = v.split('x').map(|n| n.trim().parse().unwrap_or(0)).collect();
                o.window = (p.len() == 3).then(|| instance::Window { width: p[0], height: p[1], fullscreen: p[2] == 1 });
            }
            "env" => {
                o.env = launch::split_args(v)
                    .iter()
                    .filter_map(|p| p.split_once('='))
                    .filter(|p| !p.0.is_empty())
                    .map(|(a, b)| (a.into(), b.into()))
                    .collect()
            }
            "wrapper" => o.wrapper = v.into(),
            "pre_launch" => o.pre_launch = v.into(),
            "post_exit" => o.post_exit = v.into(),
            "gamemode" => o.gamemode = v == "true",
            "mangohud" => o.mangohud = v == "true",
            "discrete_gpu" => o.discrete_gpu = v == "true",
            _ => return Err(Error::Invalid(key.into())),
        }
        i.save(&self.ctx)
    }

    // --- Contenido -----------------------------------------------------------------

    fn kind(&self) -> Kind {
        Kind::parse(&self.edg().get_kind())
    }
    pub fn load_items(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let kind = self.kind();
        let client = self.edg().get_kind() == "client";
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let (rows, probs, mods, states, own) = u
                .disk(move |ctx| {
                    let rows = content::rows(ctx, &j, kind, &j.game_dir(ctx).join(kind.dir()));
                    let (p, n) = diagnose(ctx, &j);
                    let own: Vec<(String, bool)> = if client {
                        modules::own(ctx).into_iter().map(|f| (f.clone(), modules::own_on(ctx, &j, &f))).collect()
                    } else {
                        vec![]
                    };
                    (rows, p, n, if client { modules::states(ctx, &j) } else { vec![] }, own)
                })
                .await;
            if u.edg().get_id() != i.id.as_str() || u.kind() != kind {
                return;
            }
            let en = ender_core::lang::english();
            u.edg().set_modules(list(
                states
                    .into_iter()
                    .map(|m| {
                        let [name, text] = if en { m.module.en } else { m.module.es };
                        g::Module { id: s(m.module.id), icon: s(m.module.icon), name: s(name), text: s(text), on: m.on, by: s(m.by) }
                    })
                    .collect(),
            ));
            u.edg()
                .set_own_mods(list(own.into_iter().map(|(f, on)| g::Module { id: s(&f), name: s(f), on, ..Default::default() }).collect()));
            u.edg().set_problems(list(
                probs
                    .iter()
                    .map(|p| g::Problem { level: level(p.level), title: s(&p.title), detail: s(&p.detail), action: s(&p.fix_label) })
                    .collect(),
            ));
            let errors: Vec<String> = probs.iter().filter(|p| p.level == Level::Error).map(|p| p.title.clone()).collect();
            u.edg().set_errors(errors.len() as i32);
            let warnings = probs.iter().filter(|p| p.level == Level::Warning).count();
            u.home.borrow_mut().sums.insert(i.id.clone(), crate::home::Sum { mods, errors, warnings });
            {
                let mut ed = u.ed.borrow_mut();
                ed.problems = probs;
                ed.picked.retain(|f| rows.iter().any(|r| r.file == *f));
                ed.rows = rows;
            }
            u.push_items();
            u.push_edit();
            u.push_sel();
            u.identify(&i);
        });
    }
    /// Reconoce por hash los ficheros que no puso el launcher. Una vez por instancia y sesión.
    fn identify(self: &Rc<Self>, i: &Instance) {
        let unknown =
            self.ed.borrow().rows.iter().filter(|r| r.item.project.is_empty()).map(|r| r.file.clone()).collect::<Vec<_>>().join("|");
        if unknown.is_empty() || !self.ed.borrow_mut().identified.insert(format!("{}:{unknown}", i.id)) {
            return;
        }
        let (u, i) = (self.clone(), i.clone());
        self.go(async move {
            let (ctx, j) = (u.ctx.clone(), i.clone());
            if let Ok(true) = u.bg(async move { content::identify(&ctx, &j).await }).await {
                u.home.borrow_mut().updates.remove(&i.id);
                u.load_items();
                u.check_selected();
            }
        });
    }
    pub fn push_items(self: &Rc<Self>) {
        let e = self.edg();
        let id = e.get_id().to_string();
        let ups: Vec<Update> = self.home.borrow().updates.get(&id).cloned().unwrap_or_default();
        let kind = self.kind();
        let (q, filter) = (e.get_query().to_string(), e.get_filter().to_string());
        let ed = self.ed.borrow();
        let locked: HashSet<&str> = ed.rows.iter().filter(|r| r.item.locked).map(|r| r.item.file.as_str()).collect();
        let mine: Vec<&Update> = ups.iter().filter(|u| u.kind == kind && !locked.contains(u.file.as_str())).collect();
        e.set_updates(mine.len() as i32);
        let rows: Vec<Row> = ed
            .rows
            .iter()
            .map(|r| {
                let p = if kind == Kind::Mod { ed.problems.iter().find(|p| p.file == r.file && p.level != Level::Info) } else { None };
                Row {
                    level: p.map_or(0, |p| level(p.level)),
                    note: p.map(|p| p.title.clone()).unwrap_or_default(),
                    update: mine
                        .iter()
                        .find(|u| u.file == r.item.file)
                        .map(|u| format!("{} → {}", r.item.version, u.version.version_number))
                        .unwrap_or_default(),
                    picked: ed.picked.contains(&r.file),
                    row: r.clone(),
                }
            })
            .filter(|r| {
                matches(&format!("{} {}", r.row.item.title, r.row.file), &q)
                    && match filter.as_str() {
                        "on" => r.row.enabled,
                        "off" => !r.row.enabled,
                        "update" => !r.update.is_empty(),
                        "problem" => r.level > 0,
                        "auto" => r.row.item.auto,
                        _ => true,
                    }
            })
            .collect();
        e.set_picked(ed.picked.len() as i32);
        drop(ed);
        self.m().items.set(rows);
    }
    pub fn item_pick(self: &Rc<Self>, file: &str) {
        let mut ed = self.ed.borrow_mut();
        if !ed.picked.remove(file) {
            ed.picked.insert(file.into());
        }
        let (on, n) = (ed.picked.contains(file), ed.picked.len());
        drop(ed);
        self.edg().set_picked(n as i32);
        self.m().items.update(|r| {
            let hit = r.row.file == file;
            if hit {
                r.picked = on;
            }
            hit
        });
    }
    fn after_mods(self: &Rc<Self>) {
        self.load_items();
        self.check_selected();
        self.mark_have();
    }
    pub fn set_enabled(self: &Rc<Self>, files: Vec<String>, on: Option<bool>) {
        let Some(i) = self.editing() else { return };
        let kind = self.kind();
        let now: HashSet<String> = self.ed.borrow().rows.iter().filter(|r| r.enabled).map(|r| r.file.clone()).collect();
        let r = files.iter().try_for_each(|f| content::set_enabled(&self.ctx, &i, kind, f, on.unwrap_or(!now.contains(f))).map(|_| ()));
        self.ok(r);
        self.after_mods();
    }
    pub fn picked(&self) -> Vec<String> {
        self.ed.borrow().picked.iter().cloned().collect()
    }
    pub fn picked_none(self: &Rc<Self>) {
        self.ed.borrow_mut().picked.clear();
        self.push_items();
    }
    /// Quita ficheros y ofrece llevarse las dependencias que ya nadie usa.
    pub fn remove_items(self: &Rc<Self>, files: Vec<String>) {
        let Some(i) = self.editing() else { return };
        let kind = self.kind();
        let rows = self.ed.borrow().rows.clone();
        let name = |f: &String| rows.iter().find(|r| r.file == *f).map_or(f.clone(), |r| r.item.title.clone());
        let extra = if kind == Kind::Mod { content::orphans(&self.ctx, &i, &files) } else { vec![] };
        let title = if files.len() == 1 {
            t!("¿Quitar {}?", "Remove {}?", name(&files[0]))
        } else {
            t!("¿Quitar {} ficheros?", "Remove {} files?", files.len())
        };
        let lines = if files.len() > 1 { files.iter().map(&name).collect() } else { vec![] };
        let names: Vec<String> = extra.iter().map(&name).collect();
        self.confirm(title, t!("Van a la papelera.", "They go to the trash."), lines, &t!("Quitar", "Remove"), true, move |u| {
            let mut all = files;
            if u.app().get_dlg_check() {
                all.extend(extra);
            }
            let r = content::remove(&u.ctx, &i, kind, &i.game_dir(&u.ctx).join(kind.dir()), &all);
            u.ok(r);
            u.after_mods();
        });
        if !names.is_empty() {
            self.app().set_dlg_check(true);
            self.app().set_dlg_check_text(s(t!(
                "Quitar también lo que ya no hace falta: {}",
                "Also remove what's no longer needed: {}",
                names.join(", ")
            )));
        }
    }
    pub fn item_menu(self: &Rc<Self>, file: &str, at: &str) {
        let ed = self.ed.borrow();
        let Some(r) = ed.rows.iter().find(|r| r.file == file).cloned() else { return };
        drop(ed);
        let mut v =
            vec![("item.toggle", file, if r.enabled { t!("Desactivar", "Disable") } else { t!("Activar", "Enable") }, "check", false)];
        if !r.item.project.is_empty() {
            v.push(("item.open", file, t!("Ver en Explorar", "Show in Browse"), "explore", false));
            v.push(("item.versions", file, t!("Elegir versión", "Choose version"), "refresh", false));
            v.push((
                "item.lock",
                file,
                if r.item.locked { t!("Desbloquear versión", "Unlock version") } else { t!("Bloquear versión", "Lock version") },
                "lock",
                false,
            ));
        }
        v.push(("item.folder", file, t!("Abrir carpeta", "Open folder"), "folder", false));
        v.push(("item.remove", file, t!("Quitar", "Remove"), "trash", true));
        self.menu(at, v);
    }
    pub fn item_lock(self: &Rc<Self>, file: &str) {
        let Some(i) = self.editing() else { return };
        let mut c = Content::load(&self.ctx, &i);
        let kind = self.kind();
        if let Some(x) = c.items.iter_mut().find(|x| x.kind == kind && x.file == content::base(file)) {
            x.locked = !x.locked;
        }
        let r = c.save(&self.ctx, &i);
        self.ok(r);
        self.load_items();
    }
    pub fn item_row(&self, file: &str) -> Option<content::Row> {
        self.ed.borrow().rows.iter().find(|r| r.file == file).cloned()
    }
    pub fn item_versions(self: &Rc<Self>, file: &str) {
        let (Some(i), Some(r)) = (self.editing(), self.item_row(file)) else { return };
        let loaders: Vec<&'static str> = if self.kind() == Kind::Mod { i.loader.kind.accepts().to_vec() } else { vec![] };
        self.show_versions(
            t!("Versiones de {}", "Versions of {}", r.item.title),
            file.into(),
            r.item.version_id.clone(),
            async move |ctx: Ctx| modrinth::versions(&ctx, &r.item.project, &loaders, &i.minecraft).await,
        );
    }
    pub fn pack_versions(self: &Rc<Self>) {
        let Some(p) = self.editing().and_then(|i| i.pack) else { return };
        self.show_versions(t!("Versiones del modpack", "Modpack versions"), "pack".into(), p.version.clone(), async move |ctx: Ctx| {
            modrinth::versions(&ctx, &p.project, &[], "").await
        });
    }
    fn show_versions<F>(self: &Rc<Self>, title: String, of: String, now: String, get: impl FnOnce(Ctx) -> F)
    where
        F: Future<Output = Result<Vec<Version>>> + Send + 'static,
    {
        let a = self.app();
        a.set_dlg_title(s(title));
        a.set_dlg_busy(true);
        a.set_versions(list(vec![]));
        a.set_dialog("versions".into());
        let (u, f) = (self.clone(), get(self.ctx.clone()));
        self.go(async move {
            let r = u.bg(f).await;
            u.app().set_dlg_busy(false);
            match r {
                Ok(v) => {
                    u.app().set_versions(list(v.iter().map(|x| version_row(x, x.id == now)).collect()));
                    let mut ed = u.ed.borrow_mut();
                    (ed.versions, ed.versions_of) = (v, of);
                }
                Err(e) => {
                    u.app().set_dialog("".into());
                    u.fail(&e);
                }
            }
        });
    }
    pub fn versions_pick(self: &Rc<Self>, id: &str) {
        let (v, of) = {
            let ed = self.ed.borrow();
            (ed.versions.iter().find(|v| v.id == id).cloned(), ed.versions_of.clone())
        };
        let (Some(v), Some(i)) = (v, self.editing()) else { return };
        self.app().set_dialog("".into());
        if of == "pack" {
            self.pack_update(i, v);
        } else if self.kind() == Kind::Mod {
            self.plan(vec![Goal::Switch { file: of, version: Some(v.id) }], true);
        } else {
            self.replace_simple(of, v);
        }
    }
    /// Packs y shaders no tienen dependencias: se cambia el fichero sin más.
    fn replace_simple(self: &Rc<Self>, file: String, v: Version) {
        let (Some(i), Some(r)) = (self.editing(), self.item_row(&file)) else { return };
        let kind = self.kind();
        self.task(
            &format!("item:{}:{file}", i.id),
            t!("Cambiar {} a {}", "Change {} to {}", r.item.title, v.version_number),
            move |ctx, p| {
                let (i, v, r, file) = (i.clone(), v.clone(), r.clone(), file.clone());
                Box::pin(async move {
                    content::install_simple(&ctx, &i, kind, "", &v, &r.item.title, &r.item.icon_url, &p).await?;
                    if v.file()?.filename != content::base(&file) {
                        content::remove(&ctx, &i, kind, &i.game_dir(&ctx).join(kind.dir()), &[file])?;
                    }
                    Ok(String::new())
                })
            },
            |u, _| {
                if let Some(i) = u.editing() {
                    u.home.borrow_mut().updates.remove(&i.id);
                }
                u.after_mods();
            },
        );
    }
    fn pack_update(self: &Rc<Self>, i: Instance, v: Version) {
        let diff: Arc<Mutex<Option<packs::PackDiff>>> = Arc::default();
        let (d, j, w) = (diff.clone(), i.clone(), v.clone());
        self.task(
            &format!("pack:{}", i.id),
            t!("Comparar {} con {}", "Compare {} with {}", i.name, v.version_number),
            move |ctx, p| {
                let (d, i, v) = (d.clone(), j.clone(), w.clone());
                Box::pin(async move {
                    let x = packs::preview_update(&ctx, &i, &v, &p).await?;
                    *d.lock().unwrap_or_else(|e| e.into_inner()) = Some(x);
                    Ok(String::new())
                })
            },
            move |u, _| {
                let Some(d) = diff.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
                let mut lines = vec![format!("Minecraft {} · {}", d.minecraft, d.loader)];
                lines.extend(d.added.iter().map(|x| format!("+ {x}")));
                lines.extend(d.removed.iter().map(|x| format!("− {x}")));
                lines.extend(d.kept.iter().map(|x| t!("Se conserva {}", "Keeps {}", x)));
                let (i, v) = (i.clone(), v.clone());
                u.confirm(
                    t!("Actualizar a {}", "Update to {}", v.version_number),
                    t!("Tus mundos y opciones se conservan.", "Your worlds and options are kept."),
                    lines,
                    &t!("Actualizar", "Update"),
                    false,
                    move |u| {
                        let id = i.id.clone();
                        u.task(
                            &id,
                            t!("Actualizar {}", "Update {}", i.name),
                            move |ctx, p| {
                                let (i, v) = (i.clone(), v.clone());
                                Box::pin(async move { packs::update(&ctx, &i, &v, &p).await.map(|()| i.id) })
                            },
                            |u, id| {
                                u.home.borrow_mut().updates.remove(&id);
                                u.refresh();
                                u.load_tab();
                                u.toast(0, t!("Modpack actualizado.", "Modpack updated."), "");
                            },
                        );
                    },
                );
            },
        );
    }

    /// Calcula un plan y lo aplica; pregunta antes si arrastra algo más que lo pedido.
    pub fn plan(self: &Rc<Self>, goals: Vec<Goal>, ask: bool) {
        if let Some(i) = self.editing() {
            self.plan_for(i, goals, ask);
        }
    }
    pub fn plan_for(self: &Rc<Self>, i: Instance, goals: Vec<Goal>, ask: bool) {
        let out: Arc<Mutex<Option<Plan>>> = Arc::default();
        let (o, j, key) = (out.clone(), i.clone(), format!("plan:{}:{goals:?}", i.id));
        self.task(
            &key,
            t!("Calcular cambios en {}", "Work out changes for {}", i.name),
            move |ctx, p| {
                let (o, i, g) = (o.clone(), j.clone(), goals.clone());
                Box::pin(async move {
                    let x = resolve::plan(&ctx, &i, g, &p).await?;
                    *o.lock().unwrap_or_else(|e| e.into_inner()) = Some(x);
                    Ok(String::new())
                })
            },
            move |u, _| {
                // El cálculo no es una tarea que interese conservar en el panel.
                u.tasks.borrow_mut().retain(|t| t.state != 1 || !t.key.starts_with("plan:"));
                u.push_tasks();
                let Some(plan) = out.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
                if plan.is_empty() {
                    let why = plan.unresolved.join(" ");
                    if why.is_empty() {
                        u.toast(0, t!("No hay nada que cambiar.", "There's nothing to change."), "");
                    } else {
                        u.toast(1, t!("No hay una combinación que funcione.", "No combination works."), why);
                    }
                    return;
                }
                let simple = plan.steps.len() + plan.enable.len() + plan.disable.len() + usize::from(plan.use_managed_java) == 1
                    && plan.unresolved.is_empty();
                let i = i.clone();
                if simple && !ask {
                    u.apply_plan(i, plan);
                    return;
                }
                let size = plan.size();
                let text = if size > 0 {
                    t!("Descarga: {}. Se aplica todo o nada.", "Download: {}. It's all or nothing.", fsx::human(size))
                } else {
                    t!("Se aplica todo o nada.", "It's all or nothing.")
                };
                let (lines, bad) = (plan.lines(), plan.unresolved.clone());
                u.confirm(t!("Cambios en {}", "Changes to {}", i.name), text, lines, &t!("Aplicar", "Apply"), false, move |u| {
                    u.apply_plan(i, plan)
                });
                u.app().set_dlg_warnings(list(bad.iter().map(s).collect()));
            },
        );
    }
    fn apply_plan(self: &Rc<Self>, i: Instance, plan: Plan) {
        let title = match plan.steps.as_slice() {
            [x] => t!("Instalar {}", "Install {}", x.title),
            _ => t!("Aplicar cambios en {}", "Apply changes to {}", i.name),
        };
        let id = i.id.clone();
        self.task(
            &format!("apply:{id}:{title}"),
            title,
            move |ctx, p| {
                let (i, plan) = (i.clone(), plan.clone());
                Box::pin(async move { resolve::apply(&ctx, &i, &plan, "", &p).await.map(|()| i.id) })
            },
            |u, id| {
                u.home.borrow_mut().updates.remove(&id);
                u.after_mods();
                u.toast(0, t!("Cambios aplicados.", "Changes applied."), "");
            },
        );
    }
    pub fn fix(self: &Rc<Self>, n: usize) {
        let f = self.ed.borrow().problems.get(n).map(|p| p.fix.clone());
        if let Some(f) = f.filter(|f| *f != Fix::None) {
            self.plan(vec![Goal::Fix(f)], true);
        }
    }
    pub fn update_all(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let kind = self.kind();
        let ups: Vec<Update> = self
            .home
            .borrow()
            .updates
            .get(&i.id)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|x| x.kind == kind && self.item_row_base(&x.file).is_some_and(|r| !r.item.locked))
            .collect();
        if kind == Kind::Mod {
            let goals = ups
                .into_iter()
                .filter_map(|x| self.item_row_base(&x.file).map(|r| Goal::Switch { file: r.file, version: Some(x.version.id) }))
                .collect();
            self.plan(goals, true);
        } else {
            for x in ups {
                if let Some(r) = self.item_row_base(&x.file) {
                    self.replace_simple(r.file, x.version);
                }
            }
        }
    }
    fn item_row_base(&self, base: &str) -> Option<content::Row> {
        self.ed.borrow().rows.iter().find(|r| r.item.file == base).cloned()
    }
    pub fn item_update(self: &Rc<Self>, file: &str) {
        let (Some(i), Some(r)) = (self.editing(), self.item_row(file)) else { return };
        let up = self.home.borrow().updates.get(&i.id).and_then(|v| v.iter().find(|x| x.file == r.item.file).cloned());
        let Some(x) = up else { return };
        if self.kind() == Kind::Mod {
            self.plan(vec![Goal::Switch { file: file.into(), version: Some(x.version.id) }], false)
        } else {
            self.replace_simple(file.into(), x.version)
        }
    }
    pub fn check_updates(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        self.edg().set_checking(true);
        let u = self.clone();
        self.go(async move {
            let (ctx, j) = (u.ctx.clone(), i.clone());
            let r = u.bg(async move { content::check_updates(&ctx, &j).await }).await;
            u.edg().set_checking(false);
            if let Some(v) = u.ok(r) {
                if v.is_empty() {
                    u.toast(0, t!("Todo está al día.", "Everything is up to date."), "");
                }
                u.set_updates(&i.id, v);
            }
        });
    }
    pub fn undo_mods(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let Some(from) = content::last_snapshot(&self.ctx, &i) else { return };
        self.confirm(
            t!("¿Volver al estado anterior?", "Go back to the previous state?"),
            t!("La carpeta de mods quedará como antes del último cambio.", "The mods folder will be as it was before the last change."),
            vec![],
            &t!("Deshacer", "Undo"),
            false,
            move |u| {
                let r = content::restore(&u.ctx, &i, &from);
                if u.ok(r).is_some() {
                    u.home.borrow_mut().updates.remove(&i.id);
                    u.toast(0, t!("Mods restaurados.", "Mods restored."), "");
                }
                u.after_mods();
            },
        );
    }
    pub fn add_files(self: &Rc<Self>, files: Vec<std::path::PathBuf>) {
        let Some(i) = self.editing() else { return };
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let r = u.disk(move |ctx| content::import_files(ctx, &j, &files)).await;
            if let Some(n) = u.ok(r) {
                u.toast(
                    0,
                    if n == 1 { t!("1 fichero añadido.", "1 file added.") } else { t!("{} ficheros añadidos.", "{} files added.", n) },
                    "",
                );
            }
            u.after_mods();
        });
    }
    pub fn export_list(self: &Rc<Self>, md: bool) {
        if let Some(i) = self.editing() {
            self.copy(content::export_list(&self.ctx, &i, md));
        }
    }
    pub fn module(self: &Rc<Self>, ids: Vec<String>, on: bool) {
        let Some(i) = self.editing() else { return };
        self.task(
            &format!("module:{}:{}", i.id, ids.join(",")),
            if on {
                t!("Activar módulos en {}", "Enable modules in {}", i.name)
            } else {
                t!("Apagar módulos en {}", "Turn off modules in {}", i.name)
            },
            move |ctx, p| {
                let (i, ids) = (i.clone(), ids.clone());
                Box::pin(async move {
                    let many = ids.len() > 1;
                    let mut missing = vec![];
                    for id in &ids {
                        match modules::set(&ctx, &i, id, on, &p).await {
                            Err(e @ Error::User { .. }) if many => missing.push(e.explain().0),
                            r => r?,
                        }
                    }
                    Ok(missing.join(" "))
                })
            },
            |u, missing| {
                u.after_mods();
                if !missing.is_empty() {
                    u.toast(2, t!("Algunos módulos no existen para esta versión.", "Some modules don't exist for this version."), missing);
                }
            },
        );
        // El interruptor vuelve a su sitio hasta que el cambio sea real.
        let m = self.edg().get_modules();
        for n in 0..m.row_count() {
            if let Some(r) = m.row_data(n) {
                m.set_row_data(n, r);
            }
        }
    }
    pub fn client_own(self: &Rc<Self>, file: &str, on: bool) {
        if let Some(i) = self.editing() {
            let r = modules::set_own(&self.ctx, &i, file, on);
            self.ok(r);
            self.after_mods();
        }
    }
    /// Vigila `mods/` de la instancia elegida: un jar añadido a mano se analiza solo.
    pub fn watch_mods(self: &Rc<Self>, i: &Instance) {
        use notify::Watcher;
        let dir = i.mods_dir(&self.ctx);
        if self.ed.borrow().watched == dir {
            return;
        }
        let _ = fsx::mkdirs(&dir);
        let themes = self.ctx.paths.themes();
        let themes2 = themes.clone();
        let w = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            if e.kind.is_access() {
                return;
            }
            let theme = e.paths.iter().any(|p| p.starts_with(&themes2));
            crate::app::on_ui(move |u| u.files_changed(theme));
        });
        let Ok(mut w) = w else { return };
        let _ = w.watch(&dir, notify::RecursiveMode::NonRecursive);
        let _ = w.watch(&themes, notify::RecursiveMode::NonRecursive);
        let mut ed = self.ed.borrow_mut();
        (ed.notify, ed.watched) = (Some(w), dir);
    }
    fn files_changed(self: &Rc<Self>, theme: bool) {
        let w = Rc::downgrade(self);
        self.ed.borrow().debounce.start(slint::TimerMode::SingleShot, Duration::from_millis(400), move || {
            let Some(u) = w.upgrade() else { return };
            if theme {
                u.push_cfg();
            } else {
                u.check_selected();
                if u.app().get_page() == "edit" && u.edg().get_tab() == "content" {
                    u.load_items();
                }
            }
        });
    }

    // --- Mundos ----------------------------------------------------------------------

    pub fn load_worlds(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let world = self.ed.borrow().world.clone();
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let w2 = world.clone();
            let (w, b, quick, packs) = u
                .disk(move |ctx| {
                    let packs = if w2.is_empty() {
                        vec![]
                    } else {
                        content::dir_for(ctx, &j, Kind::DataPack, &w2)
                            .map(|d| content::rows(ctx, &j, Kind::DataPack, &d))
                            .unwrap_or_default()
                    };
                    (worlds::list(ctx, &j), worlds::backups(ctx, &j), launch::supports_quick_world(ctx, &j), packs)
                })
                .await;
            let e = u.edg();
            e.set_quick(quick);
            e.set_pack_world(s(w.iter().find(|x| x.dir == world).map(|x| x.name.as_str()).unwrap_or_default()));
            e.set_datapacks(list(
                packs.iter().map(|r| g::Item { file: s(&r.file), title: s(&r.item.title), ..Default::default() }).collect(),
            ));
            e.set_backups(list(
                b.iter()
                    .map(|b| g::Backup { file: s(&b.file), world: s(&b.world), line: s(format!("{} · {}", b.when, fsx::human(b.size))) })
                    .collect(),
            ));
            u.m().worlds.set(w);
        });
    }
    pub fn world_menu(self: &Rc<Self>, w: &str, at: &str) {
        self.menu(
            at,
            vec![
                ("world.packs", w, t!("Datapacks", "Data packs"), "cube", false),
                ("world.export", w, t!("Exportar .zip", "Export .zip"), "upload", false),
                ("world.folder", w, t!("Abrir carpeta", "Open folder"), "folder", false),
                ("world.delete", w, t!("Borrar", "Delete"), "trash", true),
            ],
        );
    }
    fn world_name(&self, dir: &str) -> String {
        let m = self.edg().get_worlds();
        (0..m.row_count()).filter_map(|n| m.row_data(n)).find(|w| w.dir == dir).map_or_else(|| dir.to_string(), |w| w.name.to_string())
    }
    fn world_task(
        self: &Rc<Self>,
        key: String,
        title: String,
        f: impl Fn(&Ctx, &Instance) -> Result<()> + Send + Sync + 'static,
        ok: String,
    ) {
        let Some(i) = self.editing() else { return };
        let f = Arc::new(f);
        self.task(
            &key,
            title,
            move |ctx, _| {
                let (i, f) = (i.clone(), f.clone());
                Box::pin(ender_core::blocking(move || f(&ctx, &i).map(|()| String::new())))
            },
            move |u, _| {
                u.load_worlds();
                u.toast(0, &ok, "");
            },
        );
    }
    /// Un mundo abierto no se puede copiar ni restaurar sin riesgo de estropearlo.
    fn world_closed(self: &Rc<Self>) -> bool {
        let run = self.editing().is_some_and(|i| watch::running(&self.ctx, &i.id).is_some());
        if run {
            self.toast(
                2,
                t!("El juego está abierto.", "The game is running."),
                t!("Ciérralo para tocar sus mundos sin estropearlos.", "Close it so its worlds aren't damaged."),
            );
        }
        !run
    }
    pub fn world_backup(self: &Rc<Self>, w: &str) {
        if self.world_closed() {
            let (n, w) = (self.world_name(w), w.to_string());
            self.world_task(
                format!("backup:{w}"),
                t!("Copia de {}", "Back up {}", n),
                move |c, i| worlds::backup(c, i, &w).map(|_| ()),
                t!("Copia guardada.", "Backup saved."),
            );
        }
    }
    pub fn world_export(self: &Rc<Self>, w: &str) {
        let (n, w) = (self.world_name(w), w.to_string());
        self.pick(Pick::Save(format!("{}.zip", fsx::safe_name(&n))), &["zip"], move |u, f| {
            let to = f[0].with_extension("zip");
            u.world_task(
                format!("wexport:{w}"),
                t!("Exportar {}", "Export {}", n),
                move |c, i| worlds::export(c, i, &w, &to),
                t!("Mundo exportado.", "World exported."),
            );
        });
    }
    pub fn world_import(self: &Rc<Self>) {
        self.pick(Pick::File, &["zip"], |u, f| {
            let f = f[0].clone();
            u.world_task(
                format!("wimport:{}", f.display()),
                t!("Importar mundo", "Import world"),
                move |c, i| worlds::import(c, i, &f, false),
                t!("Mundo importado.", "World imported."),
            );
        });
    }
    pub fn world_delete(self: &Rc<Self>, w: &str) {
        let (Some(i), true) = (self.editing(), self.world_closed()) else { return };
        let w = w.to_string();
        self.confirm(
            t!("¿Borrar {}?", "Delete {}?", self.world_name(&w)),
            t!("Irá a la papelera.", "It goes to the trash."),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let r = worlds::delete(&u.ctx, &i, &w);
                u.ok(r);
                u.load_worlds();
            },
        );
    }
    pub fn backup_restore(self: &Rc<Self>, file: &str, world: &str) {
        if !self.world_closed() {
            return;
        }
        let file = file.to_string();
        self.confirm(
            t!("¿Restaurar esta copia?", "Restore this backup?"),
            t!(
                "Sustituye el estado actual de {}. Antes se guarda otra copia.",
                "It replaces the current state of {}. Another backup is made first.",
                world
            ),
            vec![],
            &t!("Restaurar", "Restore"),
            true,
            move |u| {
                u.world_task(
                    format!("restore:{file}"),
                    t!("Restaurar copia", "Restore backup"),
                    move |c, i| worlds::restore(c, i, &file),
                    t!("Mundo restaurado.", "World restored."),
                );
            },
        );
    }
    pub fn backup_delete(self: &Rc<Self>, file: &str) {
        let Some(i) = self.editing() else { return };
        let file = file.to_string();
        self.confirm(
            t!("¿Borrar esta copia?", "Delete this backup?"),
            t!("Irá a la papelera.", "It goes to the trash."),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let r = fsx::safe_join(&i.dir(&u.ctx).join("backups"), &file).and_then(|p| fsx::trash(&p));
                u.ok(r);
                u.load_worlds();
            },
        );
    }
    pub fn world_packs(self: &Rc<Self>, w: &str) {
        self.ed.borrow_mut().world = w.into();
        self.load_worlds();
    }
    pub fn datapack_remove(self: &Rc<Self>, file: &str) {
        let Some(i) = self.editing() else { return };
        let w = self.ed.borrow().world.clone();
        let r = content::dir_for(&self.ctx, &i, Kind::DataPack, &w)
            .and_then(|d| content::remove(&self.ctx, &i, Kind::DataPack, &d, &[file.to_string()]));
        self.ok(r);
        self.load_worlds();
    }
    pub fn world_now(&self) -> String {
        self.ed.borrow().world.clone()
    }

    // --- Rendimiento --------------------------------------------------------------------

    pub fn load_perf(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let u = self.clone();
        self.go(async move {
            let v = java_choices(&u, t!("Automático", "Automatic")).await;
            let need = u.disk(move |ctx| content::env(ctx, &i).java).await;
            let e = u.edg();
            e.set_javas(list(v));
            e.set_java_note(s(t!(
                "Automático usa el Java que pide esta versión. Ahora: Java {}.",
                "Automatic uses the Java this version needs. Right now: Java {}.",
                need
            )));
        });
    }

    // --- Registros -----------------------------------------------------------------------

    pub fn load_log(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let src = self.edg().get_log_source().to_string();
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let (lines, reports, len) = u
                .disk(move |ctx| {
                    let reports = crash::reports(ctx, &j);
                    let file = crash::log_file(ctx, &j);
                    let text = if src == "live" || !reports.contains(&src) {
                        tail(&file, 2 << 20)
                    } else {
                        crash::read_report(ctx, &j, &src).unwrap_or_default()
                    };
                    let mut l = crash::lines(&text);
                    let extra = l.len().saturating_sub(5000);
                    l.drain(..extra);
                    let len = file.metadata().map_or(0, |m| m.len());
                    (l, reports, (file, len))
                })
                .await;
            let mut v = vec![choice("live", t!("Última partida", "Latest session"), "")];
            v.extend(reports.iter().map(|r| choice(r, r.trim_start_matches("crash-").trim_end_matches(".txt"), t!("Fallo", "Crash"))));
            let e = u.edg();
            if e.get_log_source() != "live" && !reports.iter().any(|r| *r == e.get_log_source().as_str()) {
                e.set_log_source("live".into());
            }
            if e.get_log_sources().row_count() != v.len() {
                e.set_log_sources(list(v));
            }
            {
                let mut ed = u.ed.borrow_mut();
                (ed.lines, ed.log_len) = (lines, len);
            }
            u.push_log();
            u.follow_log();
        });
    }
    /// Solo hay temporizador con la pestaña a la vista y el juego en marcha.
    fn follow_log(self: &Rc<Self>) {
        let ed = self.ed.borrow();
        if ed.log_timer.running() {
            return;
        }
        let w = Rc::downgrade(self);
        ed.log_timer.start(slint::TimerMode::Repeated, Duration::from_millis(700), move || {
            let Some(u) = w.upgrade() else { return };
            let e = u.edg();
            if u.app().get_page() != "edit" || e.get_tab() != "logs" || !e.get_running() {
                u.ed.borrow().log_timer.stop();
                return;
            }
            let (f, len) = u.ed.borrow().log_len.clone();
            if e.get_log_source() == "live" && f.metadata().map_or(0, |m| m.len()) != len {
                u.load_log();
            }
        });
    }
    pub fn push_log(&self) {
        let e = self.edg();
        let (q, min) = (e.get_log_query().to_lowercase(), e.get_log_level());
        let ed = self.ed.borrow();
        let v = ed
            .lines
            .iter()
            .filter(|l| i32::from(l.level) >= min && (q.is_empty() || l.text.to_lowercase().contains(&q)))
            .map(|l| g::Line { level: i32::from(l.level), text: s(&l.text) })
            .collect();
        e.set_log(list(v));
    }
    pub fn log_text(&self) -> String {
        crash::redact(&self.ed.borrow().lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"))
    }
    pub fn share(self: &Rc<Self>, text: String, done: impl Fn(&Rc<Ui>, &str) + 'static) {
        self.confirm(t!("¿Publicar este registro?", "Publish this log?"), t!("Se sube a mclo.gs y cualquiera con el enlace podrá leerlo. Antes se quitan tu usuario del sistema, tus rutas y las direcciones IP.", "It's uploaded to mclo.gs and anyone with the link can read it. Your system user name, paths and IP addresses are removed first."), vec![], &t!("Publicar", "Publish"), false, move |u| {
            u.task(
                "share",
                t!("Publicar registro", "Publish log"),
                move |ctx, p| {
                    let text = text.clone();
                    Box::pin(async move { p.guard(crash::share(&ctx, &text)).await })
                },
                move |u, link| {
                    u.clipboard(|c| c.set_text(link.clone()), t!("Enlace copiado: {}", "Link copied: {}", link));
                    done(u, &link);
                },
            );
        });
    }

    // --- Versión -------------------------------------------------------------------------

    pub fn version_open(self: &Rc<Self>) {
        let e = self.edg();
        e.set_to_mc(e.get_mc());
        e.set_to_loader(e.get_loader());
        e.set_to_lv(e.get_lv());
        e.set_sim_done(false);
        if let Some(i) = self.editing() {
            let kind = self.home.borrow().manifest.as_ref().and_then(|m| m.find(&i.minecraft).map(|v| v.kind.clone()));
            match kind.as_deref() {
                Some("snapshot") => self.app().set_new_snap(true),
                Some("old_beta" | "old_alpha") => self.app().set_new_old(true),
                _ => {}
            }
        }
        self.mc_list(false);
        self.version_loaders();
    }
    pub fn version_loaders(self: &Rc<Self>) {
        let e = self.edg();
        e.set_sim_done(false);
        e.set_loaders_busy(true);
        let mc = e.get_to_mc().to_string();
        let n = {
            let mut ed = self.ed.borrow_mut();
            ed.asked += 1;
            ed.asked
        };
        let u = self.clone();
        self.go(async move {
            let ctx = u.ctx.clone();
            let v = u.bg(async move { loaders::available(&ctx, &mc).await }).await;
            if u.ed.borrow().asked != n {
                return;
            }
            let e = u.edg();
            let mut c = vec![choice("vanilla", "Vanilla", "")];
            c.extend(v.iter().filter(|x| x.0 != LoaderKind::Vanilla && !x.1.is_empty()).map(|x| choice(x.0.id(), x.0.label(), "")));
            if !c.iter().any(|c| c.id == e.get_to_loader()) {
                e.set_to_loader("vanilla".into());
            }
            e.set_loader_list(list(c));
            e.set_loaders_busy(false);
            u.ed.borrow_mut().loaders = v;
            u.version_lv();
        });
    }
    pub fn version_lv(self: &Rc<Self>) {
        let e = self.edg();
        e.set_sim_done(false);
        let kind = LoaderKind::parse(&e.get_to_loader());
        let all = self.ed.borrow().loaders.iter().find(|l| l.0 == kind).map(|l| l.1.clone()).unwrap_or_default();
        let (mut v, best) = loader_choices(&all, false);
        let same = e.get_to_mc() == e.get_mc() && e.get_to_loader() == e.get_loader();
        if same && !e.get_lv().is_empty() && !v.iter().any(|c| c.id == e.get_lv()) {
            v.insert(0, choice(e.get_lv(), e.get_lv(), ""));
        }
        e.set_lv_list(list(v));
        e.set_to_lv(if same { e.get_lv() } else { s(best) });
    }
    pub fn simulate(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let e = self.edg();
        let (mc, kind) = (e.get_to_mc().to_string(), LoaderKind::parse(&e.get_to_loader()));
        e.set_sim_busy(true);
        let u = self.clone();
        self.go(async move {
            let (ctx, j, m) = (u.ctx.clone(), i.clone(), mc.clone());
            let r =
                u.bg(async move {
                    if j.loader.kind == LoaderKind::Vanilla { Ok(vec![]) } else { simulate::simulate(&ctx, &j, &m, kind).await }
                })
                .await;
            let e = u.edg();
            e.set_sim_busy(false);
            let Some(v) = u.ok(r) else { return };
            e.set_sim_text(s(sim_text(&v, &mc, kind)));
            e.set_sim(list(
                v.iter()
                    .map(|o| g::Sim {
                        title: s(&o.title),
                        note: s(&o.note),
                        level: match o.verdict {
                            Verdict::Missing => 1,
                            Verdict::Doubt => 2,
                            Verdict::Ready => 0,
                        },
                    })
                    .collect(),
            ));
            e.set_sim_done(true);
        });
    }
    pub fn version_apply(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        let e = self.edg();
        let (mc, kind, lv) = (e.get_to_mc().to_string(), LoaderKind::parse(&e.get_to_loader()), e.get_to_lv().to_string());
        let lv = if kind == LoaderKind::Vanilla { String::new() } else { lv };
        let to = format!("Minecraft {mc} · {} {lv}", kind.label());
        self.confirm(
            t!("¿Cambiar {}?", "Change {}?", i.name),
            t!(
                "Pasará a {}. Los mods sin versión se desactivan. Haz una copia de tus mundos si vas a una versión anterior.",
                "It moves to {}. Mods without a version get disabled. Back up your worlds if you're going to an older version.",
                to.trim()
            ),
            vec![],
            &t!("Cambiar", "Change"),
            false,
            move |u| {
                let id = i.id.clone();
                u.task(
                    &id,
                    t!("Cambiar {} a {}", "Change {} to {}", i.name, mc),
                    move |ctx, p| {
                        let (id, mc, lv) = (i.id.clone(), mc.clone(), lv.clone());
                        Box::pin(async move {
                            simulate::migrate(&ctx, &id, &mc, kind, &lv, &p).await?;
                            launch::install(&ctx, &instance::load(&ctx, &id)?, &p, false).await?;
                            Ok(id)
                        })
                    },
                    |u, id| {
                        u.home.borrow_mut().updates.remove(&id);
                        let u = u.clone();
                        let v = u.clone();
                        u.go(async move {
                            v.reload().await;
                            v.version_open();
                            v.load_items();
                            v.toast(0, t!("Versión cambiada.", "Version changed."), "");
                        });
                    },
                );
            },
        );
    }
    pub fn icon_file(self: &Rc<Self>) {
        let Some(i) = self.editing() else { return };
        self.pick(Pick::File, &["png", "jpg", "jpeg", "webp", "gif"], move |u, f| {
            let r = instance::set_icon(&u.ctx, &i.id, &f[0]);
            u.ok(r);
            u.imgs.borrow_mut().forget(&i.dir(&u.ctx).join("icon.png"));
            u.refresh();
        });
    }
    pub fn scene_file(self: &Rc<Self>, id: &str) {
        let id = id.to_string();
        self.pick(Pick::File, &["png", "jpg", "jpeg", "webp"], move |u, f| u.scene_from(id, f[0].clone()));
    }
    pub fn scene_from(self: &Rc<Self>, id: String, f: std::path::PathBuf) {
        let u = self.clone();
        self.go(async move {
            let j = id.clone();
            let r = u.disk(move |ctx| shots::use_as_scene(ctx, &j, &f)).await;
            if u.ok(r).is_some() {
                let p =
                    if id.is_empty() { u.ctx.paths.data.join("scene.jpg") } else { u.ctx.paths.instances().join(&id).join("scene.jpg") };
                u.imgs.borrow_mut().forget(&p);
                u.push_cfg();
                u.reload().await;
                u.toast(0, t!("Escena cambiada.", "Scene changed."), "");
            }
        });
    }
}
fn sim_text(v: &[Outcome], mc: &str, kind: LoaderKind) -> String {
    let n = |x: Verdict| v.iter().filter(|o| o.verdict == x).count();
    if v.is_empty() {
        t!("No hay mods que comprobar: puedes cambiar sin más.", "There are no mods to check: go ahead and change.")
    } else if kind == LoaderKind::Vanilla {
        t!("Vanilla no carga mods: los {} quedarán desactivados.", "Vanilla doesn't load mods: all {} will be disabled.", v.len())
    } else {
        t!(
            "{} de {} tienen versión para {} con {}. Sin versión: {}. Dudosos: {}.",
            "{} of {} have a version for {} with {}. Without one: {}. Unsure: {}.",
            n(Verdict::Ready),
            v.len(),
            mc,
            kind.label(),
            n(Verdict::Missing),
            n(Verdict::Doubt)
        )
    }
}
pub fn version_row(v: &Version, have: bool) -> g::Ver {
    let date = v.date_published.get(..10).unwrap_or_default();
    let games = if v.game_versions.len() > 3 {
        format!("{} – {}", v.game_versions[0], v.game_versions[v.game_versions.len() - 1])
    } else {
        v.game_versions.join(", ")
    };
    g::Ver {
        id: s(&v.id),
        name: s(&v.version_number),
        line: s([date, &games, &v.loaders.join(", ")].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ")),
        pre: v.is_pre(),
        have,
    }
}
fn tail(p: &std::path::Path, max: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut b = vec![];
    if let Ok(mut f) = std::fs::File::open(p) {
        let len = f.metadata().map_or(0, |m| m.len());
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(max)));
        let _ = f.take(max).read_to_end(&mut b);
    }
    String::from_utf8_lossy(&b).into_owned()
}
