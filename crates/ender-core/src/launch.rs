//! De una instancia a la orden de Java: descargas, nativos y argumentos.
use crate::auth::{Accounts, Profile};
use crate::instance::Instance;
use crate::meta::{self, Platform, VersionJson};
use crate::net::Download;
use crate::watch::Job;
use crate::{Ctx, Error, Progress, Result, fsx, t};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

const RESOURCES: &str = "https://resources.download.minecraft.net";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Quick {
    #[default]
    None,
    World(String),
    Server(String),
}

/// Lanza procesos auxiliares sin abrir una consola en Windows.
pub fn quiet(c: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

pub async fn ensure_client(ctx: &Ctx, v: &VersionJson, p: &Progress) -> Result<()> {
    let base = client_id(ctx, &v.id);
    if let Some(a) = v.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        ctx.http
            .fetch_all(vec![Download::new(&a.url, ctx.paths.version_jar(&base)).sha1(a.sha1.clone()).size(a.size)], 1, p, false)
            .await?;
    }
    Ok(())
}
/// Sube por `inheritsFrom` hasta la versión de Mojang.
fn client_id(ctx: &Ctx, id: &str) -> String {
    let v: Option<VersionJson> = fsx::read_json(&ctx.paths.version_json(id)).ok();
    match v.and_then(|v| v.inherits_from) {
        Some(p) if p != id => client_id(ctx, &p),
        _ => id.into(),
    }
}

#[derive(Deserialize)]
struct AssetIndex {
    objects: BTreeMap<String, AssetObj>,
    #[serde(default)]
    r#virtual: bool,
    #[serde(default)]
    map_to_resources: bool,
}
#[derive(Deserialize)]
struct AssetObj {
    hash: String,
    size: u64,
}

/// Todo lo que hace falta en disco para arrancar. Sin nada pendiente no usa la red.
pub async fn install(ctx: &Ctx, i: &Instance, p: &Progress, deep: bool) -> Result<(VersionJson, PathBuf)> {
    p.stage(t!("Comprobando Minecraft {}", "Checking Minecraft {}", i.minecraft));
    let id = crate::loaders::ensure(ctx, i.loader.kind, &i.minecraft, &i.loader.version, p, deep).await?;
    let v = meta::load_local(ctx, &id)?;
    let par = ctx.settings().downloads.parallel as usize;

    let custom = i.overrides.java_path.clone().unwrap_or_else(|| ctx.settings().game.java_path);
    let java = if custom.is_empty() {
        crate::java::ensure(ctx, &v.java(), p, deep).await?
    } else {
        let c = PathBuf::from(&custom);
        if !c.exists() {
            return Err(Error::user(
                t!("No existe el Java elegido: {}", "The chosen Java doesn't exist: {}", custom),
                t!("Elige otro en Rendimiento o vuelve al automático.", "Pick another one in Performance or go back to automatic."),
            ));
        }
        c
    };

    p.stage(t!("Descargando Minecraft {}", "Downloading Minecraft {}", i.minecraft));
    let plat = Platform::current();
    let base = client_id(ctx, &id);
    let mut list: Vec<Download> = meta::libraries(&v, &plat, &ctx.paths.libraries()).into_iter().filter_map(|l| l.dl).collect();
    if let Some(a) = v.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        list.push(Download::new(&a.url, ctx.paths.version_jar(&base)).sha1(a.sha1.clone()).size(a.size));
    }
    if let Some(l) = v.logging.as_ref().and_then(|l| l.client.as_ref()) {
        list.push(Download::new(&l.file.url, log_config(ctx, &l.file.id)).sha1(l.file.sha1.clone()).size(l.file.size));
    }
    if let Some(ai) = &v.asset_index {
        let f = ctx.paths.assets().join("indexes").join(format!("{}.json", fsx::safe_name(&ai.id)));
        let d = Download::new(&ai.url, &f).sha1(ai.sha1.clone()).size(ai.size);
        if !d.present() {
            ctx.http.download(&d, &Progress::default()).await?;
        }
        let idx: AssetIndex = fsx::read_json(&f)?;
        for o in idx.objects.values().filter(|o| o.hash.len() == 40) {
            let rel = format!("{}/{}", &o.hash[..2], o.hash);
            list.push(
                Download::new(format!("{RESOURCES}/{rel}"), ctx.paths.assets().join("objects").join(rel))
                    .sha1(Some(o.hash.clone()))
                    .size(Some(o.size)),
            );
        }
        ctx.http.fetch_all(list, par, p, deep).await?;
        if idx.r#virtual || idx.map_to_resources {
            legacy_assets(ctx, i, &ai.id, &idx)?;
        }
    } else {
        ctx.http.fetch_all(list, par, p, deep).await?;
    }

    p.stage(t!("Preparando nativos", "Preparing natives"));
    if base != id {
        // Forge y NeoForge excluyen del módulo el jar llamado exactamente <version_name>.jar.
        let to = ctx.paths.version_jar(&id);
        if !to.exists() || deep {
            fsx::link_or_copy(&ctx.paths.version_jar(&base), &to)?;
        }
    }
    let (natives, libs) = (natives_dir(ctx, &id), meta::libraries(&v, &plat, &ctx.paths.libraries()));
    let root = ctx.paths.libraries();
    crate::blocking(move || {
        for d in ["java", "jna", "lwjgl", "netty"] {
            fsx::mkdirs(&natives.join(d))?;
        }
        let ok = natives.join(".ok");
        if !ok.exists() || deep {
            for l in libs {
                if let Some(ex) = l.extract {
                    fsx::unzip(&root.join(&l.rel), &natives, |n| {
                        (!ex.iter().any(|e| n.starts_with(e.as_str())) && !n.starts_with("META-INF/")).then(|| n.to_string())
                    })?;
                }
            }
            fsx::write_atomic(&ok, b"")?;
        }
        Ok(())
    })
    .await?;
    Ok((v, java))
}
fn natives_dir(ctx: &Ctx, id: &str) -> PathBuf {
    ctx.paths.version_dir(id).join("natives")
}
fn log_config(ctx: &Ctx, id: &str) -> PathBuf {
    ctx.paths.assets().join("log_configs").join(fsx::safe_name(id))
}
fn legacy_dir(ctx: &Ctx, idx: &str) -> PathBuf {
    ctx.paths.assets().join("virtual").join(fsx::safe_name(idx))
}
fn legacy_assets(ctx: &Ctx, i: &Instance, id: &str, idx: &AssetIndex) -> Result<()> {
    let dirs = [Some(legacy_dir(ctx, id)), idx.map_to_resources.then(|| i.game_dir(ctx).join("resources"))];
    for root in dirs.into_iter().flatten() {
        for (name, o) in &idx.objects {
            let to = fsx::safe_join(&root, name)?;
            if to.metadata().is_ok_and(|m| m.len() == o.size) || o.hash.len() != 40 {
                continue;
            }
            fsx::link_or_copy(&ctx.paths.assets().join("objects").join(&o.hash[..2]).join(&o.hash), &to)?;
        }
    }
    Ok(())
}
/// ¿Está todo lo grande en disco? Decide entre "Instalar" y "Jugar".
/// Versión que arranca de verdad: la de Minecraft o la que creó el loader. Vacío si aún no está.
pub fn version_id(ctx: &Ctx, i: &Instance) -> String {
    if i.loader.kind == crate::instance::LoaderKind::Vanilla {
        return i.minecraft.clone();
    }
    let mark = ctx.paths.meta().join("loaders").join(format!(
        "{}-{}-{}.txt",
        i.loader.kind.id(),
        fsx::safe_name(&i.minecraft),
        fsx::safe_name(&i.loader.version)
    ));
    std::fs::read_to_string(mark).unwrap_or_default()
}
pub fn installed(ctx: &Ctx, i: &Instance) -> bool {
    let id = version_id(ctx, i);
    !id.is_empty() && natives_dir(ctx, &id).join(".ok").exists() && ctx.paths.version_jar(&id).exists()
}

/// Datos para montar los argumentos; sin disco ni red, para poder compararlos en pruebas.
pub struct Input<'a> {
    pub version: &'a VersionJson,
    pub platform: Platform,
    pub profile: &'a Profile,
    pub game_dir: String,
    pub assets_root: String,
    pub game_assets: String,
    pub natives: String,
    pub libraries: String,
    pub client_jar: String,
    pub log_config: Option<String>,
    pub memory_mb: u32,
    pub user_jvm: Vec<String>,
    pub gc: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub quick: Quick,
}
pub struct Args {
    pub jvm: Vec<String>,
    pub main: String,
    pub game: Vec<String>,
    pub classpath: String,
}
fn is_heap(a: &str) -> bool {
    ["-Xmx", "-XX:MaxRAMPercentage", "-XX:MaxHeapSize", "-XX:ErgoHeapSizeLimit"].iter().any(|p| a.starts_with(p))
}
fn is_gc(a: &str) -> bool {
    a.starts_with("-XX:") && (a.ends_with("GC") || a.contains("G1"))
}

pub fn build(i: &Input) -> Result<Args> {
    let v = i.version;
    let p = &i.platform;
    let sep = p.sep();
    let slash = if p.os == "windows" { "\\" } else { "/" };
    let mut cp: Vec<String> = meta::libraries(v, p, Path::new(""))
        .into_iter()
        .filter(|l| l.extract.is_none())
        .map(|l| format!("{}{slash}{}", i.libraries, l.rel.replace('/', slash)))
        .collect();
    cp.push(i.client_jar.clone());
    let classpath = cp.join(&sep.to_string());

    let mut feat: HashSet<&str> = HashSet::new();
    if i.width > 0 && i.height > 0 {
        feat.insert("has_custom_resolution");
    }
    let (mut world, mut server) = (String::new(), String::new());
    match &i.quick {
        Quick::World(w) => {
            feat.extend(["has_quick_plays_support", "is_quick_play_singleplayer"]);
            world = w.clone();
        }
        Quick::Server(s) => {
            feat.extend(["has_quick_plays_support", "is_quick_play_multiplayer"]);
            server = s.clone();
        }
        Quick::None => {}
    }
    let assets_id = v.asset_index.as_ref().map(|a| a.id.clone()).or(v.assets.clone()).unwrap_or_else(|| "legacy".into());
    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", i.profile.name.clone()),
        ("version_name", v.id.clone()),
        ("game_directory", i.game_dir.clone()),
        ("assets_root", i.assets_root.clone()),
        ("game_assets", i.game_assets.clone()),
        ("assets_index_name", assets_id),
        ("auth_uuid", i.profile.uuid.clone()),
        ("auth_access_token", "0".into()),
        ("auth_session", "0".into()),
        ("clientid", String::new()),
        ("auth_xuid", String::new()),
        ("user_type", "legacy".into()),
        ("version_type", v.kind.clone().unwrap_or_else(|| "release".into())),
        ("user_properties", "{}".into()),
        ("natives_directory", i.natives.clone()),
        ("launcher_name", crate::APP.into()),
        ("launcher_version", crate::VERSION.into()),
        ("classpath", classpath.clone()),
        ("classpath_separator", sep.into()),
        ("library_directory", i.libraries.clone()),
        ("resolution_width", i.width.to_string()),
        ("resolution_height", i.height.to_string()),
        ("quickPlayPath", format!("quickPlay{slash}java{slash}ender.json")),
        ("quickPlaySingleplayer", world),
        ("quickPlayMultiplayer", server.clone()),
        ("quickPlayRealms", String::new()),
    ]);
    let subst = |s: &String| -> Result<String> {
        let mut out = String::new();
        let mut rest = s.as_str();
        while let Some(a) = rest.find("${") {
            let b = rest[a..].find('}').map(|b| a + b).ok_or_else(|| Error::parse("${", s))?;
            let k = &rest[a + 2..b];
            let val = vars.get(k).ok_or_else(|| {
                Error::user(
                    t!("La versión usa una variable desconocida: {}.", "This version uses an unknown variable: {}.", k),
                    t!("Actualiza el launcher o elige otra versión.", "Update the launcher or pick another version."),
                )
            })?;
            out += &rest[..a];
            out += val;
            rest = &rest[b + 1..];
        }
        Ok(out + rest)
    };

    let args = v.arguments.as_ref();
    let mut jvm = vec![format!("-Xmx{}M", i.memory_mb)];
    let gc = match i.gc.as_str() {
        "g1" => vec!["-XX:+UseG1GC".to_string()],
        "zgc" => vec!["-XX:+UseZGC".to_string()],
        _ => vec![],
    };
    if i.user_jvm.is_empty() {
        let def = args.map(|a| meta::eval(&a.default_user_jvm, p, &feat)).unwrap_or_default();
        jvm.extend(def.into_iter().filter(|a| !is_heap(a) && (gc.is_empty() || !is_gc(a))));
        jvm.extend(gc);
    } else {
        if i.user_jvm.iter().any(|a| a.starts_with("-Xmx")) {
            jvm.clear();
        }
        if !i.user_jvm.iter().any(|a| is_gc(a)) {
            jvm.extend(gc);
        }
        jvm.extend(i.user_jvm.iter().cloned());
    }
    let from_json = args.map(|a| meta::eval(&a.jvm, p, &feat)).unwrap_or_default();
    if from_json.is_empty() {
        // Hasta 1.12.2 el JSON no trae argumentos de la JVM.
        for a in [
            "-Djava.library.path=${natives_directory}",
            "-Dminecraft.launcher.brand=${launcher_name}",
            "-Dminecraft.launcher.version=${launcher_version}",
            "-cp",
            "${classpath}",
        ] {
            jvm.push(subst(&a.to_string())?);
        }
    } else {
        for a in &from_json {
            jvm.push(subst(a)?);
        }
        if !from_json.iter().any(|a| a == "-cp") {
            jvm.extend(["-cp".into(), classpath.clone()]);
        }
    }
    if let (Some(l), Some(f)) = (v.logging.as_ref().and_then(|l| l.client.as_ref()), &i.log_config) {
        jvm.push(l.argument.replace("${path}", f));
    }

    let mut game = vec![];
    let modern = args.map(|a| meta::eval(&a.game, p, &feat)).unwrap_or_default();
    match &v.minecraft_arguments {
        Some(m) if modern.is_empty() => {
            for a in m.split_whitespace() {
                game.push(subst(&a.to_string())?);
            }
            if i.width > 0 && i.height > 0 {
                game.extend(["--width".into(), i.width.to_string(), "--height".into(), i.height.to_string()]);
            }
        }
        _ => {
            for a in &modern {
                game.push(subst(a)?);
            }
        }
    }
    if !server.is_empty() && !game.iter().any(|a| a == "--quickPlayMultiplayer") {
        let (h, port) = split_addr(&server);
        game.extend(["--server".into(), h, "--port".into(), port.to_string()]);
    }
    if i.fullscreen {
        game.push("--fullscreen".into());
    }
    let main = v.main_class.clone().ok_or_else(|| Error::parse(format!("{}.json", v.id), "mainClass"))?;
    Ok(Args { jvm, main, game, classpath })
}
pub fn split_addr(a: &str) -> (String, u16) {
    match a.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') || h.ends_with(']') => (h.trim_matches(['[', ']']).into(), p.parse().unwrap_or(25565)),
        _ => (a.into(), 25565),
    }
}
/// ¿Se puede entrar directo a un mundo en esta versión? Necesita Quick Play (1.20+).
pub fn supports_quick_world(ctx: &Ctx, i: &Instance) -> bool {
    std::fs::read_to_string(ctx.paths.version_json(&i.minecraft)).is_ok_and(|s| s.contains("is_quick_play_singleplayer"))
}

/// Separa argumentos como lo haría una terminal, sin ejecutar ninguna.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur: Option<String> = None;
    let mut q = None;
    for c in s.chars() {
        match (q, c) {
            (Some(x), c) if c == x => q = None,
            (Some(_), c) => cur.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                q = Some(c);
                cur.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => out.extend(cur.take()),
            (None, c) => cur.get_or_insert_default().push(c),
        }
    }
    out.extend(cur);
    out
}
pub fn in_path(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

pub fn effective_memory(ctx: &Ctx, i: &Instance) -> u32 {
    let g = ctx.settings().game.memory_mb;
    i.overrides.memory_mb.unwrap_or(if g == 0 { crate::config::auto_memory_mb() } else { g })
}

/// Prepara todo y devuelve el trabajo para el vigilante.
pub async fn prepare(ctx: &Ctx, i: &Instance, quick: Quick, p: &Progress) -> Result<Job> {
    let acc = Accounts::load(ctx);
    let profile = acc.get(&i.profile).or(acc.active()).cloned().ok_or_else(|| {
        Error::user(
            t!("Falta un perfil de jugador.", "A player profile is missing."),
            t!("Crea uno en Ajustes, Cuentas.", "Create one in Settings, Accounts."),
        )
    })?;
    let (v, java) = install(ctx, i, p, false).await?;
    p.check()?;
    crate::skin::deploy(ctx, i, &profile)?;
    let s = ctx.settings();
    let o = &i.overrides;
    let win = o.window.unwrap_or(crate::instance::Window { width: s.game.width, height: s.game.height, fullscreen: s.game.fullscreen });
    let st = |p: PathBuf| p.to_string_lossy().into_owned();
    let assets_id = v.asset_index.as_ref().map(|a| a.id.clone()).unwrap_or_default();
    let a = build(&Input {
        version: &v,
        platform: Platform::current(),
        profile: &profile,
        game_dir: st(i.game_dir(ctx)),
        assets_root: st(ctx.paths.assets()),
        game_assets: st(legacy_dir(ctx, &assets_id)),
        natives: st(natives_dir(ctx, &v.id)),
        libraries: st(ctx.paths.libraries()),
        client_jar: st(ctx.paths.version_jar(&v.id)),
        log_config: v.logging.as_ref().and_then(|l| l.client.as_ref()).map(|l| st(log_config(ctx, &l.file.id))),
        memory_mb: effective_memory(ctx, i),
        user_jvm: split_args(o.jvm_args.as_ref().unwrap_or(&s.game.jvm_args)),
        gc: o.gc.clone(),
        width: win.width,
        height: win.height,
        fullscreen: win.fullscreen,
        quick,
    })?;

    let mut env = o.env.clone();
    if o.discrete_gpu && cfg!(target_os = "linux") {
        if Path::new("/proc/driver/nvidia/version").exists() {
            env.extend([
                ("__NV_PRIME_RENDER_OFFLOAD".into(), "1".into()),
                ("__GLX_VENDOR_LIBRARY_NAME".into(), "nvidia".into()),
                ("__VK_LAYER_NV_optimus".into(), "NVIDIA_only".into()),
            ]);
        } else {
            env.insert("DRI_PRIME".into(), "1".into());
        }
    }
    let mut wrapper = split_args(&o.wrapper);
    if o.mangohud && in_path("mangohud") {
        wrapper.insert(0, "mangohud".into());
    }
    if o.gamemode && in_path("gamemoderun") {
        wrapper.insert(0, "gamemoderun".into());
    }
    let mut jvm = a.jvm;
    let len: usize = jvm.iter().chain(&a.game).map(|x| x.len() + 3).sum::<usize>() + java.as_os_str().len();
    if cfg!(windows) && len > 32_000 {
        if v.java().major_version >= 9 {
            let f = i.dir(ctx).join("jvm.args");
            fsx::write_atomic(&f, argfile(&jvm).as_bytes())?;
            jvm = vec![format!("@{}", f.display())];
        } else if let Some(n) = jvm.iter().position(|x| x == "-cp") {
            jvm.drain(n..n + 2);
            env.insert("CLASSPATH".into(), a.classpath);
        }
    }
    fsx::mkdirs(&i.game_dir(ctx)).and_then(|()| fsx::mkdirs(&i.dir(ctx).join("logs")))?;
    Ok(Job {
        instance: i.id.clone(),
        dir: i.dir(ctx),
        java,
        args: jvm.into_iter().chain([a.main]).chain(a.game).collect(),
        env,
        wrapper,
        pre_launch: o.pre_launch.clone(),
        post_exit: o.post_exit.clone(),
        launcher: crate::paths::exe()?,
        reopen: s.on_exit == "reopen",
    })
}
pub fn argfile(a: &[String]) -> String {
    a.iter().map(|x| format!("\"{}\"\n", x.replace('\\', "\\\\").replace('"', "\\\""))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::tests::{fixture, linux, windows};
    fn show(v: &VersionJson, platform: Platform, quick: Quick) -> String {
        let prof = Profile {
            name: "Jugador".into(),
            uuid: crate::auth::offline_uuid("Jugador"),
            skin: String::new(),
            slim: false,
            cape: String::new(),
        };
        let win = platform.os == "windows";
        let r = |s: &str| if win { format!("C:\\E\\{s}") } else { format!("/e/{s}") };
        let a = build(&Input {
            version: v,
            platform,
            profile: &prof,
            game_dir: r("game"),
            assets_root: r("assets"),
            game_assets: r("virtual"),
            natives: r("natives"),
            libraries: r("libraries"),
            client_jar: r(&format!("{}.jar", v.id)),
            log_config: Some(r("log.xml")),
            memory_mb: 4096,
            user_jvm: vec![],
            gc: String::new(),
            width: 0,
            height: 0,
            fullscreen: false,
            quick,
        })
        .unwrap();
        let all: Vec<_> = a.jvm.iter().chain([&a.main]).chain(&a.game).cloned().collect();
        assert!(all.iter().all(|x| !x.contains("${")), "{all:?}");
        let sep = if win { ";" } else { ":" };
        all.iter().map(|x| if *x == a.classpath { x.replace(sep, "\n    ") } else { x.clone() }).collect::<Vec<_>>().join("\n")
    }
    #[test]
    fn snapshots() {
        for (name, os) in [("linux", linux()), ("windows", windows())] {
            for v in ["1.8.9", "1.12.2", "1.20.1", "26.4.1"] {
                insta::assert_snapshot!(format!("{v}-{name}"), show(&fixture(&format!("{v}.json")), os.clone(), Quick::None));
            }
            insta::assert_snapshot!(
                format!("1.21.1-fabric-{name}"),
                show(&fixture("fabric-1.21.1.json").inherit(fixture("1.21.1.json")), os.clone(), Quick::None)
            );
            for (f, base) in [("forge-1.20.1.json", "1.20.1.json"), ("neoforge-1.21.1.json", "1.21.1.json")] {
                insta::assert_snapshot!(
                    format!("{}-{name}", f.trim_end_matches(".json")),
                    show(&fixture(f).inherit(fixture(base)), os.clone(), Quick::None)
                );
            }
        }
    }
    #[test]
    fn quick_play() {
        let new = show(&fixture("26.4.1.json"), linux(), Quick::Server("play.x.net".into()));
        assert!(new.contains("--quickPlayMultiplayer\nplay.x.net") && !new.contains("--server"));
        let old = show(&fixture("1.8.9.json"), linux(), Quick::Server("play.x.net:25570".into()));
        assert!(old.contains("--server\nplay.x.net\n--port\n25570"));
        assert!(show(&fixture("26.4.1.json"), linux(), Quick::World("Mi mundo".into())).contains("--quickPlaySingleplayer\nMi mundo"));
    }
    #[test]
    fn splitting() {
        assert_eq!(split_args(r#"-Da="b c" -x '' "#), ["-Da=b c", "-x", ""]);
        assert_eq!(argfile(&["C:\\a b".into()]), "\"C:\\\\a b\"\n");
    }
}
