//! Textos de la interfaz: el español es el original y `lang/en/…/ender-launcher.po` la traducción.
//! `cargo xtask i18n` añade lo nuevo, quita lo que ya no se usa y avisa de lo que falta.
use std::collections::BTreeMap;
use std::path::Path;

fn unquote(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\")
}
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}
fn slint_files(d: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            slint_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "slint") {
            out.push(p);
        }
    }
}
/// Contenido de cada `@tr("…")`.
fn extract(text: &str) -> Vec<String> {
    text.split("@tr(\"")
        .skip(1)
        .map(|r| {
            let mut end = 0;
            let b = r.as_bytes();
            while end < b.len() && b[end] != b'"' {
                end += if b[end] == b'\\' { 2 } else { 1 };
            }
            unquote(&r[..end])
        })
        .collect()
}
fn parse(po: &str) -> BTreeMap<String, String> {
    let field = |l: &str, k: &str| l.strip_prefix(k).and_then(|r| r.trim().strip_prefix('"')?.strip_suffix('"').map(unquote));
    let mut out = BTreeMap::new();
    let mut id = String::new();
    for l in po.lines() {
        if let Some(v) = field(l, "msgid ") {
            id = v;
        } else if let Some(v) = field(l, "msgstr ").filter(|_| !id.is_empty()) {
            out.insert(std::mem::take(&mut id), v);
        }
    }
    out
}
pub fn run(check: bool) -> bool {
    let ui = crate::root().join("crates/ender-launcher");
    let mut files = vec![];
    slint_files(&ui.join("ui"), &mut files);
    let mut used: Vec<String> = files.iter().flat_map(|f| extract(&std::fs::read_to_string(f).expect("slint"))).collect();
    used.sort();
    used.dedup();
    let po = ui.join("lang/en/LC_MESSAGES/ender-launcher.po");
    let old = parse(&std::fs::read_to_string(&po).unwrap_or_default());
    let holes = |s: &str| s.matches("{}").count();
    let bad: Vec<&String> = used.iter().filter(|u| old.get(*u).is_none_or(|t| t.is_empty() || holes(t) != holes(u))).collect();
    for b in &bad {
        println!("falta: {b:?}");
    }
    if !check {
        let mut s = String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\"Language: en\\n\"\n");
        for u in &used {
            s.push_str(&format!("\nmsgid {}\nmsgstr {}\n", quote(u), quote(old.get(u).map_or("", |t| t))));
        }
        std::fs::create_dir_all(po.parent().expect("lang")).expect("lang");
        std::fs::write(&po, s).expect("po");
    }
    println!("{} textos, {} sin traducir", used.len(), bad.len());
    bad.is_empty()
}
#[cfg(test)]
mod tests {
    #[test]
    fn english_is_complete() {
        assert!(super::run(true), "ejecuta `cargo xtask i18n` y completa el .po");
    }
}
