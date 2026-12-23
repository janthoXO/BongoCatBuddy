//! Copies the default cat sprites out of a locally installed copy of the game,
//! and item sprites the CDN lacks (bongos) on demand (`item`).
//!
//! Each sprite is its own 256x256 RGBA32 Texture2D whose pixels live in
//! `sharedassets0.assets.resS`, so all we need from the Unity file (`unity.rs`) is
//! each texture's name and the offset of its pixel data.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::unity::{bad, get, objects};

/// (texture name in the game, file name we write). Item art comes from the CDN, but
/// bongo parts are only in the game, see `item`.
pub const SPRITES: [(&str, &str); 4] = [
    ("CatLeft", "catLeft"),
    ("CatLeftPunch", "catLeftPunch"),
    ("CatRight", "catRight"),
    ("CatRightPunch", "catRightPunch"),
];

const SIZE: u32 = 256;
const BYTES: u32 = SIZE * SIZE * 4;
const TEXTURE_2D: i32 = 28;
pub const ASSETS: &str = "sharedassets0.assets";

/// Returns the folder with all sprites, extracting them first if they are missing.
pub fn ensure(app_data: &Path, install_dir: Option<&str>) -> Option<PathBuf> {
    let art = app_data.join("art");
    if SPRITES.iter().all(|(_, n)| art.join(format!("{n}.png")).exists()) {
        return Some(art);
    }
    let data = data_dir(Path::new(install_dir?))?;
    // Extract into a temp folder and swap it in, so a crash never leaves half a set.
    let tmp = app_data.join("art.tmp");
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_dir_all(&art);
    match extract(&data, &tmp).and_then(|_| fs::rename(&tmp, &art)) {
        Ok(()) => Some(art),
        Err(e) => {
            log::warn!("art extraction failed, using placeholder: {e}");
            let _ = fs::remove_dir_all(&tmp);
            None
        }
    }
}

/// The game's Unity data folder (macOS app bundle, or `<name>_Data` on Windows/Linux).
pub fn data_dir(install: &Path) -> Option<PathBuf> {
    [
        install.join("BongoCat.app/Contents/Resources/Data"),
        install.join("BongoCat_Data"),
    ]
    .into_iter()
    .find(|d| d.join(ASSETS).exists())
}

fn extract(data: &Path, out: &Path) -> io::Result<()> {
    let assets = fs::read(data.join(ASSETS))?;
    let mut res = File::open(data.join(format!("{ASSETS}.resS")))?;
    let found = find_textures(&assets, |n| SPRITES.iter().any(|(s, _)| *s == n))?;
    fs::create_dir_all(out)?;
    for (name, file) in SPRITES {
        let &(_, offset) = found
            .iter()
            .find(|(n, _)| n == name)
            .ok_or_else(|| bad(&format!("texture {name} not found")))?;
        write_png(&mut res, offset, &out.join(format!("{file}.png")))?;
    }
    Ok(())
}

/// The game's sprite `name` (e.g. `RhythmDrumsLeft`) as a png in `<app_data>/art/items`,
/// extracted on first use.
pub fn item(app_data: &Path, install_dir: &str, name: &str) -> io::Result<PathBuf> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(bad("bad sprite name"));
    }
    let dir = app_data.join("art/items");
    let path = dir.join(format!("{name}.png"));
    if path.exists() {
        return Ok(path);
    }
    let data = data_dir(Path::new(install_dir)).ok_or_else(|| bad("game not installed"))?;
    let found = find_textures(&fs::read(data.join(ASSETS))?, |n| n == name)?;
    let &(_, offset) = found.first().ok_or_else(|| bad(&format!("texture {name} not found")))?;
    fs::create_dir_all(&dir)?;
    // written aside and moved in, so a half-written file never counts as done
    let tmp = dir.join(format!("{name}.tmp"));
    write_png(&mut File::open(data.join(format!("{ASSETS}.resS")))?, offset, &tmp)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// The item CDN's sprite `name` (e.g. `PartyHat`), kept in `<app_data>/art/cdn` so it is there offline too.
// ponytail: never cleaned up; only what our cat wore lands here, ~30 KB each
pub fn cdn(app_data: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':', '?', '#', '%']) {
        return Err("bad sprite name".into());
    }
    // one at a time: two for the same sprite would write the same file
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let path = app_data.join("art/cdn").join(format!("{name}.png"));
    if !path.exists() {
        crate::write_whole(&path, &crate::fetch(&format!("{}{name}.png", crate::CDN))?)?;
    }
    Ok(path)
}

fn write_png(res: &mut File, offset: u64, path: &Path) -> io::Result<()> {
    let mut px = vec![0u8; BYTES as usize];
    res.seek(SeekFrom::Start(offset))?;
    res.read_exact(&mut px)?;
    // Unity stores rows bottom-up.
    let row = (SIZE * 4) as usize;
    let flipped: Vec<u8> = px.chunks_exact(row).rev().flatten().copied().collect();
    let mut enc = png::Encoder::new(File::create(path)?, SIZE, SIZE);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&flipped)?;
    Ok(())
}

/// Name and `.resS` offset of every wanted 256x256 RGBA32 texture.
fn find_textures(f: &[u8], want: impl Fn(&str) -> bool) -> io::Result<Vec<(String, u64)>> {
    let res_name = format!("{ASSETS}.resS");
    let mut out = Vec::new();
    for o in objects(f)?.into_iter().filter(|o| o.class == TEXTURE_2D) {
        let obj = o.data;
        let name_len = u32::from_le_bytes(get(obj, 0)?) as usize;
        let Some(name) = obj.get(4..4 + name_len).and_then(|n| std::str::from_utf8(n).ok()) else {
            continue;
        };
        if !want(name) {
            continue;
        }
        if !is_rgba32_256(obj) {
            return Err(bad(&format!("texture {name} is not 256x256 RGBA32")));
        }
        // m_StreamData ends the object: offset u64, size u32, path string.
        let p = find(obj, res_name.as_bytes())
            .filter(|&p| p >= 16)
            .ok_or_else(|| bad("stream path not found"))?;
        let size = u32::from_le_bytes(get(obj, p - 8)?);
        if u32::from_le_bytes(get(obj, p - 4)?) as usize != res_name.len() || size != BYTES {
            return Err(bad(&format!("unexpected stream data for {name}")));
        }
        out.push((name.to_string(), u64::from_le_bytes(get(obj, p - 16)?)));
    }
    Ok(out)
}

/// Looks for width, height, image size, mip-stripped, format = 256, 256, 262144, _, 4.
fn is_rgba32_256(obj: &[u8]) -> bool {
    let w: Vec<u32> = obj.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
    w.windows(5).any(|v| v[0] == SIZE && v[1] == SIZE && v[2] == BYTES && v[4] == 4)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    /// Runs against the real game when it is installed in the default Steam library.
    #[test]
    fn extracts_from_installed_game() {
        let home = std::env::var("HOME").unwrap();
        let install = format!("{home}/Library/Application Support/Steam/steamapps/common/BongoCat");
        let Some(data) = super::data_dir(install.as_ref()) else {
            eprintln!("game not installed, skipping");
            return;
        };
        let out = std::env::temp_dir().join("bongocatbuddy-art-test");
        let _ = std::fs::remove_dir_all(&out);
        super::extract(&data, &out).unwrap();
        for (_, file) in super::SPRITES {
            assert!(out.join(format!("{file}.png")).exists(), "{file} missing");
        }
        // bongo art is only in the game
        let p = super::item(&out, &install, "DefaultBongoLeft").unwrap();
        assert!(p.ends_with("art/items/DefaultBongoLeft.png"));
        assert!(super::item(&out, &install, "../x").is_err());
    }
}
