//! Imágenes: caché en memoria con tope y modelos que solo piden lo que se ve.
use crate::app::Ui;
use ender_core::{fsx, shots};
use image::RgbaImage;
use slint::{Image, Model, ModelNotify, ModelTracker, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

const LIMIT: usize = 16 << 20;

macro_rules! blocks {
    ($($n:literal)*) => {
        pub const BLOCKS: &[(&str, &[u8])] = &[$(($n, include_bytes!(concat!("../ui/art/block/", $n, ".png")))),*];
    };
}
blocks!("grass" "endstone" "pearl" "purpur" "obsidian" "cobble" "planks" "log" "bricks" "diamond" "gold" "redstone" "emerald" "iron" "netherrack" "lava" "water" "ice" "leaves" "tnt" "chest" "furnace" "books" "craft" "sand" "sword" "pick");
macro_rules! scenes {
    ($($n:literal)*) => {
        pub const SCENES: &[(&str, &[u8], &[u8])] = &[$(($n, include_bytes!(concat!("../ui/art/scene-", $n, ".png")), include_bytes!(concat!("../ui/art/scene-", $n, "-spark.png")))),*];
    };
}
scenes!("end" "day" "night" "nether" "cave" "ocean");

pub fn to_image(im: &RgbaImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(im.as_raw(), im.width(), im.height()))
}
pub fn decode(b: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(b).ok().map(|i| i.to_rgba8())
}

/// De dónde sale una imagen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Src {
    Block(String),
    /// Fichero local, reducido a este lado.
    File(PathBuf, u32),
    Url(String, u32),
    Thumb(PathBuf, u32, u32),
    Remote(String, u32, u32),
}
type Wake = Box<dyn Fn()>;
#[derive(Default)]
pub struct Images {
    ready: HashMap<Src, (Image, usize, u64)>,
    failed: HashSet<Src>,
    waiting: HashMap<Src, Vec<Wake>>,
    clock: u64,
    size: usize,
}
impl Images {
    fn put(&mut self, k: Src, im: Image) {
        let n = (im.size().width * im.size().height * 4) as usize;
        self.clock += 1;
        self.size += n;
        self.ready.insert(k, (im, n, self.clock));
        while self.size > LIMIT && self.ready.len() > 1 {
            let Some(old) = self.ready.iter().min_by_key(|x| x.1.2).map(|x| x.0.clone()) else { break };
            self.size -= self.ready.remove(&old).map_or(0, |x| x.1);
        }
    }
    pub fn forget(&mut self, file: &std::path::Path) {
        let hit = |s: &Src| matches!(s, Src::File(p, _) if p == file);
        self.size -= self.ready.iter().filter(|x| hit(x.0)).map(|x| x.1.1).sum::<usize>();
        self.ready.retain(|k, _| !hit(k));
        self.failed.retain(|k| !hit(k));
    }
}
impl Ui {
    /// Devuelve la imagen si está; si no, la pide y avisa con `wake` cuando llega.
    pub fn image(self: &Rc<Self>, src: &Src, wake: impl Fn() + 'static) -> Image {
        let mut im = self.imgs.borrow_mut();
        im.clock += 1;
        let now = im.clock;
        if let Some(x) = im.ready.get_mut(src) {
            x.2 = now;
            return x.0.clone();
        }
        if let Src::Block(n) = src {
            let b = BLOCKS.iter().find(|b| b.0 == n).unwrap_or(&BLOCKS[0]).1;
            let i = decode(b).map(|i| to_image(&i)).unwrap_or_default();
            im.put(src.clone(), i.clone());
            return i;
        }
        if im.failed.contains(src) {
            drop(im);
            return self.blank(src);
        }
        let first = !im.waiting.contains_key(src);
        im.waiting.entry(src.clone()).or_default().push(Box::new(wake));
        drop(im);
        if first {
            let (u, src, ctx) = (self.clone(), src.clone(), self.ctx.clone());
            let s = src.clone();
            self.go(async move {
                let px = u
                    .bg(async move {
                        let (file, side) = match s {
                            Src::File(p, n) => (p, n),
                            Src::Url(l, n) => (shots::icon(&ctx, &l, n).await.ok()?, 0),
                            Src::Remote(l, w, h) => (shots::remote(&ctx, &l, w, h).await.ok()?, 0),
                            Src::Thumb(p, w, h) => (ender_core::blocking(move || shots::thumb(&ctx, &p, w, h)).await.ok()?, 0),
                            Src::Block(_) => return None,
                        };
                        ender_core::blocking(move || {
                            let im = decode(&fsx::read(&file)?).ok_or_else(|| ender_core::Error::Invalid(file.display().to_string()))?;
                            Ok(if side > 0 && im.width().max(im.height()) > side {
                                image::DynamicImage::from(im).thumbnail(side, side).to_rgba8()
                            } else {
                                im
                            })
                        })
                        .await
                        .ok()
                    })
                    .await;
                let wakes = {
                    let mut im = u.imgs.borrow_mut();
                    match px {
                        Some(p) => im.put(src.clone(), to_image(&p)),
                        None => {
                            im.failed.insert(src.clone());
                        }
                    }
                    im.waiting.remove(&src).unwrap_or_default()
                };
                wakes.iter().for_each(|w| w());
            });
        }
        self.blank(src)
    }
    /// Mientras un icono llega (o si falla) se ve una mesa de trabajo, no un hueco.
    fn blank(self: &Rc<Self>, src: &Src) -> Image {
        if matches!(src, Src::Url(..)) { self.image(&Src::Block("craft".into()), || {}) } else { Image::default() }
    }
}

/// Modelo perezoso: convierte cada fila al pedirla, así una lista larga no carga todas sus imágenes.
pub struct Lazy<T, R> {
    rows: RefCell<Vec<T>>,
    #[allow(clippy::type_complexity)]
    map: Box<dyn Fn(&T, &dyn Fn(&Src) -> Image) -> R>,
    note: ModelNotify,
    me: Weak<Self>,
    ui: Weak<Ui>,
}
impl<T: 'static, R: 'static> Lazy<T, R> {
    pub fn new(ui: &Rc<Ui>, map: impl Fn(&T, &dyn Fn(&Src) -> Image) -> R + 'static) -> Rc<Self> {
        Rc::new_cyclic(|me| Lazy {
            rows: RefCell::default(),
            map: Box::new(map),
            note: ModelNotify::default(),
            me: me.clone(),
            ui: Rc::downgrade(ui),
        })
    }
    pub fn set(&self, v: Vec<T>) {
        *self.rows.borrow_mut() = v;
        self.note.reset();
    }
    pub fn extend(&self, v: Vec<T>) {
        let (at, n) = (self.rows.borrow().len(), v.len());
        self.rows.borrow_mut().extend(v);
        self.note.row_added(at, n);
    }
    /// Cambia filas en su sitio, sin mover la lista.
    pub fn update(&self, f: impl Fn(&mut T) -> bool) {
        let hit: Vec<usize> = self.rows.borrow_mut().iter_mut().enumerate().filter_map(|(i, r)| f(r).then_some(i)).collect();
        hit.into_iter().for_each(|i| self.note.row_changed(i));
    }
}
impl<T: 'static, R: 'static> Model for Lazy<T, R> {
    type Data = R;
    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }
    fn row_data(&self, i: usize) -> Option<R> {
        let ui = self.ui.upgrade()?;
        let rows = self.rows.borrow();
        let img = |s: &Src| {
            let me = self.me.clone();
            ui.image(s, move || {
                if let Some(m) = me.upgrade().filter(|m| i < m.rows.borrow().len()) {
                    m.note.row_changed(i);
                }
            })
        };
        rows.get(i).map(|r| (self.map)(r, &img))
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.note
    }
}
