//! Vigilante: padre del juego. Ni interfaz ni runtime asíncrono.
use crate::error::IoCtx;
use crate::{Ctx, Error, Result, fsx, instance, t};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub instance: String,
    pub dir: PathBuf,
    pub java: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub wrapper: Vec<String>,
    pub pre_launch: String,
    pub post_exit: String,
    pub launcher: PathBuf,
    pub reopen: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub watcher: u32,
    pub game: u32,
    pub started: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Exit {
    pub code: i32,
    pub crashed: bool,
    pub started: u64,
    pub seconds: u64,
}

/// Arranca el vigilante, le pasa el trabajo por stdin y espera a que el juego esté vivo.
pub fn spawn(job: &Job) -> Result<u32> {
    let mut c = Command::new(&job.launcher);
    c.arg("--watch").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut ch = crate::launch::quiet(&mut c).spawn().at(&job.launcher)?;
    if let Some(mut i) = ch.stdin.take() {
        i.write_all(&serde_json::to_vec(job)?).at("stdin")?;
    }
    let mut line = String::new();
    if let Some(o) = ch.stdout.take() {
        std::io::BufRead::read_line(&mut std::io::BufReader::new(o), &mut line).at("stdout")?;
    }
    // Se recoge al terminar para no dejar un proceso zombi si la ventana sigue abierta.
    std::thread::spawn(move || ch.wait());
    match line.trim().strip_prefix("ok ") {
        Some(pid) => Ok(pid.parse().unwrap_or(0)),
        None => {
            Err(Error::user(t!("El juego no arrancó.", "The game didn't start."), line.trim().trim_start_matches("error ").to_string()))
        }
    }
}

fn shell(cmd: &str, dir: &Path) -> std::io::Result<bool> {
    let mut c = if cfg!(windows) { Command::new("cmd") } else { Command::new("sh") };
    c.arg(if cfg!(windows) { "/C" } else { "-c" }).arg(cmd).current_dir(dir).env("INST_DIR", dir);
    c.stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null());
    Ok(crate::launch::quiet(&mut c).status()?.success())
}
fn crash_reports(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("minecraft/crash-reports")).map_or(0, |d| d.count())
}

/// Devuelve al sistema el código del arranque: durante horas solo hará falta esperar.
fn trim() {
    #[cfg(target_os = "linux")]
    if let (Ok(maps), Ok(exe)) = (std::fs::read_to_string("/proc/self/maps"), std::env::current_exe()) {
        let exe = exe.to_string_lossy();
        // Solo el segmento de código: nunca se modifica, así que se relee del fichero si vuelve a hacer falta.
        for l in maps.lines().filter(|l| l.contains(" r-xp ") && l.ends_with(&*exe)) {
            let Some((a, b)) = l.split(' ').next().and_then(|r| r.split_once('-')) else { continue };
            if let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) {
                // SAFETY: es un rango propio, mapeado de un fichero, privado y sin escribir; DONTNEED solo descarta las páginas.
                unsafe { libc::madvise(a as *mut libc::c_void, b - a, libc::MADV_DONTNEED) };
            }
        }
    }
}

/// Cuerpo de `ender-launcher --watch`.
pub fn main() -> i32 {
    let mut s = String::new();
    let say = |m: &str| {
        let mut o = std::io::stdout();
        let _ = writeln!(o, "{m}").and_then(|()| o.flush());
    };
    let job: Job = match std::io::stdin()
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(j) => j,
        Err(e) => {
            say(&format!("error {e}"));
            return 2;
        }
    };
    drop(s);
    let game = job.dir.join("minecraft");
    if !job.pre_launch.is_empty() && !shell(&job.pre_launch, &game).unwrap_or(false) {
        say(&format!("error {}", t!("La orden previa falló: {}", "The pre-launch command failed: {}", job.pre_launch)));
        return 2;
    }
    let before = crash_reports(&job.dir);
    let log = job.dir.join("logs/output.log");
    let out = fsx::mkparent(&log).and_then(|()| std::fs::File::create(&log).at(&log));
    let (out, err) = match out.and_then(|f| Ok((f.try_clone().at(&log)?, f))) {
        Ok(x) => x,
        Err(e) => {
            say(&format!("error {e}"));
            return 2;
        }
    };
    let mut c = match job.wrapper.split_first() {
        Some((w, rest)) => {
            let mut c = Command::new(w);
            c.args(rest).arg(&job.java);
            c
        }
        None => Command::new(&job.java),
    };
    c.args(&job.args).envs(&job.env).current_dir(&game).stdin(Stdio::null()).stdout(out).stderr(err);
    // Las variables de la AppImage romperían las librerías del juego.
    if std::env::var_os("APPIMAGE").is_some() {
        c.env_remove("LD_LIBRARY_PATH");
    }
    let started = fsx::now();
    let mut child = match c.spawn() {
        Ok(c) => c,
        Err(e) => {
            say(&format!("error {}: {e}", job.java.display()));
            return 2;
        }
    };
    drop(c);
    let run = Run { watcher: std::process::id(), game: child.id(), started };
    let _ = fsx::write_json(&job.dir.join("run.json"), &run);
    let _ = std::fs::remove_file(job.dir.join("stopped"));
    say(&format!("ok {}", child.id()));
    trim();

    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    let seconds = fsx::now().saturating_sub(started);
    let stopped = std::fs::remove_file(job.dir.join("stopped")).is_ok();
    // 130 y 143: lo cerró alguien con una señal, por ejemplo al apagar el equipo.
    let crashed = !stopped && (!matches!(code, 0 | 130 | 143) || crash_reports(&job.dir) > before);
    let _ = std::fs::remove_file(job.dir.join("run.json"));
    let _ = fsx::write_json(&job.dir.join("last-exit.json"), &Exit { code, crashed, started, seconds });
    if let Ok(mut i) = instance::load_at(&job.dir) {
        i.playtime_seconds += seconds;
        i.last_played = fsx::now();
        let _ = instance::save_at(&job.dir, &i);
    }
    if !job.post_exit.is_empty() {
        let _ = shell(&job.post_exit, &game);
    }
    let next = if crashed { Some("--diagnose") } else { job.reopen.then_some("--finished") };
    if let Some(a) = next {
        let mut c = Command::new(&job.launcher);
        c.args([a, &job.instance]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        let _ = c.spawn();
    }
    0
}

fn alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        // Un zombi sigue en /proc, pero ya no está vivo.
        return std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|s| s.rsplit(')').next().is_some_and(|r| !r.trim_start().starts_with('Z')));
    }
    let Ok(mut s) = sysinfo::System::new() else { return false };
    let p = sysinfo::Pid::from_u32(pid);
    s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
    s.process(p).is_some()
}
pub fn running(ctx: &Ctx, id: &str) -> Option<Run> {
    let f = ctx.paths.instances().join(id).join("run.json");
    let r: Run = fsx::read_json(&f).ok()?;
    if alive(r.watcher) || alive(r.game) {
        Some(r)
    } else {
        let _ = std::fs::remove_file(f);
        None
    }
}
pub fn stop(ctx: &Ctx, id: &str) -> Result<()> {
    if let Some(r) = running(ctx, id) {
        fsx::write_atomic(&ctx.paths.instances().join(id).join("stopped"), b"")?;
        let mut s = sysinfo::System::new().map_err(|e| Error::Invalid(e.to_string()))?;
        let p = sysinfo::Pid::from_u32(r.game);
        s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
        if let Some(pr) = s.process(p) {
            // Primero con educación: así el mundo se guarda.
            if pr.kill_with(sysinfo::Signal::Term).is_none() {
                pr.kill();
            }
        }
    }
    Ok(())
}
pub fn last_exit(ctx: &Ctx, id: &str) -> Option<Exit> {
    fsx::read_json(&ctx.paths.instances().join(id).join("last-exit.json")).ok()
}
