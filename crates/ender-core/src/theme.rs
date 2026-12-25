//! Temas: los cuatro incluidos y los del usuario, en TOML. Solo datos.
use crate::{Ctx, Error, Result, fsx, t};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const TOKENS: [&str; 11] = ["bg", "panel", "raised", "text", "dim", "accent", "action", "on-action", "danger", "warn", "ok"];
pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub base: String,
    pub colors: [Rgb; 11],
    pub image: Option<PathBuf>,
    pub dim: f32,
}
const BUILTIN: [(&str, &str, &str, [u32; 11]); 4] = [
    ("end", "End", "End", [0x15121d, 0x231e2e, 0x342d43, 0xf1eee0, 0xaaa2b8, 0xe6e3a4, 0x1b7360, 0xf1eee0, 0xe8837a, 0xe8b45a, 0x6fcf9f]),
    (
        "surface",
        "Superficie",
        "Overworld",
        [0xd9d3c0, 0xc8c0a9, 0xe8e3d3, 0x2a2419, 0x4f4738, 0x6b4423, 0x3f6b2a, 0xffffff, 0x8a271d, 0x694000, 0x28541e],
    ),
    (
        "nether",
        "Nether",
        "Nether",
        [0x1c1011, 0x2b1819, 0x432627, 0xf4e6d8, 0xbfa197, 0xf0b050, 0xa63a22, 0xffffff, 0xf08a7c, 0xf0b050, 0x7cc79a],
    ),
    (
        "stone",
        "Piedra",
        "Stone",
        [0x2b2b2b, 0x3a3a3a, 0x4c4c4c, 0xf5f5f5, 0xbdbdbd, 0xffe07a, 0x3c7a34, 0xffffff, 0xffada5, 0xffcf66, 0x8fd98a],
    ),
];
fn rgb(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.trim().strip_prefix('#').unwrap_or(s.trim());
    (h.len() == 6 && h.is_ascii()).then(|| u32::from_str_radix(h, 16).ok().map(rgb)).flatten()
}
pub fn to_hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
pub fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) * (1.0 - k) + f32::from(b[i]) * k).round() as u8)
}
fn lum(c: Rgb) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Colores de los bordes: (claro, oscuro, línea, acción clara, acción oscura).
pub struct Edges {
    pub hi: Rgb,
    pub lo: Rgb,
    pub line: Rgb,
    pub action_hi: Rgb,
    pub action_lo: Rgb,
}

impl Theme {
    pub fn builtin(id: &str) -> Option<Theme> {
        let b = BUILTIN.iter().find(|b| b.0 == id)?;
        Some(Theme {
            id: id.into(),
            name: if crate::lang::english() { b.2 } else { b.1 }.into(),
            base: id.into(),
            colors: b.3.map(rgb),
            image: None,
            dim: 0.0,
        })
    }
    pub fn is_builtin(&self) -> bool {
        BUILTIN.iter().any(|b| b.0 == self.id)
    }
    pub fn get(&self, token: &str) -> Rgb {
        TOKENS.iter().position(|t| *t == token).map_or([255, 0, 255], |i| self.colors[i])
    }
    pub fn set(&mut self, token: &str, c: Rgb) {
        if let Some(i) = TOKENS.iter().position(|t| *t == token) {
            self.colors[i] = c;
        }
    }
    pub fn edges(&self) -> Edges {
        let end = BUILTIN[0].3.map(rgb);
        let (raised, action) = (self.get("raised"), self.get("action"));
        let l = |c| mix(c, [255; 3], 0.25);
        let d = |c| mix(c, [0; 3], 0.45);
        let same = self.colors[1] == end[1] && raised == end[2];
        Edges {
            hi: if same { rgb(0x51476a) } else { l(raised) },
            lo: if same { rgb(0x120f19) } else { d(self.get("panel")) },
            line: if same { rgb(0x08070b) } else { mix(self.get("bg"), [0; 3], if lum(self.get("bg")) > 0.4 { 0.72 } else { 0.62 }) },
            action_hi: if action == end[6] { rgb(0x39b897) } else { l(action) },
            action_lo: if action == end[6] { rgb(0x125244) } else { d(action) },
        }
    }
    /// Parejas de texto y fondo que no llegan a 4,5:1.
    pub fn low_contrast(&self) -> Vec<(String, f32)> {
        let mut out = vec![];
        for fg in ["text", "dim", "accent", "danger", "warn", "ok"] {
            for bg in ["bg", "panel", "raised"] {
                let c = contrast(self.get(fg), self.get(bg));
                if c < 4.5 {
                    out.push((format!("{fg} / {bg}"), c));
                }
            }
        }
        let c = contrast(self.get("on-action"), self.get("action"));
        if c < 4.5 {
            out.push(("on-action / action".into(), c));
        }
        out
    }
    pub fn parse(id: &str, text: &str, dir: Option<&std::path::Path>) -> Result<Theme> {
        let bad = |e: String| Error::parse(t!("el tema {}", "theme {}", id), e);
        let v: toml::Table = text.parse().map_err(|e: toml::de::Error| bad(e.to_string()))?;
        let st = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
        let base = st("base").filter(|b| BUILTIN.iter().any(|x| x.0 == b)).unwrap_or_else(|| "end".into());
        let mut th = Theme::builtin(&base).ok_or_else(|| bad(base.clone()))?;
        th.id = id.into();
        th.name = st("name").unwrap_or_else(|| id.into()).chars().take(40).collect();
        th.base = base;
        for (k, c) in v.get("colors").and_then(|c| c.as_table()).into_iter().flatten() {
            let c = c.as_str().and_then(parse_hex).ok_or_else(|| bad(format!("{k} = {c}")))?;
            th.set(k, c);
        }
        if let Some(s) = v.get("scene").and_then(|s| s.as_table()) {
            th.dim = s.get("dim").and_then(|d| d.as_float().or(d.as_integer().map(|i| i as f64))).unwrap_or(0.0).clamp(0.0, 0.9) as f32;
            if let (Some(i), Some(d)) = (s.get("image").and_then(|i| i.as_str()), dir) {
                th.image = Some(fsx::safe_join(d, i)?).filter(|p| p.exists());
            }
        }
        Ok(th)
    }
    pub fn to_toml(&self) -> String {
        let base = Theme::builtin(&self.base).map(|b| b.colors).unwrap_or([[0; 3]; 11]);
        let mut t = toml::Table::new();
        t.insert("schema".into(), 1.into());
        t.insert("name".into(), self.name.clone().into());
        t.insert("base".into(), self.base.clone().into());
        let c: toml::Table = TOKENS
            .iter()
            .enumerate()
            .filter(|(i, _)| self.colors[*i] != base[*i])
            .map(|(i, k)| (k.to_string(), to_hex(self.colors[i]).into()))
            .collect();
        t.insert("colors".into(), c.into());
        if let Some(f) = self.image.as_ref().and_then(|p| p.file_name()) {
            let mut s = toml::Table::new();
            s.insert("image".into(), f.to_string_lossy().into_owned().into());
            s.insert("dim".into(), f64::from(self.dim).into());
            t.insert("scene".into(), s.into());
        }
        toml::to_string_pretty(&t).unwrap_or_default()
    }
    pub fn save(&self, ctx: &Ctx) -> Result<()> {
        fsx::write_atomic(&ctx.paths.themes().join(format!("{}.toml", fsx::safe_name(&self.id))), self.to_toml().as_bytes())
    }
}
pub fn load(ctx: &Ctx, id: &str) -> Theme {
    let user = || {
        let p = ctx.paths.themes().join(format!("{}.toml", fsx::safe_name(id)));
        Theme::parse(id, &fsx::read_text(&p).ok()?, p.parent()).inspect_err(|e| tracing::warn!("{e}")).ok()
    };
    Theme::builtin(id).or_else(user).or_else(|| Theme::builtin("end")).unwrap_or(Theme {
        id: "end".into(),
        name: "End".into(),
        base: "end".into(),
        colors: BUILTIN[0].3.map(rgb),
        image: None,
        dim: 0.0,
    })
}
pub fn list(ctx: &Ctx) -> Vec<Theme> {
    let mut v: Vec<Theme> = BUILTIN.iter().filter_map(|b| Theme::builtin(b.0)).collect();
    let mut own: BTreeMap<String, Theme> = BTreeMap::new();
    for e in std::fs::read_dir(ctx.paths.themes()).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "toml") {
            let id = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if let Ok(t) = fsx::read_text(&p).and_then(|s| Theme::parse(&id, &s, p.parent())) {
                own.insert(id, t);
            }
        }
    }
    v.extend(own.into_values());
    v
}
pub fn free_id(ctx: &Ctx, name: &str) -> String {
    let b = fsx::slug(name);
    (1..)
        .map(|n| if n == 1 { b.clone() } else { format!("{b}-{n}") })
        .find(|i| Theme::builtin(i).is_none() && !ctx.paths.themes().join(format!("{i}.toml")).exists())
        .unwrap_or(b)
}
pub fn import(ctx: &Ctx, from: &std::path::Path) -> Result<String> {
    let text = fsx::read_text(from)?;
    let mut th = Theme::parse("nuevo", &text, None)?;
    th.id = free_id(ctx, &th.name);
    th.save(ctx)?;
    Ok(th.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtins_are_readable() {
        for b in BUILTIN {
            let t = Theme::builtin(b.0).unwrap();
            assert!(t.low_contrast().is_empty(), "{}: {:?}", b.0, t.low_contrast());
        }
    }
    #[test]
    fn roundtrip_and_validation() {
        let t = Theme::parse("x", "name='Mi tema'\nbase='nether'\n[colors]\naccent='#112233'\n", None).unwrap();
        assert_eq!((t.get("accent"), t.get("bg")), ([0x11, 0x22, 0x33], [0x1c, 0x10, 0x11]));
        assert_eq!(Theme::parse("x", &t.to_toml(), None).unwrap(), t);
        assert!(Theme::parse("x", "[colors]\nbg='rojo'", None).is_err());
        assert!(Theme::parse("x", "[scene]\nimage='../../etc/passwd'", Some(std::path::Path::new("/tmp"))).is_err());
    }
}
