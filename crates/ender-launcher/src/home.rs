//! Jugar e Instancias: selección, estado real, lanzar, crear, importar.
use crate::app::{Pick, Ui, choice, list, s};
use crate::g;
use crate::img::{BLOCKS, Lazy, SCENES, Src, decode, to_image};
use ender_core::compat::{self, Level};
use ender_core::content::{self, Update};
use ender_core::instance::{self, Instance, LoaderKind};
use ender_core::launch::{self, Quick};
use ender_core::loaders::{self, LoaderVersion};
use ender_core::{Error, auth, fsx, meta, packs, skin, t, watch};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

/// Lo que se sabe de los mods de una instancia.
#[derive(Clone, Debug, Default)]
pub struct Sum {
    pub mods: usize,
    pub errors: Vec<String>,
    pub warnings: usize,
}
#[derive(Default)]
pub struct Home {
    pub insts: Vec<Instance>,
    pub ready: HashSet<String>,
    pub running: HashSet<String>,
    pub sums: HashMap<String, Sum>,
    pub updates: HashMap<String, Vec<Update>>,
    folded: HashSet<String>,
    pub manifest: Option<meta::Manifest>,
    loaders: Vec<(LoaderKind, Vec<LoaderVersion>)>,
    asked: u32,
    pub foreign: Vec<packs::Foreign>,
    slot: u32,
    watch: slint::Timer,
    pub news_link: String,
    icon_file: Option<std::path::PathBuf>,
}
pub enum Row {
    Head { name: String, open: bool, count: usize },
    Inst { i: Box<Instance>, icon: Src, running: bool, ready: bool },
}
pub fn model(u: &Rc<Ui>) -> Rc<Lazy<Row, g::InstRow>> {
    Lazy::new(u, |r: &Row, img| match r {
        Row::Head { name, open, count } => {
            g::InstRow { head: true, name: s(name), open: *open, count: *count as i32, ..Default::default() }
        }
        Row::Inst { i, icon, running, ready } => g::InstRow {
            id: s(&i.id),
            name: s(&i.name),
            line: s(format!("Minecraft {} · {}", i.minecraft, i.loader_line())),
            icon: img(icon),
            last: s(if i.last_played == 0 { t!("Sin jugar", "Never played") } else { fsx::ago(i.last_played) }),
            time: s(if i.playtime_seconds == 0 { "—".into() } else { fsx::playtime(i.playtime_seconds) }),
            slot: i.slot as i32,
            running: *running,
            ready: *ready,
            ..Default::default()
        },
    })
}
fn natural(v: &str) -> Vec<u32> {
    v.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()
}
/// Minúsculas y sin tildes, para que buscar sea cómodo.
pub fn plain(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' => 'e',
            'í' | 'ì' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            c => c,
        })
        .collect()
}
pub fn matches(text: &str, query: &str) -> bool {
    let t = plain(text);
    plain(query).split_whitespace().all(|w| t.contains(w))
}
pub fn diagnose(ctx: &ender_core::Ctx, i: &Instance) -> (Vec<compat::Problem>, usize) {
    let e = content::entries(&content::scan_mods(ctx, i));
    let n = e.iter().filter(|e| e.enabled).count();
    let p = if i.loader.kind == LoaderKind::Vanilla { vec![] } else { compat::diagnose(&e, &content::env(ctx, i)) };
    (p, n)
}
fn summary(p: &[compat::Problem], mods: usize) -> Sum {
    Sum {
        mods,
        errors: p.iter().filter(|p| p.level == Level::Error).map(|p| p.title.clone()).collect(),
        warnings: p.iter().filter(|p| p.level == Level::Warning).count(),
    }
}

type Then = Box<dyn FnOnce(&Rc<Ui>)>;

impl Ui {
    pub fn inst(&self, id: &str) -> Option<Instance> {
        self.home.borrow().insts.iter().find(|i| i.id == id).cloned()
    }
    pub fn selected(&self) -> Option<Instance> {
        let id = self.ctx.settings().selected_instance;
        let h = self.home.borrow();
        h.insts.iter().find(|i| i.id == id).or(h.insts.iter().max_by_key(|i| (i.last_played, i.created))).cloned()
    }
    pub fn icon_src(&self, i: &Instance) -> Src {
        match i.look.icon.as_str() {
            "custom" => Src::File(i.dir(&self.ctx).join("icon.png"), 96),
            "" => Src::Block("grass".into()),
            b => Src::Block(b.into()),
        }
    }
    /// Relee las instancias del disco y repinta todo lo que depende de ellas.
    pub fn refresh(self: &Rc<Self>) {
        let u = self.clone();
        self.go(async move { u.reload().await });
    }
    pub async fn reload(self: &Rc<Self>) {
        let (insts, ready, running) = self
            .disk(|ctx| {
                let v = instance::list(ctx);
                let ready: HashSet<String> = v.iter().filter(|i| launch::installed(ctx, i)).map(|i| i.id.clone()).collect();
                let run: HashSet<String> = v.iter().filter(|i| watch::running(ctx, &i.id).is_some()).map(|i| i.id.clone()).collect();
                (v, ready, run)
            })
            .await;
        {
            let mut h = self.home.borrow_mut();
            (h.insts, h.ready, h.running) = (insts, ready, running);
        }
        self.push_home();
        self.track_running();
        self.check_selected();
    }
    pub fn push_home(self: &Rc<Self>) {
        self.push_instances();
        self.push_slots();
        self.push_sel();
        self.push_targets();
        self.push_edit_head();
    }
    /// Con un juego en marcha y la ventana abierta, mira una vez por segundo si ha terminado.
    fn track_running(self: &Rc<Self>) {
        let h = self.home.borrow();
        if h.running.is_empty() {
            h.watch.stop();
        } else if !h.watch.running() {
            let w = Rc::downgrade(self);
            h.watch.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
                let Some(u) = w.upgrade() else { return };
                let ids: Vec<String> = u.home.borrow().running.iter().cloned().collect();
                if ids.iter().any(|id| watch::running(&u.ctx, id).is_none()) {
                    u.refresh();
                }
            });
        }
    }

    pub fn push_instances(self: &Rc<Self>) {
        let a = self.app();
        let (q, sort) = (a.get_inst_query().to_string(), a.get_inst_sort().to_string());
        let h = self.home.borrow();
        let mut v: Vec<&Instance> =
            h.insts.iter().filter(|i| matches(&format!("{} {} {} {}", i.name, i.minecraft, i.loader.kind.label(), i.group), &q)).collect();
        match sort.as_str() {
            "last" => v.sort_by_key(|i| std::cmp::Reverse(i.last_played)),
            "time" => v.sort_by_key(|i| std::cmp::Reverse(i.playtime_seconds)),
            "version" => v.sort_by(|a, b| natural(&b.minecraft).cmp(&natural(&a.minecraft)).then_with(|| a.name.cmp(&b.name))),
            _ => v.sort_by_key(|i| plain(&i.name)),
        }
        let mut groups: Vec<String> = v.iter().map(|i| i.group.clone()).filter(|g| !g.is_empty()).collect();
        groups.sort_by_key(|g| plain(g));
        groups.dedup();
        let row = |i: &Instance| Row::Inst {
            icon: self.icon_src(i),
            running: h.running.contains(&i.id),
            ready: h.ready.contains(&i.id),
            i: Box::new(i.clone()),
        };
        let mut rows = vec![];
        for g in &groups {
            let inside: Vec<_> = v.iter().filter(|i| i.group == *g).collect();
            let open = !h.folded.contains(g) || !q.is_empty();
            rows.push(Row::Head { name: g.clone(), open, count: inside.len() });
            if open {
                rows.extend(inside.into_iter().map(|i| row(i)));
            }
        }
        let rest: Vec<_> = v.iter().filter(|i| i.group.is_empty()).collect();
        let none = t!("Sin grupo", "No group");
        if !groups.is_empty() && !rest.is_empty() {
            rows.push(Row::Head { name: none.clone(), open: !h.folded.contains(&none), count: rest.len() });
        }
        if groups.is_empty() || !h.folded.contains(&none) {
            rows.extend(rest.into_iter().map(|i| row(i)));
        }
        a.set_instance_count(h.insts.len() as i32);
        drop(h);
        self.m().inst.set(rows);
    }
    pub fn push_slots(self: &Rc<Self>) {
        let h = self.home.borrow();
        let v: Vec<(u32, Option<Instance>)> = (1..=9).map(|n| (n, h.insts.iter().find(|i| i.slot == n).cloned())).collect();
        drop(h);
        let w = Rc::downgrade(self);
        let v = v
            .into_iter()
            .map(|(n, i)| {
                let Some(i) = i else { return g::Slot { n: n as i32, ..Default::default() } };
                let w = w.clone();
                let icon = self.image(&self.icon_src(&i), move || {
                    if let Some(u) = w.upgrade() {
                        u.push_slots();
                    }
                });
                g::Slot { n: n as i32, id: s(&i.id), name: s(&i.name), icon }
            })
            .collect();
        self.app().set_slots(list(v));
    }
    fn state_of(&self, id: &str) -> &'static str {
        let h = self.home.borrow();
        if h.running.contains(id) {
            "running"
        } else if self.busy(id) {
            "busy"
        } else if h.sums.get(id).is_some_and(|s| !s.errors.is_empty()) {
            "problems"
        } else if h.ready.contains(id) {
            "play"
        } else {
            "install"
        }
    }
    pub fn push_progress(&self) {
        let a = self.app();
        let mut sel = a.get_sel();
        if sel.state != "busy" {
            return;
        }
        if let Some(t) = self.tasks.borrow().iter().find(|t| t.state == 0 && t.key == sel.id.as_str()) {
            let (d, n) = t.p.get();
            let pct = if n == 0 { -1.0 } else { ((d.min(n) as f32 / n as f32) * 100.0).floor() / 100.0 };
            let stage = s(t.p.stage_name());
            if pct != sel.pct || stage != sel.info_detail {
                (sel.pct, sel.info_detail) = (pct, stage);
                a.set_sel(sel);
            }
        }
    }
    pub fn push_sel(self: &Rc<Self>) {
        let a = self.app();
        let cfg = self.ctx.settings();
        let Some(i) = self.selected() else {
            let mut x = g::Sel { state: "none".into(), ..Default::default() };
            self.scene_into(&mut x, None);
            a.set_sel(x);
            self.push_theme();
            return;
        };
        let state = self.state_of(&i.id);
        let h = self.home.borrow();
        let sum = h.sums.get(&i.id).cloned().unwrap_or_default();
        let ups = h.updates.get(&i.id).map_or(0, Vec::len);
        drop(h);
        let mut line = vec![format!("Minecraft {}", i.minecraft), i.loader_line()];
        if i.loader.kind != LoaderKind::Vanilla {
            line.push(if sum.mods == 1 { t!("1 mod", "1 mod") } else { t!("{} mods", "{} mods", sum.mods) });
        } else {
            line.remove(1);
        }
        line.push(if i.last_played == 0 { t!("sin jugar", "never played") } else { t!("jugado {}", "played {}", fsx::ago(i.last_played)) });
        if cfg.look.show_playtime && i.playtime_seconds >= 60 {
            line.push(t!("{} en total", "{} in total", fsx::playtime(i.playtime_seconds)));
        }
        let review = t!("Revisar", "Review");
        let (level, title, detail, action, cmd) = match state {
            "running" => (
                0,
                t!("En ejecución", "Running"),
                t!("Puedes cerrar esta ventana sin afectar al juego.", "You can close this window without affecting the game."),
                String::new(),
                "",
            ),
            "busy" => (3, t!("Trabajando en ella", "Working on it"), a.get_sel().info_detail.to_string(), String::new(), ""),
            "problems" => (
                1,
                sum.errors[0].clone(),
                if sum.errors.len() > 1 { t!("Y {} más", "And {} more", sum.errors.len() - 1) } else { String::new() },
                review,
                "edit",
            ),
            _ if ups > 0 => (
                3,
                if ups == 1 {
                    t!("1 mod tiene actualización", "1 mod has an update")
                } else {
                    t!("{} mods tienen actualización", "{} mods have updates", ups)
                },
                t!("Todo compatible con {}", "Everything works with {}", i.minecraft),
                review,
                "edit",
            ),
            _ if sum.warnings > 0 => (
                2,
                if sum.warnings == 1 {
                    t!("1 aviso sobre los mods", "1 warning about the mods")
                } else {
                    t!("{} avisos sobre los mods", "{} warnings about the mods", sum.warnings)
                },
                t!("No impide jugar", "It doesn't stop you from playing"),
                review,
                "edit",
            ),
            "install" => (
                3,
                t!("Falta descargar el juego", "The game isn't downloaded yet"),
                t!("Se hace una sola vez.", "This happens only once."),
                String::new(),
                "",
            ),
            _ if sum.mods > 0 => (
                0,
                t!("Todo compatible", "Everything is compatible"),
                t!("Minecraft {} con {}", "Minecraft {} with {}", i.minecraft, i.loader.kind.label()),
                String::new(),
                "",
            ),
            _ => (0, t!("Lista para jugar", "Ready to play"), String::new(), String::new(), ""),
        };
        let mut x = g::Sel {
            id: s(&i.id),
            name: s(&i.name),
            line: s(line.join("  ·  ")),
            state: state.into(),
            pct: a.get_sel().pct,
            problems: sum.errors.len() as i32,
            info_level: level,
            info_title: s(title),
            info_detail: s(detail),
            info_action: s(action),
            info_cmd: cmd.into(),
            ..Default::default()
        };
        if state == "busy" && a.get_sel().state != "busy" {
            x.pct = -1.0;
        }
        self.scene_into(&mut x, Some(&i));
        a.set_sel(x);
        self.push_theme();
    }
    fn scene_into(self: &Rc<Self>, x: &mut g::Sel, i: Option<&Instance>) {
        let look = self.ctx.settings().look;
        let own = i.map(|i| i.look.scene.clone()).unwrap_or_default();
        let th = self.cfg.borrow().theme.clone();
        let theme_image = th.as_ref().and_then(|t| t.image.clone()).filter(|p| own.is_empty() && look.scene.is_empty() && p.exists());
        let id = if own.is_empty() { look.scene.clone() } else { own.clone() };
        x.dim = th.filter(|_| theme_image.is_some() && look.scene_dim == 0.0).map_or(look.scene_dim, |t| t.dim);
        let file = theme_image.or_else(|| {
            (id == "custom").then(|| match i {
                Some(i) if own == "custom" => i.dir(&self.ctx).join("scene.jpg"),
                _ => self.ctx.paths.data.join("scene.jpg"),
            })
        });
        if let Some(f) = file {
            let w = Rc::downgrade(self);
            x.custom = true;
            x.scene = self.image(&Src::File(f, 1600), move || {
                if let Some(u) = w.upgrade() {
                    u.push_sel();
                }
            });
            return;
        }
        // Una sola escena decodificada a la vez.
        let mut c = self.cfg.borrow_mut();
        if c.scene.0 != id || c.scene.1.size().width == 0 {
            let e = SCENES.iter().find(|e| e.0 == id).unwrap_or(&SCENES[0]);
            c.scene = (id, decode(e.1).map(|i| to_image(&i)).unwrap_or_default(), decode(e.2).map(|i| to_image(&i)).unwrap_or_default());
        }
        (x.scene, x.spark, x.sparks) = (c.scene.1.clone(), c.scene.2.clone(), true);
    }
    /// Diagnóstico y actualizaciones de la instancia elegida, sin bloquear nada.
    pub fn check_selected(self: &Rc<Self>) {
        let Some(i) = self.selected() else { return };
        self.watch_mods(&i);
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let sum = u.disk(move |ctx| diagnose(ctx, &j)).await;
            let sum = summary(&sum.0, sum.1);
            let old = u.home.borrow_mut().sums.insert(i.id.clone(), sum.clone());
            if old.is_none_or(|o| o.mods != sum.mods || o.errors != sum.errors || o.warnings != sum.warnings) {
                u.push_sel();
            }
            if sum.mods > 0 && !u.home.borrow().updates.contains_key(&i.id) {
                u.home.borrow_mut().updates.insert(i.id.clone(), vec![]);
                let (ctx, j) = (u.ctx.clone(), i.clone());
                if let Ok(v) = u.bg(async move { content::check_updates(&ctx, &j).await }).await {
                    u.set_updates(&i.id, v);
                }
            }
        });
    }
    pub fn set_updates(self: &Rc<Self>, id: &str, v: Vec<Update>) {
        self.home.borrow_mut().updates.insert(id.into(), v);
        self.push_sel();
        self.push_items();
    }
    pub fn select(self: &Rc<Self>, id: &str) {
        let r = self.ctx.update_settings(|s| s.selected_instance = id.into());
        self.ok(r);
        self.exg().set_target(id.into());
        self.libg().set_servers_of(id.into());
        self.ex.borrow_mut().loaded = false;
        self.push_sel();
        self.check_selected();
    }
    // --- Jugar -------------------------------------------------------------------

    pub fn install(self: &Rc<Self>, id: &str, deep: bool) {
        let Some(i) = self.inst(id) else { return };
        let title = if deep { t!("Reparar {}", "Repair {}", i.name) } else { t!("Instalar {}", "Install {}", i.name) };
        let j = i.clone();
        self.task(
            id,
            title,
            move |ctx, p| {
                let i = j.clone();
                Box::pin(async move { launch::install(&ctx, &i, &p, deep).await.map(|_| String::new()) })
            },
            move |u, _| {
                u.refresh();
                u.toast(
                    0,
                    if deep {
                        t!("{} está en orden.", "{} is in good shape.", i.name)
                    } else {
                        t!("{} está lista.", "{} is ready.", i.name)
                    },
                    "",
                );
            },
        );
    }
    pub fn play(self: &Rc<Self>, id: &str, quick: Quick, force: bool) {
        let Some(i) = self.inst(id) else {
            self.toast(1, t!("Esa instancia ya no existe.", "That instance no longer exists."), "");
            return;
        };
        if self.home.borrow().running.contains(id) || self.busy(id) {
            self.toast(3, t!("{} ya está en marcha.", "{} is already running.", i.name), "");
            return;
        }
        if auth::Accounts::load(&self.ctx).active().is_none() {
            let (id, u) = (id.to_string(), self.clone());
            u.ask_profile(move |u| u.play(&id, quick, force));
            return;
        }
        self.select(id);
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let (p, n) = u.disk(move |ctx| diagnose(ctx, &j)).await;
            let sum = summary(&p, n);
            let errors = sum.errors.len();
            u.home.borrow_mut().sums.insert(i.id.clone(), sum);
            if errors > 0 && !force {
                u.push_sel();
                u.edit(&i.id, "content");
                return;
            }
            let j = i.clone();
            let name = i.name.clone();
            u.task(
                &i.id,
                t!("Abrir {}", "Start {}", name),
                move |ctx, p| {
                    let (i, quick) = (j.clone(), quick.clone());
                    Box::pin(async move {
                        let job = launch::prepare(&ctx, &i, quick, &p).await?;
                        p.check()?;
                        p.stage(t!("Abriendo el juego", "Starting the game"));
                        ender_core::blocking(move || watch::spawn(&job)).await.map(|pid| pid.to_string())
                    })
                },
                |u, _| u.launched(),
            );
        });
    }
    fn launched(self: &Rc<Self>) {
        let how = self.ctx.settings().on_play;
        match how.as_str() {
            "close" if self.running_tasks() == 0 => {
                let _ = slint::quit_event_loop();
            }
            "close" | "minimize" => {
                slint::ComponentHandle::window(&self.win).set_minimized(true);
                self.refresh();
            }
            _ => self.refresh(),
        }
    }
    pub fn stop(self: &Rc<Self>, id: &str) {
        let Some(i) = self.inst(id) else { return };
        let id = id.to_string();
        self.confirm(
            t!("¿Detener {}?", "Stop {}?", i.name),
            t!(
                "El mundo abierto se guarda si el juego responde. Lo más seguro es salir desde el propio juego.",
                "The open world is saved if the game responds. Quitting from the game itself is safest."
            ),
            vec![],
            &t!("Detener", "Stop"),
            true,
            move |u| {
                let u = u.clone();
                let v = u.clone();
                u.go(async move {
                    let r = v.disk(move |ctx| watch::stop(ctx, &id)).await;
                    v.ok(r);
                    tokio::time::sleep(Duration::ZERO).await;
                    v.reload().await;
                });
            },
        );
    }

    // --- Crear -------------------------------------------------------------------

    pub fn create_open(self: &Rc<Self>, slot: &str) {
        let a = self.app();
        let free = {
            let mut h = self.home.borrow_mut();
            h.slot = slot.parse().unwrap_or(0);
            h.icon_file = None;
            if h.slot == 0 {
                h.slot = (1..=9).find(|n| !h.insts.iter().any(|i| i.slot == *n)).unwrap_or(0);
            }
            (1..)
                .map(|n| if n == 1 { t!("Nueva instancia", "New instance") } else { t!("Nueva instancia {}", "New instance {}", n) })
                .find(|n| !h.insts.iter().any(|i| i.name == *n))
                .unwrap_or_default()
        };
        a.set_new_name(s(free));
        a.set_new_loader("vanilla".into());
        a.set_new_scene(s(if self.ctx.settings().look.scene.is_empty() || self.ctx.settings().look.scene == "custom" {
            "end".into()
        } else {
            self.ctx.settings().look.scene
        }));
        a.set_dlg_error("".into());
        self.set_new_icon("grass");
        a.set_dialog("create".into());
        self.mc_list(true);
    }
    pub fn set_new_icon(self: &Rc<Self>, id: &str) {
        self.app().set_new_icon(s(id));
        let im = self.image(&Src::Block(id.into()), || {});
        self.app().set_new_icon_img(im);
    }
    /// Lista de versiones de Minecraft según las casillas. `pick` elige la última estable.
    pub fn mc_list(self: &Rc<Self>, pick: bool) {
        let u = self.clone();
        self.go(async move {
            if u.home.borrow().manifest.is_none() {
                let ctx = u.ctx.clone();
                match u.bg(async move { meta::Manifest::get(&ctx).await }).await {
                    Ok(m) => u.home.borrow_mut().manifest = Some(m),
                    Err(e) => {
                        let (a, b) = e.explain();
                        u.app().set_dlg_error(s(format!("{a} {b}")));
                        return;
                    }
                }
            }
            let a = u.app();
            let (snap, old) = (a.get_new_snap(), a.get_new_old());
            let (v, latest) = {
                let h = u.home.borrow();
                let Some(m) = h.manifest.as_ref() else { return };
                let v: Vec<g::Choice> = m
                    .versions
                    .iter()
                    .filter(|v| match v.kind.as_str() {
                        "release" => true,
                        "snapshot" => snap,
                        _ => old,
                    })
                    .map(|v| choice(&v.id, &v.id, v.release_time.get(..10).unwrap_or_default()))
                    .collect();
                (v, m.latest.release.clone())
            };
            let cur = a.get_new_mc();
            let keep = !pick && v.iter().any(|c| c.id == cur);
            a.set_mc_list(list(v));
            if !keep && a.get_dialog() == "create" {
                a.set_new_mc(s(latest));
                u.create_mc();
            }
        });
    }
    /// Loaders que existen de verdad para la versión elegida.
    pub fn create_mc(self: &Rc<Self>) {
        let a = self.app();
        let mc = a.get_new_mc().to_string();
        a.set_dlg_error("".into());
        a.set_loaders_busy(true);
        a.set_dlg_label("|vanilla|".into());
        let n = {
            let mut h = self.home.borrow_mut();
            h.asked += 1;
            h.asked
        };
        let u = self.clone();
        self.go(async move {
            let ctx = u.ctx.clone();
            let v = u.bg(async move { loaders::available(&ctx, &mc).await }).await;
            if u.home.borrow().asked != n {
                return;
            }
            let a = u.app();
            let ids: String =
                v.iter().filter(|x| x.0 == LoaderKind::Vanilla || !x.1.is_empty()).map(|x| format!("{}|", x.0.id())).collect();
            a.set_dlg_label(s(format!("|vanilla|{ids}")));
            if !ids.contains(&format!("{}|", a.get_new_loader())) {
                a.set_new_loader("vanilla".into());
            }
            u.home.borrow_mut().loaders = v;
            a.set_loaders_busy(false);
            u.create_loader();
        });
    }
    pub fn create_loader(self: &Rc<Self>) {
        let a = self.app();
        let kind = LoaderKind::parse(&a.get_new_loader());
        let h = self.home.borrow();
        let all = h.loaders.iter().find(|l| l.0 == kind).map(|l| l.1.clone()).unwrap_or_default();
        drop(h);
        let (v, d) = loader_choices(&all, a.get_new_betas());
        a.set_lv_list(list(v));
        a.set_new_lv(s(d));
    }
    pub fn create_ok(self: &Rc<Self>) {
        let a = self.app();
        if a.get_new_mc().is_empty() || a.get_loaders_busy() {
            return;
        }
        let kind = LoaderKind::parse(&a.get_new_loader());
        let i = Instance {
            name: a.get_new_name().trim().into(),
            minecraft: a.get_new_mc().into(),
            slot: self.home.borrow().slot,
            loader: instance::Loader { kind, version: if kind == LoaderKind::Vanilla { String::new() } else { a.get_new_lv().into() } },
            look: instance::InstanceLook { icon: a.get_new_icon().into(), scene: a.get_new_scene().into(), ..Default::default() },
            ..Default::default()
        };
        match instance::create(&self.ctx, i) {
            Ok(i) => {
                a.set_dialog("".into());
                self.created(&i.id, true);
            }
            Err(e) => {
                let (x, y) = e.explain();
                a.set_dlg_error(s(format!("{x} {y}")));
            }
        }
    }
    /// Tras crear o importar: se elige, se enseña y, si procede, se descarga.
    pub fn created(self: &Rc<Self>, id: &str, install: bool) {
        let (u, id) = (self.clone(), id.to_string());
        self.go(async move {
            let r = u.ctx.update_settings(|s| s.selected_instance = id.clone());
            u.ok(r);
            u.reload().await;
            u.app().set_page("play".into());
            if install {
                u.install(&id, false);
            }
        });
    }

    // --- Importar ----------------------------------------------------------------

    pub fn import_open(self: &Rc<Self>) {
        let a = self.app();
        a.set_dlg_check(true);
        a.set_dialog("import".into());
        self.find_foreign();
    }
    pub fn find_foreign(self: &Rc<Self>) {
        let u = self.clone();
        self.go(async move {
            let v = u.disk(|_| packs::detect()).await;
            u.app().set_foreign(list(
                v.iter()
                    .enumerate()
                    .map(|(n, f)| g::Foreign {
                        at: n as i32,
                        name: s(&f.name),
                        line: s(format!(
                            "{} · Minecraft {} · {}",
                            if f.kind == "minecraft" { ".minecraft" } else { &f.kind },
                            f.minecraft,
                            f.loader.kind.label()
                        )),
                        picked: false,
                    })
                    .collect(),
            ));
            u.home.borrow_mut().foreign = v;
        });
    }
    pub fn import_foreign(self: &Rc<Self>, f: packs::Foreign) {
        let all = self.app().get_dlg_check();
        self.app().set_dialog("".into());
        let title = t!("Importar {}", "Import {}", f.name);
        self.task(
            &format!("import:{}", f.path.display()),
            title,
            move |ctx, p| {
                let f = f.clone();
                Box::pin(async move { packs::import_foreign(&ctx, &f, all, &p).await.map(|i| i.id) })
            },
            |u, id| u.created(&id, true),
        );
    }
    pub fn import_mrpack(self: &Rc<Self>, f: std::path::PathBuf) {
        self.app().set_dialog("".into());
        let u = self.clone();
        self.go(async move {
            let g = f.clone();
            let Some(ix) = u.ok(u.disk(move |_| packs::read_index(&g)).await) else { return };
            let mb = ix.files.iter().map(|f| f.file_size).sum::<u64>();
            let mc = ix.dependencies.get("minecraft").cloned().unwrap_or_default();
            let text = t!("Minecraft {} · {} ficheros · {}", "Minecraft {} · {} files · {}", mc, ix.files.len(), fsx::human(mb));
            u.confirm(t!("Importar {}", "Import {}", ix.name), text, vec![], &t!("Importar", "Import"), false, move |u| {
                let name = ix.name.clone();
                u.task(
                    &format!("import:{}", f.display()),
                    t!("Importar {}", "Import {}", name),
                    move |ctx, p| {
                        let f = f.clone();
                        Box::pin(async move { packs::import_mrpack(&ctx, &f, None, &p).await.map(|i| i.id) })
                    },
                    |u, id| u.created(&id, true),
                );
            });
        });
    }

    // --- Menú de instancia ---------------------------------------------------------

    pub fn inst_menu(self: &Rc<Self>, id: &str, at: &str) {
        let run = self.home.borrow().running.contains(id);
        let mut v = vec![
            if run { ("stop", id, t!("Detener", "Stop"), "stop", false) } else { ("play", id, t!("Jugar", "Play"), "play", false) },
            ("edit", id, t!("Editar", "Edit"), "edit", false),
            ("inst.clone", id, t!("Clonar", "Clone"), "copy", false),
            ("inst.export", id, t!("Exportar .mrpack", "Export .mrpack"), "upload", false),
            ("inst.shortcut", id, t!("Crear acceso directo", "Create shortcut"), "link", false),
            ("inst.slot", id, t!("Cambiar de ranura", "Change slot"), "play", false),
            ("inst.folder", id, t!("Abrir carpeta", "Open folder"), "folder", false),
        ];
        if !run {
            v.push(("inst.delete", id, t!("Borrar", "Delete"), "trash", true));
        }
        self.menu(at, v);
    }
    pub fn inst_clone(self: &Rc<Self>, id: &str) {
        let Some(i) = self.inst(id) else { return };
        let id = id.to_string();
        fn run(u: &Rc<Ui>, id: String) {
            let (name, worlds) = (u.field(), u.app().get_dlg_check());
            if let Err(e) = instance::check_name(&name) {
                u.again(&e, move |u| run(u, id));
                return;
            }
            u.task(
                &format!("clone:{id}"),
                t!("Clonar en {}", "Clone to {}", name),
                move |ctx, _| {
                    let (id, name) = (id.clone(), name.clone());
                    Box::pin(ender_core::blocking(move || instance::clone(&ctx, &id, &name, worlds).map(|i| i.id)))
                },
                |u, _| {
                    u.refresh();
                    u.toast(0, t!("Copia creada.", "Copy created."), "");
                },
            );
        }
        self.prompt(
            t!("Clonar {}", "Clone {}", i.name),
            "",
            t!("Nombre de la copia", "Name of the copy"),
            &t!("{} copia", "{} copy", i.name),
            &t!("Clonar", "Clone"),
            move |u| run(u, id),
        );
        self.app().set_dlg_check(true);
        self.app().set_dlg_check_text(s(t!("Copiar también los mundos", "Copy the worlds too")));
    }
    pub fn inst_export(self: &Rc<Self>, id: &str) {
        let Some(i) = self.inst(id) else { return };
        self.prompt(
            t!("Exportar {}", "Export {}", i.name),
            t!(
                "Los mods de Modrinth van como enlaces; el resto, dentro del fichero.",
                "Modrinth mods go as links; everything else goes inside the file."
            ),
            t!("Versión del modpack", "Modpack version"),
            "1.0.0",
            &t!("Elegir dónde", "Choose where"),
            move |u| {
                let (version, worlds) = (u.field(), u.app().get_dlg_check());
                let name = format!("{} {}.mrpack", fsx::safe_name(&i.name), fsx::safe_name(&version));
                u.pick(Pick::Save(name), &["mrpack"], move |u, f| {
                    let to = f[0].with_extension("mrpack");
                    let show = to.clone();
                    u.task(
                        &format!("export:{}", i.id),
                        t!("Exportar {}", "Export {}", i.name),
                        move |ctx, p| {
                            let (i, v, to) = (i.clone(), version.clone(), to.clone());
                            Box::pin(async move { packs::export_mrpack(&ctx, &i, &v, worlds, &to, &p).await.map(|()| String::new()) })
                        },
                        move |u, _| u.toast(0, t!("Modpack exportado.", "Modpack exported."), show.display().to_string()),
                    );
                });
            },
        );
        self.app().set_dlg_check_text(s(t!("Incluir los mundos", "Include the worlds")));
    }
    pub fn inst_delete(self: &Rc<Self>, id: &str) {
        let Some(i) = self.inst(id) else { return };
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let (worlds, size) = u.disk(move |ctx| (j.worlds(ctx), fsx::dir_size(&j.dir(ctx)))).await;
            let text = match worlds {
                0 => t!("Irá a la papelera ({}).", "It goes to the trash ({}).", fsx::human(size)),
                1 => t!("Irá a la papelera con su mundo ({}).", "It goes to the trash with its world ({}).", fsx::human(size)),
                n => t!("Irá a la papelera con sus {} mundos ({}).", "It goes to the trash with its {} worlds ({}).", n, fsx::human(size)),
            };
            u.confirm(t!("¿Borrar {}?", "Delete {}?", i.name), text, vec![], &t!("Borrar", "Delete"), true, move |u| {
                let r = instance::delete(&u.ctx, &i.id);
                if u.ok(r).is_some() {
                    if u.edg().get_id() == i.id.as_str() {
                        u.app().set_page("instances".into());
                    }
                    u.refresh();
                    u.toast(0, t!("{} está en la papelera.", "{} is in the trash.", i.name), "");
                }
            });
        });
    }
    pub fn inst_slot(self: &Rc<Self>, id: &str) {
        let Some(i) = self.inst(id) else { return };
        let id = id.to_string();
        fn run(u: &Rc<Ui>, id: String) {
            match u.field().parse::<u32>() {
                Ok(n) if n <= 9 => {
                    let r = instance::set_slot(&u.ctx, &id, n);
                    u.ok(r);
                    u.refresh();
                }
                _ => u.again(&Error::Invalid(t!("Escribe un número del 0 al 9.", "Type a number from 0 to 9.")), move |u| run(u, id)),
            }
        }
        self.prompt(
            t!("Ranura de {}", "Slot for {}", i.name),
            t!("Si está ocupada, se intercambian. Con 0 sale de la barra.", "If it's taken, they swap. 0 removes it from the bar."),
            t!("Del 1 al 9", "From 1 to 9"),
            &i.slot.to_string(),
            &t!("Cambiar", "Change"),
            move |u| run(u, id),
        );
    }

    pub fn fold(self: &Rc<Self>, name: &str) {
        let mut h = self.home.borrow_mut();
        if !h.folded.remove(name) {
            h.folded.insert(name.into());
        }
        drop(h);
        self.push_instances();
    }

    // --- Perfil --------------------------------------------------------------------

    pub fn push_player(self: &Rc<Self>) {
        let a = self.app();
        let acc = auth::Accounts::load(&self.ctx);
        let p = acc.active().cloned();
        a.set_player(s(p.as_ref().map_or_else(|| t!("Sin perfil", "No profile"), |p| p.name.clone())));
        a.set_player_line(s(if p.is_some() { t!("Perfil local", "Local profile") } else { t!("Elige un nombre", "Choose a name") }));
        let skin = p.map(|p| p.skin).unwrap_or_default();
        a.set_face(to_image(&skin::face(&skin::load(&self.ctx, &skin))));
    }
    pub fn ask_profile(self: &Rc<Self>, then: impl FnOnce(&Rc<Ui>) + 'static) {
        fn run(u: &Rc<Ui>, then: Then) {
            let mut a = auth::Accounts::load(&u.ctx);
            let n = u.field();
            let r = a.add(&n).and_then(|()| {
                a.active = n.clone();
                a.save(&u.ctx)
            });
            match r {
                Ok(()) => {
                    u.push_player();
                    u.push_profiles();
                    then(u);
                }
                Err(e) => u.again(&e, move |u| run(u, then)),
            }
        }
        let then: Then = Box::new(then);
        self.prompt(
            t!("Añadir perfil", "Add profile"),
            t!(
                "De 3 a 16 letras, números o _. Es local: no necesita cuenta.",
                "3 to 16 letters, numbers or _. It's local: no account needed."
            ),
            t!("Nombre de jugador", "Player name"),
            "",
            &t!("Añadir", "Add"),
            move |u| run(u, then),
        );
    }
    pub fn profile_menu(self: &Rc<Self>, at: &str) {
        let a = auth::Accounts::load(&self.ctx);
        let mut v: Vec<(&str, &str, String, &str, bool)> = a
            .profiles
            .iter()
            .map(|p| ("profile.use", p.name.as_str(), p.name.clone(), if p.name == a.active { "check" } else { "skins" }, false))
            .collect();
        v.push(("profile.add", "", t!("Añadir perfil", "Add profile"), "plus", false));
        v.push(("page", "skins", t!("Cambiar skin", "Change skin"), "palette", false));
        // Se abre hacia arriba: el botón está al pie.
        let (x, y) = at.split_once(',').unwrap_or(("0", "0"));
        let y = y.parse::<f32>().unwrap_or(0.0) - v.len() as f32 * 36.0 - 12.0;
        self.menu(&format!("{x},{y}"), v);
    }
    pub fn push_pickers(self: &Rc<Self>) {
        let names = [
            t!("Hierba", "Grass"),
            t!("Piedra del End", "End stone"),
            t!("Perla", "Pearl"),
            t!("Púrpura", "Purpur"),
            t!("Obsidiana", "Obsidian"),
            t!("Roca", "Cobblestone"),
            t!("Tablones", "Planks"),
            t!("Tronco", "Log"),
            t!("Ladrillos", "Bricks"),
            t!("Diamante", "Diamond"),
            t!("Oro", "Gold"),
            t!("Redstone", "Redstone"),
            t!("Esmeralda", "Emerald"),
            t!("Hierro", "Iron"),
            t!("Netherrack", "Netherrack"),
            t!("Lava", "Lava"),
            t!("Agua", "Water"),
            t!("Hielo", "Ice"),
            t!("Hojas", "Leaves"),
            t!("Dinamita", "TNT"),
            t!("Cofre", "Chest"),
            t!("Horno", "Furnace"),
            t!("Libros", "Books"),
            t!("Mesa de trabajo", "Crafting table"),
        ];
        let icons = names
            .iter()
            .zip(BLOCKS)
            .map(|(l, b)| g::Pick { id: b.0.into(), label: s(l), icon: decode(b.1).map(|i| to_image(&i)).unwrap_or_default() })
            .collect();
        self.app().set_picks(list(icons));
        let names =
            [t!("End", "End"), t!("Día", "Day"), t!("Noche", "Night"), t!("Nether", "Nether"), t!("Cueva", "Cave"), t!("Océano", "Ocean")];
        let v = names
            .iter()
            .zip(SCENES)
            .map(|(l, e)| {
                let small = decode(e.1)
                    .map(|i| to_image(&image::imageops::resize(&i, 320, 108, image::imageops::FilterType::Nearest)))
                    .unwrap_or_default();
                g::Pick { id: e.0.into(), label: s(l), icon: small }
            })
            .collect();
        self.app().set_scenes(list(v));
    }
}
/// Versiones de un loader para un desplegable y la que conviene.
pub fn loader_choices(all: &[LoaderVersion], betas: bool) -> (Vec<g::Choice>, String) {
    let best = loaders::default_version(all).map(|v| v.version.clone()).unwrap_or_default();
    let v = all
        .iter()
        .filter(|v| betas || v.stable || v.version == best)
        .map(|v| {
            choice(
                &v.version,
                &v.version,
                if v.version == best {
                    t!("Recomendada", "Recommended")
                } else if v.stable {
                    String::new()
                } else {
                    t!("Beta", "Beta")
                },
            )
        })
        .collect();
    (v, best)
}
