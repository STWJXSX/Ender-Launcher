//! Versiones y rangos. Dos analizadores propios: el de Fabric y el de Maven (Forge y NeoForge).
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Yes,
    No,
    /// La versión no se puede analizar: no es un error.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Req {
    Any,
    /// Lista = O; dentro de cada texto, espacios = Y.
    Fabric(Vec<String>),
    Quilt(Vec<String>),
    Maven(String),
}

/// Versión al estilo de Fabric: números, `-preliminar` y `+compilación` (que se ignora).
#[derive(Clone, Debug, PartialEq)]
pub struct Sem {
    n: Vec<u64>,
    pre: Option<String>,
}
impl Sem {
    pub fn parse(s: &str) -> Option<Sem> {
        let s = s.trim().split('+').next()?;
        let s = s.strip_prefix('v').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(s);
        let (core, pre) = s.split_once('-').map_or((s, None), |(a, b)| (a, Some(b.to_string())));
        let n = core.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u64>>>()?;
        Some(Sem { n, pre })
    }
    fn at(&self, i: usize) -> u64 {
        self.n.get(i).copied().unwrap_or(0)
    }
    pub fn order(&self, o: &Sem) -> Ordering {
        for i in 0..self.n.len().max(o.n.len()) {
            match self.at(i).cmp(&o.at(i)) {
                Ordering::Equal => {}
                x => return x,
            }
        }
        match (&self.pre, &o.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => pre_cmp(a, b),
        }
    }
}
fn pre_cmp(a: &str, b: &str) -> Ordering {
    // El guion final ("1.21-") es la preliminar más baja posible.
    let parts = |s: &str| if s.is_empty() { vec![] } else { s.split('.').map(String::from).collect::<Vec<_>>() };
    let (a, b) = (parts(a), parts(b));
    for (x, y) in a.iter().zip(&b) {
        let o = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            _ => x.cmp(y),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

fn fabric_pred(p: &str, v: &str, sem: Option<&Sem>, bare_caret: bool) -> Check {
    if p == "*" || p.is_empty() {
        return Check::Yes;
    }
    let (op, rest) = [">=", "<=", ">", "<", "=", "~", "^"]
        .iter()
        .find_map(|o| p.strip_prefix(o).map(|r| (*o, r.trim())))
        .unwrap_or((if bare_caret { "^" } else { "=" }, p));
    if op == "=" && rest == v {
        return Check::Yes;
    }
    let Some(sem) = sem else { return Check::Unknown };
    let yes = |b| if b { Check::Yes } else { Check::No };
    // Comodines: 0.8.x, 1.21.*
    let core = rest.split(['-', '+']).next().unwrap_or(rest);
    let parts: Vec<_> = core.split('.').collect();
    if let Some(n) = parts.iter().position(|c| matches!(*c, "x" | "X" | "*")) {
        let Some(fix) = parts[..n].iter().map(|c| c.parse::<u64>().ok()).collect::<Option<Vec<_>>>() else { return Check::Unknown };
        return yes(fix.iter().enumerate().all(|(i, x)| sem.at(i) == *x));
    }
    let Some(r) = Sem::parse(rest) else { return Check::Unknown };
    let o = sem.order(&r);
    let below = |n: Vec<u64>| sem.order(&Sem { n, pre: Some(String::new()) }) == Ordering::Less;
    yes(match op {
        ">=" => o != Ordering::Less,
        "<=" => o != Ordering::Greater,
        ">" => o == Ordering::Greater,
        "<" => o == Ordering::Less,
        "~" => o != Ordering::Less && below(vec![r.at(0), r.at(1) + 1]),
        "^" => o != Ordering::Less && below(vec![r.at(0) + 1]),
        _ => o == Ordering::Equal,
    })
}
fn fabric(list: &[String], v: &str, quilt: bool) -> Check {
    let sem = Sem::parse(v);
    let mut best = Check::No;
    for alt in list {
        // "> 1.0" con espacio tras el operador cuenta como un solo término.
        let mut terms: Vec<String> = vec![];
        for w in alt.split_whitespace() {
            match terms.last_mut() {
                Some(l) if l.chars().all(|c| "<>=~^".contains(c)) => l.push_str(w),
                _ => terms.push(w.into()),
            }
        }
        let mut acc = Check::Yes;
        for t in &terms {
            match fabric_pred(t, v, sem.as_ref(), quilt) {
                Check::No => {
                    acc = Check::No;
                    break;
                }
                Check::Unknown => acc = Check::Unknown,
                Check::Yes => {}
            }
        }
        match acc {
            Check::Yes => return Check::Yes,
            Check::Unknown => best = Check::Unknown,
            Check::No => {}
        }
    }
    if list.is_empty() { Check::Yes } else { best }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(u64),
    Str(String),
}
fn maven_tokens(v: &str) -> Vec<Tok> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut flush = |c: &mut String| {
        if !c.is_empty() {
            out.push(c.parse().map(Tok::Num).unwrap_or_else(|_| Tok::Str(c.to_lowercase())));
            c.clear();
        }
    };
    for c in v.chars() {
        if matches!(c, '.' | '-' | '_') {
            flush(&mut cur);
        } else {
            if cur.chars().last().is_some_and(|l| l.is_ascii_digit() != c.is_ascii_digit()) {
                flush(&mut cur);
            }
            cur.push(c);
        }
    }
    flush(&mut cur);
    while matches!(out.last(), Some(Tok::Num(0))) {
        out.pop();
    }
    out
}
fn qual(s: &str) -> (u8, &str) {
    match s {
        "alpha" | "a" => (0, ""),
        "beta" | "b" => (1, ""),
        "milestone" | "m" => (2, ""),
        "rc" | "cr" | "pre" => (3, ""),
        "snapshot" => (4, ""),
        "" | "ga" | "final" | "release" => (5, ""),
        "sp" => (6, ""),
        o => (7, o),
    }
}
pub fn maven_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (maven_tokens(a), maven_tokens(b));
    for i in 0..a.len().max(b.len()) {
        let o = match (a.get(i), b.get(i)) {
            (Some(Tok::Num(x)), Some(Tok::Num(y))) => x.cmp(y),
            (Some(Tok::Str(x)), Some(Tok::Str(y))) => qual(x).cmp(&qual(y)),
            (Some(Tok::Num(_)), Some(Tok::Str(_))) => Ordering::Greater,
            (Some(Tok::Str(_)), Some(Tok::Num(_))) => Ordering::Less,
            (Some(Tok::Num(x)), None) => x.cmp(&0),
            (None, Some(Tok::Num(y))) => 0.cmp(y),
            (Some(Tok::Str(x)), None) => qual(x).cmp(&qual("")),
            (None, Some(Tok::Str(y))) => qual("").cmp(&qual(y)),
            (None, None) => Ordering::Equal,
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}
fn maven(range: &str, v: &str) -> Check {
    let r = range.trim();
    if r.is_empty() || r == "*" || !r.starts_with(['[', '(']) {
        return Check::Yes; // un valor suelto es "preferida", no exacta
    }
    if !v.starts_with(|c: char| c.is_ascii_digit()) {
        return Check::Unknown;
    }
    let mut rest = r;
    while let Some(open) = rest.chars().next() {
        if open == ',' || open.is_whitespace() {
            rest = &rest[1..];
            continue;
        }
        let Some(end) = rest.find([']', ')']).filter(|_| "[(".contains(open)) else { return Check::Unknown };
        let (body, close) = (&rest[1..end], &rest[end..=end]);
        let hit = match body.split_once(',') {
            None => maven_cmp(v, body.trim()) == Ordering::Equal,
            Some((lo, hi)) => {
                let (lo, hi) = (lo.trim(), hi.trim());
                let a = lo.is_empty() || matches!((maven_cmp(v, lo), open), (Ordering::Greater, _) | (Ordering::Equal, '['));
                let b = hi.is_empty() || matches!((maven_cmp(v, hi), close), (Ordering::Less, _) | (Ordering::Equal, "]"));
                a && b
            }
        };
        if hit {
            return Check::Yes;
        }
        rest = &rest[end + 1..];
    }
    Check::No
}

impl Req {
    pub fn check(&self, v: &str) -> Check {
        match self {
            Req::Any => Check::Yes,
            _ if v.is_empty() || v.contains("${") => Check::Unknown,
            Req::Fabric(l) => fabric(l, v, false),
            Req::Quilt(l) => fabric(l, v, true),
            Req::Maven(r) => maven(r, v),
        }
    }
    pub fn text(&self) -> String {
        match self {
            Req::Any => "*".into(),
            Req::Fabric(l) | Req::Quilt(l) => l.join(" | "),
            Req::Maven(r) => r.clone(),
        }
    }
}
/// Orden para elegir "la más nueva" sin saber el formato.
pub fn newest(a: &str, b: &str) -> Ordering {
    match (Sem::parse(a), Sem::parse(b)) {
        (Some(x), Some(y)) => x.order(&y),
        _ => maven_cmp(a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Check::*;
    fn f(r: &[&str], v: &str) -> Check {
        Req::Fabric(r.iter().map(|s| s.to_string()).collect()).check(v)
    }
    #[test]
    fn fabric_ranges() {
        for (r, v, want) in [
            (&[">=1.21- <1.21.2-"][..], "1.21.1", Yes),
            (&[">=1.21- <1.21.2-"], "1.21-rc.1", Yes),
            (&[">=1.21- <1.21.2-"], "1.21.2-pre.1", No),
            (&[">=1.21- <1.21.2-"], "1.21.2", No),
            (&["1.21", "1.21.1"], "1.21.1", Yes),
            (&["1.21", "1.21.1"], "1.21.4", No),
            (&["0.8.x"], "0.8.15+mc1.21.1", Yes),
            (&["0.8.x"], "0.9.0", No),
            (&["<=1.21-4.5"], "1.21-4.5", Yes),
            (&["<=1.21-4.5"], "1.21-4.6", No),
            (&["<=1.21-4.5"], "1.21", No),
            (&["<3.0.22-1.21"], "3.0.21-1.21", Yes),
            (&["<3.0.22-1.21"], "3.0.22", No),
            (&[">=0.115.0"], "0.116.19+1.21.1", Yes),
            (&["~1.2.3"], "1.2.9", Yes),
            (&["~1.2.3"], "1.3.0", No),
            (&["^1.2"], "1.9", Yes),
            (&["^1.2"], "2.0.0-beta", No),
            (&["*"], "loquesea", Yes),
            (&[">= 1.0 < 2.0"], "1.5", Yes),
            (&["1.21.*"], "1.21", Yes),
            (&[">=1.0"], "abc", Unknown),
            (&["abc"], "abc", Yes),
            (&["=1.21"], "1.21.0", Yes),
        ] {
            assert_eq!(f(r, v), want, "{r:?} {v}");
        }
    }
    #[test]
    fn maven_ranges() {
        for (r, v, want) in [
            ("[4,)", "4", Yes),
            ("[4,)", "3.9", No),
            ("[1.20,1.21)", "1.20.1", Yes),
            ("[1.20,1.21)", "1.21", No),
            ("(,2.0]", "2.0", Yes),
            ("(,2.0]", "2.0.1", No),
            ("(,2.0)", "2.0-beta", Yes),
            ("[1.0]", "1.0.0", Yes),
            ("[1.0]", "1.1", No),
            ("1.5", "1.0", Yes),
            ("[1.0,1.1),[1.3,)", "1.2", No),
            ("[1.0,1.1),[1.3,)", "1.4", Yes),
            ("[21.1.0,)", "21.1.268", Yes),
            ("[1.0", "1.0", Unknown),
            ("[1.0,)", "${file.jarVersion}", Unknown),
        ] {
            assert_eq!(Req::Maven(r.into()).check(v), want, "{r} {v}");
        }
    }
    #[test]
    fn ordering() {
        for (a, b) in
            [("1.0-alpha", "1.0-beta"), ("1.0-rc1", "1.0"), ("1.9", "1.10"), ("21.1.9", "21.1.268"), ("26.4.1.4-beta", "26.4.1.5-beta")]
        {
            assert_eq!(maven_cmp(a, b), Ordering::Less, "{a} {b}");
        }
        assert_eq!(maven_cmp("1.0", "1"), Ordering::Equal);
        assert_eq!(newest("mc1-2", "mc1-3"), Ordering::Less);
    }
}
