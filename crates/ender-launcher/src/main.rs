#![cfg_attr(windows, windows_subsystem = "windows")]
mod act;
mod app;
mod edit;
mod explore;
mod home;
mod img;
mod library;
mod settings;
mod sys;

/// Código que genera Slint.
#[allow(clippy::all, clippy::pedantic, unused)]
mod g {
    slint::include_modules!();
}

use app::Ui;
use ender_core::{Core, paths::Paths, t};
use interprocess::local_socket::{GenericFilePath, ListenerOptions, Stream, ToFsName, prelude::*};
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit};
use std::io::{BufRead, BufReader, Read, Write};
use std::rc::Rc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // El vigilante sale por aquí sin tocar la interfaz.
        Some("--watch") => std::process::exit(ender_core::watch::main()),
        Some("--version") => {
            println!("ender-launcher {}", ender_core::VERSION);
            return;
        }
        _ => {}
    }
    if let Err(e) = run(&args) {
        eprintln!("{e}");
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Ender Launcher").set_description(e).show();
        std::process::exit(1);
    }
}
fn socket(p: &Paths) -> String {
    let id = &ender_core::fsx::hash_bytes(p.data.to_string_lossy().as_bytes(), ender_core::fsx::Algo::Sha1)[..12];
    if cfg!(windows) {
        return format!(r"\\.\pipe\ender-launcher-{id}");
    }
    // Carpeta privada del usuario: nadie más puede mandar órdenes.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| p.cache.clone(), Into::into);
    dir.join(format!("ender-launcher-{id}.sock")).to_string_lossy().into_owned()
}
/// Entrega los argumentos a la ventana ya abierta. `true` si había una.
fn hand_over(name: &str, args: &[String]) -> bool {
    let Ok(n) = name.to_fs_name::<GenericFilePath>() else { return false };
    let Ok(mut c) = Stream::connect(n) else { return false };
    c.write_all(format!("{}\n", args.join("\t")).as_bytes()).is_ok()
}
fn listen(name: &str) {
    if !cfg!(windows) {
        // Nadie contestó: el fichero es de una sesión anterior.
        let _ = std::fs::remove_file(name);
    }
    let Ok(l) = name.to_fs_name::<GenericFilePath>().and_then(|n| ListenerOptions::new().name(n).create_sync()) else {
        tracing::warn!("sin canal entre ventanas");
        return;
    };
    let _ = std::thread::Builder::new().name("instancia".into()).stack_size(128 << 10).spawn(move || {
        for c in l.incoming().flatten() {
            let mut s = String::new();
            if BufReader::new(c.take(8192)).read_line(&mut s).is_ok() {
                let args: Vec<String> = s.trim_end().split('\t').map(str::to_string).filter(|a| !a.is_empty()).collect();
                app::on_ui(move |u| {
                    let w = u.win.window();
                    w.set_minimized(false);
                    w.with_winit_window(winit::window::Window::focus_window);
                    let v = u.clone();
                    u.go(async move {
                        v.reload().await;
                        arrive(&v, &args);
                    });
                });
            }
        }
    });
}
/// Órdenes que llegan por la línea de comandos o por un enlace.
fn arrive(u: &Rc<Ui>, args: &[String]) {
    let Some(a) = args.first() else { return };
    let id = args.get(1).cloned().unwrap_or_default();
    match a.as_str() {
        "--diagnose" => {
            u.select(&id);
            u.diagnose(&id);
        }
        "--finished" => {
            u.select(&id);
            // Con una búsqueda en marcha, lo siguiente es contestar si ha fallado.
            match u.inst(&id).filter(|i| ender_core::bisect::current(&u.ctx, i).is_some()) {
                Some(_) => u.diagnose(&id),
                None => u.app().set_page("play".into()),
            }
        }
        "--launch" => u.play(&id, ender_core::launch::Quick::None, false),
        x if x.starts_with("ender://launch/") => {
            let id = x.trim_start_matches("ender://launch/").trim_end_matches('/').to_string();
            match u.inst(&id) {
                Some(i) => u.confirm(
                    t!("¿Abrir {}?", "Start {}?", i.name),
                    t!("Lo pide un enlace de fuera del launcher.", "A link from outside the launcher is asking."),
                    vec![],
                    &t!("Jugar", "Play"),
                    false,
                    move |u| u.play(&id, ender_core::launch::Quick::None, false),
                ),
                None => u.toast(
                    1,
                    t!("Ese enlace apunta a una instancia que no existe.", "That link points to an instance that doesn't exist."),
                    "",
                ),
            }
        }
        f if f.ends_with(".mrpack") => u.import_mrpack(f.into()),
        _ => {}
    }
}
pub fn native_scale(w: &slint::Window) -> f32 {
    w.with_winit_window(winit::window::Window::scale_factor).map_or(1.0, |s| s as f32)
}
/// Cierra y vuelve a abrir, por ejemplo tras mover los datos.
pub fn restart() {
    if let Ok(e) = ender_core::paths::exe() {
        let _ = std::process::Command::new(e).arg("--restarted").spawn();
    }
    let _ = slint::quit_event_loop();
}

fn run(args: &[String]) -> Result<(), String> {
    let start = std::time::Instant::now();
    let paths = Paths::detect();
    let name = socket(&paths);
    if args.first().is_some_and(|a| a == "--restarted") {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if hand_over(&name, args) {
        return Ok(());
    }
    logging(&paths);
    let ctx = Core::open(paths).map_err(|e| {
        let (a, b) = e.explain();
        format!("{a} {b}")
    })?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_stack_size(1 << 20)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let cfg = ctx.settings();
    if cfg.look.scale > 0 && std::env::var_os("SLINT_SCALE_FACTOR").is_none() {
        // SAFETY: aún no se ha creado ningún hilo que lea el entorno a la vez que esto.
        unsafe { std::env::set_var("SLINT_SCALE_FACTOR", format!("{}", cfg.look.scale as f32 / 100.0)) };
    }
    let _ = slint::set_xdg_app_id("ender-launcher");
    let win = g::Main::new().map_err(|e| e.to_string())?;
    let _ = slint::select_bundled_translation(if ender_core::lang::english() { "en" } else { "" });
    let u = Ui::new(ctx, win, rt.handle().clone());
    act::wire(&u);
    listen(&name);

    let a = u.app();
    a.set_version(ender_core::VERSION.into());
    a.set_linux(cfg!(target_os = "linux"));
    a.set_page(cfg.start_page.as_str().into());
    let e = u.edg();
    e.set_has_gamemode(cfg!(target_os = "linux") && ender_core::launch::in_path("gamemoderun"));
    e.set_has_mangohud(cfg!(target_os = "linux") && ender_core::launch::in_path("mangohud"));
    e.set_has_gpu(
        cfg!(target_os = "linux")
            && std::fs::read_dir("/sys/class/drm")
                .is_ok_and(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("renderD")).count() > 1),
    );
    u.push_cfg();
    u.push_player();
    u.push_pickers();
    u.win.set_welcome(!cfg.onboarded);

    u.win.on_minimize(|| app::with_ui(|u| u.win.window().set_minimized(true)));
    u.win.on_quit(|| app::with_ui(ask_quit));
    u.win.window().on_close_requested(|| {
        app::with_ui(ask_quit);
        slint::CloseRequestResponse::KeepWindowShown
    });
    u.win.window().on_winit_window_event(|w, ev| {
        match ev {
            winit::event::WindowEvent::Focused(on) => {
                let on = *on;
                app::with_ui(|u| {
                    u.focused.set(on);
                    u.app().set_focused(on);
                });
            }
            winit::event::WindowEvent::ScaleFactorChanged { .. } | winit::event::WindowEvent::Resized(_) => {
                let k = w.scale_factor();
                app::with_ui(|u| u.win.global::<g::Th>().set_sf(k));
            }
            _ => {}
        }
        slint::winit_030::EventResult::Propagate
    });

    let (v, args) = (u.clone(), args.to_vec());
    u.go(async move {
        v.win.global::<g::Th>().set_sf(v.win.window().scale_factor());
        v.reload().await;
        v.load_page();
        arrive(&v, &args);
        tracing::info!("listo en {} ms", start.elapsed().as_millis());
        let (still, mono) = v.disk(|_| (sys::wants_stillness(), sys::mono_font())).await;
        v.win.global::<g::Th>().set_mono(mono.into());
        v.cfg.borrow_mut().still = still;
        if still {
            v.push_cfg();
        }
        if v.ctx.settings().look.show_news {
            let ctx = v.ctx.clone();
            if let Ok(Some(n)) = v.bg(async move { ender_core::news::latest(&ctx).await }).await {
                v.app().set_news(n.title.into());
                v.home.borrow_mut().news_link = n.link;
            }
        }
    });
    // Solo para las capturas de prueba: `ENDER_WINDOW=960x600`.
    #[cfg(debug_assertions)]
    if let Some((w, h)) = std::env::var("ENDER_WINDOW")
        .ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))))
    {
        u.win.window().set_size(slint::LogicalSize::new(w, h));
    }
    u.win.show().map_err(|e| e.to_string())?;
    tracing::info!("ventana en {} ms", start.elapsed().as_millis());
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
    let _ = u.win.hide();
    if !cfg!(windows) {
        let _ = std::fs::remove_file(&name);
    }
    // Las descargas a medias se retoman con su `.part`; no hay que esperarlas.
    rt.shutdown_background();
    Ok(())
}
fn ask_quit(u: &Rc<Ui>) {
    if u.running_tasks() == 0 {
        let _ = slint::quit_event_loop();
        return;
    }
    u.confirm(
        t!("Hay tareas en marcha", "Tasks are running"),
        t!(
            "Si sales se cancelan. Las descargas continúan donde estaban la próxima vez.",
            "Leaving cancels them. Downloads pick up where they were next time."
        ),
        vec![],
        &t!("Salir", "Quit"),
        true,
        |_| {
            let _ = slint::quit_event_loop();
        },
    );
}
/// Registro del launcher en la caché, con una sola copia anterior.
fn logging(p: &Paths) {
    let f = p.cache.join("launcher.log");
    let _ = std::fs::create_dir_all(&p.cache);
    let _ = std::fs::rename(&f, p.cache.join("launcher.old.log"));
    if let Ok(f) = std::fs::File::create(f) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .with_writer(std::sync::Mutex::new(f))
            .try_init();
    }
}
