//! Dark textures: replaces Roblox's textures (`PlatformContent/pc/textures`) with a dark set,
//! and puts Roblox's own back on request.
//!
//! The pack is applied as an ordinary mod profile (`mods/dark-textures`), so it goes through
//! the same machinery as every other mod (mods.rs): each stock file it replaces is backed up
//! the first time it is touched, files the pack adds that Roblox doesn't have are remembered
//! as "created by Luna", Roblox's file check leaves them alone, and the pack follows Roblox
//! across updates. "Restore original" deletes the profile and runs that machinery at once, so
//! every stock file comes back from its backup and every file the pack added is removed:
//! no dark texture file is left in Roblox's folder, nor in Luna's mods folder.
//!
//! The pack never contains, and is never allowed to write, anything inside `textures/sky`:
//! that is where Roblox's skybox lives, and where Luna puts the skybox the person chose
//! (see dark_pack.rs).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::AppHandle;

use crate::dark_pack;
use crate::mods::{delete_profile_in, mods_root, profile_exists, sync_mods, walk_files};
use crate::paths::{latest_version_folder, luna_state_dir};

/// The mod profile the pack lives in. Hidden from the profile list in Settings: the Dark
/// textures panel owns it (renaming or switching it off there would leave the panel and the
/// files disagreeing).
pub(crate) const PROFILE: &str = "dark-textures";

/// The pack itself: the dark textures, without the skybox, as a zip.
const ARCHIVE: &[u8] = include_bytes!("../dark_textures/dark_textures.zip");

static BUSY: AtomicBool = AtomicBool::new(false);

/// True while the pack is being applied or removed. A launch waits for it: both rewrite the
/// same files.
pub(crate) fn is_busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

struct BusyGuard;

impl BusyGuard {
    fn take() -> Result<Self, String> {
        if BUSY.swap(true, Ordering::SeqCst) {
            Err("The textures are already being changed — wait a moment".to_string())
        } else {
            Ok(BusyGuard)
        }
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

#[derive(Serialize)]
pub struct DarkTexturesState {
    applied: bool,
}

#[derive(Serialize)]
pub struct DarkOutcome {
    /// Files of the pack that were written (apply) or stock files put back (restore).
    files: usize,
    /// The files are in Roblox's folder now. False when there is no Roblox on this PC yet:
    /// the pack is then kept and placed at the first launch.
    placed_now: bool,
}

/// What the Dark textures panel shows: whether the pack is switched on.
#[tauri::command]
pub fn get_dark_textures_state(app_handle: AppHandle) -> Result<DarkTexturesState, String> {
    let root = mods_root(&app_handle)?;
    Ok(DarkTexturesState { applied: root.join(PROFILE).is_dir() })
}

/// Refuses only while a launch is under way (it rewrites the same files). A Roblox that merely
/// sits in the tray after its game was closed does not stop anything: the texture files are
/// only a problem if Roblox really has them open, and that shows up as a write error (see
/// `explain`).
fn ensure_idle() -> Result<(), String> {
    if crate::launch::is_starting() {
        return Err("Roblox is starting — try again in a moment".to_string());
    }
    Ok(())
}

/// A write error, with — if Roblox is still running — what to do about it.
fn explain(error: String) -> String {
    match crate::cache::running_roblox(&mut sysinfo::System::new()) {
        Some((pid, _)) => format!(
            "{error}. Roblox is still running in the background (RobloxPlayerBeta.exe, PID {pid}) and may be holding the texture files: quit it from its tray icon, or end that process in Task Manager, then try again."
        ),
        None => error,
    }
}

/// Moves a folder; across volumes (or when the system refuses to rename) it is copied.
fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let copied = (|| -> Result<(), String> {
        for file in walk_files(from)? {
            let relative = file.strip_prefix(from).map_err(|e| e.to_string())?;
            let dest = to.join(relative);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(&file, &dest).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    match copied {
        Ok(()) => {
            let _ = fs::remove_dir_all(from);
            Ok(())
        }
        Err(e) => {
            // never leave a half-copied profile behind: it would be applied at the next launch
            let _ = fs::remove_dir_all(to);
            let _ = fs::remove_dir_all(from);
            Err(e)
        }
    }
}

fn staging_dir() -> Result<std::path::PathBuf, String> {
    Ok(luna_state_dir()?.join("dark-textures-staging"))
}

fn apply_blocking(app: &AppHandle) -> Result<DarkOutcome, String> {
    let _guard = BusyGuard::take()?;
    ensure_idle()?;

    let root = mods_root(app)?;
    // Unpacked next to the mods first and moved in whole, so a failed unpack can never leave
    // a half pack in `mods/` for a launch to apply.
    let staging = staging_dir()?;
    let _ = fs::remove_dir_all(&staging);
    let files = match dark_pack::write_profile(&staging, ARCHIVE) {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    if profile_exists(&root, PROFILE) {
        delete_profile_in(&root, PROFILE)?;
    }
    move_dir(&staging, &root.join(PROFILE))?;

    // Into Roblox's folder right now (backing up what it replaces), so the person doesn't
    // have to wonder whether it took. Without a Roblox on this PC it waits for the first launch.
    match latest_version_folder() {
        Ok(version_folder) => {
            sync_mods(app, &version_folder)
                .map_err(|e| format!("The dark textures are saved but could not be placed yet: {}. They are placed at the next launch.", explain(e)))?;
            Ok(DarkOutcome { files, placed_now: true })
        }
        Err(_) => Ok(DarkOutcome { files, placed_now: false }),
    }
}

fn restore_blocking(app: &AppHandle) -> Result<DarkOutcome, String> {
    let _guard = BusyGuard::take()?;
    ensure_idle()?;

    let root = mods_root(app)?;
    if let Ok(staging) = staging_dir() {
        let _ = fs::remove_dir_all(staging);
    }
    // The pack goes first (both its enabled and disabled forms), so nothing of it is left in
    // Luna's mods folder and the sync below no longer wants any of its files.
    if profile_exists(&root, PROFILE) {
        delete_profile_in(&root, PROFILE)?;
    }

    // The sync puts every stock file back from its backup and removes the files the pack
    // added. It runs even when no profile was found: a pack that was applied earlier and
    // lost its profile (deleted by hand) is still listed in the version's record and is
    // cleaned up here too.
    match latest_version_folder() {
        Ok(version_folder) => {
            let (_, restored) = sync_mods(app, &version_folder).map_err(|e| {
                format!("Couldn't put every original texture back: {}. Try again; whatever is left is also removed at the next launch.", explain(e))
            })?;
            Ok(DarkOutcome { files: restored, placed_now: true })
        }
        Err(_) => Ok(DarkOutcome { files: 0, placed_now: false }),
    }
}

/// "Apply dark textures".
#[tauri::command]
pub async fn apply_dark_textures(app_handle: AppHandle) -> Result<DarkOutcome, String> {
    tokio::task::spawn_blocking(move || apply_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

/// "Restore original textures".
#[tauri::command]
pub async fn restore_original_textures(app_handle: AppHandle) -> Result<DarkOutcome, String> {
    tokio::task::spawn_blocking(move || restore_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::{sync_profiles, walk_files};
    use std::io::{Cursor, Write};
    use std::path::PathBuf;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn fake_pack() -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("brick/diffuse.dds", "dark-brick"),
                ("studs.dds", "dark-studs"),
                ("wangIndex.dds", "dark-wang"), // a file Roblox's own install doesn't have
                ("sky/sky512_up.tex", "dark-sky"), // must never be written
                ("sky/diffuse.dds", "dark-sky-diffuse"),
            ] {
                w.start_file(name, opts).unwrap();
                w.write_all(data.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    /// Apply the pack next to a skybox the person chose, then restore: Roblox's own files are
    /// back, the file the pack added is gone, the skybox was never touched, and nothing dark
    /// is left anywhere in the version folder or in Luna's mods folder.
    #[test]
    fn apply_then_restore_leaves_nothing_dark_and_never_touches_the_skybox() {
        let base = std::env::temp_dir().join(format!("luna-dark-e2e-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let local = base.join("local");
        fs::create_dir_all(&local).unwrap();
        // Luna keeps its state (manifests, backups) under %LOCALAPPDATA%\Luna
        std::env::set_var("LOCALAPPDATA", &local);

        let version = base.join("Versions").join("version-test");
        let tex = version.join("PlatformContent/pc/textures");
        write(&tex.join("brick/diffuse.dds"), "stock-brick");
        write(&tex.join("studs.dds"), "stock-studs");
        write(&tex.join("sky/sky512_up.tex"), "stock-sky");

        let mods = base.join("mods");
        let my_sky = mods.join("custom-skybox");
        write(&my_sky.join("PlatformContent/pc/textures/sky/sky512_up.tex"), "MY-SKY");
        let dark = mods.join(PROFILE);
        let written = dark_pack::write_profile(&dark, &fake_pack()).unwrap();
        assert_eq!(written, 3, "the two sky entries are not unpacked");

        let profiles: Vec<PathBuf> = vec![my_sky.clone(), dark.clone()];
        let (applied, _) = sync_profiles(&profiles, &version).unwrap();
        assert!(applied >= 4);
        assert_eq!(read(&tex.join("brick/diffuse.dds")), "dark-brick");
        assert_eq!(read(&tex.join("studs.dds")), "dark-studs");
        assert_eq!(read(&tex.join("wangIndex.dds")), "dark-wang");
        assert_eq!(read(&tex.join("sky/sky512_up.tex")), "MY-SKY", "the person's skybox stays");

        // Applying twice changes nothing and must not back up the dark files as "stock".
        sync_profiles(&profiles, &version).unwrap();
        assert_eq!(read(&tex.join("brick/diffuse.dds")), "dark-brick");

        // Restore: the profile is deleted, then the sync runs.
        fs::remove_dir_all(&dark).unwrap();
        let (_, restored) = sync_profiles(&[my_sky.clone()], &version).unwrap();
        assert_eq!(restored, 3);
        assert_eq!(read(&tex.join("brick/diffuse.dds")), "stock-brick");
        assert_eq!(read(&tex.join("studs.dds")), "stock-studs");
        assert!(!tex.join("wangIndex.dds").exists(), "a file only the pack had is removed");
        assert_eq!(read(&tex.join("sky/sky512_up.tex")), "MY-SKY", "the skybox is still the person's");

        for file in walk_files(&base).unwrap() {
            let text = fs::read_to_string(&file).unwrap_or_default();
            assert!(!text.starts_with("dark-"), "dark file left behind: {}", file.display());
        }

        // Records of a Roblox version that is gone are swept; those of a version that is still
        // there are never touched.
        let state = local.join("Luna").join("state");
        write(&state.join("manifest-version-gone.json"), "{}");
        write(&state.join("backups/version-gone/PlatformContent/pc/textures/x.dds"), "stock");
        assert!(state.join("manifest-version-test.json").is_file());
        let present: std::collections::HashSet<String> = ["version-test".to_string()].into();
        crate::mods::forget_missing_versions(&present);
        assert!(!state.join("manifest-version-gone.json").exists());
        assert!(!state.join("backups/version-gone").exists());
        assert!(state.join("manifest-version-test.json").is_file(), "a present version keeps its record");

        let _ = fs::remove_dir_all(&base);
    }
}
