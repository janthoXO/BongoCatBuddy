//! The tray icon in our own colors, for tray only: the game's cat or our skin, with our hat and
//! bongos if wanted, drawn from the full art and shrunk to the menu bar. Not known yet or art
//! missing: the plain cat of `tray_only`.

use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::{AppHandle, Manager};

use crate::{Shared, art, fetch, inventory};

/// How often what we wear is compared, and how long until art that didn't load is tried again.
const LOOK: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_secs(300);

/// Parts of the cat and of bongos, by file name.
const PARTS: [&str; 4] = ["Left", "LeftPunch", "Right", "RightPunch"];

/// Layout like `CatFigure.tsx`, in px of the art (2 per unit): top left corner of each layer.
const BODY: (usize, usize) = (20, 70);
const HAT: (usize, usize) = (52, 0);
const BONGOS: (usize, usize) = (0, 152);
const ART: usize = 256;
const CANVAS: (usize, usize) = (ART + HAT.0, ART + BONGOS.1);

/// Icon height: the menu bar shows 18 pt, so this is sharp on a Retina screen.
const HEIGHT: usize = 36;
/// The chest dot: radius, and the system blue the app uses.
const DOT: (f64, [u8; 3]) = (5.0, [10, 132, 255]);

/// Item names to draw; no skin = the game's own cat.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    skin: Option<String>,
    hat: Option<String>,
    bongos: Option<String>,
}

/// Premultiplied RGBA, `ART` x `ART`.
type Sprite = Vec<[f32; 4]>;
/// The cat with no paw down, the left one, the right one.
type Frames = [Image<'static>; 3];
type Loaded = (Look, Result<Frames, String>);

#[derive(Default)]
pub struct TrayCat {
    looked: Option<Instant>,
    look: Option<Look>,
    frames: Option<Frames>,
    failed: Option<Instant>,
    /// Where the loading thread leaves its result.
    loaded: Arc<Mutex<Option<Loaded>>>,
}

impl TrayCat {
    /// Follows prefs and outfit. True when the icon has to be drawn again.
    pub fn tick(&mut self, app: &AppHandle, sh: &Arc<Shared>, on: bool) -> bool {
        let mut changed = false;
        let loaded = self.loaded.lock().unwrap().take();
        if let Some((look, frames)) = loaded
            && self.look.as_ref() == Some(&look)
        {
            if let Err(e) = &frames {
                log::warn!("tray cat: {e}");
                self.failed = Some(Instant::now());
            }
            self.frames = frames.ok();
            changed = true;
        }
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return changed;
        }
        self.looked = Some(Instant::now());
        let look = if on { wanted(sh) } else { None };
        let retry = self.failed.is_some_and(|t| t.elapsed() >= RETRY);
        if look == self.look && !retry {
            return changed;
        }
        self.look = look.clone();
        self.failed = None;
        let Some(look) = look else {
            return self.frames.take().is_some() || changed;
        };
        // the old one stays until the new one is there
        let (app, sh, loaded) = (app.clone(), sh.clone(), self.loaded.clone());
        thread::spawn(move || {
            let frames = load(&app, &sh, &look);
            *loaded.lock().unwrap() = Some((look, frames));
        });
        changed
    }

    /// The icon with paw `hit` (0 left, 1 right) down and the chest dot, if we have one.
    pub fn icon(&self, hit: Option<usize>, dot: bool) -> Option<Image<'static>> {
        let f = &self.frames.as_ref()?[hit.map_or(0, |i| i + 1)];
        Some(if dot { with_dot(f) } else { f.clone() })
    }
}

/// None = the plain cat.
fn wanted(sh: &Shared) -> Option<Look> {
    let p = sh.prefs.get()?;
    if !(p.tray_skin || p.tray_hat || p.tray_bongos) {
        return None;
    }
    let (catalog, stacks) = sh.economy.items();
    let (catalog, stacks) = (catalog.as_ref()?, stacks.as_ref()?);
    let worn = |on: bool, slot: &str| {
        let id = *p.equipped.get(slot).filter(|_| on)?;
        let def = catalog.iter().find(|d| d.id == id && inventory::count(stacks, id) > 0)?;
        Some(def.name.replace(' ', ""))
    };
    Some(Look { skin: worn(p.tray_skin, "skin"), hat: worn(p.tray_hat, "hat"), bongos: worn(p.tray_bongos, "bongos") })
}

fn load(app: &AppHandle, sh: &Shared, look: &Look) -> Result<Frames, String> {
    let cdn = |name: String| decode(&fetch(&format!("{}{name}.png", crate::CDN))?);
    let read = |path: std::path::PathBuf| decode(&fs::read(path).map_err(|e| e.to_string())?);
    let body = parts(|part| match &look.skin {
        Some(skin) => cdn(format!("{skin}{part}")),
        None => read(sh.art.get().ok_or("no game art")?.join(format!("cat{part}.png"))),
    })?;
    let hat = look.hat.clone().map(cdn).transpose()?;
    let bongos = look.bongos.as_ref().map(|name| {
        let install = sh.install.get().filter(|d| !d.is_empty()).ok_or("game not installed")?;
        let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
        parts(|part| read(art::item(&data, install, &format!("{name}{part}")).map_err(|e| e.to_string())?))
    });
    Ok(draw(&body, hat.as_ref(), bongos.transpose()?.as_ref()))
}

fn parts(f: impl Fn(&str) -> Result<Sprite, String>) -> Result<[Sprite; 4], String> {
    let [a, b, c, d] = PARTS.map(f);
    Ok([a?, b?, c?, d?])
}

/// Any PNG as a sprite, scaled to `ART` if it isn't.
fn decode(bytes: &[u8]) -> Result<Sprite, String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("image too big")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h, n) = (info.width as usize, info.height as usize, info.color_type.samples());
    Ok((0..ART * ART)
        .map(|i| {
            let px = &buf[(i / ART * h / ART * w + i % ART * w / ART) * n..][..n];
            let a = f32::from(px[n - 1]) / 255.0;
            // gray has one channel, color three
            let c = |k: usize| f32::from(px[k.min(n - 2)]) * a;
            [c(0), c(1), c(2), a]
        })
        .collect())
}

/// Stacks the layers like the game's scene, cuts off what no frame uses and shrinks the rest.
fn draw(body: &[Sprite; 4], hat: Option<&Sprite>, bongos: Option<&[Sprite; 4]>) -> Frames {
    let (w, h) = CANVAS;
    let frames = [(false, false), (true, false), (false, true)].map(|(l, r)| {
        let mut out = vec![[0f32; 4]; w * h];
        let mut put = |s: Option<&Sprite>, (x, y): (usize, usize)| {
            for (i, px) in s.into_iter().flatten().enumerate() {
                let to = &mut out[(y + i / ART) * w + x + i % ART];
                *to = std::array::from_fn(|k| px[k] + to[k] * (1.0 - px[3]));
            }
        };
        let drum = |i: usize| bongos.map(|b| &b[i]);
        put(drum(1).filter(|_| l), BONGOS);
        put(Some(&body[usize::from(l)]), BODY);
        put(Some(&body[2]).filter(|_| !r), BODY);
        put(drum(0).filter(|_| !l), BONGOS);
        put(drum(if r { 3 } else { 2 }), BONGOS);
        put(Some(&body[3]).filter(|_| r), BODY);
        put(hat, HAT);
        out
    });
    // the same cut for all, so the cat doesn't jump when it taps
    let used = |x: usize, y: usize| frames.iter().any(|f| f[y * w + x][3] > 0.1);
    let ys: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| used(x, y))).collect();
    let xs: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| used(x, y))).collect();
    let (x0, x1) = (xs.first().copied().unwrap_or(0), xs.last().map_or(w, |x| x + 1));
    let (y0, y1) = (ys.first().copied().unwrap_or(0), ys.last().map_or(h, |y| y + 1));
    frames.map(|f| shrink(&f, w, (x0, y0, x1 - x0, y1 - y0)))
}

/// The part `(x, y, w, h)` of an image `row` px wide, `HEIGHT` high; each px is the average of what it covers.
fn shrink(src: &[[f32; 4]], row: usize, (x0, y0, w, h): (usize, usize, usize, usize)) -> Image<'static> {
    let ow = (w * HEIGHT).div_ceil(h);
    let span = |i: usize, n: usize, out: usize| (i * n / out, ((i + 1) * n).div_ceil(out).min(n));
    let mut out = Vec::with_capacity(ow * HEIGHT * 4);
    for y in 0..HEIGHT {
        for x in 0..ow {
            let ((ax, bx), (ay, by)) = (span(x, w, ow), span(y, h, HEIGHT));
            let mut sum = [0f32; 4];
            for sy in ay..by {
                for px in &src[(y0 + sy) * row + x0..][ax..bx] {
                    sum = std::array::from_fn(|k| sum[k] + px[k]);
                }
            }
            let a = sum[3] / ((bx - ax) * (by - ay)) as f32;
            out.extend([0, 1, 2].map(|k| if sum[3] > 0.0 { (sum[k] / sum[3]).round() as u8 } else { 0 }));
            out.push((a * 255.0).round() as u8);
        }
    }
    Image::new_owned(out, ow as u32, HEIGHT as u32)
}

/// Blue, in the top right corner.
fn with_dot(i: &Image) -> Image<'static> {
    let (w, (r, [red, green, blue])) = (i.width() as usize, DOT);
    let mut out = i.rgba().to_vec();
    for (n, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if ((n % w) as f64 + 0.5 - (w as f64 - r)).hypot((n / w) as f64 + 0.5 - r) <= r {
            *px = [red, green, blue, 255];
        }
    }
    Image::new_owned(out, i.width(), i.height())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sprite with one opaque box: x, y, size.
    fn boxed(color: [f32; 3], (x, y, n): (usize, usize, usize)) -> Sprite {
        let inside = |i: usize| (x..x + n).contains(&(i % ART)) && (y..y + n).contains(&(i / ART));
        (0..ART * ART).map(|i| if inside(i) { [color[0], color[1], color[2], 1.0] } else { [0.0; 4] }).collect()
    }

    #[test]
    fn paws_and_layers() {
        let (red, green) = ([255.0, 0.0, 0.0], [0.0, 255.0, 0.0]);
        // left paw: top when up, bottom when down; the right one never moves
        let body = [boxed(red, (0, 0, 80)), boxed(red, (0, 120, 80)), boxed(red, (120, 120, 80)), boxed(red, (120, 120, 80))];
        let f = draw(&body, None, None);
        let px = |i: &Image, x: u32, y: u32| <[u8; 4]>::try_from(&i.rgba()[((y * i.width() + x) * 4) as usize..][..4]).unwrap();
        assert!(f.iter().all(|i| (i.width(), i.height()) == (36, 36)));
        assert_eq!([0, 1, 2].map(|i| (px(&f[i], 5, 5)[3], px(&f[i], 5, 30)[3])), [(255, 0), (0, 255), (255, 0)]);
        // a hat lies over the cat; the dot over everything
        let hat = draw(&body, Some(&boxed(green, (0, 70, 60))), None);
        assert_eq!((px(&hat[0], 12, 5), px(&f[0], 12, 5)), ([0, 255, 0, 255], [255, 0, 0, 255]));
        assert_eq!(px(&with_dot(&f[0]), 31, 5), [10, 132, 255, 255]);
    }
}
