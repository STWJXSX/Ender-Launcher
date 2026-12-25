//! Logo, iconos de instancia y skin por defecto. Dibujos propios.
use crate::{Img, Rng, hex, put, rect};

fn map(rows: &str, pal: &[(char, &str)]) -> Img {
    let rows: Vec<Vec<char>> = rows.trim_start_matches('\n').lines().map(|l| l.chars().collect()).collect();
    let mut im = Img::new(rows[0].len() as u32, rows.len() as u32);
    for (y, r) in rows.iter().enumerate() {
        assert_eq!(r.len(), im.width() as usize, "fila {y}");
        for (x, c) in r.iter().enumerate() {
            if let Some((_, h)) = pal.iter().find(|p| p.0 == *c) {
                im.put_pixel(x as u32, y as u32, hex(h));
            }
        }
    }
    im
}

const INK: &str = "07130f";
/// La marca: una perla con el botón de jugar por pupila y la estela del salto.
pub fn logo32() -> Img {
    let mut im = Img::new(32, 32);
    let (cx, cy, r) = (17.5f32, 15.5f32, 13.6f32);
    // Estela: bloques que se deshacen hacia la izquierda.
    for (x, y, w, h, c) in [
        (0, 13, 1, 1, "39b897"),
        (1, 19, 2, 2, "1f7d67"),
        (2, 9, 2, 2, "1f7d67"),
        (3, 24, 2, 2, "125244"),
        (1, 5, 1, 1, "39b897"),
        (5, 28, 1, 1, "39b897"),
        (0, 22, 1, 1, "125244"),
    ] {
        rect(&mut im, x, y, x + w - 1, y + h - 1, hex(c));
    }
    for y in 0..32 {
        for x in 0..32 {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            if d > r {
                continue;
            }
            // Luz arriba a la izquierda; cuatro tonos planos.
            let l = (-dx * 0.62 - dy * 0.78) / r;
            let c = if d > r - 1.35 {
                INK
            } else if l > 0.62 {
                "7fe3c6"
            } else if l > 0.2 {
                "39b897"
            } else if l > -0.42 {
                "1f7d67"
            } else {
                "125244"
            };
            put(&mut im, x, y, hex(c));
        }
    }
    // Brillo y reflejo inferior.
    rect(&mut im, 10, 6, 13, 7, hex("d6f5ea"));
    rect(&mut im, 9, 8, 10, 10, hex("d6f5ea"));
    for (x, y) in [(22, 25), (23, 25), (24, 24), (25, 23), (26, 22)] {
        put(&mut im, x, y, hex("1f7d67"));
    }
    // Pupila: triángulo de piedra del End con su sombra.
    for i in 0..12i32 {
        let w = if i < 6 { 2 * i + 1 } else { 2 * (11 - i) + 1 };
        rect(&mut im, 13, 10 + i, 13 + w + 1, 11 + i, hex(INK));
    }
    for i in 0..10i32 {
        let w = if i < 5 { 2 * i + 1 } else { 2 * (9 - i) + 1 };
        let c = if i < 3 {
            "fbf9d2"
        } else if i < 7 {
            "e6e3a4"
        } else {
            "b5b074"
        };
        rect(&mut im, 14, 11 + i, 14 + w - 1, 11 + i, hex(c));
    }
    im
}
pub fn logo16() -> Img {
    map(
        "
.....kkkkkk.....
...kkaabbbbkk...
..kawwabbbbbbk..
.kawaakkbbbbbbk.
.kawabkykbbbbbk.
kaaabbkyykbbbcck
kaabbbkyyykbbcck
kabbbbkyyyykbcck
kbbbbbkyyyykccck
kbbbbbkyyykcccdk
kbbbbbkzzkccccdk
.kbbbbkzkccccdk.
.kbbbbkkccccddk.
..kbcccccccddk..
...kkccccdddk...
.....kkkkkk.....",
        &[
            ('k', INK),
            ('a', "7fe3c6"),
            ('w', "d6f5ea"),
            ('b', "39b897"),
            ('c', "1f7d67"),
            ('d', "125244"),
            ('y', "e6e3a4"),
            ('z', "b5b074"),
        ],
    )
}

/// Ruido por manchas con tres tonos y borde de luz: la base de casi todos los bloques.
fn noise(seed: u64, tones: [&str; 4]) -> Img {
    let mut r = Rng::new(seed);
    let mut im = Img::from_pixel(16, 16, hex(tones[1]));
    for _ in 0..26 {
        let (x, y, w, c) = (r.below(16), r.below(16), 1 + r.below(3), r.pick(&[tones[0], tones[2], tones[2], tones[3]]));
        rect(&mut im, x, y, x + w, y, hex(c));
    }
    im
}
fn frame(im: &mut Img, hi: &str, lo: &str) {
    rect(im, 0, 0, 15, 0, hex(hi));
    rect(im, 0, 0, 0, 15, hex(hi));
    rect(im, 0, 15, 15, 15, hex(lo));
    rect(im, 15, 0, 15, 15, hex(lo));
}
fn gems(im: &mut Img, seed: u64, c: [&str; 3]) {
    let mut r = Rng::new(seed);
    for (x, y) in [(3, 3), (10, 2), (6, 8), (12, 9), (2, 11), (9, 13)] {
        let (x, y) = (x + r.below(2), y + r.below(2) - 1);
        rect(im, x, y, x + 1, y + 1, hex(c[1]));
        put(im, x, y, hex(c[0]));
        put(im, x + 2, y + 1, hex(c[2]));
        put(im, x + 1, y + 2, hex(c[2]));
    }
}
fn bricks(tone: [&str; 3], mortar: &str) -> Img {
    let mut im = Img::from_pixel(16, 16, hex(mortar));
    for row in 0..4 {
        let off = if row % 2 == 0 { 0 } else { -4 };
        for n in 0..3 {
            let (x, y) = (off + n * 8, row * 4);
            rect(&mut im, x, y, x + 6, y + 2, hex(tone[1]));
            rect(&mut im, x, y, x + 6, y, hex(tone[0]));
            rect(&mut im, x, y + 2, x + 6, y + 2, hex(tone[2]));
        }
    }
    im
}
fn planks(t: [&str; 4]) -> Img {
    let mut im = Img::new(16, 16);
    let mut r = Rng::new(5);
    for p in 0..4 {
        let y = p * 4;
        rect(&mut im, 0, y, 15, y + 3, hex(t[1]));
        rect(&mut im, 0, y, 15, y, hex(t[0]));
        rect(&mut im, 0, y + 3, 15, y + 3, hex(t[3]));
        for _ in 0..3 {
            let x = r.below(12);
            rect(&mut im, x, y + 1 + r.below(2), x + 3, y + 1 + r.below(2), hex(t[2]));
        }
        let s = [4, 12, 7, 1][p as usize];
        rect(&mut im, s, y, s, y + 3, hex(t[3]));
    }
    im
}

pub fn blocks() -> Vec<(&'static str, Img)> {
    let stone = ["9a9aa2", "7f7f88", "6d6d76", "5c5c65"];
    let mut v: Vec<(&'static str, Img)> = vec![];
    let mut grass = noise(11, ["9c7148", "84603c", "6f4f31", "5d4128"]);
    for x in 0..16 {
        let h = [3, 4, 3, 5, 4, 3, 4, 4, 3, 5, 3, 4, 5, 3, 4, 3][x as usize];
        rect(&mut grass, x, 0, x, h, hex("5f9a3c"));
        put(&mut grass, x, h, hex("467a2c"));
        put(&mut grass, x, 0, hex("86c254"));
        if x % 3 == 0 {
            put(&mut grass, x, 2, hex("76b048"));
        }
    }
    v.push(("grass", grass));
    let mut end = noise(3, ["f3f0bd", "dedb9b", "c9c586", "a8a36c"]);
    frame(&mut end, "f3f0bd", "a8a36c");
    v.push(("endstone", end));
    v.push((
        "pearl",
        map(
            "
................
.....kkkkkk.....
...kkbbbbbbkk...
..kbbccccbbbbk..
..kbcddccbbbbk..
.kbccddccbbbbbk.
.kbcccccbbbbbek.
.kbbcccbbbbbbek.
.kbbbbbbbbbbeek.
.kbbbbbbbbbbeek.
.kbbbbbbbbbeeek.
..kbbbbbbbeeek..
..kebbbbeeeeek..
...kkeeeeeekk...
.....kkkkkk.....
................",
            &[('k', "0a2b25"), ('b', "1f7d67"), ('c', "39b897"), ('d', "d6f5ea"), ('e', "125244")],
        ),
    ));
    let mut purpur = Img::from_pixel(16, 16, hex("a97fac"));
    for (x, y) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
        rect(&mut purpur, x, y, x + 7, y, hex("cda6cf"));
        rect(&mut purpur, x, y, x, y + 7, hex("cda6cf"));
        rect(&mut purpur, x, y + 7, x + 7, y + 7, hex("7a5580"));
        rect(&mut purpur, x + 7, y, x + 7, y + 7, hex("7a5580"));
    }
    v.push(("purpur", purpur));
    let mut ob = noise(21, ["4a3d66", "241c38", "1a1429", "0f0b19"]);
    frame(&mut ob, "3a2f54", "0f0b19");
    v.push(("obsidian", ob));
    let mut cob = Img::from_pixel(16, 16, hex("4e4e57"));
    for (x, y, w, h) in
        [(0, 0, 4, 3), (6, 0, 5, 4), (13, 1, 2, 3), (1, 5, 5, 4), (8, 6, 3, 3), (12, 6, 3, 5), (0, 11, 3, 4), (5, 11, 5, 4), (11, 12, 4, 3)]
    {
        rect(&mut cob, x, y, x + w - 1, y + h - 1, hex("85858e"));
        rect(&mut cob, x, y, x + w - 1, y, hex("a4a4ad"));
        rect(&mut cob, x, y + h - 1, x + w - 1, y + h - 1, hex("6b6b74"));
    }
    v.push(("cobble", cob));
    v.push(("planks", planks(["c79a5e", "b0854d", "9b7240", "7a5730"])));
    let mut log = Img::from_pixel(16, 16, hex("6b4f2e"));
    for x in 0..16 {
        rect(&mut log, x, 0, x, 15, hex(["7d5f3a", "6b4f2e", "553d22", "6b4f2e"][(x * 7 % 4) as usize]));
        put(&mut log, x, x * 5 % 16, hex("46311b"));
        put(&mut log, x, (x * 5 + 7) % 16, hex("46311b"));
    }
    v.push(("log", log));
    v.push(("bricks", bricks(["c9705a", "a9543f", "8a4030"], "c3b5a6")));
    for (n, s, c) in [
        ("diamond", 1, ["d2fbf5", "5fd9cf", "2f9c98"]),
        ("gold", 2, ["fff3a6", "f2c84b", "b98a22"]),
        ("redstone", 3, ["ff9a8a", "d8301f", "8e1a10"]),
        ("emerald", 4, ["b6f7c4", "35c25b", "1b7f3a"]),
    ] {
        let mut o = noise(40, stone);
        gems(&mut o, s, c);
        v.push((n, o));
    }
    let mut iron = Img::from_pixel(16, 16, hex("d5d5d8"));
    for y in [3, 7, 11] {
        rect(&mut iron, 1, y, 14, y, hex("bcbcc2"));
        rect(&mut iron, 1, y + 1, 14, y + 1, hex("e9e9ec"));
    }
    frame(&mut iron, "f6f6f8", "9a9aa2");
    v.push(("iron", iron));
    v.push(("netherrack", noise(9, ["a34a48", "7f3232", "672626", "4d1a1b"])));
    let mut lava = noise(14, ["ffd257", "f08a24", "d8601a", "b5430f"]);
    rect(&mut lava, 3, 4, 7, 5, hex("fff0a0"));
    rect(&mut lava, 10, 10, 13, 11, hex("fff0a0"));
    v.push(("lava", lava));
    let mut water = Img::from_pixel(16, 16, hex("2f62b8"));
    for (x, y, w) in [(0, 2, 6), (9, 4, 7), (3, 7, 8), (12, 9, 4), (0, 11, 5), (7, 13, 7)] {
        rect(&mut water, x, y, x + w - 1, y, hex("5d92e0"));
        rect(&mut water, x + 1, y + 1, x + w - 1, y + 1, hex("24509c"));
    }
    v.push(("water", water));
    let mut ice = Img::from_pixel(16, 16, hex("9cc4f2"));
    for i in 0..7 {
        put(&mut ice, 2 + i, 9 - i, hex("d9ecff"));
        put(&mut ice, 7 + i, 13 - i, hex("d9ecff"));
        put(&mut ice, 8 + i, 13 - i, hex("7ba6dd"));
    }
    frame(&mut ice, "d9ecff", "6c96cf");
    v.push(("ice", ice));
    v.push(("leaves", noise(17, ["76b048", "467a2c", "35611f", "244615"])));
    let mut tnt = Img::from_pixel(16, 16, hex("c23a2b"));
    for x in 0..16 {
        rect(
            &mut tnt,
            x,
            0,
            x,
            15,
            hex(if x % 4 == 3 {
                "8e2418"
            } else if x % 4 == 0 {
                "e05a48"
            } else {
                "c23a2b"
            }),
        );
    }
    rect(&mut tnt, 0, 5, 15, 10, hex("ece6d6"));
    rect(&mut tnt, 0, 10, 15, 10, hex("bdb5a2"));
    for (x, rows) in [(2, ["###", ".#.", ".#."]), (6, ["##.", "#.#", "#.#"]), (11, ["###", ".#.", ".#."])] {
        for (y, r) in rows.iter().enumerate() {
            for (dx, c) in r.chars().enumerate() {
                if c == '#' {
                    put(&mut tnt, x + dx as i32, 6 + y as i32, hex("2a2419"));
                }
            }
        }
    }
    v.push(("tnt", tnt));
    v.push((
        "chest",
        map(
            "
................
.kkkkkkkkkkkkkk.
.kaaaaaaaaaaaak.
.kabbbbbbbbbbck.
.kabbbbbbbbbbck.
.kabbbbbbbbbbck.
.kccccckkccccck.
.kkkkkkyykkkkkk.
.kaaaakyykaaaak.
.kabbbkzzkbbbck.
.kabbbbkkbbbbck.
.kabbbbbbbbbbck.
.kabbbbbbbbbbck.
.kcccccccccccck.
.kkkkkkkkkkkkkk.
................",
            &[('k', "2e1f10"), ('a', "d9a55a"), ('b', "b17c3a"), ('c', "85592a"), ('y', "e9e9ec"), ('z', "9a9aa2")],
        ),
    ));
    let mut furn = noise(33, stone);
    frame(&mut furn, "b4b4bc", "4a4a53");
    rect(&mut furn, 3, 2, 12, 5, hex("3a3a42"));
    rect(&mut furn, 3, 8, 12, 13, hex("2a2a31"));
    rect(&mut furn, 4, 11, 11, 13, hex("f08a24"));
    for x in [4, 7, 10] {
        rect(&mut furn, x, 10, x + 1, 11, hex("ffd257"));
    }
    v.push(("furnace", furn));
    let mut book = planks(["c79a5e", "b0854d", "9b7240", "7a5730"]);
    for (row, s) in [(2, 1u64), (9, 2)] {
        rect(&mut book, 1, row, 14, row + 4, hex("3b2814"));
        let mut r = Rng::new(s);
        let mut x = 1;
        while x < 15 {
            let c = r.pick(&["a63a22", "2f62b8", "467a2c", "e6e3a4", "7a5580", "1f7d67"]);
            let h = r.below(2);
            rect(&mut book, x, row + h, (x + 1).min(14), row + 4, hex(c));
            x += 2 + r.below(2);
        }
    }
    v.push(("books", book));
    let mut craft = planks(["d8ae72", "c0935a", "a87d49", "7a5730"]);
    frame(&mut craft, "8a6236", "5d4128");
    for n in [5, 10] {
        rect(&mut craft, n, 2, n, 13, hex("5d4128"));
        rect(&mut craft, 2, n, 13, n, hex("5d4128"));
    }
    v.push(("craft", craft));
    v.push(("sand", noise(27, ["f3e6b3", "e0d09a", "cdbb84", "b7a470"])));
    v.push(v_sword());
    v.push(v_pick());
    v
}
fn v_sword() -> (&'static str, Img) {
    let mut im = Img::new(16, 16);
    for i in 0..9 {
        rect(&mut im, 5 + i, 9 - i, 7 + i, 10 - i, hex("2a5f5c"));
    }
    for i in 0..8 {
        put(&mut im, 6 + i, 9 - i, hex("5fd9cf"));
        put(&mut im, 7 + i, 9 - i, hex("d2fbf5"));
    }
    for i in 0..5 {
        put(&mut im, 3 + i, 8 + i, hex("2f9c98"));
        put(&mut im, 3 + i, 9 + i, hex("1c4442"));
    }
    for i in 0..3 {
        put(&mut im, 4 - i, 11 + i, hex("b0854d"));
        put(&mut im, 3 - i, 11 + i, hex("6b4f2e"));
    }
    rect(&mut im, 1, 13, 2, 14, hex("2f9c98"));
    ("sword", im)
}
fn v_pick() -> (&'static str, Img) {
    let mut im = Img::new(16, 16);
    for i in 0..10 {
        put(&mut im, 2 + i, 13 - i, hex("b0854d"));
        put(&mut im, 2 + i, 14 - i, hex("6b4f2e"));
    }
    for (x0, x1, y, c) in [(5, 10, 1, "f6f6f8"), (4, 12, 2, "d5d5d8"), (10, 13, 3, "d5d5d8"), (12, 14, 4, "d5d5d8")] {
        rect(&mut im, x0, y, x1, y, hex(c));
    }
    rect(&mut im, 13, 5, 14, 10, hex("bcbcc2"));
    rect(&mut im, 12, 5, 12, 6, hex("9a9aa2"));
    put(&mut im, 13, 11, hex("9a9aa2"));
    put(&mut im, 4, 3, hex("9a9aa2"));
    ("pick", im)
}

/// Skin por defecto: exploradora del End con capucha. Original.
pub fn skin() -> Img {
    let mut im = Img::new(64, 64);
    let mut r = Rng::new(77);
    let mut fill = |x: i32, y: i32, w: i32, h: i32, c: [&str; 3]| {
        for yy in y..y + h {
            for xx in x..x + w {
                let k = if r.chance(0.14) {
                    c[0]
                } else if r.chance(0.16) {
                    c[2]
                } else {
                    c[1]
                };
                put(&mut im, xx, yy, hex(k));
            }
        }
    };
    let skin = ["e2b48f", "d9a680", "cf9a74"];
    let hood = ["3f3556", "342b48", "2a223b"];
    let coat = ["2a8a72", "1f7560", "185f4e"];
    let boots = ["4a3d66", "2f2741", "241c33"];
    let pants = ["4b4358", "3d3648", "322c3c"];
    fill(8, 0, 16, 8, hood);
    fill(0, 8, 32, 8, hood);
    fill(9, 10, 6, 6, skin);
    fill(16, 16, 24, 16, coat);
    for (x, y) in [(40, 16), (32, 48)] {
        fill(x, y, 16, 16, coat);
        fill(x, y + 12, 16, 4, skin);
        fill(x + 8, y, 4, 4, skin);
    }
    for (x, y) in [(0, 16), (16, 48)] {
        fill(x, y, 16, 16, pants);
        fill(x, y + 11, 16, 5, boots);
        fill(x + 8, y, 4, 4, boots);
    }
    let mut p = |x0, y0, x1, y1, c: &str| rect(&mut im, x0, y0, x1, y1, hex(c));
    // Cara: flequillo, ojos de perla, boca.
    p(9, 10, 14, 10, "6b3f24");
    p(9, 11, 10, 11, "6b3f24");
    p(14, 11, 14, 12, "6b3f24");
    p(9, 12, 9, 12, "f1eee0");
    p(10, 12, 10, 12, "1f7d67");
    p(13, 12, 13, 12, "1f7d67");
    p(14, 12, 14, 12, "f1eee0");
    p(11, 14, 12, 14, "a8694e");
    // Broche y cinturón de piedra del End.
    p(23, 20, 24, 21, "e6e3a4");
    p(23, 22, 24, 25, "185f4e");
    p(16, 28, 39, 28, "8f8b5c");
    p(23, 28, 24, 28, "f3f0bd");
    // Ribete de la capucha en la capa exterior.
    p(40, 8, 47, 8, "51476a");
    p(40, 9, 40, 15, "51476a");
    p(47, 9, 47, 15, "51476a");
    for x in [44, 36] {
        let y = if x == 44 { 29 } else { 61 };
        p(x, y, x + 3, y, "e6e3a4");
    }
    im
}
