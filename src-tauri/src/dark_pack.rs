//! The dark textures pack: what it contains and how it is unpacked into a mod profile.
//!
//! This file knows nothing about Roblox or Tauri on purpose, so its rules (above all: the
//! pack must never touch the skybox) can be tested on their own.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path};

/// Where the textures live inside a Roblox version folder. The pack's files are laid out
/// relative to this folder, and the mod profile mirrors it.
pub(crate) const TEXTURES_DIR: &str = "PlatformContent/pc/textures";

/// The skybox lives inside the textures folder, in `sky`. Luna's own skyboxes are written
/// there, so the pack must never replace anything in it.
const PROTECTED_TOP_FOLDERS: [&str; 1] = ["sky"];

/// True if a path inside the pack (relative to the textures folder) must be left alone.
pub(crate) fn is_protected(relative: &str) -> bool {
    let normalized = relative.replace('\\', "/");
    let first = normalized
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    PROTECTED_TOP_FOLDERS.contains(&first.as_str())
}

/// Unpacks the pack into `<profile_dir>/PlatformContent/pc/textures/…`, skipping everything
/// protected. Returns how many files were written. Fails (and leaves nothing half-trusted:
/// the caller works in a staging folder) if the archive is damaged or holds no usable file.
pub(crate) fn write_profile(profile_dir: &Path, archive_bytes: &[u8]) -> Result<usize, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|e| format!("The dark textures pack is damaged: {e}"))?;
    let target_root = profile_dir.join(TEXTURES_DIR);
    let mut written = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        // enclosed_name() refuses "..", absolute paths and the like.
        let Some(inner) = entry.enclosed_name() else { continue };
        if inner.components().any(|c| !matches!(c, Component::Normal(_))) {
            continue;
        }
        let relative = inner.to_string_lossy().replace('\\', "/");
        if is_protected(&relative) {
            continue;
        }
        let dest = target_root.join(&inner);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        fs::write(&dest, bytes).map_err(|e| e.to_string())?;
        written += 1;
    }

    if written == 0 {
        return Err("The dark textures pack holds no files".into());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("luna-dark-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn the_sky_folder_is_protected_in_every_spelling() {
        for p in ["sky/diffuse.dds", "Sky/x.tex", "SKY/a/b.tex", "sky\\x.tex", "/sky/x"] {
            assert!(is_protected(p), "{p} must be protected");
        }
        for p in ["brick/diffuse.dds", "studs.dds", "skyline/x.dds", "water/sky/x.dds", "wood/sky.dds"] {
            assert!(!is_protected(p), "{p} must not be protected");
        }
    }

    #[test]
    fn writes_the_textures_and_never_the_sky() {
        let zip_bytes = make_zip(&[
            ("brick/diffuse.dds", b"b"),
            ("studs.dds", b"s"),
            ("sky/diffuse.dds", b"no"),
            ("sky/sky512_up.tex", b"no"),
            ("Sky/indoor512_bk.tex", b"no"),
            ("../evil.txt", b"no"),
        ]);
        let profile = temp("write");
        let n = write_profile(&profile, &zip_bytes).unwrap();
        assert_eq!(n, 2);
        let textures = profile.join(TEXTURES_DIR);
        assert_eq!(fs::read(textures.join("brick/diffuse.dds")).unwrap(), b"b");
        assert_eq!(fs::read(textures.join("studs.dds")).unwrap(), b"s");
        assert!(!textures.join("sky").exists(), "the sky folder must not be created at all");
        assert!(!profile.join("evil.txt").exists() && !profile.parent().unwrap().join("evil.txt").exists());
        let _ = fs::remove_dir_all(&profile);
    }

    #[test]
    fn an_empty_or_damaged_pack_is_an_error() {
        let profile = temp("bad");
        assert!(write_profile(&profile, b"not a zip").is_err());
        let only_sky = make_zip(&[("sky/a.tex", b"x")]);
        assert!(write_profile(&profile, &only_sky).is_err());
        let _ = fs::remove_dir_all(&profile);
    }
}
