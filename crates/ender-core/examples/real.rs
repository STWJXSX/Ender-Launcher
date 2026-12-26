//! Pruebas reales con red: instala y arranca de verdad.
//! `real install|run|content <mc> <loader> [proyectos…]` con ENDER_DATA_DIR.
use ender_core::compat::resolve::{self, Goal};
use ender_core::instance::{self, Instance, Loader, LoaderKind};
use ender_core::{Core, Progress, auth, launch, loaders, paths, watch};
use std::time::{Duration, Instant};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("--watch") => std::process::exit(watch::main()),
        Some("--diagnose" | "--finished") | None => return Ok(()),
        _ => {}
    }
    assert!(std::env::var_os("ENDER_DATA_DIR").is_some(), "define ENDER_DATA_DIR");
    let ctx = Core::open(paths::Paths::detect())?;
    let mut acc = auth::Accounts::load(&ctx);
    if acc.profiles.is_empty() {
        acc.add("Jugador")?;
        acc.save(&ctx)?;
    }
    let (mc, kind) = (&a[1], LoaderKind::parse(&a[2]));
    let name = format!("{mc} {}", kind.label());
    let i = match instance::list(&ctx).into_iter().find(|i| i.name == name) {
        Some(i) => i,
        None => {
            let v = loaders::versions(&ctx, kind, mc).await?;
            let version = loaders::default_version(&v).map(|v| v.version.clone()).unwrap_or_default();
            instance::create(
                &ctx,
                Instance { name: name.clone(), minecraft: mc.clone(), loader: Loader { kind, version }, ..Default::default() },
            )?
        }
    };
    let p = Progress::default();
    let t = Instant::now();
    if a.len() > 3 {
        let goals = a[3..].iter().map(|x| Goal::Install { project: x.clone(), version: None }).collect();
        let plan = resolve::plan(&ctx, &i, goals, &p).await?;
        for l in plan.lines() {
            println!("  plan: {l}");
        }
        println!("  sin resolver: {:?}", plan.unresolved);
        resolve::apply(&ctx, &i, &plan, "", &p).await?;
        let c = ctx.clone();
        let left = ender_core::compat::diagnose(
            &ender_core::content::entries(&ender_core::content::scan_mods(&c, &i)),
            &ender_core::content::env(&c, &i),
        );
        println!(
            "  problemas: {:?}",
            left.iter().filter(|p| p.level != ender_core::compat::Level::Info).map(|p| &p.title).collect::<Vec<_>>()
        );
    }
    let job = launch::prepare(&ctx, &i, launch::Quick::None, &p).await?;
    println!("{name} ({}): preparado en {:.1}s", i.loader.version, t.elapsed().as_secs_f32());
    if a[0] != "run" {
        return Ok(());
    }
    // Si no, se leería la marca de la partida anterior.
    let _ = std::fs::remove_file(i.game_dir(&ctx).join("logs/latest.log"));
    let pid = watch::spawn(&job)?;
    let t = Instant::now();
    let marks = ["Sound engine started", "OpenAL initialized", "SoundSystem", "Starting up SoundSystem", "Narrator library"];
    let ok = loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let log = std::fs::read_to_string(i.dir(&ctx).join("logs/output.log")).unwrap_or_default()
            + &std::fs::read_to_string(i.game_dir(&ctx).join("logs/latest.log")).unwrap_or_default();
        if let Some(m) = marks.iter().find(|m| log.contains(**m)) {
            break Some(*m);
        }
        if watch::running(&ctx, &i.id).is_none() || t.elapsed().as_secs() > 150 {
            break None;
        }
    };
    println!("{name}: pid {pid}, {} en {:.1}s", ok.map_or("NO LLEGÓ AL MENÚ".into(), |m| format!("menú ({m})")), t.elapsed().as_secs_f32());
    let rss = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/status"))
            .unwrap_or_default()
            .lines()
            .find(|l| l.starts_with("VmRSS"))
            .map(String::from)
    };
    if let Some(r) = watch::running(&ctx, &i.id) {
        println!("  vigilante {:?} · juego {:?}", rss(r.watcher), rss(r.game));
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    watch::stop(&ctx, &i.id)?;
    for _ in 0..40 {
        if watch::running(&ctx, &i.id).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    println!("  salida: {:?} · tiempo jugado {}s", watch::last_exit(&ctx, &i.id), instance::load(&ctx, &i.id)?.playtime_seconds);
    if ok.is_none() {
        let r = ender_core::crash::analyze(&ctx, &i);
        println!(
            "  causas: {:?}\n{}",
            r.causes,
            r.text.lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
        );
    }
    Ok(())
}
