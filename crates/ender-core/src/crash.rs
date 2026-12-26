//! Análisis de fallos con reglas en un fichero de datos.
use crate::instance::Instance;
use crate::{Ctx, Result, content, fsx};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Rule {
    id: String,
    pattern: String,
    fix: String,
    es: [String; 2],
    en: [String; 2],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cause {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// java | memory | jvm | content | mod | gpu | worlds | repair | space | folder
    pub fix: String,
    /// Fichero del mod señalado, si se conoce.
    pub file: String,
}
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub causes: Vec<Cause>,
    pub source: PathBuf,
    pub text: String,
}

pub fn match_rules(text: &str) -> Vec<(String, String, [String; 2])> {
    let rules: Vec<Rule> = serde_json::from_str(include_str!("../data/crash-rules.json")).unwrap_or_default();
    let mut out = vec![];
    for r in rules {
        let Ok(re) = regex::RegexBuilder::new(&r.pattern).size_limit(4 << 20).build() else { continue };
        if let Some(c) = re.captures(text) {
            let name =
                c.iter().skip(1).flatten().map(|m| m.as_str().trim().trim_matches(['\'', '"'])).find(|s| !s.is_empty()).unwrap_or("");
            let msg = if crate::lang::english() { r.en } else { r.es };
            out.push((r.id, r.fix, msg.map(|s| s.replace("{1}", name).trim().trim_end_matches(':').to_string())));
        }
    }
    out
}
fn newest(dir: &Path, ok: impl Fn(&str) -> bool, since: u64) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| ok(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| t.duration_since(std::time::UNIX_EPOCH).is_ok_and(|d| d.as_secs() + 2 >= since))
        .max()
        .map(|x| x.1)
}
fn tail(p: &Path, max: usize) -> String {
    let b = std::fs::read(p).unwrap_or_default();
    String::from_utf8_lossy(&b[b.len().saturating_sub(max)..]).into_owned()
}

/// Mira el informe de fallo, el de la JVM, latest.log y la salida del proceso.
pub fn analyze(ctx: &Ctx, i: &Instance) -> Report {
    let g = i.game_dir(ctx);
    let since = crate::watch::last_exit(ctx, &i.id).map_or(0, |e| e.started);
    let files: Vec<PathBuf> = [
        newest(&g.join("crash-reports"), |n| n.ends_with(".txt"), since),
        newest(&g, |n| n.starts_with("hs_err_pid"), since),
        newest(&g.join("logs"), |n| n == "latest.log", since),
        Some(i.dir(ctx).join("logs/output.log")).filter(|p| p.exists()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let texts: Vec<(PathBuf, String)> =
        files.into_iter().map(|p| (p.clone(), tail(&p, 3 << 20))).filter(|t| !t.1.trim().is_empty()).collect();
    let mut causes: Vec<Cause> = vec![];
    let scan = content::scan_mods(ctx, i);
    for (_, t) in &texts {
        for (id, fix, [title, detail]) in match_rules(t) {
            if !causes.iter().any(|c| c.id == id) {
                causes.push(Cause { id, title, detail, fix, file: String::new() });
            }
        }
    }
    // Fabric llama «incompatible» también a lo que falta: si se sabe qué falta, sobra.
    if causes.iter().any(|c| c.id == "missing-dep") {
        causes.retain(|c| c.id != "incompatible");
    }
    for c in causes.iter_mut().filter(|c| c.fix == "mod") {
        // Se busca el mod por su id, su nombre o su fichero de mixins.
        let hay = c.title.to_lowercase();
        if let Some((f, x)) = scan.iter().find(|(_, x)| {
            x.info.first().is_some_and(|m| {
                m.id.len() > 2
                    && (hay.contains(&m.id.to_lowercase())
                        || hay.contains(&m.name.to_lowercase())
                        || m.mixins.iter().any(|n| hay.contains(&n.to_lowercase())))
            })
        }) {
            c.file = f.clone();
            if let Some(m) = x.info.first() {
                c.title = c.title.replace(&m.id, &m.name);
            }
        }
    }
    let (source, text) = texts.into_iter().next().unwrap_or_default();
    Report { causes, source, text }
}

/// Quita usuario, rutas personales e IPs antes de compartir.
pub fn redact(text: &str) -> String {
    let mut s = text.to_string();
    if let Some(h) = directories::UserDirs::new().map(|u| u.home_dir().to_string_lossy().into_owned()).filter(|h| h.len() > 3) {
        s = s.replace(&h, "~").replace(&h.replace('\\', "/"), "~");
    }
    for (re, to) in [
        (r"(?i)(/home/|/Users/|\\Users\\|/run/media/)[^/\\\s:]+", "${1}***"),
        (r"\b(?:\d{1,3}\.){3}\d{1,3}(:\d+)?\b", "***"),
        (r"\b(?:[0-9a-fA-F]{1,4}:){4,7}[0-9a-fA-F]{1,4}\b", "***"),
        (r"(?i)(--accessToken|--uuid|--username|--xuid)[ ,]+\S+", "$1 ***"),
    ] {
        if let Ok(r) = regex::Regex::new(re) {
            s = r.replace_all(&s, to).into_owned();
        }
    }
    for v in ["USER", "USERNAME", "LOGNAME"] {
        if let Some(u) = std::env::var(v).ok().filter(|u| u.len() >= 3)
            && let Ok(r) = regex::Regex::new(&format!(r"\b{}\b", regex::escape(&u)))
        {
            s = r.replace_all(&s, "***").into_owned();
        }
    }
    s
}
/// Sube el registro ya limpio a mclo.gs y devuelve el enlace. Solo si el usuario lo pide.
pub async fn share(ctx: &Ctx, text: &str) -> Result<String> {
    let clean = redact(text);
    let start = clean.char_indices().rev().nth(9_000_000).map_or(0, |c| c.0);
    let v: serde_json::Value = ctx.http.post_json("https://api.mclo.gs/1/log", &serde_json::json!({ "content": &clean[start..] })).await?;
    v["url"].as_str().map(String::from).ok_or_else(|| crate::Error::parse("mclo.gs", v["error"].as_str().unwrap_or("?")))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// 0 traza/depuración, 1 información, 2 aviso, 3 error
    pub level: u8,
    pub text: String,
}
/// Convierte el registro (texto o XML de log4j) en líneas con nivel.
pub fn lines(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let mut level = 1;
    let lv = |s: &str| match s {
        "FATAL" | "ERROR" | "SEVERE" => 3,
        "WARN" | "WARNING" => 2,
        "DEBUG" | "TRACE" => 0,
        _ => 1,
    };
    for l in text.lines() {
        let l = l.trim_end();
        if l.starts_with("<log4j:Event") {
            level = l.split("level=\"").nth(1).and_then(|s| s.split('"').next()).map_or(1, lv);
            continue;
        }
        if let Some(m) = l.trim_start().strip_prefix("<log4j:Message>").or_else(|| l.trim_start().strip_prefix("<log4j:Throwable>")) {
            let m = m.trim_start_matches("<![CDATA[").split("]]>").next().unwrap_or(m);
            out.push(Line { level, text: m.into() });
            continue;
        }
        if l.starts_with("</log4j:Event") || l.is_empty() || l == "]]></log4j:Throwable>" {
            continue;
        }
        if let Some(h) = l.starts_with('[').then(|| l.split("]: ").next().or(l.split("] ").next())).flatten() {
            level = ["FATAL", "ERROR", "WARN", "DEBUG", "TRACE", "INFO"]
                .iter()
                .find(|k| h.contains(&format!("/{k}")) || h.contains(&format!("[{k}]")))
                .map_or(if h.len() < l.len() { 1 } else { level }, |k| lv(k));
        }
        out.push(Line { level, text: l.replace('\t', "    ") });
    }
    out
}
/// Registro que se enseña: el del juego si es de esta partida; si no, la salida del proceso.
pub fn log_file(ctx: &Ctx, i: &Instance) -> PathBuf {
    let (a, b) = (i.game_dir(ctx).join("logs/latest.log"), i.dir(ctx).join("logs/output.log"));
    let t = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    match (t(&a), t(&b)) {
        (Some(x), Some(y)) if x + std::time::Duration::from_secs(5) < y => b,
        (None, _) => b,
        _ => a,
    }
}
pub fn reports(ctx: &Ctx, i: &Instance) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(i.game_dir(ctx).join("crash-reports"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".txt"))
        .collect();
    v.sort_by(|a, b| b.cmp(a));
    v
}
pub fn read_report(ctx: &Ctx, i: &Instance, name: &str) -> Result<String> {
    fsx::read_text(&fsx::safe_join(&i.game_dir(ctx).join("crash-reports"), name)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules() {
        for (text, id) in [
            ("java.lang.OutOfMemoryError: Java heap space", "memory"),
            ("java.lang.UnsupportedClassVersionError: x has been compiled by a more recent version", "java"),
            ("\t - Install fabric-api, any version.", "missing-dep"),
            ("Immediate reason: [HARD_DEP_NO_CANDIDATE jei 19.76 {depends mezz_config @ [>=0.6.10]}]", "missing-dep"),
            ("# Problematic frame:\n# C  [libgallium-26.so+0x1]", "gpu"),
            ("Mixin apply for mod sodium failed sodium.mixins.json:X", "mixin"),
            ("Unrecognized VM option 'UseFoo'", "jvm-args"),
            ("java.util.zip.ZipException: zip END header not found", "corrupt"),
            ("java.io.IOException: No space left on device", "space"),
            ("Could not execute entrypoint stage 'main' due to errors, provided by 'malo'", "mod-entry"),
            ("GLFW error 65542: WGL", "gpu"),
            ("net.minecraftforge.fml.common.DuplicateModsFoundException", "duplicate"),
        ] {
            let m = match_rules(text);
            assert!(m.iter().any(|r| r.0 == id), "{text}: {m:?}");
        }
        assert!(match_rules("todo bien\n7f00 /usr/lib/libgallium-26.so").is_empty());
        let title = &match_rules("HARD_DEP_NO_CANDIDATE jei 19.76 {depends mezz_config @")[0].2[0];
        assert!(matches!(title.as_str(), "Falta una dependencia: mezz_config" | "A dependency is missing: mezz_config"), "{title}");
        assert!(match_rules("Mixin apply for mod sodium failed x")[0].2[0].contains("sodium"));
    }
    #[test]
    fn redaction() {
        let r = redact("en /home/pepe/juego desde 192.168.1.20:25565 --accessToken abc C:\\Users\\Ana\\x");
        assert!(!r.contains("pepe") && !r.contains("192.168") && !r.contains("abc") && !r.contains("Ana"), "{r}");
    }
    #[test]
    fn levels() {
        let l = lines(
            "[12:00:00] [main/WARN]: ojo\n  at x\n<log4j:Event logger=\"a\" level=\"ERROR\" thread=\"b\">\n  <log4j:Message><![CDATA[malo]]></log4j:Message>\n</log4j:Event>\n",
        );
        assert_eq!(l.iter().map(|l| l.level).collect::<Vec<_>>(), [2, 2, 3]);
        assert_eq!(l[2].text, "malo");
    }
}
