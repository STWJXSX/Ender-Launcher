//! Manifiesto, JSON de versión, reglas y herencia.
use crate::net::Download;
use crate::{Ctx, Error, Result, fsx, t};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const LIBS: &str = "https://libraries.minecraft.net/";

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub latest: Latest,
    pub versions: Vec<ManifestVersion>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Latest {
    pub release: String,
    pub snapshot: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub release_time: String,
    #[serde(default)]
    pub sha1: Option<String>,
}
impl Manifest {
    pub fn parse(b: &[u8]) -> Result<Self> {
        let mut m: Manifest = serde_json::from_slice(b).map_err(|e| Error::parse("version_manifest_v2.json", e))?;
        // Orden por fecha: la numeración cambió de 1.21.11 a 26.1.
        m.versions.sort_by(|a, b| b.release_time.cmp(&a.release_time));
        Ok(m)
    }
    pub async fn get(ctx: &Ctx) -> Result<Self> {
        Self::parse(&ctx.http.cached(MANIFEST, Duration::from_secs(600)).await?)
    }
    pub fn find(&self, id: &str) -> Option<&ManifestVersion> {
        self.versions.iter().find(|v| v.id == id)
    }
    /// Posición por antigüedad: mayor = más nueva.
    pub fn rank(&self, id: &str) -> Option<usize> {
        self.versions.iter().rev().position(|v| v.id == id)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VersionJson {
    pub id: String,
    pub inherits_from: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub main_class: Option<String>,
    pub minecraft_arguments: Option<String>,
    pub arguments: Option<Arguments>,
    pub libraries: Vec<Library>,
    pub asset_index: Option<AssetRef>,
    pub assets: Option<String>,
    pub downloads: Option<VersionDownloads>,
    pub java_version: Option<JavaVersion>,
    pub logging: Option<Logging>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Arguments {
    pub game: Vec<Argument>,
    pub jvm: Vec<Argument>,
    #[serde(rename = "default-user-jvm")]
    pub default_user_jvm: Vec<Argument>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Plain(String),
    Cond {
        #[serde(default)]
        rules: Vec<Rule>,
        value: OneOrMany,
    },
}
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}
#[derive(Clone, Debug, Deserialize)]
pub struct Rule {
    pub action: String,
    pub os: Option<OsRule>,
    pub features: Option<BTreeMap<String, bool>>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
    pub version: Option<String>,
    #[serde(rename = "versionRange")]
    pub version_range: Option<VersionRange>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VersionRange {
    pub min: Option<String>,
    pub max: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibDownloads>,
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub natives: Option<BTreeMap<String, String>>,
    pub extract: Option<Extract>,
    pub rules: Vec<Rule>,
    pub clientreq: Option<bool>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct LibDownloads {
    pub artifact: Option<Artifact>,
    pub classifiers: BTreeMap<String, Artifact>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Artifact {
    pub path: Option<String>,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Extract {
    pub exclude: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRef {
    pub id: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub total_size: Option<u64>,
}
#[derive(Clone, Debug, Default, Deserialize)]
pub struct VersionDownloads {
    pub client: Option<Artifact>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaVersion {
    pub component: String,
    pub major_version: u32,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Logging {
    pub client: Option<LoggingClient>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct LoggingClient {
    pub argument: String,
    pub file: LoggingFile,
}
#[derive(Clone, Debug, Deserialize)]
pub struct LoggingFile {
    pub id: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

/// Sistema para el que se evalúan las reglas; explícito para poder probar los dos.
#[derive(Clone, Debug)]
pub struct Platform {
    pub os: &'static str,
    pub arch: &'static str,
    pub version: String,
}
impl Platform {
    pub fn current() -> Self {
        let version = if cfg!(windows) {
            sysinfo::System::kernel_version().map(|b| if b.contains('.') { b } else { format!("10.0.{b}") })
        } else {
            sysinfo::System::kernel_version()
        };
        Platform { os: if cfg!(windows) { "windows" } else { "linux" }, arch: "x86_64", version: version.unwrap_or_default() }
    }
    pub fn sep(&self) -> char {
        if self.os == "windows" { ';' } else { ':' }
    }
}
fn dotted(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}
impl OsRule {
    fn matches(&self, p: &Platform) -> bool {
        self.name.as_ref().is_none_or(|n| n == p.os)
            && self.arch.as_ref().is_none_or(|a| a == p.arch || (a == "x64" && p.arch == "x86_64"))
            && self.version.as_ref().is_none_or(|r| regex::Regex::new(r).is_ok_and(|r| r.is_match(&p.version)))
            && self.version_range.as_ref().is_none_or(|r| {
                let v = dotted(&p.version);
                r.min.as_ref().is_none_or(|m| v >= dotted(m)) && r.max.as_ref().is_none_or(|m| v < dotted(m))
            })
    }
}
/// Sin reglas se permite; con reglas se parte de "no" y gana la última que coincida.
pub fn allowed(rules: &[Rule], p: &Platform, features: &HashSet<&str>) -> bool {
    rules.iter().fold(rules.is_empty(), |acc, r| {
        let hit = r.os.as_ref().is_none_or(|o| o.matches(p))
            && r.features.as_ref().is_none_or(|f| f.iter().all(|(k, v)| features.contains(k.as_str()) == *v));
        if hit { r.action == "allow" } else { acc }
    })
}
pub fn eval(args: &[Argument], p: &Platform, features: &HashSet<&str>) -> Vec<String> {
    let mut out = vec![];
    for a in args {
        match a {
            Argument::Plain(s) => out.push(s.clone()),
            Argument::Cond { rules, value } if allowed(rules, p, features) => match value {
                OneOrMany::One(s) => out.push(s.clone()),
                OneOrMany::Many(v) => out.extend(v.iter().cloned()),
            },
            _ => {}
        }
    }
    out
}

/// `grupo:artefacto:versión[:clasificador][@ext]` → ruta maven.
pub fn maven_path(name: &str) -> Option<String> {
    let (coord, ext) = name.split_once('@').unwrap_or((name, "jar"));
    let p: Vec<_> = coord.split(':').collect();
    let (g, a, v) = (p.first()?, p.get(1)?, p.get(2)?);
    let cls = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{}/{a}/{v}/{a}-{v}{cls}.{ext}", g.replace('.', "/")))
}
impl Library {
    /// Identidad sin versión, con clasificador: sin él se perderían los nativos.
    pub fn key(&self) -> String {
        let coord = self.name.split('@').next().unwrap_or(&self.name);
        let p: Vec<_> = coord.split(':').collect();
        let cls = p.get(3).copied().unwrap_or("");
        format!("{}:{}:{cls}:{}", p.first().unwrap_or(&""), p.get(1).unwrap_or(&""), self.natives.is_some())
    }
}

impl VersionJson {
    /// `self` es el hijo.
    pub fn inherit(self, mut parent: VersionJson) -> VersionJson {
        let keys: HashSet<_> = self.libraries.iter().map(Library::key).collect();
        parent.libraries.retain(|l| !keys.contains(&l.key()));
        let mut libraries = self.libraries;
        libraries.append(&mut parent.libraries);
        let arguments = match (parent.arguments, self.arguments) {
            (Some(mut a), Some(mut b)) => {
                a.game.append(&mut b.game);
                a.jvm.append(&mut b.jvm);
                a.default_user_jvm.append(&mut b.default_user_jvm);
                Some(a)
            }
            (a, b) => b.or(a),
        };
        VersionJson {
            id: self.id,
            inherits_from: None,
            kind: self.kind.or(parent.kind),
            main_class: self.main_class.or(parent.main_class),
            minecraft_arguments: self.minecraft_arguments.or(parent.minecraft_arguments),
            arguments,
            libraries,
            asset_index: self.asset_index.or(parent.asset_index),
            assets: self.assets.or(parent.assets),
            downloads: self.downloads.filter(|d| d.client.is_some()).or(parent.downloads),
            java_version: self.java_version.or(parent.java_version),
            logging: self.logging.filter(|l| l.client.is_some()).or(parent.logging),
        }
    }
    pub fn java(&self) -> JavaVersion {
        self.java_version.clone().unwrap_or(JavaVersion { component: "jre-legacy".into(), major_version: 8 })
    }
}

/// Librería ya resuelta para un sistema concreto.
#[derive(Clone, Debug)]
pub struct LibFile {
    pub rel: String,
    pub dl: Option<Download>,
    /// Si es un paquete de nativos: qué rutas no extraer.
    pub extract: Option<Vec<String>>,
}
pub fn libraries(v: &VersionJson, p: &Platform, root: &Path) -> Vec<LibFile> {
    let none = HashSet::new();
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut push = |rel: String, url: Option<String>, sha1: Option<String>, size: Option<u64>, extract: Option<Vec<String>>| {
        if seen.insert(rel.clone()) {
            let dl = url.filter(|u| !u.is_empty()).map(|u| Download::new(u, root.join(&rel)).sha1(sha1).size(size));
            out.push(LibFile { rel, dl, extract });
        }
    };
    for l in v.libraries.iter().filter(|l| allowed(&l.rules, p, &none) && l.clientreq != Some(false)) {
        let base = l.url.clone().unwrap_or_else(|| LIBS.into());
        let base = if base.ends_with('/') { base } else { format!("{base}/") };
        if let Some(cls) = l.natives.as_ref().and_then(|n| n.get(p.os)) {
            let cls = cls.replace("${arch}", "64");
            let ex = Some(l.extract.clone().unwrap_or_default().exclude);
            if let Some(a) = l.downloads.as_ref().and_then(|d| d.classifiers.get(&cls)) {
                let rel = a.path.clone().or_else(|| maven_path(&format!("{}:{cls}", l.name)));
                if let Some(rel) = rel {
                    push(rel, Some(a.url.clone()), a.sha1.clone(), a.size, ex);
                }
            } else if l.downloads.is_none()
                && let Some(rel) = maven_path(&format!("{}:{cls}", l.name))
            {
                push(rel.clone(), Some(format!("{base}{rel}")), None, None, ex);
            }
        }
        match &l.downloads {
            Some(d) => {
                if let Some(a) = &d.artifact
                    && let Some(rel) = a.path.clone().or_else(|| maven_path(&l.name))
                {
                    push(rel, Some(a.url.clone()), a.sha1.clone(), a.size, None);
                }
            }
            None if l.natives.is_none() => {
                if let Some(rel) = maven_path(&l.name) {
                    push(rel.clone(), Some(format!("{base}{rel}")), l.sha1.clone(), l.size, None);
                }
            }
            _ => {}
        }
    }
    out
}

pub fn load_local(ctx: &Ctx, id: &str) -> Result<VersionJson> {
    let v: VersionJson = fsx::read_json(&ctx.paths.version_json(id))?;
    match v.inherits_from.clone() {
        Some(p) if p != id => Ok(v.inherit(load_local(ctx, &p)?)),
        _ => Ok(v),
    }
}
/// Garantiza el JSON de una versión de Mojang. Con copia local no toca la red.
pub async fn ensure_vanilla(ctx: &Ctx, mc: &str) -> Result<PathBuf> {
    let file = ctx.paths.version_json(mc);
    if !file.exists() {
        let m = Manifest::get(ctx).await?;
        let v = m.find(mc).ok_or_else(|| {
            Error::user(
                t!("Minecraft {} no existe.", "Minecraft {} doesn't exist.", mc),
                t!("Elige otra versión en la pestaña Versión.", "Pick another version in the Version tab."),
            )
        })?;
        ctx.http.download(&Download::new(&v.url, &file).sha1(v.sha1.clone()), &crate::Progress::default()).await?;
    }
    Ok(file)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn fixture(n: &str) -> VersionJson {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(n);
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    }
    pub fn linux() -> Platform {
        Platform { os: "linux", arch: "x86_64", version: "6.12.1".into() }
    }
    pub fn windows() -> Platform {
        Platform { os: "windows", arch: "x86_64", version: "10.0.22631".into() }
    }
    #[test]
    fn manifest_order() {
        let m = Manifest::parse(include_bytes!("../tests/fixtures/manifest.json")).unwrap();
        assert!(m.rank("26.1").unwrap() > m.rank("1.21.11").unwrap());
        assert_eq!(m.versions.iter().filter(|v| v.kind == "release").count(), 105);
    }
    #[test]
    fn rules() {
        let v = fixture("26.4.1.json");
        let a = v.arguments.unwrap();
        let none = HashSet::new();
        assert!(eval(&a.default_user_jvm, &linux(), &none).contains(&"-XX:+UseZGC".to_string()));
        let old = Platform { version: "10.0.16000".into(), ..windows() };
        let o = eval(&a.default_user_jvm, &old, &none);
        assert!(o.contains(&"-XX:+UseG1GC".to_string()) && !o.contains(&"-XX:+UseZGC".to_string()));
        assert!(eval(&a.default_user_jvm, &windows(), &none).contains(&"-XX:+UseZGC".to_string()));
        assert!(!eval(&a.game, &linux(), &none).contains(&"--demo".to_string()));
        let r: Vec<Rule> = serde_json::from_str(r#"[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]"#).unwrap();
        assert!(allowed(&r, &linux(), &none));
    }
    #[test]
    fn natives_and_maven() {
        assert_eq!(maven_path("a.b:c:1:natives-linux@zip").unwrap(), "a/b/c/1/c-1-natives-linux.zip");
        let l = libraries(&fixture("1.8.9.json"), &linux(), Path::new("/l"));
        let n: Vec<_> = l.iter().filter(|l| l.extract.is_some()).collect();
        assert!(n.iter().any(|l| l.rel.contains("lwjgl-platform") && l.rel.ends_with("natives-linux.jar")), "{n:?}");
        assert!(n.iter().all(|l| l.extract.as_ref().unwrap().contains(&"META-INF/".to_string())));
        let l = libraries(&fixture("26.4.1.json"), &linux(), Path::new("/l"));
        assert!(l.iter().all(|l| l.extract.is_none()));
        assert!(l.iter().any(|l| l.rel.contains("natives-linux")));
    }
    #[test]
    fn child_wins_but_keeps_natives() {
        let child: VersionJson =
            serde_json::from_str(r#"{"id":"c","inheritsFrom":"1.21.1","mainClass":"X","libraries":[{"name":"org.lwjgl:lwjgl:9.9"}]}"#)
                .unwrap();
        let v = child.inherit(fixture("1.21.1.json"));
        assert_eq!(v.libraries[0].name, "org.lwjgl:lwjgl:9.9");
        assert_eq!(v.libraries.iter().filter(|l| l.name.starts_with("org.lwjgl:lwjgl:") && !l.name.contains("natives")).count(), 1);
        assert!(v.libraries.iter().any(|l| l.name.starts_with("org.lwjgl:lwjgl:3") && l.name.contains("natives-linux")));
        assert_eq!((v.id.as_str(), v.main_class.as_deref()), ("c", Some("X")));
    }
}
