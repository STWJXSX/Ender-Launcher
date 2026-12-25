//! Qué dice cada jar de sí mismo, incluidos los mods que lleva dentro.
use super::version::Req;
use crate::error::IoCtx;
use crate::instance::LoaderKind;
use crate::{Result, fsx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DepKind {
    Required,
    Recommends,
    Suggests,
    Breaks,
    Conflicts,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dep {
    pub id: String,
    pub kind: DepKind,
    pub req: Req,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModMeta {
    pub id: String,
    pub version: String,
    pub name: String,
    pub deps: Vec<Dep>,
    /// (id, versión) que también cuentan como presentes.
    pub provides: Vec<(String, String)>,
    pub server_only: bool,
    pub mixins: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JarInfo {
    /// Un mismo jar puede servir para varios loaders.
    pub metas: Vec<(LoaderKind, Vec<ModMeta>)>,
    pub nested: Vec<JarInfo>,
    /// Entradas de primer nivel: permite reconocer jars que no son mods.
    pub unreadable: bool,
}

const MAX: u64 = 64 << 20;

impl JarInfo {
    pub fn loaders(&self) -> Vec<LoaderKind> {
        self.metas.iter().map(|m| m.0).collect()
    }
    fn pick(&self, k: LoaderKind) -> Option<&Vec<ModMeta>> {
        let get = |k| self.metas.iter().find(|m| m.0 == k).map(|m| &m.1);
        match k {
            LoaderKind::Quilt => get(LoaderKind::Quilt).or_else(|| get(LoaderKind::Fabric)),
            k => get(k),
        }
    }
    /// Mods de primer nivel para ese loader.
    pub fn mods(&self, k: LoaderKind) -> &[ModMeta] {
        self.pick(k).map_or(&[], |v| v)
    }
    /// Con los anidados.
    pub fn all(&self, k: LoaderKind) -> Vec<&ModMeta> {
        let mut v: Vec<_> = self.mods(k).iter().collect();
        for n in &self.nested {
            v.extend(n.all(k));
        }
        v
    }
    pub fn provided(&self, k: LoaderKind) -> Vec<(&str, &str)> {
        let mut out = vec![];
        for m in self.all(k) {
            out.push((m.id.as_str(), m.version.as_str()));
            out.extend(m.provides.iter().map(|p| (p.0.as_str(), p.1.as_str())));
        }
        out
    }
    pub fn first(&self) -> Option<&ModMeta> {
        self.metas.iter().find_map(|m| m.1.first())
    }
}

/// JSON tal y como lo escriben los mods: con comentarios, saltos crudos y comas de más.
pub fn lenient_json(s: &str) -> Option<Value> {
    let s = s.trim_start_matches('\u{feff}');
    if let Ok(v) = serde_json::from_str(s) {
        return Some(v);
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    let mut in_str = false;
    while let Some(c) = it.next() {
        match (in_str, c) {
            (true, '\\') => {
                out.push(c);
                out.extend(it.next());
            }
            (true, '\n') => out.push_str("\\n"),
            (true, '\r') => {}
            (true, '\t') => out.push_str("\\t"),
            (true, c) if c.is_control() => {}
            (_, '"') => {
                in_str = !in_str;
                out.push(c);
            }
            (false, '/') if it.peek() == Some(&'/') => while it.next_if(|c| *c != '\n').is_some() {},
            (false, '/') if it.peek() == Some(&'*') => {
                let mut prev = ' ';
                for c in it.by_ref().skip(1) {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            (false, '}' | ']') => {
                let t = out.trim_end().len();
                if out[..t].ends_with(',') {
                    out.truncate(t - 1);
                }
                out.push(c);
            }
            (_, c) => out.push(c),
        }
    }
    serde_json::from_str(&out).ok()
}

fn s(v: &Value) -> String {
    v.as_str().map(String::from).unwrap_or_else(|| if v.is_number() { v.to_string() } else { String::new() })
}
fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(x) => vec![x.clone()],
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => vec![],
    }
}

fn fabric(v: &Value) -> Option<(ModMeta, Vec<String>)> {
    let v = v.as_array().and_then(|a| a.first()).unwrap_or(v);
    let id = v["id"].as_str()?.to_string();
    let version = s(&v["version"]);
    let mut deps = vec![];
    for (key, kind) in [
        ("depends", DepKind::Required),
        ("recommends", DepKind::Recommends),
        ("suggests", DepKind::Suggests),
        ("breaks", DepKind::Breaks),
        ("conflicts", DepKind::Conflicts),
    ] {
        for (k, r) in v[key].as_object().into_iter().flatten() {
            deps.push(Dep { id: k.clone(), kind, req: Req::Fabric(strings(r)) });
        }
    }
    let mixins =
        v["mixins"].as_array().into_iter().flatten().filter_map(|m| m.as_str().or(m["config"].as_str()).map(String::from)).collect();
    let jars = v["jars"].as_array().into_iter().flatten().filter_map(|j| j["file"].as_str().map(String::from)).collect();
    let name = v["name"].as_str().unwrap_or(&id).to_string();
    let provides = strings(&v["provides"]).into_iter().map(|p| (p, version.clone())).collect();
    Some((ModMeta { name, version, deps, provides, server_only: v["environment"] == "server", mixins, id }, jars))
}

fn quilt_req(v: &Value) -> Req {
    match v {
        Value::Null => Req::Any,
        Value::Object(o) => {
            if let Some(a) = o.get("any") {
                return Req::Quilt(strings(a));
            }
            o.get("all").map_or(Req::Any, |a| Req::Quilt(vec![strings(a).join(" ")]))
        }
        v => Req::Quilt(strings(v)),
    }
}
fn quilt(v: &Value) -> Option<(ModMeta, Vec<String>)> {
    let q = &v["quilt_loader"];
    let id = q["id"].as_str()?.to_string();
    let version = s(&q["version"]);
    let mut deps = vec![];
    for (key, kind) in [("depends", DepKind::Required), ("breaks", DepKind::Breaks)] {
        for d in q[key].as_array().into_iter().flatten() {
            let kind = if kind == DepKind::Required && d["optional"] == true { DepKind::Suggests } else { kind };
            // "grupo:id" también es válido.
            let raw = d.as_str().map(String::from).unwrap_or_else(|| s(&d["id"]));
            let id = raw.rsplit(':').next().unwrap_or(&raw).to_string();
            if !id.is_empty() {
                deps.push(Dep { id, kind, req: quilt_req(&d["versions"]) });
            }
        }
    }
    let provides = q["provides"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| (p.as_str().map(String::from).unwrap_or_else(|| s(&p["id"])), p["version"].as_str().unwrap_or(&version).to_string()))
        .collect();
    let name = q["metadata"]["name"].as_str().unwrap_or(&id).to_string();
    let env = &v["minecraft"]["environment"];
    Some((
        ModMeta { name, version, deps, provides, server_only: env == "dedicated_server", mixins: strings(&v["mixin"]), id },
        strings(&q["jars"]),
    ))
}

fn forge(text: &str, jar_version: &str) -> Option<Vec<ModMeta>> {
    let t: toml::Table = text.trim_start_matches('\u{feff}').parse().ok()?;
    let st = |v: Option<&toml::Value>| v.and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let mixins: Vec<String> = t.get("mixins").and_then(|m| m.as_array()).into_iter().flatten().map(|m| st(m.get("config"))).collect();
    let mut out = vec![];
    for m in t.get("mods")?.as_array()? {
        let id = st(m.get("modId"));
        let mut version = st(m.get("version"));
        if version.contains("${file.jarVersion}") {
            version = version.replace("${file.jarVersion}", if jar_version.is_empty() { "${file.jarVersion}" } else { jar_version });
        }
        let mut deps = vec![];
        for d in t.get("dependencies").and_then(|d| d.get(&id)).and_then(|d| d.as_array()).into_iter().flatten() {
            let ty = st(d.get("type")).to_lowercase();
            let kind = match ty.as_str() {
                "required" => DepKind::Required,
                "optional" => DepKind::Suggests,
                "incompatible" => DepKind::Breaks,
                "discouraged" => DepKind::Conflicts,
                _ if d.get("mandatory").and_then(|m| m.as_bool()) == Some(true) => DepKind::Required,
                _ if ty.is_empty() && d.get("mandatory").is_none() => DepKind::Required,
                _ => DepKind::Suggests,
            };
            if st(d.get("side")).eq_ignore_ascii_case("server") {
                continue;
            }
            deps.push(Dep { id: st(d.get("modId")), kind, req: Req::Maven(st(d.get("versionRange"))) });
        }
        let name = Some(st(m.get("displayName"))).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
        out.push(ModMeta { id, version, name, deps, mixins: mixins.clone(), ..Default::default() });
    }
    Some(out)
}
fn legacy(v: &Value) -> Vec<ModMeta> {
    let list = v.as_array().or_else(|| v["modList"].as_array());
    list.into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["modid"].as_str()?.to_string();
            Some(ModMeta { name: m["name"].as_str().unwrap_or(&id).into(), version: s(&m["version"]), id, ..Default::default() })
        })
        .collect()
}

pub fn read_jar(p: &Path) -> Result<JarInfo> {
    let f = std::fs::File::open(p).at(p)?;
    Ok(read_from(std::io::BufReader::new(f), 0))
}
pub fn read_from(r: impl Read + Seek, depth: u8) -> JarInfo {
    let Ok(mut z) = zip::ZipArchive::new(r) else { return JarInfo { unreadable: true, ..Default::default() } };
    fn text<R: Read + Seek>(z: &mut zip::ZipArchive<R>, n: &str) -> Option<String> {
        let mut b = vec![];
        z.by_name(n).ok()?.take(4 << 20).read_to_end(&mut b).ok()?;
        Some(String::from_utf8_lossy(&b).into_owned())
    }
    let mut out = JarInfo::default();
    let mut jars: Vec<String> = vec![];
    if let Some((m, j)) = text(&mut z, "fabric.mod.json").and_then(|t| lenient_json(&t)).as_ref().and_then(fabric) {
        out.metas.push((LoaderKind::Fabric, vec![m]));
        jars.extend(j);
    }
    if let Some((m, j)) = text(&mut z, "quilt.mod.json").and_then(|t| lenient_json(&t)).as_ref().and_then(quilt) {
        out.metas.push((LoaderKind::Quilt, vec![m]));
        jars.extend(j);
    }
    let neo = text(&mut z, "META-INF/neoforge.mods.toml");
    let fml = text(&mut z, "META-INF/mods.toml");
    if neo.is_some() || fml.is_some() {
        let man = text(&mut z, "META-INF/MANIFEST.MF").unwrap_or_default();
        let ver = man.lines().find_map(|l| l.strip_prefix("Implementation-Version:")).unwrap_or("").trim().to_string();
        if let Some(m) = neo.as_deref().and_then(|t| forge(t, &ver)) {
            out.metas.push((LoaderKind::NeoForge, m));
        }
        if let Some(m) = fml.as_deref().and_then(|t| forge(t, &ver)) {
            // Antes de 1.20.5 NeoForge también usaba mods.toml y lo declara en sus dependencias.
            let is_neo = m.iter().any(|m| m.deps.iter().any(|d| d.id == "neoforge"));
            let k = if is_neo && neo.is_none() { LoaderKind::NeoForge } else { LoaderKind::Forge };
            out.metas.push((k, m));
        }
    } else if let Some(v) = text(&mut z, "mcmod.info").and_then(|t| lenient_json(&t)) {
        let m = legacy(&v);
        if !m.is_empty() {
            out.metas.push((LoaderKind::Forge, m));
        }
    }
    if let Some(v) = text(&mut z, "META-INF/jarjar/metadata.json").and_then(|t| lenient_json(&t)) {
        jars.extend(v["jars"].as_array().into_iter().flatten().filter_map(|j| j["path"].as_str().map(String::from)));
    }
    jars.sort();
    jars.dedup();
    if depth < 4 {
        for j in jars {
            let mut b = vec![];
            if z.by_name(&j).ok().and_then(|f| f.take(MAX).read_to_end(&mut b).ok()).is_some() {
                let n = read_from(Cursor::new(b), depth + 1);
                if !n.metas.is_empty() || !n.nested.is_empty() {
                    out.nested.push(n);
                }
            }
        }
    }
    out
}

/// Índice por instancia: con fecha y tamaño iguales no se vuelve a abrir ni a calcular nada.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Indexed {
    pub size: u64,
    pub mtime: u128,
    pub sha1: String,
    pub info: JarInfo,
}
type Index = std::collections::BTreeMap<String, Indexed>;
const INDEX_V: u32 = 1;

pub fn scan(dir: &Path, cache: &Path) -> Vec<(String, Indexed)> {
    let old: (u32, Index) = fsx::read_json(cache).unwrap_or_default();
    let mut old = if old.0 == INDEX_V { old.1 } else { Index::default() };
    let n_old = old.len();
    let mut hit = vec![];
    let mut miss = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let base = name.strip_suffix(".disabled").unwrap_or(&name);
        if !base.ends_with(".jar") && !base.ends_with(".litemod") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        // Activar y desactivar solo cambia el nombre: la clave es el nombre base.
        match old.remove(base) {
            Some(i) if i.size == m.len() && i.mtime == mtime => hit.push((name, i)),
            _ => miss.push((name, e.path(), m.len(), mtime)),
        }
    }
    let changed = !miss.is_empty() || n_old != hit.len();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let chunk = miss.len().div_ceil(threads).max(1);
    let fresh: Vec<(String, Indexed)> = std::thread::scope(|s| {
        let hs: Vec<_> = miss
            .chunks(chunk)
            .map(|c| {
                s.spawn(move || {
                    c.iter()
                        .map(|(n, p, size, mtime)| {
                            let info = read_jar(p).unwrap_or(JarInfo { unreadable: true, ..Default::default() });
                            (
                                n.clone(),
                                Indexed { size: *size, mtime: *mtime, sha1: fsx::hash_file(p, fsx::Algo::Sha1).unwrap_or_default(), info },
                            )
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    hit.extend(fresh);
    hit.sort_by_key(|a| a.0.to_lowercase());
    if changed {
        let idx: Index = hit.iter().map(|(n, i)| (n.strip_suffix(".disabled").unwrap_or(n).to_string(), i.clone())).collect();
        if let Ok(b) = serde_json::to_vec(&(INDEX_V, idx)) {
            let _ = fsx::write_atomic(cache, &b);
        }
    }
    hit
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    pub fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, b) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    #[test]
    fn nested_and_provides() {
        let inner = jar(&[("fabric.mod.json", br#"{"id":"dentro","version":"1.0"}"#)]);
        let j = jar(&[
            ("fabric.mod.json", br#"{"id":"fuera","version":"2.0","provides":["alias"],"jars":[{"file":"META-INF/jars/a.jar"}]}"#),
            ("META-INF/jars/a.jar", &inner),
        ]);
        let i = read_from(Cursor::new(j), 0);
        let p = i.provided(LoaderKind::Fabric);
        assert_eq!(p, [("fuera", "2.0"), ("alias", "2.0"), ("dentro", "1.0")]);
        assert_eq!(i.provided(LoaderKind::Quilt).len(), 3);
        assert!(i.provided(LoaderKind::Forge).is_empty());
    }
    #[test]
    fn sloppy_json() {
        let v = lenient_json("{ // nota\n \"id\": \"a\", /* x */ \"d\": \"uno\ndos // no\", \"l\": [1,2,], }").unwrap();
        assert_eq!(v["d"], "uno\ndos // no");
        assert_eq!(v["l"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn neoforge_toml() {
        let t = b"modLoader='javafml'\n[[mods]]\nmodId='jei'\nversion='${file.jarVersion}'\ndisplayName='JEI'\n[[dependencies.jei]]\nmodId='neoforge'\ntype='required'\nversionRange='[21.1,)'\n[[dependencies.jei]]\nmodId='malo'\ntype='incompatible'\nversionRange='(,2.0]'\n";
        let j = jar(&[
            ("META-INF/neoforge.mods.toml", t),
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\nImplementation-Version: 19.5\r\n"),
        ]);
        let i = read_from(Cursor::new(j), 0);
        let m = &i.mods(LoaderKind::NeoForge)[0];
        assert_eq!((m.version.as_str(), m.deps[1].kind), ("19.5", DepKind::Breaks));
    }
    #[test]
    fn garbage_is_not_fatal() {
        assert!(read_from(Cursor::new(b"no soy un zip".to_vec()), 0).unreadable);
    }
}
