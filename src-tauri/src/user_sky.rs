//! Skybox presets the person saved themselves: a named set of faces kept in
//! `%LOCALAPPDATA%\Luna\state\user-sky-presets\<folder>\` that can be applied
//! again at any time, like the built-in templates.
//!
//! The name a person gives is NOT the folder's name: it is kept in `name.txt` inside the folder,
//! and the folder gets a plain generated name. That way a name can hold any character (`:`,
//! `)`, `/`, `?`, emoji ...) without Windows' file-name rules getting a say. Folders saved
//! by older versions, which are named after the skybox and have no `name.txt`, still work: the
//! folder's name is the name.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::mods::{ensure_profile_writable, mods_root};
use crate::paths::luna_state_dir;
use crate::settings::{get_settings, update_settings};
use crate::sky::{decode_bc1_dds, decode_raw_dds, encode_sky_face, SKY_DIRS};
use crate::sky_presets::FACE_KEYS;

fn presets_root() -> Result<PathBuf, String> {
    let dir = luna_state_dir()?.join("user-sky-presets");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() / 3 * 4 + 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

#[derive(Serialize)]
pub struct UserPresetInfo {
    name: String,
    faces: Vec<String>,
    /// `data:image/jpeg;base64,...`, when a preview could be made.
    thumb: Option<String>,
}

fn face_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("sky512_{key}.tex"))
}

/// Marks a preset whose preview follows the current rule (see `make_thumb`); presets without
/// it get their preview made again the next time the list is read.
const THUMB_MARK: &str = "thumb.v2";

/// How many skyboxes a person can keep. The list is shown as a grid of three rows of four.
pub(crate) const MAX_USER_PRESETS: usize = 12;

/// Reads the pixels of a face file, whatever it holds. A `.tex` is only a name: Roblox takes
/// compressed DDS, uncompressed DDS and also plain PNG/JPEG data under it, and skyboxes
/// that were added by hand or come from elsewhere use all of them.
fn decode_face(bytes: &[u8]) -> Option<image::DynamicImage> {
    if let Some(img) = decode_bc1_dds(bytes) {
        return Some(image::DynamicImage::ImageRgb8(img));
    }
    if let Some(img) = decode_raw_dds(bytes) {
        return Some(image::DynamicImage::ImageRgb8(img));
    }
    image::load_from_memory(bytes).ok()
}

/// The preview of a saved skybox: its front face (`ft`) when all six faces are saved; when
/// some are missing, whichever face it has. `sources` are the image files the person picked
/// just now (face key -> path): those are used as they are, which is sharper than the stored
/// `.tex`; every other face is decoded from the stored `.tex`.
fn make_thumb(dir: &Path, sources: &HashMap<String, String>) {
    let present: Vec<&str> = FACE_KEYS.iter().copied().filter(|k| face_file(dir, k).is_file()).collect();
    // `ft` first; if it is missing (or can't be read) any other face will do
    let mut order = vec!["ft"];
    order.extend(present.iter().copied().filter(|k| *k != "ft"));
    for key in order {
        if !present.contains(&key) {
            continue;
        }
        // the file that was added (the one the person picked) first: it is the sharpest ...
        let from_source = sources
            .get(key)
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| decode_face(&bytes))
            .map(|img| img.thumbnail(128, 128).to_rgb8());
        // ... otherwise the face as it was stored
        let thumb = from_source.or_else(|| {
            let bytes = fs::read(face_file(dir, key)).ok()?;
            decode_face(&bytes).map(|img| img.thumbnail(128, 128).to_rgb8())
        });
        if let Some(thumb) = thumb {
            if thumb.save_with_format(dir.join("thumb.jpg"), image::ImageFormat::Jpeg).is_ok() {
                let _ = fs::write(dir.join(THUMB_MARK), b"");
                return;
            }
        }
    }
}

/// The name Luna remembers for the faces of a saved skybox, so it can't be mistaken
/// for a built-in template of the same name.
fn applied_label(name: &str) -> String {
    format!("my:{name}")
}

fn count_user_presets(root: &Path) -> usize {
    fs::read_dir(root)
        .map(|entries| entries.flatten().filter(|e| e.path().is_dir()).count())
        .unwrap_or(0)
}

/// The file inside a preset's folder that holds the name the person gave it.
const NAME_FILE: &str = "name.txt";
/// The longest name (in characters) a skybox can have.
const MAX_NAME_CHARS: usize = 40;

/// A name is anything the person types, as long as it is something to read: not empty, no
/// line breaks or other control characters, not absurdly long. It never becomes a file name.
fn checked_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The name can't be empty".to_string());
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("The name can't contain line breaks or other control characters".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("The name can be up to {MAX_NAME_CHARS} characters"));
    }
    Ok(name.to_string())
}

/// The name of the preset kept in `dir`.
fn display_name(dir: &Path) -> String {
    fs::read_to_string(dir.join(NAME_FILE))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        // saved by an older version: the folder is named after the skybox
        .unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

/// The folder of the preset called `name` (compared without regard to case, as before).
fn find_preset(root: &Path, name: &str) -> Option<PathBuf> {
    let wanted = name.trim().to_lowercase();
    fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .find(|p| display_name(p).to_lowercase() == wanted)
}

/// A folder for a new preset: a plain name that is not taken. It is not created.
fn new_preset_dir(root: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut n = 0u32;
    loop {
        let candidate = root.join(if n == 0 { format!("s{stamp:x}") } else { format!("s{stamp:x}-{n}") });
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn list_in(root: &Path) -> Result<Vec<UserPresetInfo>, String> {
    let mut list = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_dir() {
            continue;
        }
        let name = display_name(&path);
        let faces = FACE_KEYS
            .iter()
            .filter(|k| face_file(&path, k).is_file())
            .map(|k| k.to_string())
            .collect();
        if !path.join(THUMB_MARK).is_file() {
            make_thumb(&path, &HashMap::new()); // saved before previews, or under an older rule
        }
        let thumb = fs::read(path.join("thumb.jpg"))
            .ok()
            .map(|b| format!("data:image/jpeg;base64,{}", base64(&b)));
        list.push(UserPresetInfo { name, faces, thumb });
    }
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(list)
}

#[tauri::command]
pub fn list_user_sky_presets() -> Result<Vec<UserPresetInfo>, String> {
    list_in(&presets_root()?)
}

/// Saves the faces picked in the Skybox section (`faces`: face key -> image path)
/// under `name`. A face that wasn't picked is taken from the skybox that is
/// applied right now, so "tweak one face, save" keeps the other five.
#[tauri::command]
pub fn save_user_sky_preset(
    app_handle: tauri::AppHandle,
    name: String,
    faces: HashMap<String, String>,
) -> Result<String, String> {
    // Built-in templates and saved skyboxes are separate lists: the same name is fine.
    let name = checked_name(&name)?;

    let root = mods_root(&app_handle)?;
    let applied_dir = root.join("custom-skybox").join("content").join("sky");

    let mut encoded: Vec<(&str, Vec<u8>)> = Vec::new();
    for key in FACE_KEYS {
        if let Some(path) = faces.get(key) {
            encoded.push((key, encode_sky_face(Path::new(path))?));
        } else if let Ok(bytes) = fs::read(face_file(&applied_dir, key)) {
            encoded.push((key, bytes));
        }
    }
    if encoded.is_empty() {
        return Err("Pick at least one face first".into());
    }

    let presets = presets_root()?;
    let existing = find_preset(&presets, &name);
    // Saving over a name that is already there is always fine; a new name needs a free slot.
    if existing.is_none() && count_user_presets(&presets) >= MAX_USER_PRESETS {
        return Err(format!(
            "You can keep up to {MAX_USER_PRESETS} saved skyboxes. Delete one to save another."
        ));
    }
    let dir = existing.unwrap_or_else(|| new_preset_dir(&presets));
    if dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join(NAME_FILE), &name).map_err(|e| e.to_string())?;
    for (key, bytes) in &encoded {
        fs::write(face_file(&dir, key), bytes).map_err(|e| e.to_string())?;
    }
    make_thumb(&dir, &faces);
    Ok(name)
}

/// Makes a saved preset the applied skybox: the `custom-skybox` profile is
/// rewritten with exactly its faces.
#[tauri::command]
pub fn apply_user_sky_preset(app_handle: tauri::AppHandle, name: String) -> Result<String, String> {
    let name = checked_name(&name)?;
    let dir = find_preset(&presets_root()?, &name)
        .ok_or_else(|| format!("No saved skybox named '{name}'"))?;
    let name = display_name(&dir);
    let root = mods_root(&app_handle)?;
    let profile = ensure_profile_writable(&root, "custom-skybox")?;
    let sky_dir = profile.join("content").join("sky");
    if sky_dir.is_dir() {
        fs::remove_dir_all(&sky_dir).map_err(|e| e.to_string())?;
    }
    // Older Luna versions or a hand-made layout may have left faces elsewhere in the profile.
    for other in SKY_DIRS.iter() {
        let d = profile.join(other);
        if d != sky_dir && d.is_dir() {
            let _ = fs::remove_dir_all(&d);
        }
    }
    fs::create_dir_all(&sky_dir).map_err(|e| e.to_string())?;

    let mut settings = get_settings().unwrap_or_default();
    settings.active_sky_faces.clear();
    let mut written = 0;
    for key in FACE_KEYS {
        let src = face_file(&dir, key);
        if src.is_file() {
            fs::copy(&src, face_file(&sky_dir, key)).map_err(|e| e.to_string())?;
            settings.active_sky_faces.insert(key.to_string(), applied_label(&name));
            written += 1;
        }
    }
    if written == 0 {
        return Err("That saved skybox has no faces".into());
    }
    let _ = update_settings(settings);
    crate::skyfix::sync_with_skybox(&root);
    Ok(name)
}

/// Renames a saved skybox. If it is the one applied right now, the remembered name follows.
#[tauri::command]
pub fn rename_user_sky_preset(old_name: String, new_name: String) -> Result<String, String> {
    let old = checked_name(&old_name)?;
    let new = checked_name(&new_name)?;
    let root = presets_root()?;
    let from = find_preset(&root, &old).ok_or_else(|| format!("No saved skybox named '{old}'"))?;
    let old = display_name(&from);
    if old == new {
        return Ok(new);
    }
    // another skybox with that name (the same one, only in other letter case, is fine)
    if let Some(other) = find_preset(&root, &new) {
        if other != from {
            return Err(format!("A saved skybox named '{new}' already exists"));
        }
    }
    // only the name changes: the folder keeps its own plain name
    fs::write(from.join(NAME_FILE), &new).map_err(|e| e.to_string())?;
    let mut settings = get_settings().unwrap_or_default();
    let (was, now) = (applied_label(&old), applied_label(&new));
    for label in settings.active_sky_faces.values_mut() {
        if *label == was {
            *label = now.clone();
        }
    }
    let _ = update_settings(settings);
    Ok(new)
}

#[tauri::command]
pub fn delete_user_sky_preset(name: String) -> Result<(), String> {
    let name = checked_name(&name)?;
    if let Some(dir) = find_preset(&presets_root()?, &name) {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use crate::sky::encode_sky_image;

    fn face(dir: &Path, key: &str, rgb: [u8; 3]) {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb(rgb)));
        fs::write(face_file(dir, key), encode_sky_image(&img)).unwrap();
    }

    fn thumb_pixel(dir: &Path) -> [u8; 3] {
        let img = image::open(dir.join("thumb.jpg")).unwrap().to_rgb8();
        let p = img.get_pixel(img.width() / 2, img.height() / 2);
        [p[0], p[1], p[2]]
    }

    #[test]
    fn the_preview_is_the_front_face_or_any_face() {
        let root = std::env::temp_dir().join("luna-user-sky-test");
        let _ = fs::remove_dir_all(&root);

        // all six faces: the front one (red) is shown
        let full = root.join("full");
        fs::create_dir_all(&full).unwrap();
        for key in FACE_KEYS {
            face(&full, key, if key == "ft" { [250, 10, 10] } else { [10, 10, 250] });
        }
        make_thumb(&full, &HashMap::new());
        let p = thumb_pixel(&full);
        assert!(p[0] > 200 && p[2] < 80, "expected red, got {p:?}");

        // some faces missing, and no front face: whichever one exists is shown
        let partial = root.join("partial");
        fs::create_dir_all(&partial).unwrap();
        face(&partial, "lf", [10, 10, 250]);
        make_thumb(&partial, &HashMap::new());
        let p = thumb_pixel(&partial);
        assert!(p[2] > 200 && p[0] < 80, "expected blue, got {p:?}");
        assert!(partial.join(THUMB_MARK).is_file());
    }

    #[test]
    fn other_dds_flavours_can_be_previewed() {
        // a 4x4 DXT5 image: 16-byte block = 8 bytes of alpha, then the BC1-style colour block
        let mut dds = vec![0u8; 128];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&4u32.to_le_bytes());
        dds[16..20].copy_from_slice(&4u32.to_le_bytes());
        dds[84..88].copy_from_slice(b"DXT5");
        let mut block = vec![0xFFu8; 8]; // alpha
        block.extend_from_slice(&0xF800u16.to_le_bytes()); // colour 0: pure red
        block.extend_from_slice(&0xF800u16.to_le_bytes());
        block.extend_from_slice(&[0, 0, 0, 0]); // every pixel uses colour 0
        dds.extend(block);
        let img = decode_bc1_dds(&dds).expect("DXT5 is previewable");
        assert_eq!(img.get_pixel(1, 1).0, [255, 0, 0]);
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    use std::io::Cursor;

    fn png_bytes(rgb: [u8; 3]) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(16, 16, image::Rgb(rgb)));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// An uncompressed 32-bit BGRA DDS, the way many tools save one.
    fn bgra_dds(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[0..4].copy_from_slice(b"DDS ");
        b[4..8].copy_from_slice(&124u32.to_le_bytes());
        b[12..16].copy_from_slice(&h.to_le_bytes());
        b[16..20].copy_from_slice(&w.to_le_bytes());
        b[76..80].copy_from_slice(&32u32.to_le_bytes());
        b[80..84].copy_from_slice(&0x41u32.to_le_bytes()); // RGB | ALPHAPIXELS
        b[88..92].copy_from_slice(&32u32.to_le_bytes());
        b[92..96].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        b[96..100].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        b[100..104].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        b[104..108].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        for _ in 0..(w * h) {
            b.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
        b
    }

    fn thumb_pixel(dir: &Path) -> [u8; 3] {
        let img = image::open(dir.join("thumb.jpg")).unwrap().to_rgb8();
        let p = img.get_pixel(img.width() / 2, img.height() / 2);
        [p[0], p[1], p[2]]
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() < 14)
    }

    #[test]
    fn a_face_stored_as_png_or_raw_dds_still_gets_a_preview() {
        let root = std::env::temp_dir().join(format!("luna-user-sky-formats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        // a ".tex" that is really PNG data
        let png = root.join("png");
        fs::create_dir_all(&png).unwrap();
        fs::write(face_file(&png, "ft"), png_bytes([30, 160, 40])).unwrap();
        make_thumb(&png, &HashMap::new());
        assert!(near(thumb_pixel(&png), [30, 160, 40]));

        // an uncompressed DDS
        let raw = root.join("raw");
        fs::create_dir_all(&raw).unwrap();
        fs::write(face_file(&raw, "ft"), bgra_dds(8, 8, [200, 60, 20])).unwrap();
        make_thumb(&raw, &HashMap::new());
        assert!(near(thumb_pixel(&raw), [200, 60, 20]));

        // the file that was picked (a .tex holding PNG) is read directly, even though what is
        // stored is something else
        let picked = root.join("picked");
        fs::create_dir_all(&picked).unwrap();
        fs::write(face_file(&picked, "ft"), b"not an image").unwrap();
        let source = root.join("picked-face.tex");
        fs::write(&source, png_bytes([10, 10, 240])).unwrap();
        let mut sources = HashMap::new();
        sources.insert("ft".to_string(), source.to_string_lossy().to_string());
        make_thumb(&picked, &sources);
        assert!(near(thumb_pixel(&picked), [10, 10, 240]));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_count_of_saved_skyboxes_counts_folders_only() {
        let root = std::env::temp_dir().join(format!("luna-user-sky-count-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a")).unwrap();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(root.join("stray.txt"), b"x").unwrap();
        assert_eq!(count_user_presets(&root), 2);
        assert_eq!(MAX_USER_PRESETS, 12);
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    fn store(root: &Path, name: &str) -> PathBuf {
        let dir = new_preset_dir(root);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(NAME_FILE), name).unwrap();
        fs::write(face_file(&dir, "ft"), b"tex").unwrap();
        dir
    }

    #[test]
    fn any_readable_name_is_accepted_and_junk_is_not() {
        for ok in ["Night: (v2)", "a/b\\c", "what?*\"<>|", "…emoji 🌙…", "  padded  ", "ends with dot.", "CON", "_disabled_x"] {
            assert!(checked_name(ok).is_ok(), "{ok} should be a fine name");
        }
        assert_eq!(checked_name("  padded  ").unwrap(), "padded");
        assert!(checked_name("   ").is_err());
        assert!(checked_name("two\nlines").is_err());
        assert!(checked_name(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(checked_name(&"x".repeat(MAX_NAME_CHARS)).is_ok());
    }

    #[test]
    fn names_with_awkward_characters_are_stored_and_found_under_plain_folders() {
        let root = std::env::temp_dir().join(format!("luna-user-sky-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let colon = store(&root, "Sky: (night) 1");
        let slashes = store(&root, "a/b\\c*?\"<>|");
        // saved by an older version: no name.txt, the folder is the name
        let legacy = root.join("Blue Illust Sky");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(face_file(&legacy, "ft"), b"tex").unwrap();

        // the folders themselves have plain names
        for dir in [&colon, &slashes] {
            let folder = dir.file_name().unwrap().to_string_lossy().to_string();
            assert!(folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{folder}");
        }
        assert_ne!(colon, slashes);

        let names: Vec<String> = list_in(&root).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names.len(), 3);
        for want in ["Sky: (night) 1", "a/b\\c*?\"<>|", "Blue Illust Sky"] {
            assert!(names.iter().any(|n| n == want), "{want} missing from {names:?}");
        }

        assert_eq!(find_preset(&root, "sky: (NIGHT) 1"), Some(colon.clone()));
        assert_eq!(find_preset(&root, "blue illust sky"), Some(legacy.clone()));
        assert_eq!(find_preset(&root, "nope"), None);
        assert_eq!(count_user_presets(&root), 3);
        let _ = fs::remove_dir_all(&root);
    }
}
