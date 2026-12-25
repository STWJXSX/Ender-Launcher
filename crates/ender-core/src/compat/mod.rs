//! Motor de compatibilidad. La fuente de verdad es lo que dice cada jar.
pub mod jar;
pub mod resolve;
pub mod simulate;
pub mod version;

use crate::instance::LoaderKind;
use crate::t;
use jar::{DepKind, JarInfo};
use std::collections::{BTreeMap, HashMap};
use version::{Check, newest};

#[derive(Clone, Debug)]
pub struct Env {
    pub minecraft: String,
    pub loader: LoaderKind,
    pub loader_version: String,
    pub java: u32,
    /// Versión de MixinExtras que trae el loader; vacía si no se sabe.
    pub mixin_extras: String,
}
/// Un jar instalado (o propuesto) tal y como lo ve el motor.
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: String,
    pub enabled: bool,
    pub info: JarInfo,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    Info,
}
/// Arreglo de un clic que se propone para cada problema.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    None,
    /// Buscar otra versión de este fichero que sirva aquí.
    Replace(String),
    Install {
        id: String,
        wanted_by: String,
    },
    ChangeDep {
        file: String,
        id: String,
        wanted_by: String,
    },
    Separate {
        a: String,
        b: String,
    },
    KeepNewest {
        keep: String,
        drop: Vec<String>,
    },
    Enable(String),
    Disable(String),
    UseManagedJava,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub level: Level,
    pub file: String,
    pub title: String,
    pub detail: String,
    pub fix: Fix,
    pub fix_label: String,
}

impl Env {
    fn builtin(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![("minecraft", self.minecraft.clone()), ("java", self.java.to_string())];
        match self.loader {
            LoaderKind::Fabric => v.push(("fabricloader", self.loader_version.clone())),
            // Quilt imita a fabricloader con un número propio: basta con que esté.
            LoaderKind::Quilt => v.extend([("quilt_loader", self.loader_version.clone()), ("fabricloader", String::new())]),
            LoaderKind::Forge => v.push(("forge", self.loader_version.clone())),
            LoaderKind::NeoForge => v.push(("neoforge", self.loader_version.clone())),
            LoaderKind::Vanilla => {}
        }
        if self.loader != LoaderKind::Vanilla {
            v.push(("mixinextras", self.mixin_extras.clone()));
        }
        // Excepciones que el propio FML lleva dentro (VersionSupportMatrix): acepta también lo declarado
        // para la versión hermana. Sin esto se rechazarían mods que cargan, como JEI en 1.21.1.
        let also: &[(&'static str, &str)] = match (self.loader, self.minecraft.as_str()) {
            (LoaderKind::NeoForge, "1.21.1") => &[("minecraft", "1.21"), ("neoforge", "21.0.166")],
            (LoaderKind::NeoForge, "1.21.8") => &[("minecraft", "1.21.7"), ("neoforge", "21.7.26-beta")],
            (LoaderKind::Forge, "1.20.1") => &[("forge", "47.1.79")],
            _ => &[],
        };
        v.extend(also.iter().map(|(id, ver)| (*id, ver.to_string())));
        v
    }
}
fn builtin_label(id: &str) -> Option<&'static str> {
    Some(match id {
        "minecraft" => "Minecraft",
        "java" => "Java",
        "fabricloader" => "Fabric Loader",
        "quilt_loader" => "Quilt Loader",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        _ => return None,
    })
}
/// Nombre legible de dependencias muy conocidas que aún no están instaladas.
pub fn known_name(id: &str) -> String {
    match id {
        "fabric" | "fabric-api" => "Fabric API".into(),
        i if i.starts_with("fabric-") && i.contains("-v") => "Fabric API".into(),
        "fabric-language-kotlin" => "Fabric Language Kotlin".into(),
        "yet_another_config_lib_v3" | "yet-another-config-lib" => "YetAnotherConfigLib".into(),
        "cloth-config" | "cloth-config2" | "cloth_config" => "Cloth Config".into(),
        "modmenu" => "Mod Menu".into(),
        "architectury" => "Architectury API".into(),
        "sodium" => "Sodium".into(),
        "iris" => "Iris".into(),
        // Un id con separadores se lee mejor como palabras: mezz_config → Mezz Config.
        i if i.contains(['_', '-']) => i
            .split(['_', '-'])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
        i => i.into(),
    }
}

pub fn diagnose(entries: &[Entry], env: &Env) -> Vec<Problem> {
    let k = env.loader;
    let mut out: Vec<Problem> = vec![];
    if k == LoaderKind::Vanilla {
        let n = entries.iter().filter(|e| e.enabled).count();
        if n > 0 {
            out.push(Problem {
                level: Level::Warning,
                file: String::new(),
                title: t!("Vanilla no carga mods.", "Vanilla doesn't load mods."),
                detail: t!(
                    "Hay {} en la carpeta. Elige un loader en la pestaña Versión.",
                    "There are {} in the folder. Pick a loader in the Version tab.",
                    n
                ),
                fix: Fix::None,
                fix_label: String::new(),
            });
        }
        return out;
    }
    // id → [(versión, fichero, nombre)]; fichero vacío = integrado.
    let mut have: HashMap<&str, Vec<(String, &str, String)>> = HashMap::new();
    let mut off: HashMap<&str, &str> = HashMap::new();
    for (id, v) in env.builtin() {
        have.entry(id).or_default().push((v, "", builtin_label(id).unwrap_or(id).into()));
    }
    for e in entries {
        for m in e.info.all(k) {
            for (id, v) in std::iter::once((&m.id, &m.version)).chain(m.provides.iter().map(|p| (&p.0, &p.1))) {
                if e.enabled {
                    have.entry(id).or_default().push((v.clone(), &e.file, m.name.clone()));
                } else {
                    off.entry(id).or_insert(&e.file);
                }
            }
        }
    }
    let connector = have.contains_key("connector") || have.contains_key("connectormod");

    let mut dup: BTreeMap<&str, Vec<(&Entry, &str, &str)>> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.enabled) {
        let mods = e.info.mods(k);
        let short = e.info.first().map_or(e.file.clone(), |m| m.name.clone());
        if e.info.unreadable {
            out.push(Problem {
                level: Level::Warning,
                file: e.file.clone(),
                title: t!("No se puede leer {}.", "Can't read {}.", e.file),
                detail: t!("Puede estar dañado. Descárgalo otra vez.", "It may be corrupted. Download it again."),
                fix: Fix::Disable(e.file.clone()),
                fix_label: t!("Desactivar", "Disable"),
            });
            continue;
        }
        if mods.is_empty() {
            let theirs: Vec<_> = e.info.loaders().iter().map(|l| l.label()).collect();
            if theirs.is_empty() {
                continue; // una librería suelta no es un problema
            }
            let bridged = connector && e.info.loaders().contains(&LoaderKind::Fabric);
            out.push(Problem {
                level: if bridged { Level::Warning } else { Level::Error },
                file: e.file.clone(),
                title: t!("{} es para {}.", "{} is for {}.", short, theirs.join(" / ")),
                detail: if bridged {
                    t!("Connector intentará cargarlo, pero puede fallar.", "Connector will try to load it, but it may fail.")
                } else {
                    t!("Esta instancia usa {}.", "This instance uses {}.", k.label())
                },
                fix: Fix::Replace(e.file.clone()),
                fix_label: t!("Buscar versión para {}", "Find {} version", k.label()),
            });
            continue;
        }
        for m in mods {
            dup.entry(&m.id).or_default().push((e, &m.version, &m.name));
            if m.server_only {
                out.push(Problem {
                    level: Level::Warning,
                    file: e.file.clone(),
                    title: t!("{} es solo para servidores.", "{} is server-only.", m.name),
                    detail: t!("Aquí no hace nada.", "It does nothing here."),
                    fix: Fix::Disable(e.file.clone()),
                    fix_label: t!("Desactivar", "Disable"),
                });
            }
        }
        // Las dependencias de los anidados también cuentan, a nombre del jar que los trae.
        let top: Vec<&str> = mods.iter().map(|m| m.id.as_str()).collect();
        for m in e.info.all(k) {
            let is_top = top.contains(&m.id.as_str());
            // En Fabric y Quilt un anidado que no encaja simplemente no se carga.
            if !is_top && matches!(k, LoaderKind::Fabric | LoaderKind::Quilt) {
                continue;
            }
            for d in &m.deps {
                let there = have.get(d.id.as_str());
                let file = e.file.clone();
                match d.kind {
                    DepKind::Required => match there {
                        None => {
                            let nice = known_name(&d.id);
                            if out.iter().any(|p| p.file == file && matches!(&p.fix, Fix::Install { id, .. } if known_name(id) == nice)) {
                                continue;
                            }
                            let (fix, label) = match off.get(d.id.as_str()) {
                                Some(f) => (Fix::Enable(f.to_string()), t!("Activar {}", "Enable {}", nice)),
                                None if builtin_label(&d.id).is_some() => {
                                    (Fix::Replace(file.clone()), t!("Buscar versión para {}", "Find {} version", k.label()))
                                }
                                None => (Fix::Install { id: d.id.clone(), wanted_by: file.clone() }, t!("Instalar {}", "Install {}", nice)),
                            };
                            out.push(Problem {
                                level: Level::Error,
                                file,
                                title: t!("Falta {}.", "{} is missing.", nice),
                                detail: t!("{} la necesita para funcionar.", "{} needs it to work.", m.name),
                                fix,
                                fix_label: label,
                            });
                        }
                        Some(v) => {
                            if v.iter().any(|(ver, ..)| d.req.check(ver) != Check::No) {
                                continue;
                            }
                            let (ver, prov, pname) = &v[0];
                            let (fix, label) = match (d.id.as_str(), prov.is_empty()) {
                                ("java", _) => (Fix::UseManagedJava, t!("Usar el Java correcto", "Use the right Java")),
                                (_, true) => (Fix::Replace(file.clone()), t!("Cambiar a la compatible", "Switch to a compatible one")),
                                _ => (
                                    Fix::ChangeDep { file: prov.to_string(), id: d.id.clone(), wanted_by: file.clone() },
                                    t!("Cambiar {}", "Change {}", pname),
                                ),
                            };
                            let title = if d.id == "minecraft" {
                                t!("{} no admite Minecraft {}.", "{} doesn't support Minecraft {}.", m.name, ver)
                            } else {
                                t!("{} necesita otra versión de {}.", "{} needs another version of {}.", m.name, pname)
                            };
                            out.push(Problem {
                                level: Level::Error,
                                file,
                                title,
                                detail: t!("Pide {} y tienes {}.", "It wants {} and you have {}.", human_req(&d.req.text()), ver),
                                fix,
                                fix_label: label,
                            });
                        }
                    },
                    DepKind::Breaks | DepKind::Conflicts => {
                        for (ver, prov, pname) in there.into_iter().flatten() {
                            if *prov == e.file || d.req.check(ver) != Check::Yes {
                                continue;
                            }
                            let hard = d.kind == DepKind::Breaks;
                            let fix = if prov.is_empty() {
                                Fix::Replace(file.clone())
                            } else {
                                Fix::Separate { a: file.clone(), b: prov.to_string() }
                            };
                            out.push(Problem {
                                level: if hard { Level::Error } else { Level::Warning },
                                file: file.clone(),
                                title: if hard {
                                    t!("{} y {} no funcionan juntos.", "{} and {} don't work together.", m.name, pname)
                                } else {
                                    t!("{} desaconseja usar {}.", "{} advises against using {}.", m.name, pname)
                                },
                                detail: t!(
                                    "{} es incompatible con {} {} y tienes {}.",
                                    "{} is incompatible with {} {} and you have {}.",
                                    m.name,
                                    pname,
                                    human_req(&d.req.text()),
                                    ver
                                ),
                                fix: if hard { fix } else { Fix::None },
                                fix_label: if hard { t!("Buscar versiones que encajen", "Find versions that fit") } else { String::new() },
                            });
                            break;
                        }
                    }
                    DepKind::Recommends if is_top && there.is_none() => out.push(Problem {
                        level: Level::Warning,
                        file: file.clone(),
                        title: t!("{} recomienda {}.", "{} recommends {}.", m.name, known_name(&d.id)),
                        detail: t!("Funciona sin él, pero con menos funciones.", "It works without it, with fewer features."),
                        fix: Fix::Install { id: d.id.clone(), wanted_by: file },
                        fix_label: t!("Instalar {}", "Install {}", known_name(&d.id)),
                    }),
                    _ => {}
                }
            }
        }
    }
    for (_, mut v) in dup {
        if v.len() > 1 {
            v.sort_by(|a, b| newest(b.1, a.1));
            let drop: Vec<_> = v[1..].iter().map(|x| x.0.file.clone()).collect();
            out.push(Problem {
                level: Level::Error,
                file: drop[0].clone(),
                title: t!("{} está repetido.", "{} is duplicated.", v[0].2),
                detail: format!("{} · {}", v[0].0.file, drop.join(" · ")),
                fix: Fix::KeepNewest { keep: v[0].0.file.clone(), drop },
                fix_label: t!("Conservar {}", "Keep {}", v[0].1),
            });
        }
    }
    out.sort_by_key(|p| p.level);
    out
}
/// `>=1.21- <1.21.2-` → `>=1.21 <1.21.2`: el guion final solo confunde al leerlo.
fn human_req(r: &str) -> String {
    r.split(' ').map(|w| w.trim_end_matches('-')).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use jar::{Dep, ModMeta};
    use std::io::Cursor;
    use version::Req;
    pub fn fab(file: &str, json: &str) -> Entry {
        Entry {
            file: file.into(),
            enabled: true,
            info: jar::read_from(Cursor::new(jar::tests::jar(&[("fabric.mod.json", json.as_bytes())])), 0),
        }
    }
    pub fn env() -> Env {
        Env {
            minecraft: "1.21.1".into(),
            loader: LoaderKind::Fabric,
            loader_version: "0.20.1".into(),
            java: 21,
            mixin_extras: String::new(),
        }
    }
    const SODIUM: &str = r#"{"id":"sodium","version":"0.8.15+mc1.21.1","name":"Sodium","depends":{"fabricloader":">=0.16.0","fabric-block-view-api-v2":"*"},"provides":["indium"]}"#;
    fn errors(v: &[Entry]) -> Vec<Problem> {
        diagnose(v, &env()).into_iter().filter(|p| p.level == Level::Error).collect()
    }
    #[test]
    fn missing_fabric_api_reported_once_per_mod() {
        let iris = r#"{"id":"iris","version":"1.8.14","name":"Iris","depends":{"sodium":["0.8.x"],"fabric-api":"*","fabric-lifecycle-events-v1":"*"}}"#;
        let e = errors(&[fab("s.jar", SODIUM), fab("i.jar", iris)]);
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e.iter().all(|p| matches!(p.fix, Fix::Install { .. }) && p.title.contains("Fabric API")));
    }
    #[test]
    fn fml_accepts_the_sister_version() {
        let dep = |mc: &str| {
            let m = ModMeta {
                id: "jei".into(),
                version: "19".into(),
                name: "JEI".into(),
                deps: vec![Dep { id: "minecraft".into(), kind: DepKind::Required, req: Req::Maven("[1.21, 1.21.1)".into()) }],
                ..Default::default()
            };
            let e = Entry {
                file: "jei.jar".into(),
                enabled: true,
                info: JarInfo { metas: vec![(LoaderKind::NeoForge, vec![m])], ..Default::default() },
            };
            diagnose(
                &[e],
                &Env {
                    minecraft: mc.into(),
                    loader: LoaderKind::NeoForge,
                    loader_version: "21.1.268".into(),
                    java: 21,
                    mixin_extras: String::new(),
                },
            )
            .len()
        };
        assert_eq!((dep("1.21.1"), dep("1.21.4")), (0, 1));
    }
    #[test]
    fn loader_brings_mixinextras() {
        let old = r#"{"id":"mixinextras","version":"0.5.4","name":"MixinExtras"}"#;
        let lith = r#"{"id":"lithium","version":"0.26.6","name":"Lithium","depends":{"mixinextras":">=0.5.5"}}"#;
        let v = [fab("old.jar", old), fab("l.jar", lith)];
        let n = |x: &str| diagnose(&v, &Env { mixin_extras: x.into(), ..env() }).len();
        assert_eq!((n("0.5.5"), n("0.5.3"), n("")), (0, 1, 0));
    }
    #[test]
    fn iris_breaks_sodium() {
        let api = r#"{"id":"fabric-api","version":"0.116.19+1.21.1","provides":["fabric","fabric-block-view-api-v2"]}"#;
        let iris = r#"{"id":"iris","version":"1.8.12","name":"Iris","depends":{"sodium":"*"},"breaks":{"sodium":">=0.8.14"}}"#;
        let e = errors(&[fab("s.jar", SODIUM), fab("a.jar", api), fab("i.jar", iris)]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert_eq!(e[0].fix, Fix::Separate { a: "i.jar".into(), b: "s.jar".into() });
    }
    #[test]
    fn duplicates_wrong_loader_disabled_and_cycles() {
        let a = |v: &str| format!(r#"{{"id":"a","version":"{v}","name":"A","depends":{{"b":"*"}}}}"#);
        let b = r#"{"id":"b","version":"1","name":"B","depends":{"a":"*"}}"#;
        let e = errors(&[fab("a1.jar", &a("1.9")), fab("a2.jar", &a("1.10")), fab("b.jar", b)]);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].fix, Fix::KeepNewest { keep: "a2.jar".into(), drop: vec!["a1.jar".into()] });
        assert!(errors(&[fab("a2.jar", &a("1")), fab("b.jar", b)]).is_empty(), "los ciclos son válidos");
        let mut off = fab("b.jar", b);
        off.enabled = false;
        assert_eq!(errors(&[fab("a.jar", &a("1")), off])[0].fix, Fix::Enable("b.jar".into()));
        let neo = Env { loader: LoaderKind::NeoForge, loader_version: "21.1.268".into(), ..env() };
        let p = diagnose(&[fab("b.jar", b)], &neo);
        assert_eq!((p[0].level, p[0].fix.clone()), (Level::Error, Fix::Replace("b.jar".into())));
    }
    #[test]
    fn minecraft_and_java() {
        let e = errors(&[fab("x.jar", r#"{"id":"x","version":"1","name":"X","depends":{"minecraft":">=26.1","java":">=25"}}"#)]);
        assert_eq!(e.len(), 2);
        assert!(e.iter().any(|p| p.fix == Fix::UseManagedJava));
    }
    #[test]
    fn fast_with_200_mods() {
        let v: Vec<_> = (0..200)
            .map(|n| {
                fab(
                    &format!("m{n}.jar"),
                    &format!(
                        r#"{{"id":"m{n}","version":"1.{n}","depends":{{"m{}":">=1.0","minecraft":">=1.21- <1.21.2-"}}}}"#,
                        (n + 1) % 200
                    ),
                )
            })
            .collect();
        let t = std::time::Instant::now();
        assert!(errors(&v).is_empty());
        assert!(t.elapsed().as_millis() < 500);
    }
}
