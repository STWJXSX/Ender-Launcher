//! Todas las órdenes de la interfaz, en un solo sitio.
use crate::app::{Pick, Ui, s};
use crate::g;
use ender_core::compat::resolve::Goal;
use ender_core::launch::Quick;
use ender_core::{auth, fsx, t};
use std::rc::Rc;

pub fn act(u: &Rc<Ui>, cmd: &str, a: &str, b: &str) {
    let app = u.app();
    let ed = u.edg();
    if let Some(n) = cmd.strip_prefix("crash.fix") {
        u.crash_fix(n.parse().unwrap_or(usize::MAX));
        return;
    }
    match cmd {
        // Navegación
        "page" => u.go_page(a),
        "back" => app.set_page(if app.get_page() == "crash" && !ed.get_id().is_empty() { "play".into() } else { "instances".into() }),
        "find" => find(u),
        "reload" => {
            u.refresh();
            u.push_cfg();
            u.load_page();
        }
        "url" => {
            if a.starts_with("https://") {
                u.open(a);
            }
        }
        "news" => {
            let l = u.home.borrow().news_link.clone();
            act(u, "url", &l, "");
        }
        "dlg.ok" => {
            let f = u.pending.borrow_mut().take();
            app.set_dialog("".into());
            if let Some(f) = f {
                f(u);
            }
        }
        "dlg.close" => {
            *u.pending.borrow_mut() = None;
            let back = if app.get_dialog() == "icon" { "create" } else { "" };
            app.set_dialog(back.into());
            u.libg().set_shot(Default::default());
        }

        // Tareas
        "tasks.open" => app.set_tasks_open(true),
        "tasks.clear" => {
            u.tasks.borrow_mut().retain(|t| t.state == 0);
            u.push_tasks();
        }
        "task.cancel" => {
            if let Some(t) = u.tasks.borrow().iter().find(|t| t.id.to_string() == a) {
                t.p.cancel();
            }
        }
        "task.retry" => u.retry(a.parse().unwrap_or(-1)),

        // Jugar
        "play" => u.play(a, Quick::None, false),
        "play.force" => u.play(a, Quick::None, true),
        "play.key" => {
            let sel = app.get_sel();
            match sel.state.as_str() {
                "none" => u.create_open(""),
                "install" => u.install(&sel.id, false),
                "play" => u.play(&sel.id, Quick::None, false),
                "problems" => u.edit(&sel.id, "content"),
                _ => {}
            }
        }
        "install" => u.install(a, false),
        "repair" => u.install(a, true),
        "stop" => u.stop(a),
        "select" => u.select(a),
        "slot" => {
            let id = u.home.borrow().insts.iter().find(|i| i.slot.to_string() == a).map(|i| i.id.clone());
            if let Some(id) = id {
                u.select(&id);
            }
        }

        "slot.wheel" => {
            // Salta los huecos vacíos y no da la vuelta.
            let h = u.home.borrow();
            let mut v: Vec<(u32, String)> = h.insts.iter().filter(|i| i.slot > 0).map(|i| (i.slot, i.id.clone())).collect();
            drop(h);
            v.sort();
            let at = v.iter().position(|x| x.1 == app.get_sel().id.as_str());
            let next = match at {
                Some(n) => (n as i64 + a.parse::<i64>().unwrap_or(0)).clamp(0, v.len() as i64 - 1) as usize,
                None => 0,
            };
            if let Some(x) = v.get(next).filter(|_| at != Some(next)) {
                u.select(&x.1);
            }
        }

        // Instancias
        "inst.filter" => u.push_instances(),
        "inst.fold" => u.fold(a),
        "inst.menu" => u.inst_menu(a, b),
        "inst.clone" => u.inst_clone(a),
        "inst.export" => u.inst_export(a),
        "inst.slot" => u.inst_slot(a),
        "inst.delete" => u.inst_delete(a),
        "inst.folder" => {
            if let Some(i) = u.inst(a) {
                u.open_dir(i.game_dir(&u.ctx));
            }
        }
        "inst.shortcut" => {
            let r = ender_core::instance::shortcut(&u.ctx, a);
            if let Some(p) = u.ok(r) {
                u.toast(0, t!("Acceso directo creado.", "Shortcut created."), p.display().to_string());
            }
        }
        "create.open" => u.create_open(a),
        "create.mc" => u.create_mc(),
        "create.loader" => u.create_loader(),
        "create.icon" => app.set_dialog("icon".into()),
        "create.icon-set" => u.set_new_icon(a),
        "create.ok" => u.create_ok(),
        "mc.list" => u.mc_list(false),
        "import.open" => u.import_open(),
        "import.mrpack" => u.pick(Pick::File, &["mrpack"], |u, f| u.import_mrpack(f[0].clone())),
        "import.folder" => u.pick(Pick::Folder, &[], |u, f| {
            let r = ender_core::packs::read_foreign(&f[0]);
            if let Some(x) = u.ok(r) {
                u.import_foreign(x);
            }
        }),
        "import.foreign" => {
            let x = a.parse::<usize>().ok().and_then(|n| u.home.borrow().foreign.get(n).cloned());
            if let Some(x) = x {
                u.import_foreign(x);
            }
        }

        // Editor
        "edit" => u.edit(a, b),
        "items" => {
            if ed.get_tab() == "content" {
                u.load_items();
            }
        }
        "item.pick" => u.item_pick(a),
        "item.toggle" => u.set_enabled(vec![a.into()], None),
        "item.menu" => u.item_menu(a, b),
        "item.lock" => u.item_lock(a),
        "item.versions" => u.item_versions(a),
        "item.update" => u.item_update(a),
        "item.remove" => u.remove_items(vec![a.into()]),
        "item.folder" => {
            if let Some(i) = u.editing() {
                u.open_dir(i.game_dir(&u.ctx).join(ender_core::content::Kind::parse(&ed.get_kind()).dir()));
            }
        }
        "item.open" => {
            if let (Some(i), Some(r)) = (u.editing(), u.item_row(a))
                && !r.item.project.is_empty()
            {
                u.explore(&i.id, &ed.get_kind());
                u.ex_open(&r.item.project);
            }
        }
        "item.add" => u.pick(Pick::Files, &["jar", "zip"], |u, f| u.add_files(f)),
        "picked.on" => u.set_enabled(u.picked(), Some(true)),
        "picked.off" => u.set_enabled(u.picked(), Some(false)),
        "picked.remove" => u.remove_items(u.picked()),
        "picked.none" => u.picked_none(),
        "list.menu" => u.menu(
            b,
            vec![
                ("list.text", "", t!("Copiar lista como texto", "Copy list as text"), "copy", false),
                ("list.md", "", t!("Copiar lista como Markdown", "Copy list as Markdown"), "copy", false),
            ],
        ),
        "list.text" => u.export_list(false),
        "list.md" => u.export_list(true),
        "mods.check" => u.check_updates(),
        "mods.update-all" => u.update_all(),
        "mods.undo" => u.undo_mods(),
        "fix" => u.fix(a.parse().unwrap_or(usize::MAX)),
        "fix.all" => u.plan(vec![Goal::FixAll], true),
        "module" => u.module(vec![a.into()], b == "true"),
        "module.all" => u.module(ender_core::modules::catalog().into_iter().map(|m| m.id).collect(), a == "true"),
        "client.own" => u.client_own(a, b == "true"),
        "client.folder" => u.open_dir(u.ctx.paths.client_mods()),
        "worlds" => u.load_worlds(),
        "world.play" => {
            if let Some(i) = u.editing() {
                u.play(&i.id, Quick::World(a.into()), false);
            }
        }
        "world.menu" => u.world_menu(a, b),
        "world.backup" => u.world_backup(a),
        "world.export" => u.world_export(a),
        "world.import" => u.world_import(),
        "world.delete" => u.world_delete(a),
        "world.packs" => u.world_packs(a),
        "world.folder" => {
            if let Some(p) = u.editing().and_then(|i| fsx::safe_join(&i.game_dir(&u.ctx).join("saves"), a).ok()) {
                u.open_dir(p);
            }
        }
        "backup.restore" => u.backup_restore(a, b),
        "backup.delete" => u.backup_delete(a),
        "datapack.remove" => u.datapack_remove(a),
        "perf" => u.load_perf(),
        "java.pick" => u.java_pick(a == "instance"),
        "icon.file" => u.icon_file(),
        "scene.file" => u.scene_file(a),
        "log" => u.load_log(),
        "log.filter" => u.push_log(),
        "log.copy" => u.copy(u.log_text()),
        "log.share" => u.share(u.log_text(), |_, _| {}),
        "ver.open" => u.version_open(),
        "ver.loaders" => u.version_loaders(),
        "ver.lv" => u.version_lv(),
        "ver.reset" => ed.set_sim_done(false),
        "ver.sim" => u.simulate(),
        "ver.apply" => u.version_apply(),
        "pack.versions" => u.pack_versions(),
        "versions.pick" => u.versions_pick(a),

        // Explorar
        "explore.for" => u.explore(a, b),
        "ex.kind" => {
            u.ex_kind();
            u.mark_have();
        }
        "ex.target" => {
            u.push_worlds_choice();
            u.search(0);
            u.mark_have();
        }
        "ex.type" => u.ex_type(),
        "ex.search" => u.search(0),
        "ex.more" => u.ex_more(),
        "ex.cat" => u.ex_cat(a),
        "ex.open" => u.ex_open(a),
        "ex.install" => u.ex_install(a, b),

        // Aspecto y perfiles
        "skin.turn" => u.turn_skin(a, b),
        "skin.slim" => {
            let on = a == "true";
            u.profile_edit(move |p| p.slim = on);
        }
        "skin.use" => {
            let (n, slim) = (a.to_string(), !a.is_empty() && ender_core::skin::looks_slim(&ender_core::skin::load(&u.ctx, a)));
            u.profile_edit(move |p| (p.skin, p.slim) = (n, slim));
        }
        "cape.use" => {
            let n = a.to_string();
            u.profile_edit(move |p| p.cape = n);
        }
        "skin.add" => {
            u.go_page("skins");
            u.skin_add(false);
        }
        "cape.add" => u.skin_add(true),
        "skin.menu" => u.skin_menu(a, b),
        "skin.export" => u.skin_export(a),
        "skin.delete" => u.skin_delete(a),
        "profile.menu" => u.profile_menu(b),
        "profile.use" => u.profile_use(a),
        "profile.add" => u.ask_profile(|_| {}),
        "profile.rename" => u.profile_rename(a),
        "profile.delete" => u.profile_delete(a),

        // Servidores y capturas
        "servers" => u.load_servers(),
        "server.save" => u.server_save(),
        "server.remove" => u.server_remove(a, b),
        "server.join" => u.server_join(a),
        "shots" => u.load_shots(),
        "shot.open" => u.shot_open(a),
        "shot.step" => u.shot_step(a.parse().unwrap_or(0)),
        "shot.copy" => u.shot_copy(a),
        "shot.scene" => u.shot_scene(a),
        "shot.delete" => u.shot_delete(a),
        "shot.folder" => {
            if let Some(d) = std::path::Path::new(a).parent() {
                u.open(d);
            }
        }

        // Fallos
        "diagnose" => u.diagnose(a),
        "crash.copy" => u.copy(u.crash_text()),
        "crash.share" => u.share(u.crash_text(), |u, l| u.libg().set_crash_link(s(l))),
        "bisect.start" => u.bisect(a, "start", false),
        "bisect.answer" => u.bisect(a, "answer", b == "true"),
        "bisect.stop" => u.bisect(a, "stop", false),

        // Ajustes
        "settings" => u.settings_load(a),
        "settings.export" => u.settings_file(true),
        "settings.import" => u.settings_file(false),
        "nav.toggle" => u.nav_toggle(a),
        "nav.move" => u.nav_move(a, b.parse().unwrap_or(0)),
        "data.folder" => u.open_dir(u.ctx.paths.data.clone()),
        "data.move" => u.data_move(),
        "data.clean" => u.data_clean(),
        "theme.edit" => u.theme_edit(a),
        "theme.token" => u.theme_token(a, b),
        "theme.save" => u.theme_save(),
        "theme.cancel" => u.theme_cancel(),
        "theme.import" => u.theme_file(false),
        "theme.export" => u.theme_file(true),
        "theme.delete" => u.theme_delete(a),
        "palette.open" => u.palette_open(),
        "palette.type" => u.palette_type(),
        "palette.run" => u.palette_run(a),

        // Primer uso
        "first.next" => first_next(u),
        "first.skip" => u.first_done(""),
        "first.done" => u.first_done(a),
        _ => tracing::error!("orden sin atender: {cmd}"),
    }
}
fn find(u: &Rc<Ui>) {
    // Ctrl+F lleva al buscador de la pantalla; donde no hay, a la paleta.
    let p = u.app().get_page();
    if !matches!(p.as_str(), "instances" | "explore" | "settings" | "edit") {
        u.palette_open();
    } else if p == "edit" && !matches!(u.edg().get_tab().as_str(), "content" | "logs") {
        u.edg().set_tab("content".into());
        u.load_items();
    }
    u.app().set_find(u.app().get_find() + 1);
}
fn first_next(u: &Rc<Ui>) {
    let app = u.app();
    if app.get_step() == 1 {
        let n = app.get_first_name().trim().to_string();
        let mut acc = auth::Accounts::load(&u.ctx);
        let r = if acc.get(&n).is_some() { Ok(()) } else { acc.add(&n) }.and_then(|()| {
            acc.active = n;
            acc.save(&u.ctx)
        });
        if let Err(e) = r {
            let (a, b) = e.explain();
            app.set_dlg_error(s(format!("{a} {b}").trim()));
            return;
        }
        u.push_player();
        u.find_foreign();
    }
    app.set_dlg_error("".into());
    app.set_step(app.get_step() + 1);
}
impl Ui {
    pub fn go_page(self: &Rc<Self>, p: &str) {
        self.app().set_page(p.into());
        self.app().set_tasks_open(false);
        self.load_page();
    }
    pub fn load_page(self: &Rc<Self>) {
        match self.app().get_page().as_str() {
            "edit" => self.load_tab(),
            "explore" => self.explore("", ""),
            "skins" => self.load_skins(),
            "servers" => self.load_servers(),
            "shots" => self.load_shots(),
            "settings" => {
                self.push_profiles();
                self.settings_load(&self.cfgg().get_section());
            }
            _ => {}
        }
    }
    fn first_done(self: &Rc<Self>, then: &str) {
        let r = self.ctx.update_settings(|c| c.onboarded = true);
        self.ok(r);
        self.app().set_dlg_error("".into());
        self.win.set_welcome(false);
        self.push_cfg();
        self.win.invoke_refocus();
        match then {
            "create" => self.create_open(""),
            "import" => self.import_open(),
            _ => {}
        }
    }
    /// Ficheros soltados sobre la ventana.
    pub fn dropped(self: &Rc<Self>, files: Vec<std::path::PathBuf>) {
        let ext = |f: &std::path::Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if let Some(f) = files.iter().find(|f| ext(f) == "mrpack") {
            self.import_mrpack(f.clone());
        } else if self.app().get_page() == "skins" && files.first().is_some_and(|f| ext(f) == "png") {
            self.skin_use_file(&files[0]);
        } else {
            // Fuera del editor, va a la instancia elegida.
            if self.app().get_page() != "edit" {
                let Some(i) = self.selected() else {
                    self.toast(2, t!("Primero hace falta una instancia.", "You need an instance first."), "");
                    return;
                };
                self.edit(&i.id, "content");
            }
            self.add_files(files);
        }
    }
}
/// Conecta las órdenes con la ventana.
pub fn wire(u: &Rc<Ui>) {
    use slint::ComponentHandle;
    let x = u.win.global::<g::Act>();
    let w = Rc::downgrade(u);
    x.on_act(move |c, a, b| {
        if let Some(u) = w.upgrade() {
            act(&u, &c, &a, &b);
        }
    });
    let w = Rc::downgrade(u);
    x.on_set(move |k, v| {
        if let Some(u) = w.upgrade() {
            u.set(&k, &v);
        }
    });
    let w = Rc::downgrade(u);
    x.on_iset(move |k, v| {
        if let Some(u) = w.upgrade() {
            u.iset(&k, &v);
        }
    });
    x.on_gb(|mb| {
        let v = format!("{:.2}", mb / 1024.0);
        let v = v.trim_end_matches('0').trim_end_matches('.');
        s(format!("{} GB", if ender_core::lang::english() { v.into() } else { v.replace('.', ",") }))
    });
    x.on_matches(|t, q| crate::home::matches(&t, &q));
    x.on_hex(|h| ender_core::theme::parse_hex(&h).map_or_else(Default::default, crate::settings::color));
    let w = Rc::downgrade(u);
    x.on_drop_files(move |d| {
        if let (Some(u), Ok(f)) = (w.upgrade(), d.file_paths()) {
            u.dropped(f.into_iter().map(Into::into).collect());
        }
    });
}
#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    fn sources(dir: &str, ext: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        ender_core::fsx::walk(&root)
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == ext))
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect()
    }
    /// Ningún botón sin efecto: toda orden que sale de la interfaz tiene su rama aquí.
    #[test]
    fn every_command_is_handled() {
        let ui = sources("ui", "slint");
        let rs = include_str!("act.rs");
        let mut cmds = BTreeSet::new();
        for part in ui.split("Act.act(").skip(1) {
            let head = part.split(");").next().unwrap_or_default();
            // El primer argumento puede ser una expresión con varios literales.
            let first = head.split(", ").next().unwrap_or_default();
            cmds.extend(first.split('"').skip(1).step_by(2).filter(|c| c.contains(|c: char| c.is_ascii_lowercase())).map(str::to_string));
        }
        assert!(cmds.len() > 100, "{}", cmds.len());
        let missing: Vec<_> = cmds.iter().filter(|c| !rs.contains(&format!("\"{c}\" =>")) && *c != "running").collect();
        assert!(missing.is_empty(), "sin atender: {missing:?}");
    }
}
