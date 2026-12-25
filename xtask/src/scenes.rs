//! Escenas: 640×216 con lo importante en el centro inferior (310×128).
//! Colores planos, tres tonos por material. Se dibujan siempre a escala entera.
use crate::{Img, Rng, hex, put, rect};

const W: i32 = 640;
const H: i32 = 216;
/// Esquina de la zona segura: ahí cae la composición de la referencia.
const OX: i32 = 165;
const OY: i32 = 84;

type Out = (&'static str, Img, Img);

fn sky(c: &str) -> (Img, Img) {
    (Img::from_pixel(W as u32, H as u32, hex(c)), Img::new(W as u32, H as u32))
}
fn stars(im: &mut Img, sp: &mut Img, r: &mut Rng, n: i32, maxy: i32, c: [&str; 3], twinkle: &str) {
    for i in 0..n {
        let (x, y) = (r.below(W), r.below(maxy));
        put(im, x, y, hex(r.pick(&c)));
        if i % 7 == 0 {
            put(sp, x, y, hex(twinkle));
        }
    }
}
/// Isla flotante con borde irregular.
fn island(im: &mut Img, r: &mut Rng, cx: i32, cy: i32, w: i32, h: i32, c: [&str; 3]) {
    for x in -w / 2..w / 2 {
        let t = 1.0 - (x.abs() as f32 / (w as f32 / 2.0)).powf(1.6);
        let depth = (h as f32 * t) as i32 + r.pick(&[0, 0, 1, 2]);
        let y0 = cy - (2.0 * t) as i32;
        for y in 0..depth {
            let mut k = if y < 2 {
                0
            } else if (y as f32) < depth as f32 * 0.55 {
                1
            } else {
                2
            };
            if r.chance(0.06) {
                k = if k == 1 { 2 } else { 1 };
            }
            put(im, cx + x, y0 + y, hex(c[k]));
        }
    }
}
/// Perfil de terreno por ondas enteras.
fn hill(x: i32, base: i32, amp: f32, f: f32, ph: f32) -> i32 {
    let x = x as f32;
    base - (amp * ((x * f + ph).sin() + 0.5 * (x * f * 2.3 + ph * 1.7).sin())) as i32
}
fn ridge(im: &mut Img, base: i32, amp: f32, f: f32, ph: f32, step: i32, [c, top]: [&str; 2]) {
    for x in 0..W {
        let y = hill(x / step * step, base, amp, f, ph);
        rect(im, x, y, x, H - 1, hex(c));
        rect(im, x, y, x, y + 1, hex(top));
    }
}
/// Suelo con capa superior y piedra moteada.
fn ground(im: &mut Img, r: &mut Rng, y0: impl Fn(i32) -> i32, top: [&str; 2], body: [&str; 3], split: i32) {
    for x in 0..W {
        let y = y0(x);
        let g = 3 + r.below(3);
        for yy in y..H {
            let d = yy - y;
            let c = if d == 0 {
                top[0]
            } else if d < g {
                top[1]
            } else if d < split + r.below(3) {
                if r.chance(0.1) { body[2] } else { body[0] }
            } else if r.chance(0.12) {
                body[0]
            } else {
                body[1]
            };
            put(im, x, yy, hex(c));
        }
    }
}

fn end() -> Out {
    let (mut im, mut sp) = sky("15121d");
    let mut r = Rng::new(7);
    stars(&mut im, &mut sp, &mut r, 330, 176, ["2b2538", "3a3249", "5a4f6e"], "aaa2b8");
    let far = ["4a4650", "3a3642", "2a2733"];
    for (x, y, w, h) in [
        (60, 66, 70, 12),
        (262, 58, 60, 10),
        (-70, 40, 90, 14),
        (390, 74, 100, 15),
        (-130, 84, 54, 9),
        (440, 30, 50, 8),
        (120, -40, 60, 9),
        (250, -20, 40, 7),
    ] {
        island(&mut im, &mut r, OX + x, OY + y, w, h, far);
    }
    for (x, h, w) in [(150, 62, 9), (182, 80, 11), (222, 54, 9), (118, 44, 8)] {
        let (x, b) = (OX + x, OY + 96);
        rect(&mut im, x, b - h, x + w, b + 4, hex("0b0910"));
        rect(&mut im, x, b - h, x + 2, b + 4, hex("221c30"));
        rect(&mut im, x, b - h, x + w, b + 1 - h, hex("2f2741"));
        let c = x + w / 2;
        rect(&mut im, c - 2, b - h - 7, c + 2, b - h - 3, hex("d6f5ea"));
        rect(&mut im, c - 1, b - h - 6, c + 1, b - h - 4, hex("39b897"));
        rect(&mut sp, c - 1, b - h - 6, c + 1, b - h - 4, hex("7fe3c6"));
    }
    island(&mut im, &mut r, OX + 178, OY + 96, 250, 44, ["e6e3a4", "c9c586", "8f8b5c"]);
    for (x, y) in [(92, 97), (262, 96), (207, 95)] {
        let (x, y) = (OX + x, OY + y);
        let s = hex("7a5580");
        for (a, b, c, d) in [(0, -16, 2, 0), (-5, -12, 0, -10), (-6, -17, -3, -11), (2, -9, 7, -7), (6, -14, 8, -8)] {
            rect(&mut im, x + a, y + b, x + c, y + d, s);
        }
        for (a, b) in [(-7, -20), (-1, -19), (5, -17)] {
            rect(&mut im, x + a, y + b, x + a + 4, y + b + 3, hex("d9b8dc"));
            rect(&mut im, x + a + 1, y + b + 1, x + a + 2, y + b + 2, hex("8e6594"));
        }
    }
    ("end", im, sp)
}

fn cloud(im: &mut Img, x: i32, y: i32, w: i32, c: [&str; 2]) {
    rect(im, x, y + 3, x + w, y + 6, hex(c[1]));
    rect(im, x + w / 6, y, x + w * 3 / 4, y + 3, hex(c[0]));
    rect(im, x, y + 3, x + w, y + 4, hex(c[0]));
}
fn tree(im: &mut Img, x: i32, y: i32, t: [&str; 2], l: [&str; 3]) {
    rect(im, x, y - 14, x + 3, y, hex(t[0]));
    rect(im, x + 3, y - 14, x + 3, y, hex(t[1]));
    for (a, b, w, h) in [(-7, -22, 17, 9), (-4, -28, 11, 6)] {
        rect(im, x + a, y + b, x + a + w, y + b + h, hex(l[1]));
        rect(im, x + a, y + b, x + a + w, y + b + 1, hex(l[0]));
        rect(im, x + a, y + b + h - 1, x + a + w, y + b + h, hex(l[2]));
    }
    for (a, b) in [(-3, -18), (4, -19), (1, -24), (8, -16), (-5, -15)] {
        rect(im, x + a, y + b, x + a + 1, y + b, hex(l[2]));
    }
}
fn overworld(night: bool) -> Out {
    let (mut im, mut sp) = sky(if night { "141a33" } else { "8fc3ea" });
    let mut r = Rng::new(if night { 31 } else { 19 });
    let (o, y) = (OX, OY);
    if night {
        stars(&mut im, &mut sp, &mut r, 260, 150, ["39436b", "5d6896", "9aa4cc"], "f1eee0");
        rect(&mut im, o + 236, y + 6, o + 251, y + 21, hex("e8ead6"));
        for (a, b, w) in [(3, 3, 3), (9, 6, 2), (5, 10, 4), (11, 11, 2)] {
            rect(&mut im, o + 236 + a, y + 6 + b, o + 236 + a + w, y + 6 + b + 1, hex("bfc3ae"));
        }
    } else {
        rect(&mut im, o + 236, y + 4, o + 253, y + 21, hex("fff6c9"));
        rect(&mut im, o + 238, y + 6, o + 251, y + 19, hex("ffe07a"));
    }
    let cl = if night { ["2a3358", "222a4a"] } else { ["ffffff", "d9ebf7"] };
    for (x, yy, w) in [(20, 14, 46), (150, 28, 34), (-90, 24, 60), (340, 10, 54), (420, 36, 40), (90, -30, 50), (260, -50, 44)] {
        cloud(&mut im, o + x, y + yy, w, cl);
    }
    let (a, b, c) = if night {
        (["1d2747", "24305a"], ["1a2f3a", "21404a"], ["2f5a35", "24462b"])
    } else {
        (["7fa9c9", "93bbd8"], ["5f9a6a", "74b07c"], ["86c254", "5f9a3c"])
    };
    ridge(&mut im, y + 74, 14.0, 0.021, 0.6, 4, [a[0], a[1]]);
    ridge(&mut im, y + 88, 9.0, 0.032, 2.4, 3, [b[0], b[1]]);
    let line = |x: i32| hill(x / 6 * 6, y + 100, 5.0, 0.026, 4.2);
    let body = if night { ["3f3226", "33343f", "4b3d2e"] } else { ["84603c", "7f7f88", "9c7148"] };
    ground(&mut im, &mut r, line, c, body, 13);
    let (tk, lf) =
        if night { (["3b2c1a", "2b1f12"], ["2f5a35", "24462b", "183020"]) } else { (["7d5f3a", "553d22"], ["76b048", "467a2c", "35611f"]) };
    for x in [-120, -84, -20, 34, 62, 244, 286, 330, 392, 430] {
        tree(&mut im, o + x, line(o + x), tk, lf);
    }
    // Casa de tablones con luz dentro.
    let (hx, hy) = (o + 158, line(o + 176));
    let (wa, wb, rf) = if night { ("6b5231", "523d24", ["4a2b22", "38201a"]) } else { ("b0854d", "8a6236", ["a9543f", "8a4030"]) };
    rect(&mut im, hx, hy - 20, hx + 36, hy + 3, hex(wa));
    for yy in (hy - 20..hy).step_by(4) {
        rect(&mut im, hx, yy + 3, hx + 36, yy + 3, hex(wb));
    }
    for s in 0..6 {
        rect(&mut im, hx - 4 + s * 4, hy - 24 - s * 3, hx + 40 - s * 4, hy - 21 - s * 3, hex(rf[0]));
        rect(&mut im, hx - 4 + s * 4, hy - 21 - s * 3, hx + 40 - s * 4, hy - 21 - s * 3, hex(rf[1]));
    }
    rect(&mut im, hx + 15, hy - 12, hx + 21, hy + 1, hex(if night { "2b1f12" } else { "553d22" }));
    let win = if night { "ffcf66" } else { "d9ebf7" };
    for x in [5, 26] {
        rect(&mut im, hx + x, hy - 14, hx + x + 5, hy - 9, hex(win));
        rect(&mut im, hx + x + 2, hy - 14, hx + x + 3, hy - 9, hex(wb));
        if night {
            rect(&mut sp, hx + x, hy - 14, hx + x + 1, hy - 9, hex("ffe07a"));
        }
    }
    for _ in 0..90 {
        let x = r.below(W);
        let yy = line(x) - 1;
        put(&mut im, x, yy, hex(c[0]));
        if r.chance(0.18) {
            put(&mut im, x, yy - 1, hex(if night { "7a6a94" } else { r.pick(&["e05a48", "ffe07a", "f1eee0"]) }));
        }
    }
    (if night { "night" } else { "day" }, im, sp)
}

fn nether() -> Out {
    let (mut im, mut sp) = sky("260d0f");
    let mut r = Rng::new(43);
    let (o, y) = (OX, OY);
    ridge(&mut im, y + 54, 20.0, 0.017, 1.2, 5, ["35131a", "431a20"]);
    // Techo con estalactitas y piedra brillante.
    for x in 0..W {
        let d = hill(x / 5 * 5, 40 + OY / 2, 12.0, 0.05, 0.3) - 24;
        for yy in 0..d {
            put(
                &mut im,
                x,
                yy,
                hex(if yy >= d - 2 {
                    "4d1a1b"
                } else if r.chance(0.1) {
                    "7f3232"
                } else {
                    "672626"
                }),
            );
        }
    }
    for (x, yy) in [(20, 8), (120, -2), (262, 6), (-70, 4), (400, 2)] {
        for (a, b, c) in [(0, 0, "f0b050"), (4, 2, "ffe07a"), (1, 4, "ffcf66"), (6, 5, "f0b050"), (3, 7, "ffe07a")] {
            rect(&mut im, o + x + a, y + yy + b, o + x + a + 3, y + yy + b + 2, hex(c));
        }
        rect(&mut sp, o + x + 4, y + yy + 2, o + x + 6, y + yy + 3, hex("fff6c9"));
    }
    // Fortaleza al fondo.
    for x in (-160..470).step_by(44) {
        rect(&mut im, o + x, y + 58, o + x + 9, y + 116, hex("2a0f14"));
        rect(&mut im, o + x, y + 58, o + x + 2, y + 116, hex("3d161c"));
    }
    rect(&mut im, 0, y + 50, W, y + 58, hex("2a0f14"));
    rect(&mut im, 0, y + 50, W, y + 51, hex("3d161c"));
    for x in (0..W).step_by(8) {
        rect(&mut im, x, y + 46, x + 3, y + 50, hex("2a0f14"));
    }
    // Mar de lava.
    for yy in y + 96..H {
        for x in 0..W {
            let w = (x / 3 + yy * 7) % 23;
            put(
                &mut im,
                x,
                yy,
                hex(if yy < y + 98 {
                    "ffd257"
                } else if w < 5 {
                    "f0a030"
                } else if w == 11 {
                    "b5430f"
                } else {
                    "d8601a"
                }),
            );
        }
    }
    for _ in 0..26 {
        let (x, yy) = (r.below(W), y + 99 + r.below(30));
        rect(&mut im, x, yy, x + 6, yy, hex("ffd257"));
        rect(&mut sp, x + 1, yy, x + 4, yy, hex("fff0a0"));
    }
    for _ in 0..34 {
        put(&mut sp, r.below(W), y + 40 + r.below(54), hex("f08a24"));
    }
    let rock = ["a34a48", "7f3232", "5a2021"];
    island(&mut im, &mut r, o + 178, y + 94, 190, 34, rock);
    island(&mut im, &mut r, o - 60, y + 90, 120, 34, rock);
    island(&mut im, &mut r, o + 400, y + 92, 140, 34, rock);
    // Hongos carmesí.
    for (x, h) in [(118, 26), (232, 34), (146, 16), (-70, 30), (-40, 18), (390, 28), (424, 18)] {
        let (x, b) = (o + x, y + 92);
        rect(&mut im, x, b - h, x + 3, b, hex("6b2a3c"));
        rect(&mut im, x, b - h, x, b, hex("8a3a50"));
        rect(&mut im, x - 7, b - h - 6, x + 10, b - h, hex("a6231f"));
        rect(&mut im, x - 7, b - h - 6, x + 10, b - h - 5, hex("d0403a"));
        rect(&mut im, x - 7, b - h, x + 10, b - h, hex("6e1514"));
        for a in [-4, 2, 7] {
            rect(&mut im, x + a, b - h - 3, x + a + 1, b - h - 2, hex("ffcf66"));
        }
    }
    // Portal roto.
    let (px, py) = (o + 178, y + 92);
    for (a, b, c, d) in [(0, -30, 3, 0), (18, -24, 21, 0), (0, -30, 13, -27), (4, -2, 17, 0)] {
        rect(&mut im, px + a, py + b, px + c, py + d, hex("0f0b19"));
        rect(&mut im, px + a, py + b, px + a, py + d, hex("3a2f54"));
    }
    for (a, b) in [(6, -20), (10, -12), (8, -6), (14, -16), (12, -23)] {
        rect(&mut im, px + a, py + b, px + a + 1, py + b + 1, hex("8e4fb8"));
        put(&mut sp, px + a, py + b, hex("d9b8dc"));
    }
    ("nether", im, sp)
}

fn cave() -> Out {
    let (mut im, mut sp) = sky("16181f");
    let mut r = Rng::new(57);
    let (o, y) = (OX, OY);
    let far = |x: i32| hill(x / 4 * 4, y + 80, 8.0, 0.04, 2.0);
    for x in 0..W {
        rect(&mut im, x, far(x), x, H - 1, hex("22252e"));
        rect(&mut im, x, 0, x, hill(x / 5 * 5, 78, 13.0, 0.037, 0.4), hex("22252e"));
    }
    let tone = ["5c5f6b", "464954", "343741"];
    let vein = |im: &mut Img, sp: &mut Img, x: i32, y: i32, c: [&str; 3]| {
        for (a, b) in [(0, 0), (4, 1), (2, 4), (7, 4)] {
            rect(im, x + a, y + b, x + a + 2, y + b + 1, hex(c[1]));
            put(im, x + a, y + b, hex(c[0]));
            put(im, x + a + 2, y + b + 1, hex(c[2]));
        }
        put(sp, x + 4, y + 1, hex("ffffff"));
    };
    // Techo cercano.
    for x in 0..W {
        let d = hill(x / 6 * 6, 56, 14.0, 0.031, 5.0);
        for yy in 0..d {
            put(
                &mut im,
                x,
                yy,
                hex(if yy > d - 3 {
                    tone[2]
                } else if r.chance(0.12) {
                    tone[0]
                } else {
                    tone[1]
                }),
            );
        }
    }
    for (x, l) in [(30, 24), (52, 14), (140, 18), (214, 30), (228, 16), (296, 22), (-80, 26), (370, 20), (430, 28)] {
        let top = hill((o + x) / 6 * 6, 56, 14.0, 0.031, 5.0) - 2;
        for n in 0..l {
            let w = (l - n) / 6;
            rect(&mut im, o + x - w, top + n, o + x + w, top + n, hex(tone[1]));
            put(&mut im, o + x - w, top + n, hex(tone[0]));
        }
    }
    let line = |x: i32| {
        let lake = (x - (o + 196)).abs();
        if lake < 46 { y + 104 } else { hill(x / 5 * 5, y + 96, 7.0, 0.03, 1.0).min(y + 102) }
    };
    ground(&mut im, &mut r, line, ["6e7280", "5c5f6b"], [tone[1], tone[2], tone[0]], 14);
    // Lago luminoso.
    rect(&mut im, o + 152, y + 104, o + 240, y + 116, hex("1f7d8a"));
    rect(&mut im, o + 152, y + 104, o + 240, y + 105, hex("5fd9cf"));
    for (a, b, w) in [(6, 108, 14), (40, 107, 20), (66, 111, 12), (22, 113, 16)] {
        rect(&mut im, o + 152 + a, y + b, o + 152 + a + w, y + b, hex("3fb3ae"));
        rect(&mut sp, o + 154 + a, y + b, o + 150 + a + w, y + b, hex("a6f3e6"));
    }
    for (x, yy, c) in [
        (20, 106, ["d2fbf5", "5fd9cf", "2f9c98"]),
        (96, 112, ["fff3a6", "f2c84b", "b98a22"]),
        (262, 110, ["ff9a8a", "d8301f", "8e1a10"]),
        (290, 118, ["d2fbf5", "5fd9cf", "2f9c98"]),
        (-60, 112, ["b6f7c4", "35c25b", "1b7f3a"]),
        (400, 112, ["fff3a6", "f2c84b", "b98a22"]),
        (70, -34, ["ff9a8a", "d8301f", "8e1a10"]),
        (250, -40, ["fff3a6", "f2c84b", "b98a22"]),
    ] {
        vein(&mut im, &mut sp, o + x, y + yy, c);
    }
    // Amatistas y antorchas.
    for (x, h) in [(116, 16), (122, 24), (129, 12), (258, 18), (265, 11), (-20, 20), (-13, 12), (356, 18), (363, 26)] {
        let b = line(o + x);
        for n in 0..h {
            let w = ((h - n) / 5).min(2);
            rect(&mut im, o + x - w, b - n, o + x + w, b - n, hex("8e6594"));
            put(&mut im, o + x - w, b - n, hex("d9b8dc"));
            put(&mut im, o + x + w, b - n, hex("5e3f66"));
        }
        put(&mut sp, o + x, b - h, hex("ffffff"));
    }
    for x in [60, 300, -110, 440] {
        let b = line(o + x);
        rect(&mut im, o + x, b - 9, o + x + 1, b, hex("b0854d"));
        rect(&mut im, o + x - 1, b - 13, o + x + 2, b - 10, hex("f08a24"));
        rect(&mut im, o + x, b - 12, o + x + 1, b - 11, hex("fff0a0"));
        rect(&mut sp, o + x, b - 15, o + x + 1, b - 12, hex("ffe07a"));
    }
    ("cave", im, sp)
}

fn ocean() -> Out {
    let (mut im, mut sp) = sky("123a63");
    let mut r = Rng::new(71);
    let (o, y) = (OX, OY);
    // Agua por bandas planas, cada vez más oscura.
    for (n, c) in ["2f7db0", "27699a", "1f5785", "184873"].iter().enumerate() {
        let a = n as i32 * 36;
        rect(&mut im, 0, a, W, a + 35, hex(c));
        for x in (0..W).step_by(6) {
            if r.chance(0.5) {
                rect(&mut im, x, a, x + 5, a + 1, hex(["5fa8cf", "2f7db0", "27699a", "1f5785"][n]));
            }
        }
    }
    ridge(&mut im, y + 78, 10.0, 0.024, 0.9, 5, ["143a5c", "1a4a70"]);
    // Templo de prismarina.
    let (tx, ty) = (o + 178, y + 100);
    for s in 0..4 {
        rect(&mut im, tx - 46 + s * 10, ty - 12 - s * 9, tx + 46 - s * 10, ty - s * 9 + 4, hex("2f7f7a"));
        rect(&mut im, tx - 46 + s * 10, ty - 12 - s * 9, tx + 46 - s * 10, ty - 11 - s * 9, hex("5fbfae"));
        rect(&mut im, tx + 40 - s * 10, ty - 11 - s * 9, tx + 46 - s * 10, ty - s * 9 + 4, hex("205c5e"));
    }
    rect(&mut im, tx - 6, ty - 10, tx + 6, ty + 4, hex("0e2b40"));
    for (a, b) in [(-30, -6), (28, -6), (-18, -16), (16, -16), (-1, -34)] {
        rect(&mut im, tx + a, ty + b, tx + a + 3, ty + b + 3, hex("d6f5ea"));
        rect(&mut sp, tx + a + 1, ty + b + 1, tx + a + 2, ty + b + 2, hex("ffe07a"));
    }
    let line = |x: i32| hill(x / 6 * 6, y + 106, 4.0, 0.03, 3.0);
    ground(&mut im, &mut r, line, ["e0d09a", "cdbb84"], ["a89a70", "857a5a", "b7a470"], 10);
    // Algas y corales.
    for x in (-150..460).step_by(13) {
        if (120..236).contains(&x) {
            continue;
        }
        let (x, h) = (o + x + r.below(8), 10 + r.below(34));
        let b = line(x);
        for n in 0..h {
            let s = [0, 1, 1, 0][(n / 3 % 4) as usize];
            rect(&mut im, x + s, b - n, x + s + 1, b - n, hex(if n % 3 == 0 { "5f9a3c" } else { "3b7a45" }));
            if n % 7 == 3 {
                rect(&mut im, x + s + 2, b - n, x + s + 3, b - n, hex("76b048"));
            }
        }
    }
    for (x, c) in [
        (44, ["f08a7c", "c2503f"]),
        (92, ["ffcf66", "c98f2c"]),
        (246, ["d9b8dc", "9a6aa0"]),
        (292, ["f08a7c", "c2503f"]),
        (-60, ["ffcf66", "c98f2c"]),
        (380, ["d9b8dc", "9a6aa0"]),
    ] {
        let (x, b) = (o + x, line(o + x));
        for (a, h) in [(-6, 7), (-2, 12), (2, 9), (6, 13), (10, 6)] {
            rect(&mut im, x + a, b - h, x + a + 2, b, hex(c[1]));
            rect(&mut im, x + a, b - h, x + a, b, hex(c[0]));
            rect(&mut im, x + a - 1, b - h - 1, x + a + 3, b - h, hex(c[0]));
        }
        rect(&mut im, x - 6, b - 3, x + 12, b, hex(c[1]));
    }
    // Peces.
    for (x, yy, c, d) in [
        (58, 40, "ffcf66", 1),
        (70, 48, "ffcf66", 1),
        (50, 52, "ffcf66", 1),
        (252, 34, "f08a7c", -1),
        (266, 42, "f08a7c", -1),
        (-40, 60, "d9b8dc", 1),
        (350, 56, "ffcf66", -1),
        (420, 30, "f08a7c", 1),
    ] {
        let (x, yy) = (o + x, y + yy);
        rect(&mut im, x, yy, x + 6, yy + 3, hex(c));
        rect(&mut im, x, yy + 3, x + 6, yy + 3, hex("8a4030"));
        let t = if d > 0 { x - 3 } else { x + 7 };
        rect(&mut im, t, yy - 1, t + 2, yy + 4, hex(c));
        put(&mut im, if d > 0 { x + 5 } else { x + 1 }, yy + 1, hex("15121d"));
    }
    for _ in 0..60 {
        let (x, yy) = (r.below(W), r.below(H - 30));
        put(&mut im, x, yy, hex("7fc0e0"));
        put(&mut sp, x, yy - 3, hex("d9ebf7"));
    }
    ("ocean", im, sp)
}

pub fn all() -> Vec<Out> {
    vec![end(), overworld(false), overworld(true), nether(), cave(), ocean()]
}
