//! Núcleo del puente: hilo de interfaz, trabajo en segundo plano, tareas y diálogos.
use crate::g;
use crate::img::Images;
use ender_core::{Ctx, Error, Progress, Result, fsx, t};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, OnceCell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T>> + Send>>;
type Make = Rc<dyn Fn(Ctx, Progress) -> Fut<String>>;
type Done = Rc<dyn Fn(&Rc<Ui>, String)>;
type Later = Box<dyn FnOnce(&Rc<Ui>)>;

pub struct Task {
    pub id: i32,
    pub key: String,
    pub title: String,
    pub p: Progress,
    /// 0 en marcha · 1 hecha · 2 fallida · 3 cancelada
    pub state: i32,
    error: String,
    make: Make,
    done: Done,
    seen: (u64, Instant, f64),
}
pub struct Ui {
    pub ctx: Ctx,
    pub win: g::Main,
    pub rt: tokio::runtime::Handle,
    pub imgs: RefCell<Images>,
    pub home: RefCell<crate::home::Home>,
    pub ed: RefCell<crate::edit::Edit>,
    pub ex: RefCell<crate::explore::Explore>,
    pub lib: RefCell<crate::library::Library>,
    pub cfg: RefCell<crate::settings::Conf>,
    pub models: OnceCell<Models>,
    pub tasks: RefCell<Vec<Task>>,
    next: Cell<i32>,
    pub poll: slint::Timer,
    pub pending: RefCell<Option<Later>>,
    clip: RefCell<Option<arboard::Clipboard>>,
    toasts: slint::Timer,
    pub focused: Cell<bool>,
}
pub struct Models {
    pub inst: Rc<crate::img::Lazy<crate::home::Row, g::InstRow>>,
    pub items: Rc<crate::img::Lazy<crate::edit::Row, g::Item>>,
    pub hits: Rc<crate::img::Lazy<crate::explore::Hit, g::Hit>>,
    pub shots: Rc<crate::img::Lazy<crate::library::ShotRow, g::ShotLine>>,
    pub servers: Rc<crate::img::Lazy<crate::library::Srv, g::Server>>,
    pub worlds: Rc<crate::img::Lazy<ender_core::worlds::World, g::World>>,
    pub gallery: Rc<crate::img::Lazy<crate::img::Src, slint::Image>>,
}
thread_local! { static UI: OnceCell<Rc<Ui>> = const { OnceCell::new() }; }

/// Ejecuta algo en el hilo de la interfaz desde cualquier otro.
pub fn on_ui(f: impl FnOnce(&Rc<Ui>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_ui(f));
}
pub fn with_ui(f: impl FnOnce(&Rc<Ui>)) {
    let u = UI.with(|u| u.get().cloned());
    if let Some(u) = u {
        f(&u);
    }
}
pub fn list<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}
pub fn s(x: impl AsRef<str>) -> SharedString {
    SharedString::from(x.as_ref())
}
pub fn choice(id: impl AsRef<str>, label: impl AsRef<str>, detail: impl AsRef<str>) -> g::Choice {
    g::Choice { id: s(id), label: s(label), detail: s(detail) }
}

impl Ui {
    pub fn new(ctx: Ctx, win: g::Main, rt: tokio::runtime::Handle) -> Rc<Ui> {
        let u = Rc::new(Ui {
            ctx,
            win,
            rt,
            imgs: RefCell::default(),
            home: RefCell::default(),
            ed: RefCell::default(),
            ex: RefCell::default(),
            lib: RefCell::default(),
            cfg: RefCell::default(),
            models: OnceCell::new(),
            tasks: RefCell::default(),
            next: Cell::new(1),
            poll: slint::Timer::default(),
            pending: RefCell::default(),
            clip: RefCell::default(),
            toasts: slint::Timer::default(),
            focused: Cell::new(true),
        });
        let m = Models {
            inst: crate::home::model(&u),
            items: crate::edit::model(&u),
            hits: crate::explore::model(&u),
            shots: crate::library::shot_model(&u),
            servers: crate::library::server_model(&u),
            worlds: crate::edit::world_model(&u),
            gallery: crate::img::Lazy::new(&u, |s: &crate::img::Src, img| img(s)),
        };
        u.app().set_instances(m.inst.clone().into());
        u.edg().set_items(m.items.clone().into());
        u.edg().set_worlds(m.worlds.clone().into());
        u.exg().set_hits(m.hits.clone().into());
        u.exg().set_gallery(m.gallery.clone().into());
        u.libg().set_shots(m.shots.clone().into());
        u.libg().set_servers(m.servers.clone().into());
        let _ = u.models.set(m);
        UI.with(|x| {
            let _ = x.set(u.clone());
        });
        u
    }
    pub fn m(&self) -> &Models {
        self.models.get().expect("modelos listos")
    }
    pub fn app(&self) -> g::App<'_> {
        self.win.global()
    }
    pub fn edg(&self) -> g::Ed<'_> {
        self.win.global()
    }
    pub fn exg(&self) -> g::Ex<'_> {
        self.win.global()
    }
    pub fn libg(&self) -> g::Lib<'_> {
        self.win.global()
    }
    pub fn cfgg(&self) -> g::Cfg<'_> {
        self.win.global()
    }

    pub fn go(&self, f: impl Future<Output = ()> + 'static) {
        let _ = slint::spawn_local(f);
    }
    /// Trabajo de red en el runtime; se espera desde el hilo de la interfaz sin bloquearlo.
    pub async fn bg<T: Send + 'static>(&self, f: impl Future<Output = T> + Send + 'static) -> T {
        match self.rt.spawn(f).await {
            Ok(v) => v,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }
    /// Trabajo de disco o CPU.
    pub async fn disk<T: Send + 'static>(&self, f: impl FnOnce(&Ctx) -> T + Send + 'static) -> T {
        let ctx = self.ctx.clone();
        match self.rt.spawn_blocking(move || f(&ctx)).await {
            Ok(v) => v,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }

    pub fn toast(self: &Rc<Self>, level: i32, title: impl AsRef<str>, detail: impl AsRef<str>) {
        self.toast_do(level, title, detail, "", "");
    }
    pub fn toast_do(self: &Rc<Self>, level: i32, title: impl AsRef<str>, detail: impl AsRef<str>, action: &str, cmd: &str) {
        let a = self.app();
        a.set_toast_level(level);
        a.set_toast_detail(s(detail));
        a.set_toast_action(s(action));
        a.set_toast_cmd(s(cmd));
        a.set_toast(s(title));
        // Los errores se quedan hasta que alguien los lee.
        self.toasts.stop();
        if level != 1 {
            let w = Rc::downgrade(self);
            self.toasts.start(slint::TimerMode::SingleShot, Duration::from_secs(6), move || {
                if let Some(u) = w.upgrade() {
                    u.app().set_toast("".into());
                }
            });
        }
    }
    pub fn fail(self: &Rc<Self>, e: &Error) {
        if !e.is_cancelled() {
            let (a, b) = e.explain();
            tracing::warn!("{e}");
            self.toast(1, a, b);
        }
    }
    /// Muestra el error si lo hay y devuelve el valor.
    pub fn ok<T>(self: &Rc<Self>, r: Result<T>) -> Option<T> {
        r.inspect_err(|e| self.fail(e)).ok()
    }

    pub fn confirm(
        &self,
        title: impl AsRef<str>,
        text: impl AsRef<str>,
        lines: Vec<String>,
        ok: &str,
        danger: bool,
        f: impl FnOnce(&Rc<Ui>) + 'static,
    ) {
        let a = self.app();
        self.reset_dialog(title, text, ok, danger);
        a.set_dlg_lines(list(lines.iter().map(s).collect()));
        *self.pending.borrow_mut() = Some(Box::new(f));
        a.set_dialog("confirm".into());
    }
    pub fn prompt(
        &self,
        title: impl AsRef<str>,
        text: impl AsRef<str>,
        label: impl AsRef<str>,
        value: &str,
        ok: &str,
        f: impl FnOnce(&Rc<Ui>) + 'static,
    ) {
        self.reset_dialog(title, text, ok, false);
        let a = self.app();
        a.set_dlg_label(s(label));
        a.set_dlg_field(s(value));
        *self.pending.borrow_mut() = Some(Box::new(f));
        a.set_dialog("prompt".into());
    }
    fn reset_dialog(&self, title: impl AsRef<str>, text: impl AsRef<str>, ok: &str, danger: bool) {
        let a = self.app();
        a.set_dialog("".into());
        a.set_dlg_title(s(title));
        a.set_dlg_text(s(text));
        a.set_dlg_ok(s(ok));
        a.set_dlg_danger(danger);
        a.set_dlg_lines(list(vec![]));
        a.set_dlg_warnings(list(vec![]));
        a.set_dlg_check(false);
        a.set_dlg_check_text("".into());
        a.set_dlg_error("".into());
    }
    pub fn field(&self) -> String {
        self.app().get_dlg_field().trim().to_string()
    }
    /// Desde un `prompt`: deja el diálogo abierto con el error a la vista.
    pub fn again(&self, e: &Error, f: impl FnOnce(&Rc<Ui>) + 'static) {
        let (a, b) = e.explain();
        self.app().set_dlg_error(s(format!("{a} {b}").trim()));
        *self.pending.borrow_mut() = Some(Box::new(f));
        self.app().set_dialog("prompt".into());
    }

    /// Menú contextual: (orden, argumento, texto, icono, peligroso).
    pub fn menu(&self, at: &str, v: Vec<(&str, &str, String, &str, bool)>) {
        let m = self.win.global::<g::Menu>();
        m.set_items(list(
            v.into_iter()
                .map(|(c, a, l, i, d)| g::MenuEntry { cmd: s(c), arg: s(a), label: s(l), icon: s(i), danger: d, on: false })
                .collect(),
        ));
        let (x, y) = at.split_once(',').unwrap_or(("0", "0"));
        m.invoke_show(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
    }

    pub fn copy(self: &Rc<Self>, text: String) {
        self.clipboard(|c| c.set_text(text), t!("Copiado.", "Copied."));
    }
    pub fn clipboard(self: &Rc<Self>, f: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<(), arboard::Error>, ok: String) {
        let mut c = self.clip.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        let r = c.as_mut().map(f);
        drop(c);
        match r {
            Some(Ok(())) if !ok.is_empty() => self.toast(0, ok, ""),
            Some(Ok(())) => {}
            _ => self.toast(1, t!("No se pudo usar el portapapeles.", "Couldn't use the clipboard."), ""),
        }
    }
    pub fn open(self: &Rc<Self>, target: impl AsRef<std::ffi::OsStr>) {
        if let Err(e) = open::that_detached(&target) {
            self.toast(1, t!("No se pudo abrir.", "Couldn't open it."), format!("{}: {e}", target.as_ref().to_string_lossy()));
        }
    }
    pub fn open_dir(self: &Rc<Self>, p: std::path::PathBuf) {
        if self.ok(fsx::mkdirs(&p)).is_some() {
            self.open(p);
        }
    }

    // --- Tareas -----------------------------------------------------------------

    pub fn busy(&self, key: &str) -> bool {
        self.tasks.borrow().iter().any(|t| t.state == 0 && t.key == key)
    }
    pub fn running_tasks(&self) -> usize {
        self.tasks.borrow().iter().filter(|t| t.state == 0).count()
    }
    /// Lanza una tarea visible, cancelable y repetible. `key` evita lanzar dos iguales.
    pub fn task(
        self: &Rc<Self>,
        key: &str,
        title: impl Into<String>,
        make: impl Fn(Ctx, Progress) -> Fut<String> + 'static,
        done: impl Fn(&Rc<Ui>, String) + 'static,
    ) {
        if self.busy(key) {
            self.app().set_tasks_open(true);
            return;
        }
        self.tasks.borrow_mut().retain(|t| t.key != key || t.state == 0);
        self.start(key.into(), title.into(), Rc::new(make), Rc::new(done));
    }
    fn start(self: &Rc<Self>, key: String, title: String, make: Make, done: Done) {
        let id = self.next.replace(self.next.get() + 1);
        let p = Progress::default();
        let job = make(self.ctx.clone(), p.clone());
        self.tasks
            .borrow_mut()
            .insert(0, Task { id, key: key.clone(), title, p, state: 0, error: String::new(), make, done, seen: (0, Instant::now(), 0.0) });
        self.push_tasks();
        self.push_sel();
        if !self.poll.running() {
            let w = Rc::downgrade(self);
            self.poll.start(slint::TimerMode::Repeated, Duration::from_millis(120), move || {
                if let Some(u) = w.upgrade() {
                    u.push_tasks();
                    u.push_progress();
                }
            });
        }
        let u = self.clone();
        self.go(async move {
            let r = u.bg(job).await;
            u.finish(id, r);
        });
    }
    fn finish(self: &Rc<Self>, id: i32, r: Result<String>) {
        let (mut ok, mut title, mut err) = (None, String::new(), None);
        if let Some(t) = self.tasks.borrow_mut().iter_mut().find(|t| t.id == id) {
            title = t.title.clone();
            match r {
                Ok(v) => {
                    t.state = 1;
                    ok = Some((t.done.clone(), v));
                }
                Err(e) if e.is_cancelled() => t.state = 3,
                Err(e) => {
                    let (a, b) = e.explain();
                    tracing::warn!("{title}: {e}");
                    t.state = 2;
                    t.error = format!("{a} {b}");
                    err = Some((a, b));
                }
            }
        }
        if self.running_tasks() == 0 {
            self.poll.stop();
        }
        self.push_tasks();
        self.push_sel();
        if let Some((a, b)) = err {
            self.toast_do(1, a, b, &t!("Ver tareas", "Show tasks"), "tasks.open");
            self.notify(&t!("{}: ha fallado", "{}: failed", title));
        } else if let Some((f, v)) = ok {
            f(self, v);
            self.notify(&t!("{}: terminado", "{}: finished", title));
        }
    }
    /// Aviso del sistema, solo con la ventana detrás.
    fn notify(&self, text: &str) {
        if self.focused.get() || !self.ctx.settings().notifications {
            return;
        }
        let text = text.to_string();
        self.rt.spawn_blocking(move || crate::sys::notify(&text));
    }
    pub fn retry(self: &Rc<Self>, id: i32) {
        let t = self.tasks.borrow().iter().position(|t| t.id == id && t.state >= 2);
        if let Some(i) = t {
            let t = self.tasks.borrow_mut().remove(i);
            self.start(t.key, t.title, t.make, t.done);
        }
    }
    pub fn push_tasks(&self) {
        let mut v = vec![];
        let (mut done, mut total, mut open, mut unknown) = (0, 0, 0, 0);
        for t in self.tasks.borrow_mut().iter_mut() {
            let (d, n) = t.p.get();
            if t.state == 0 {
                open += 1;
                if n == 0 {
                    unknown += 1;
                }
                done += d.min(n);
                total += n;
                let dt = t.seen.1.elapsed().as_secs_f64();
                if d < t.seen.0 {
                    t.seen = (d, Instant::now(), 0.0);
                } else if dt >= 1.0 {
                    let now = (d - t.seen.0) as f64 / dt;
                    t.seen = (d, Instant::now(), if t.seen.2 == 0.0 { now } else { t.seen.2 * 0.6 + now * 0.4 });
                }
            }
            let speed = t.seen.2;
            let info = match (n, speed > 1.0) {
                (0, _) => String::new(),
                (_, true) => {
                    let left = (n.saturating_sub(d) as f64 / speed).ceil() as u64;
                    let eta = if left < 60 { format!("{left} s") } else { format!("{} min", left.div_ceil(60)) };
                    t!(
                        "{} de {} · {}/s · quedan {}",
                        "{} of {} · {}/s · {} left",
                        fsx::human(d.min(n)),
                        fsx::human(n),
                        fsx::human(speed as u64),
                        eta
                    )
                }
                _ => t!("{} de {}", "{} of {}", fsx::human(d.min(n)), fsx::human(n)),
            };
            v.push(g::Task {
                id: t.id,
                title: s(&t.title),
                stage: s(t.p.stage_name()),
                part: if n == 0 { -1.0 } else { (d.min(n) as f32) / n as f32 },
                info: s(info),
                state: t.state,
                error: s(&t.error),
            });
        }
        let a = self.app();
        a.set_running_tasks(open);
        a.set_tasks_part(if total == 0 || unknown == open { -1.0 } else { done as f32 / total as f32 });
        // Se cambian solo las filas distintas para no redibujar el panel entero.
        let m = a.get_tasks();
        if m.row_count() == v.len() && m.as_any().is::<VecModel<g::Task>>() {
            for (i, t) in v.into_iter().enumerate() {
                if m.row_data(i).as_ref() != Some(&t) {
                    m.set_row_data(i, t);
                }
            }
        } else {
            a.set_tasks(list(v));
        }
    }

    /// Selector de ficheros del sistema.
    pub fn pick(
        self: &Rc<Self>,
        mode: Pick,
        filter: &'static [&'static str],
        done: impl FnOnce(&Rc<Ui>, Vec<std::path::PathBuf>) + 'static,
    ) {
        let u = self.clone();
        self.go(async move {
            let mut d = rfd::AsyncFileDialog::new();
            if !filter.is_empty() {
                d = d.add_filter(filter.join(", "), filter);
            }
            let got = u
                .bg(async move {
                    match mode {
                        Pick::File => d.pick_file().await.map(|f| vec![f]),
                        Pick::Files => d.pick_files().await,
                        Pick::Folder => d.pick_folder().await.map(|f| vec![f]),
                        Pick::Save(name) => d.set_file_name(name).save_file().await.map(|f| vec![f]),
                    }
                    .unwrap_or_default()
                    .into_iter()
                    .map(|f| f.path().to_path_buf())
                    .collect::<Vec<_>>()
                })
                .await;
            if !got.is_empty() {
                done(&u, got);
            }
        });
    }
}
pub enum Pick {
    File,
    Files,
    Folder,
    Save(String),
}
