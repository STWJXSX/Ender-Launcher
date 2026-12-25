//! Aspecto, servidores, capturas y diagnóstico de fallos.
use crate::app::{Pick, Ui, choice, list, s};
use crate::g;
use crate::img::{Lazy, Src, decode, to_image};
use ender_core::content::Kind;
use ender_core::launch::Quick;
use ender_core::{auth, bisect, content, crash, fsx, instance, servers, shots, skin, t};
use slint::Image;
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
pub struct Library {
    yaw: f32,
    pitch: f32,
    skin: image::RgbaImage,
    cape: Option<image::RgbaImage>,
    slim: bool,
    shots: Vec<shots::Shot>,
    report: Option<crash::Report>,
    asked: u32,
}
#[derive(Clone)]
pub struct Srv {
    at: usize,
    s: servers::Server,
    /// `None` mientras se pregunta; `Err` si no contesta.
    st: Option<Result<servers::Status, ()>>,
}
pub enum ShotRow {
    Head(String),
    Shots(Vec<shots::Shot>),
}
pub fn server_model(u: &Rc<Ui>) -> Rc<Lazy<Srv, g::Server>> {
    Lazy::new(u, |x: &Srv, img| {
        let png = match &x.st {
            Some(Ok(s)) if !s.icon.is_empty() => &s.icon,
            _ => &x.s.icon,
        };
        let mut r = g::Server {
            at: x.at as i32,
            name: s(&x.s.name),
            ip: s(&x.s.ip),
            icon: decode(png).map(|i| to_image(&i)).unwrap_or_else(|| img(&Src::Block("grass".into()))),
            ..Default::default()
        };
        match &x.st {
            None => r.text = s(t!("Preguntando", "Asking")),
            Some(Err(())) => {
                r.level = 1;
                r.text = s(t!("No contesta", "Not responding"));
            }
            Some(Ok(o)) => {
                r.text = s(o.motd.replace('\n', " "));
                r.players = s(t!("{} de {}", "{} of {}", o.online, o.max));
                r.ping = s(format!("{} ms", o.ping_ms));
                r.level = if o.ping_ms > 250 { 2 } else { 0 };
            }
        }
        r
    })
}
pub fn shot_model(u: &Rc<Ui>) -> Rc<Lazy<ShotRow, g::ShotLine>> {
    Lazy::new(u, |r: &ShotRow, img| match r {
        ShotRow::Head(h) => g::ShotLine { head: s(h), ..Default::default() },
        ShotRow::Shots(v) => {
            let one = |n: usize| {
                v.get(n).map_or_else(
                    || g::Shot { empty: true, ..Default::default() },
                    |x| g::Shot {
                        path: s(x.path.to_string_lossy()),
                        title: s(&x.instance_name),
                        line: s(shot_line(x)),
                        thumb: img(&Src::Thumb(x.path.clone(), 320, 180)),
                        empty: false,
                    },
                )
            };
            g::ShotLine { head: "".into(), a: one(0), b: one(1), c: one(2), d: one(3) }
        }
    })
}
fn shot_line(x: &shots::Shot) -> String {
    let (y, m, d, h, mi, _) = fsx::civil(fsx::local(x.when));
    format!("{} · {d}/{m}/{y} {h}:{mi:02}", x.instance_name)
}

impl Ui {
    // --- Skins ---------------------------------------------------------------------

    pub fn load_skins(self: &Rc<Self>) {
        let l = self.libg();
        let acc = auth::Accounts::load(&self.ctx);
        let p = acc.active().cloned().unwrap_or_default();
        let (capes, skins): (Vec<String>, Vec<String>) = skin::list(&self.ctx).into_iter().partition(|n| n.starts_with("cape-"));
        let row = |n: &String| {
            let im = skin::load(&self.ctx, n);
            g::Skin { file: s(n), name: s(n.trim_end_matches(".png")), face: to_image(&skin::face(&im)), on: *n == p.skin }
        };
        let mut v = vec![g::Skin {
            file: "".into(),
            name: s(t!("De serie", "Default")),
            face: to_image(&skin::face(&skin::load(&self.ctx, ""))),
            on: p.skin.is_empty(),
        }];
        v.extend(skins.iter().map(row));
        l.set_skins(list(v));
        let mut c = vec![g::Skin { file: "".into(), name: s(t!("Sin capa", "No cape")), on: p.cape.is_empty(), ..Default::default() }];
        c.extend(capes.iter().map(|n| {
            let im = skin::load(&self.ctx, n);
            // Cara exterior de la capa: 10×16 desde (1,1), a la escala de la imagen.
            let k = (im.width() / 64).max(1);
            let front = image::imageops::crop_imm(&im, k, k, 10 * k, 16 * k).to_image();
            g::Skin {
                file: s(n),
                name: s(n.trim_start_matches("cape-").trim_end_matches(".png")),
                face: to_image(&front),
                on: *n == p.cape,
            }
        }));
        l.set_capes(list(c));
        l.set_slim(p.slim);
        l.set_has_skin(!p.skin.is_empty());
        l.set_skin_name(s(&p.skin));
        let mut x = self.lib.borrow_mut();
        x.skin = skin::load(&self.ctx, &p.skin);
        x.cape = (!p.cape.is_empty()).then(|| skin::load(&self.ctx, &p.cape));
        x.slim = p.slim;
        if x.yaw == 0.0 && x.pitch == 0.0 {
            (x.yaw, x.pitch) = (0.5, 0.15);
        }
        drop(x);
        self.render_skin();
    }
    pub fn turn_skin(self: &Rc<Self>, dx: &str, dy: &str) {
        let mut x = self.lib.borrow_mut();
        x.yaw += dx.parse::<f32>().unwrap_or(0.0) * 0.012;
        x.pitch = (x.pitch + dy.parse::<f32>().unwrap_or(0.0) * 0.008).clamp(-0.6, 0.6);
        drop(x);
        self.render_skin();
    }
    fn render_skin(&self) {
        let x = self.lib.borrow();
        self.libg().set_view(to_image(&skin::render(&x.skin, x.cape.as_ref(), x.slim, x.yaw, x.pitch, 240, 400)));
    }
    /// Cambia el perfil activo; si aún no hay, lo pide antes.
    pub fn profile_edit(self: &Rc<Self>, f: impl FnOnce(&mut auth::Profile) + 'static) {
        let mut a = auth::Accounts::load(&self.ctx);
        let name = a.active.clone();
        let Some(p) = a.get_mut(&name) else {
            self.ask_profile(move |u| u.profile_edit(f));
            return;
        };
        f(p);
        let r = a.save(&self.ctx);
        self.ok(r);
        self.push_player();
        self.load_skins();
    }
    pub fn skin_add(self: &Rc<Self>, cape: bool) {
        self.pick(Pick::File, &["png"], move |u, f| {
            if cape {
                let r = skin::add_cape(&u.ctx, &f[0]);
                if let Some(n) = u.ok(r) {
                    u.profile_edit(move |p| p.cape = n);
                }
            } else {
                u.skin_use_file(&f[0]);
            }
        });
    }
    pub fn skin_use_file(self: &Rc<Self>, f: &std::path::Path) {
        let r = skin::add(&self.ctx, f);
        if let Some(n) = self.ok(r) {
            let slim = skin::looks_slim(&skin::load(&self.ctx, &n));
            self.profile_edit(move |p| (p.skin, p.slim) = (n, slim));
        }
    }
    pub fn skin_menu(self: &Rc<Self>, f: &str, at: &str) {
        self.menu(
            at,
            vec![
                ("skin.export", f, t!("Guardar como", "Save as"), "upload", false),
                ("skin.delete", f, t!("Borrar", "Delete"), "trash", true),
            ],
        );
    }
    pub fn skin_export(self: &Rc<Self>, f: &str) {
        let f = f.to_string();
        self.pick(Pick::Save(f.clone()), &["png"], move |u, to| {
            let r = skin::export(&u.ctx, &f, &to[0].with_extension("png"));
            if u.ok(r).is_some() {
                u.toast(0, t!("Guardada.", "Saved."), "");
            }
        });
    }
    pub fn skin_delete(self: &Rc<Self>, f: &str) {
        let f = f.to_string();
        self.confirm(
            t!("¿Borrar esta skin?", "Delete this skin?"),
            t!("Irá a la papelera.", "It goes to the trash."),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let mut a = auth::Accounts::load(&u.ctx);
                for p in &mut a.profiles {
                    if p.skin == f {
                        (p.skin, p.slim) = (String::new(), false);
                    }
                    if p.cape == f {
                        p.cape.clear();
                    }
                }
                let r = a.save(&u.ctx).and_then(|()| fsx::trash(&skin::path(&u.ctx, &f)));
                u.ok(r);
                u.push_player();
                u.load_skins();
            },
        );
    }

    // --- Servidores ------------------------------------------------------------------

    pub fn load_servers(self: &Rc<Self>) {
        let Some(i) = self.inst(&self.libg().get_servers_of()) else {
            self.m().servers.set(vec![]);
            return;
        };
        let r = servers::list(&self.ctx, &i);
        let v = self.ok(r).unwrap_or_default();
        let n = {
            let mut l = self.lib.borrow_mut();
            l.asked += 1;
            l.asked
        };
        self.m().servers.set(v.iter().cloned().enumerate().map(|(at, s)| Srv { at, s, st: None }).collect());
        for (at, x) in v.into_iter().enumerate() {
            let u = self.clone();
            self.go(async move {
                let ip = x.ip.clone();
                let r = u.bg(async move { tokio::time::timeout(Duration::from_secs(6), servers::ping(&ip)).await }).await;
                if u.lib.borrow().asked != n {
                    return;
                }
                let st = match r {
                    Ok(Ok(s)) => Ok(s),
                    _ => Err(()),
                };
                u.m().servers.update(|s| {
                    let hit = s.at == at;
                    if hit {
                        s.st = Some(st.clone());
                    }
                    hit
                });
            });
        }
    }
    pub fn server_save(self: &Rc<Self>) {
        let l = self.libg();
        let Some(i) = self.inst(&l.get_servers_of()) else { return };
        let at = l.get_srv_at();
        match servers::put(&self.ctx, &i, usize::try_from(at).ok(), l.get_srv_name().trim(), l.get_srv_ip().trim()) {
            Ok(()) => {
                self.app().set_dialog("".into());
                self.load_servers();
            }
            Err(e) => {
                let (a, b) = e.explain();
                self.app().set_dlg_error(s(format!("{a} {b}").trim()));
            }
        }
    }
    pub fn server_remove(self: &Rc<Self>, at: &str, name: &str) {
        let (Some(i), Ok(at)) = (self.inst(&self.libg().get_servers_of()), at.parse::<usize>()) else { return };
        self.confirm(
            t!("¿Quitar {}?", "Remove {}?", name),
            t!("Sale de la lista multijugador de esta instancia.", "It leaves this instance's multiplayer list."),
            vec![],
            &t!("Quitar", "Remove"),
            true,
            move |u| {
                let r = servers::remove(&u.ctx, &i, at);
                u.ok(r);
                u.load_servers();
            },
        );
    }
    pub fn server_join(self: &Rc<Self>, ip: &str) {
        let id = self.libg().get_servers_of().to_string();
        self.play(&id, Quick::Server(ip.into()), false);
    }

    // --- Capturas ----------------------------------------------------------------------

    pub fn load_shots(self: &Rc<Self>) {
        let u = self.clone();
        self.go(async move {
            let v = u.disk(shots::list).await;
            let l = u.libg();
            let mut c = vec![choice("", t!("Todas las instancias", "All instances"), "")];
            for x in &v {
                if !c.iter().any(|c| c.id == x.instance.as_str()) {
                    c.push(choice(&x.instance, &x.instance_name, ""));
                }
            }
            if !c.iter().any(|c| c.id == l.get_shots_of()) {
                l.set_shots_of("".into());
            }
            l.set_shot_insts(list(c));
            let of = l.get_shots_of();
            let v: Vec<shots::Shot> = v.into_iter().filter(|x| of.is_empty() || x.instance == of.as_str()).collect();
            let mut rows = vec![];
            let mut day = String::new();
            for x in &v {
                let (y, m, d, ..) = fsx::civil(fsx::local(x.when));
                let h = format!("{d}/{m}/{y}");
                if h != day {
                    rows.push(ShotRow::Head(h.clone()));
                    day = h;
                }
                match rows.last_mut() {
                    Some(ShotRow::Shots(r)) if r.len() < 4 => r.push(x.clone()),
                    _ => rows.push(ShotRow::Shots(vec![x.clone()])),
                }
            }
            l.set_shot_count(v.len() as i32);
            u.lib.borrow_mut().shots = v;
            u.m().shots.set(rows);
        });
    }
    pub fn shot_open(self: &Rc<Self>, path: &str) {
        let Some(x) = self.lib.borrow().shots.iter().find(|x| x.path.to_string_lossy() == path).cloned() else { return };
        let l = self.libg();
        l.set_shot(Image::default());
        l.set_shot_path(path.into());
        l.set_shot_line(s(shot_line(&x)));
        self.app().set_dialog("shot".into());
        let (u, want) = (self.clone(), path.to_string());
        self.go(async move {
            let im = u
                .disk(move |_| {
                    image::open(&x.path).ok().map(|i| if i.width() > 1920 { i.thumbnail(1920, 1200).to_rgba8() } else { i.to_rgba8() })
                })
                .await;
            // La captura grande no entra en la caché: se suelta al cerrar.
            if let Some(im) = im.filter(|_| u.libg().get_shot_path() == want.as_str()) {
                u.libg().set_shot(to_image(&im));
            }
        });
    }
    pub fn shot_step(self: &Rc<Self>, by: i64) {
        let now = self.libg().get_shot_path();
        let next = {
            let l = self.lib.borrow();
            let at = l.shots.iter().position(|x| x.path.to_string_lossy() == now.as_str()).unwrap_or(0) as i64;
            l.shots.get((at + by).clamp(0, l.shots.len() as i64 - 1) as usize).map(|x| x.path.to_string_lossy().into_owned())
        };
        if let Some(p) = next {
            self.shot_open(&p);
        }
    }
    pub fn shot_copy(self: &Rc<Self>, p: &str) {
        let (u, p) = (self.clone(), p.to_string());
        self.go(async move {
            if let Some(im) = u.disk(move |_| image::open(p).ok().map(|i| i.to_rgba8())).await {
                let (w, h) = (im.width() as usize, im.height() as usize);
                u.clipboard(
                    |c| c.set_image(arboard::ImageData { width: w, height: h, bytes: im.into_raw().into() }),
                    t!("Captura copiada.", "Screenshot copied."),
                );
            }
        });
    }
    pub fn shot_scene(self: &Rc<Self>, p: &str) {
        let of = self.lib.borrow().shots.iter().find(|x| x.path.to_string_lossy() == p).map(|x| x.instance.clone());
        self.app().set_dialog("".into());
        if let Some(id) = of {
            self.scene_from(id, p.into());
        }
    }
    pub fn shot_delete(self: &Rc<Self>, p: &str) {
        let p = std::path::PathBuf::from(p);
        self.confirm(
            t!("¿Borrar esta captura?", "Delete this screenshot?"),
            t!("Irá a la papelera.", "It goes to the trash."),
            vec![],
            &t!("Borrar", "Delete"),
            true,
            move |u| {
                let r = fsx::trash(&p);
                u.ok(r);
                u.load_shots();
            },
        );
    }

    // --- Fallos --------------------------------------------------------------------------

    pub fn diagnose(self: &Rc<Self>, id: &str) {
        let Ok(i) = instance::load(&self.ctx, id) else { return };
        let l = self.libg();
        l.set_crash_id(s(id));
        l.set_crash_link("".into());
        self.push_bisect(&i);
        self.app().set_page("crash".into());
        let u = self.clone();
        self.go(async move {
            let j = i.clone();
            let (r, crashed) =
                u.disk(move |ctx| (crash::analyze(ctx, &j), ender_core::watch::last_exit(ctx, &j.id).is_some_and(|e| e.crashed))).await;
            let l = u.libg();
            l.set_crash_title(s(if crashed {
                t!("{} se cerró por un fallo", "{} crashed", i.name)
            } else {
                t!("Última partida de {}", "Latest session of {}", i.name)
            }));
            // Si terminó bien, no se inventa un fallo: solo se enseña lo que dice el registro.
            let causes = r
                .causes
                .iter()
                .enumerate()
                .map(|(n, c)| {
                    let a = match c.fix.as_str() {
                        "memory" => t!("Cambiar memoria", "Change memory"),
                        "java" => t!("Usar el Java correcto", "Use the right Java"),
                        "content" => t!("Revisar mods", "Review mods"),
                        "mod" if !c.file.is_empty() => t!("Desactivar", "Disable"),
                        "mod" => t!("Revisar mods", "Review mods"),
                        "repair" => t!("Reparar", "Repair"),
                        "folder" => t!("Abrir carpeta", "Open folder"),
                        "gpu" => t!("Ver gráficos", "Graphics options"),
                        "jvm" => t!("Ver argumentos", "Show arguments"),
                        "space" => t!("Liberar espacio", "Free up space"),
                        "worlds" => t!("Ver mundos", "Show worlds"),
                        _ => String::new(),
                    };
                    g::Cause { title: s(&c.title), detail: s(&c.detail), action: s(a), cmd: s(format!("crash.fix{n}")) }
                })
                .collect();
            l.set_causes(list(causes));
            let mut lines = crash::lines(&r.text);
            lines.truncate(4000);
            l.set_crash_log(list(lines.into_iter().map(|x| g::Line { level: i32::from(x.level), text: s(x.text) }).collect()));
            u.lib.borrow_mut().report = Some(r);
        });
    }
    pub fn crash_text(&self) -> String {
        crash::redact(self.lib.borrow().report.as_ref().map_or("", |r| &r.text))
    }
    pub fn crash_fix(self: &Rc<Self>, n: usize) {
        let id = self.libg().get_crash_id().to_string();
        let Some((fix, file)) = self.lib.borrow().report.as_ref().and_then(|r| r.causes.get(n)).map(|c| (c.fix.clone(), c.file.clone()))
        else {
            return;
        };
        let Ok(i) = instance::load(&self.ctx, &id) else { return };
        match fix.as_str() {
            "memory" | "jvm" => self.edit(&id, "perf"),
            "gpu" => self.edit(&id, "window"),
            "worlds" => self.edit(&id, "worlds"),
            "repair" => self.install(&id, true),
            "folder" => self.open_dir(i.game_dir(&self.ctx)),
            "space" => self.settings_open("data"),
            "java" => {
                self.edit(&id, "perf");
                self.iset("java_path", "auto");
                self.toast(0, t!("Se usará el Java que pide esta versión.", "The Java this version needs will be used."), "");
            }
            "mod" if !file.is_empty() => {
                let r = content::set_enabled(&self.ctx, &i, Kind::Mod, &file, false);
                if self.ok(r).is_some() {
                    self.toast(
                        0,
                        t!("{} está desactivado.", "{} is disabled.", file),
                        t!("Prueba a jugar otra vez.", "Try playing again."),
                    );
                    self.check_selected();
                }
            }
            _ => self.edit(&id, "content"),
        }
    }
    fn push_bisect(&self, i: &instance::Instance) {
        let l = self.libg();
        match bisect::current(&self.ctx, i) {
            Some(b) => {
                l.set_bisect(b.round as i32);
                l.set_bisect_text(s(t!(
                    "Quedan {} sospechosos. Ahora hay {} mods activos. Juega y di si falla.",
                    "{} suspects left. {} mods are enabled now. Play and say whether it fails.",
                    b.suspects.len(),
                    b.testing.len()
                )));
            }
            None => l.set_bisect(0),
        }
    }
    pub fn bisect(self: &Rc<Self>, id: &str, step: &str, failed: bool) {
        let Ok(i) = instance::load(&self.ctx, id) else { return };
        let r = match step {
            "start" => bisect::start(&self.ctx, &i),
            "answer" => bisect::answer(&self.ctx, &i, failed),
            _ => {
                let r = bisect::stop(&self.ctx, &i);
                if self.ok(r).is_some() {
                    self.toast(0, t!("Tus mods están como al principio.", "Your mods are back as they were."), "");
                }
                self.push_bisect(&i);
                return;
            }
        };
        match self.ok(r) {
            Some(bisect::Next::Test(_)) => self.diagnose(id),
            Some(bisect::Next::Culprit(files)) => {
                self.push_bisect(&i);
                let rows = content::rows(&self.ctx, &i, Kind::Mod, &i.mods_dir(&self.ctx));
                let names: Vec<String> =
                    files.iter().map(|f| rows.iter().find(|r| r.item.file == *f).map_or(f.clone(), |r| r.item.title.clone())).collect();
                let title = if names.len() == 1 {
                    t!("El culpable es {}", "The culprit is {}", names[0])
                } else {
                    t!("El fallo está entre estos mods", "The problem is among these mods")
                };
                self.confirm(
                    title,
                    t!("Tus mods ya están como al principio. ¿Lo desactivo?", "Your mods are already back as they were. Disable it?"),
                    if names.len() > 1 { names } else { vec![] },
                    &t!("Desactivar", "Disable"),
                    false,
                    move |u| {
                        let r = files.iter().try_for_each(|f| content::set_enabled(&u.ctx, &i, Kind::Mod, f, false).map(|_| ()));
                        u.ok(r);
                        u.check_selected();
                    },
                );
            }
            None => {}
        }
    }
}
