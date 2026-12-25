//! Ajustes, temas, perfiles, datos y paleta de órdenes.
use crate::app::{Pick, Ui, choice, list, s};
use crate::edit::memory_note;
use crate::g;
use crate::home::matches;
use crate::img::to_image;
use ender_core::config::{self, PAGES, Settings};
use ender_core::theme::{self, Rgb, Theme};
use ender_core::{auth, fsx, java, skin, storage, t};
use slint::{Color, ComponentHandle, Image, Model};
use std::rc::Rc;

#[derive(Default)]
pub struct Conf {
    pub theme: Option<Theme>,
    /// Escena decodificada: (id, imagen, destellos).
    pub scene: (String, Image, Image),
    draft: Option<Theme>,
    pub still: bool,
    palette: Vec<(String, String, String)>,
}
pub fn color(c: Rgb) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}
pub fn page_name(id: &str) -> String {
    match id {
        "play" => t!("Jugar", "Play"),
        "instances" => t!("Instancias", "Instances"),
        "explore" => t!("Explorar", "Browse"),
        "skins" => t!("Aspecto", "Appearance"),
        "servers" => t!("Servidores", "Servers"),
        "shots" => t!("Capturas", "Screenshots"),
        _ => t!("Ajustes", "Settings"),
    }
}
fn token_name(id: &str) -> String {
    match id {
        "bg" => t!("Fondo", "Background"),
        "panel" => t!("Panel", "Panel"),
        "raised" => t!("Bloque", "Block"),
        "text" => t!("Texto", "Text"),
        "dim" => t!("Texto suave", "Soft text"),
        "accent" => t!("Detalle", "Accent"),
        "action" => t!("Acción", "Action"),
        "on-action" => t!("Sobre acción", "On action"),
        "danger" => t!("Peligro", "Danger"),
        "warn" => t!("Aviso", "Warning"),
        _ => t!("Correcto", "Success"),
    }
}
/// Orden guardado más las secciones que falten.
fn nav_order(v: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&str> = v.iter().filter_map(|x| PAGES.iter().find(|p| *p == x).copied()).collect();
    for p in PAGES {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

impl Ui {
    /// Refleja los ajustes en la interfaz.
    pub fn push_cfg(self: &Rc<Self>) {
        let c = self.ctx.settings();
        let g = self.cfgg();
        g.set_language(s(ender_core::lang::resolve(&c.language)));
        if c.language == "auto" && c.onboarded {
            g.set_language("auto".into());
        }
        g.set_on_play(s(&c.on_play));
        g.set_on_exit(s(&c.on_exit));
        g.set_start_page(s(&c.start_page));
        g.set_notifications(c.notifications);
        g.set_pages(list(PAGES.iter().map(|p| choice(p, page_name(p), "")).collect()));
        let l = &c.look;
        g.set_theme(s(&l.theme));
        g.set_accent(s(&l.accent));
        g.set_scene(s(&l.scene));
        g.set_scene_dim(l.scene_dim);
        g.set_compact(l.density == "compact");
        g.set_nav_icons(l.nav_icons_only);
        g.set_nav_right(l.nav_right);
        let order = nav_order(&l.nav_order);
        g.set_nav(list(
            order.iter().map(|p| g::Cat { id: s(p), label: s(page_name(p)), on: !l.nav_hidden.iter().any(|h| h == p) }).collect(),
        ));
        self.app().set_nav(list(
            order
                .iter()
                .filter(|p| !l.nav_hidden.iter().any(|h| h == *p))
                .map(|p| g::NavItem { id: s(p), label: s(page_name(p)), icon: s(p) })
                .collect(),
        ));
        g.set_hotbar(l.show_hotbar);
        g.set_news(l.show_news);
        g.set_playtime(l.show_playtime);
        g.set_animation(l.animation);
        g.set_motion(s(&l.reduce_motion));
        g.set_scale(s(l.scale.to_string()));
        g.set_reading(l.reading_font);
        g.set_titlebar(l.system_titlebar);
        let m = &c.game;
        let auto = config::auto_memory_mb();
        g.set_memory(m.memory_mb as i32);
        g.set_memory_auto(auto as i32);
        g.set_memory_max(config::total_ram_mb().max(4096) as i32);
        let (lv, note) = memory_note(if m.memory_mb == 0 { auto } else { m.memory_mb }, 0);
        g.set_memory_level(lv);
        g.set_memory_note(s(note));
        g.set_jvm(s(&m.jvm_args));
        g.set_java(s(&m.java_path));
        g.set_width(m.width as i32);
        g.set_height(m.height as i32);
        g.set_fullscreen(m.fullscreen);
        g.set_parallel(c.downloads.parallel as i32);
        g.set_data_dir(s(self.ctx.paths.data.to_string_lossy()));
        let th = theme::load(&self.ctx, &l.theme);
        let e = self.win.global::<g::Th>();
        e.set_compact(l.density == "compact");
        e.set_reading_font(l.reading_font);
        e.set_still(l.reduce_motion == "on" || (l.reduce_motion == "auto" && self.cfg.borrow().still));
        self.cfg.borrow_mut().theme = Some(th);
        g.set_own_theme(!self.cfg.borrow().theme.as_ref().is_none_or(Theme::is_builtin));
        g.set_themes(list(theme::list(&self.ctx).iter().map(theme_row).collect()));
        self.push_theme();
    }
    /// Colores en uso: borrador, tema, detalle global y detalle de la instancia.
    pub fn push_theme(&self) {
        let c = self.cfg.borrow();
        let Some(mut t) = c.draft.clone().or_else(|| c.theme.clone()) else { return };
        if c.draft.is_none() {
            let own = self.selected().map(|i| i.look.accent).filter(|a| !a.is_empty());
            if let Some(a) = theme::parse_hex(&own.unwrap_or_else(|| self.ctx.settings().look.accent)) {
                t.set("accent", a);
            }
        }
        let e = t.edges();
        let g = self.win.global::<g::Th>();
        let v = |k: &str| color(t.get(k));
        g.set_bg(v("bg"));
        g.set_panel(v("panel"));
        g.set_raised(v("raised"));
        g.set_text(v("text"));
        g.set_dim(v("dim"));
        g.set_accent(v("accent"));
        g.set_action(v("action"));
        g.set_on_action(v("on-action"));
        g.set_danger(v("danger"));
        g.set_warn(v("warn"));
        g.set_ok(v("ok"));
        g.set_hi(color(e.hi));
        g.set_lo(color(e.lo));
        g.set_line(color(e.line));
        g.set_action_hi(color(e.action_hi));
        g.set_action_lo(color(e.action_lo));
        // La barra de título es casi negra en todos los temas: su texto es siempre claro.
        let light = theme::contrast(e.line, t.get("text")) < 4.5;
        g.set_title(if light { v("bg") } else { v("text") });
        g.set_title_dim(if light { v("panel") } else { v("dim") });
    }
    pub fn set(self: &Rc<Self>, key: &str, val: &str) {
        let mut c = self.ctx.settings();
        if key == "look.accent" && !val.is_empty() && theme::parse_hex(val).is_none() {
            self.toast(1, t!("«{}» no es un color.", "“{}” isn't a color.", val), t!("Escríbelo como #e6e3a4.", "Write it like #e6e3a4."));
            return;
        }
        // Un campo numérico a medio escribir vale cero.
        let val = if val.is_empty() && (key == "game.width" || key == "game.height") { "0" } else { val };
        if let Err(e) = c.set(key, val) {
            self.fail(&e);
            return;
        }
        let r = self.ctx.update_settings(|x| *x = c);
        self.ok(r);
        match key {
            "language" => self.relabel(),
            "look.scale" => self.rescale(),
            _ => {}
        }
        self.push_cfg();
        if key.starts_with("look.") {
            self.push_sel();
        }
        if key.starts_with("game.") {
            self.push_edit_head();
        }
    }
    /// Cambia de idioma en caliente.
    pub fn relabel(self: &Rc<Self>) {
        let l = self.ctx.settings().language;
        ender_core::lang::set(&l);
        let _ = slint::select_bundled_translation(if ender_core::lang::english() { "en" } else { "" });
        self.push_pickers();
        self.push_player();
        self.push_home();
    }
    pub fn rescale(&self) {
        let w = self.win.window();
        let k = self.ctx.settings().look.scale as f32 / 100.0;
        let k = if k == 0.0 { crate::native_scale(w) } else { k };
        let size = w.size();
        w.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: k });
        w.dispatch_event(slint::platform::WindowEvent::Resized { size: size.to_logical(k) });
        self.win.global::<g::Th>().set_sf(k);
        w.request_redraw();
    }
    pub fn settings_open(self: &Rc<Self>, section: &str) {
        self.cfgg().set_section(s(section));
        self.cfgg().set_query("".into());
        self.app().set_page("settings".into());
        self.settings_load(section);
    }
    /// Lo que cuesta calcular se pide al abrir su sección.
    pub fn settings_load(self: &Rc<Self>, section: &str) {
        let g = self.cfgg();
        match section {
            "java" => {
                g.set_javas_busy(true);
                let u = self.clone();
                self.go(async move {
                    let root = u.ctx.paths.java();
                    let v = u.disk(java::detect).await;
                    let g = u.cfgg();
                    let mut c = vec![choice("", t!("Automático", "Automatic"), "")];
                    c.extend(v.iter().map(|j| choice(j.path.to_string_lossy(), format!("Java {}", j.major), &j.vendor)));
                    let own = u.ctx.settings().game.java_path;
                    if !own.is_empty() && !v.iter().any(|j| j.path.to_string_lossy() == own) {
                        c.push(choice(&own, &own, ""));
                    }
                    g.set_java_list(list(c));
                    g.set_javas(list(
                        v.iter()
                            .map(|j| g::Java {
                                path: s(j.path.to_string_lossy()),
                                name: s(format!("Java {} · {} {}", j.major, j.vendor, j.version)),
                                managed: j.path.starts_with(&root),
                            })
                            .collect(),
                    ));
                    g.set_javas_busy(false);
                });
            }
            "data" => {
                g.set_usage_busy(true);
                let u = self.clone();
                self.go(async move {
                    let v = u.disk(storage::usage).await;
                    let name = |id: &str| match id {
                        "instances" => t!("Instancias y mundos", "Instances and worlds"),
                        "versions" => t!("Versiones y librerías", "Versions and libraries"),
                        "assets" => t!("Sonidos y texturas del juego", "Game sounds and textures"),
                        "java" => "Java".into(),
                        "store" => t!("Mods descargados", "Downloaded mods"),
                        _ => t!("Caché", "Cache"),
                    };
                    let g = u.cfgg();
                    g.set_usage(list(
                        v.iter().map(|(id, n)| g::Usage { id: s(id), label: s(name(id)), size: s(fsx::human(*n)), clean: false }).collect(),
                    ));
                    g.set_usage_busy(false);
                });
            }
            "accounts" => self.push_profiles(),
            _ => {}
        }
    }
    pub fn data_clean(self: &Rc<Self>) {
        let u = self.clone();
        self.go(async move {
            let n: u64 = u.disk(|ctx| storage::unused(ctx).iter().map(|x| x.1).sum()).await;
            if n == 0 {
                u.toast(0, t!("No sobra nada.", "There's nothing to clean."), "");
                return;
            }
            u.confirm(
                t!("¿Liberar {}?", "Free up {}?", fsx::human(n)),
                t!(
                    "Se borran versiones, mods y miniaturas que ninguna instancia usa. Tus mundos no se tocan.",
                    "Versions, mods and thumbnails no instance uses are deleted. Your worlds are untouched."
                ),
                vec![],
                &t!("Limpiar", "Clean up"),
                false,
                |u| {
                    let (u, v) = (u.clone(), u.clone());
                    u.go(async move {
                        let r = v.disk(storage::clean).await;
                        if let Some(n) = v.ok(r) {
                            v.toast(0, t!("{} liberados.", "{} freed.", fsx::human(n)), "");
                        }
                        v.settings_load("data");
                    });
                },
            );
        });
    }
    pub fn data_move(self: &Rc<Self>) {
        if self.running_tasks() > 0 || !self.home.borrow().running.is_empty() {
            self.toast(2, t!("Espera a que terminen las tareas y cierra el juego.", "Wait for tasks to finish and close the game."), "");
            return;
        }
        self.pick(Pick::Folder, &[], |u, f| {
            let to = f[0].join("ender-launcher");
            let show = to.display().to_string();
            u.confirm(
                t!("¿Mover los datos?", "Move the data?"),
                t!(
                    "Se copian a {} y el launcher se reinicia. La carpeta antigua queda intacta para que la borres tú.",
                    "They're copied to {} and the launcher restarts. The old folder stays as is for you to delete.",
                    show
                ),
                vec![],
                &t!("Mover", "Move"),
                false,
                move |u| {
                    u.task(
                        "move",
                        t!("Mover los datos", "Move the data"),
                        move |ctx, _| {
                            let to = to.clone();
                            Box::pin(ender_core::blocking(move || ctx.paths.move_data(&to).map(|()| String::new())))
                        },
                        |_, _| crate::restart(),
                    );
                },
            );
        });
    }
    pub fn settings_file(self: &Rc<Self>, save: bool) {
        if save {
            self.pick(Pick::Save("ender-launcher.toml".into()), &["toml"], |u, f| {
                let r = Settings::export(&u.ctx, &f[0].with_extension("toml"));
                if u.ok(r).is_some() {
                    u.toast(0, t!("Ajustes exportados.", "Settings exported."), "");
                }
            });
        } else {
            self.pick(Pick::File, &["toml"], |u, f| {
                let r = Settings::import(&u.ctx, &f[0]);
                if u.ok(r).is_some() {
                    u.relabel();
                    u.push_cfg();
                    u.rescale();
                    u.toast(0, t!("Ajustes importados.", "Settings imported."), "");
                }
            });
        }
    }
    pub fn java_pick(self: &Rc<Self>, own: bool) {
        self.pick(Pick::File, &[], move |u, f| {
            let (u, v, p) = (u.clone(), u.clone(), f[0].clone());
            u.go(async move {
                let q = p.clone();
                let Some(j) = v.disk(move |_| java::probe(&q)).await else {
                    v.toast(
                        1,
                        t!("Eso no es un Java que funcione.", "That isn't a working Java."),
                        t!("Elige el ejecutable java dentro de su carpeta bin.", "Pick the java executable inside its bin folder."),
                    );
                    return;
                };
                let p = p.to_string_lossy().into_owned();
                if own {
                    v.iset("java_path", &p);
                } else {
                    v.set("game.java_path", &p);
                    v.settings_load("java");
                }
                v.toast(0, format!("Java {} · {}", j.major, j.version), "");
            });
        });
    }
    pub fn nav_toggle(self: &Rc<Self>, id: &str) {
        let r = self.ctx.update_settings(|c| {
            let h = &mut c.look.nav_hidden;
            match h.iter().position(|x| x == id) {
                Some(n) => {
                    h.remove(n);
                }
                None if id != "play" && id != "settings" => h.push(id.into()),
                None => {}
            }
        });
        self.ok(r);
        self.push_cfg();
    }
    pub fn nav_move(self: &Rc<Self>, id: &str, by: i64) {
        let r = self.ctx.update_settings(|c| {
            let mut v: Vec<String> = nav_order(&c.look.nav_order).iter().map(|x| x.to_string()).collect();
            if let Some(n) = v.iter().position(|x| x == id) {
                let m = (n as i64 + by).clamp(0, v.len() as i64 - 1) as usize;
                v.swap(n, m);
            }
            c.look.nav_order = v;
        });
        self.ok(r);
        self.push_cfg();
    }

    // --- Temas ----------------------------------------------------------------------

    pub fn theme_edit(self: &Rc<Self>, id: &str) {
        let mut t = theme::load(&self.ctx, &self.ctx.settings().look.theme);
        if id.is_empty() {
            t.base = if t.is_builtin() { t.id.clone() } else { t.base };
            t.name = t!("Mi tema", "My theme");
            t.id.clear();
        }
        self.cfgg().set_ed_name(s(&t.name));
        self.cfgg().set_editing(true);
        self.cfg.borrow_mut().draft = Some(t);
        self.push_draft(true);
    }
    fn push_draft(&self, all: bool) {
        let Some(t) = self.cfg.borrow().draft.clone() else { return };
        let low = t.low_contrast();
        let g = self.cfgg();
        let v: Vec<g::Token> = theme::TOKENS
            .iter()
            .map(|k| g::Token {
                id: s(k),
                label: s(token_name(k)),
                hex: s(theme::to_hex(t.get(k))),
                value: color(t.get(k)),
                low: low.iter().any(|l| l.0.split(" / ").next() == Some(k)),
            })
            .collect();
        if all {
            g.set_tokens(list(v));
        } else {
            // Mientras se escribe solo cambian la muestra y el aviso: el campo no se toca.
            let m = g.get_tokens();
            for (n, x) in v.into_iter().enumerate() {
                if let Some(old) = m.row_data(n)
                    && (old.value != x.value || old.low != x.low)
                {
                    m.set_row_data(n, g::Token { hex: old.hex, ..x });
                }
            }
        }
        g.set_ed_warning(s(low
            .iter()
            .map(|(p, c)| {
                let (a, b) = p.split_once(" / ").unwrap_or((p, ""));
                t!("{} sobre {}: {} de 4,5", "{} on {}: {} of 4.5", token_name(a), token_name(b), format!("{c:.1}"))
            })
            .collect::<Vec<_>>()
            .join(" · ")));
        self.push_theme();
    }
    pub fn theme_token(&self, id: &str, hex: &str) {
        if let Some(c) = theme::parse_hex(hex) {
            if let Some(d) = self.cfg.borrow_mut().draft.as_mut() {
                d.set(id, c);
            }
            self.push_draft(false);
        }
    }
    pub fn theme_save(self: &Rc<Self>) {
        let Some(mut t) = self.cfg.borrow().draft.clone() else { return };
        let name = self.cfgg().get_ed_name().trim().to_string();
        if name.is_empty() {
            self.toast(1, t!("Ponle un nombre al tema.", "Give the theme a name."), "");
            return;
        }
        t.name = name;
        if t.id.is_empty() {
            t.id = theme::free_id(&self.ctx, &t.name);
        }
        let r = t.save(&self.ctx);
        if self.ok(r).is_some() {
            self.theme_cancel();
            self.set("look.theme", &t.id);
        }
    }
    pub fn theme_cancel(self: &Rc<Self>) {
        self.cfg.borrow_mut().draft = None;
        self.cfgg().set_editing(false);
        self.push_cfg();
    }
    pub fn theme_file(self: &Rc<Self>, save: bool) {
        if save {
            let t = theme::load(&self.ctx, &self.ctx.settings().look.theme);
            self.pick(Pick::Save(format!("{}.toml", fsx::safe_name(&t.name))), &["toml"], move |u, f| {
                let r = fsx::write_atomic(&f[0].with_extension("toml"), t.to_toml().as_bytes());
                if u.ok(r).is_some() {
                    u.toast(0, t!("Tema exportado.", "Theme exported."), "");
                }
            });
        } else {
            self.pick(Pick::File, &["toml"], |u, f| {
                let r = theme::import(&u.ctx, &f[0]);
                if let Some(id) = u.ok(r) {
                    u.set("look.theme", &id);
                }
            });
        }
    }
    pub fn theme_delete(self: &Rc<Self>, id: &str) {
        let id = id.to_string();
        self.confirm(
            t!("¿Borrar este tema?", "Delete this theme?"),
            t!("Irá a la papelera.", "It goes to the trash."),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let r = fsx::trash(&u.ctx.paths.themes().join(format!("{}.toml", fsx::safe_name(&id))));
                u.ok(r);
                u.set("look.theme", "end");
            },
        );
    }

    // --- Perfiles ----------------------------------------------------------------------

    pub fn push_profiles(self: &Rc<Self>) {
        let a = auth::Accounts::load(&self.ctx);
        self.libg().set_profiles(list(
            a.profiles
                .iter()
                .map(|p| g::Profile {
                    name: s(&p.name),
                    uuid: s(&p.uuid),
                    face: to_image(&skin::face(&skin::load(&self.ctx, &p.skin))),
                    on: p.name == a.active,
                })
                .collect(),
        ));
    }
    pub fn profile_use(self: &Rc<Self>, name: &str) {
        let mut a = auth::Accounts::load(&self.ctx);
        a.active = name.into();
        let r = a.save(&self.ctx);
        self.ok(r);
        self.after_profile();
    }
    fn after_profile(self: &Rc<Self>) {
        self.push_player();
        self.push_profiles();
        self.push_edit();
        if self.app().get_page() == "skins" {
            self.load_skins();
        }
    }
    pub fn profile_rename(self: &Rc<Self>, name: &str) {
        fn run(u: &Rc<Ui>, old: String) {
            let mut a = auth::Accounts::load(&u.ctx);
            match a.rename(&old, &u.field()).and_then(|()| a.save(&u.ctx)) {
                Ok(()) => u.after_profile(),
                Err(e) => u.again(&e, move |u| run(u, old)),
            }
        }
        let old = name.to_string();
        self.prompt(
            t!("Cambiar nombre", "Rename"),
            t!(
                "El juego te tratará como a otro jugador: inventario y logros de cada mundo van con el nombre.",
                "The game will treat you as a different player: each world's inventory and advancements follow the name."
            ),
            t!("Nombre de jugador", "Player name"),
            name,
            &t!("Cambiar", "Change"),
            move |u| run(u, old),
        );
    }
    pub fn profile_delete(self: &Rc<Self>, name: &str) {
        let name = name.to_string();
        self.confirm(
            t!("¿Borrar el perfil {}?", "Delete the profile {}?", name),
            t!(
                "Los mundos no se tocan. Si lo creas otra vez con el mismo nombre, recuperas tu inventario.",
                "Worlds are untouched. Create it again with the same name to get your inventory back."
            ),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let mut a = auth::Accounts::load(&u.ctx);
                a.remove(&name);
                let r = a.save(&u.ctx);
                u.ok(r);
                u.after_profile();
            },
        );
    }

    // --- Paleta --------------------------------------------------------------------------

    pub fn palette_open(self: &Rc<Self>) {
        let a = self.app();
        a.set_palette_query("".into());
        self.palette_type();
        a.set_dialog("palette".into());
    }
    pub fn palette_type(self: &Rc<Self>) {
        let q = self.app().get_palette_query().to_string();
        // (orden, argumento, extra, texto, detalle, icono)
        let mut v: Vec<(String, String, String, String, String, &str)> = vec![];
        let verb = (t!("Jugar", "Play"), t!("Editar", "Edit"), t!("Instancia", "Instance"));
        for i in &self.home.borrow().insts {
            v.push(("play".into(), i.id.clone(), String::new(), format!("{} {}", verb.0, i.name), verb.2.clone(), "play"));
            v.push(("edit".into(), i.id.clone(), String::new(), format!("{} {}", verb.1, i.name), verb.2.clone(), "edit"));
        }
        let act = t!("Acción", "Action");
        for (c, x, l, i) in [
            ("create.open", "", t!("Crear instancia", "Create instance"), "plus"),
            ("import.open", "", t!("Importar instancia o modpack", "Import instance or modpack"), "download"),
            ("reload", "", t!("Recargar", "Reload"), "refresh"),
            ("tasks.open", "", t!("Ver tareas", "Show tasks"), "clock"),
            ("skin.add", "", t!("Añadir skin", "Add skin"), "skins"),
            ("profile.add", "", t!("Añadir perfil", "Add profile"), "skins"),
            ("data.folder", "", t!("Abrir carpeta de datos", "Open data folder"), "folder"),
        ] {
            v.push((c.into(), x.into(), String::new(), l, act.clone(), i));
        }
        for p in PAGES {
            v.push(("page".into(), p.into(), String::new(), page_name(p), t!("Sección", "Section"), p));
        }
        for x in theme::list(&self.ctx) {
            v.push(("set".into(), "look.theme".into(), x.id.clone(), t!("Tema {}", "Theme {}", x.name), act.clone(), "palette"));
        }
        let set = t!("Ajuste", "Setting");
        for l in setting_names() {
            v.push(("setting".into(), l.clone(), String::new(), l, set.clone(), "settings"));
        }
        v.retain(|x| matches(&format!("{} {}", x.3, x.4), &q));
        v.truncate(8);
        let a = self.app();
        a.set_palette_at(0);
        a.set_palette(list(
            v.iter().map(|x| g::Pal { cmd: s(&x.0), arg: s(&x.1), label: s(&x.3), detail: s(&x.4), icon: x.5.into() }).collect(),
        ));
        self.cfg.borrow_mut().palette = v.into_iter().map(|x| (x.0, x.1, x.2)).collect();
    }
    pub fn palette_run(self: &Rc<Self>, n: &str) {
        let x = n.parse::<usize>().ok().and_then(|n| self.cfg.borrow().palette.get(n).cloned());
        let Some((cmd, a, b)) = x else { return };
        self.app().set_dialog("".into());
        match cmd.as_str() {
            "set" => self.set(&a, &b),
            "setting" => {
                self.app().set_page("settings".into());
                self.cfgg().set_query(s(a));
            }
            _ => crate::act::act(self, &cmd, &a, &b),
        }
    }
}
/// Nombres tal como salen en Ajustes: la paleta los busca allí.
fn setting_names() -> Vec<String> {
    vec![
        t!("Idioma", "Language"),
        t!("Al empezar a jugar", "When you start playing"),
        t!("Al terminar", "When you finish"),
        t!("Pantalla de inicio", "Start screen"),
        t!("Tema", "Theme"),
        t!("Color de detalle", "Accent color"),
        t!("Escena", "Scene"),
        t!("Densidad", "Density"),
        t!("Tamaño de la interfaz", "Interface size"),
        t!("Navegación", "Navigation"),
        t!("Secciones", "Sections"),
        t!("Reducir movimiento", "Reduce motion"),
        t!("Memoria", "Memory"),
        t!("Argumentos de Java", "Java arguments"),
        t!("Descargas a la vez", "Simultaneous downloads"),
        t!("Perfiles de jugador", "Player profiles"),
        t!("Carpeta de datos", "Data folder"),
        t!("Espacio usado", "Space used"),
    ]
}
fn theme_row(t: &Theme) -> g::Theme {
    let v = |k: &str| color(t.get(k));
    g::Theme {
        id: s(&t.id),
        name: s(&t.name),
        bg: v("bg"),
        panel: v("panel"),
        raised: v("raised"),
        text: v("text"),
        accent: v("accent"),
        action: v("action"),
        own: !t.is_builtin(),
    }
}
