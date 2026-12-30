//! Small opt-in extras, kept in their own file: programs started together with Roblox, and
//! closing Roblox when a game is left.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, process::Command};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Extras {
    pub apps: Vec<String>,
    pub close_on_leave: bool,
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("extras.json"))
}

fn load(app: &AppHandle) -> Extras {
    file(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_extras(app_handle: AppHandle) -> Extras {
    load(&app_handle)
}

#[tauri::command]
pub fn set_extras(app_handle: AppHandle, extras: Extras) -> Result<(), String> {
    let path = file(&app_handle)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let raw = serde_json::to_string_pretty(&extras).map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| e.to_string())
}

/// Starts the chosen programs, skipping those already running. A failure never stops the launch.
pub(crate) fn on_launch(app: &AppHandle) {
    let apps = load(app).apps;
    if apps.is_empty() {
        return;
    }
    let mut sys = sysinfo::System::new();
    sys.refresh_all();
    for path in apps.iter().map(PathBuf::from) {
        let Some(name) = path.file_name() else { continue };
        if sys.processes().values().any(|p| p.name().eq_ignore_ascii_case(name)) {
            continue;
        }
        let mut command = Command::new(&path);
        if let Some(dir) = path.parent() {
            command.current_dir(dir);
        }
        let _ = command.spawn();
    }
}

/// How long Roblox must go untouched after a game is left before it is closed.
const QUIET_SECONDS: u32 = 60;

/// Is the player using this Roblox: its window in front, and mouse or keyboard just moved?
#[cfg(windows)]
fn in_use(players: &[u32]) -> bool {
    #[repr(C)]
    struct LastInput {
        size: u32,
        time: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut std::ffi::c_void;
        fn GetWindowThreadProcessId(window: *mut std::ffi::c_void, pid: *mut u32) -> u32;
        fn GetLastInputInfo(info: *mut LastInput) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut pid = 0u32;
    let mut last = LastInput { size: std::mem::size_of::<LastInput>() as u32, time: 0 };
    // SAFETY: both pointers are to live locals of the layout Windows expects.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        players.contains(&pid) && GetLastInputInfo(&mut last) != 0 && GetTickCount().wrapping_sub(last.time) < 2_000
    }
}

#[cfg(not(windows))]
fn in_use(_players: &[u32]) -> bool {
    false
}

/// Called when a game is left. Roblox is closed only after it has gone untouched for a while,
/// so looking for the next game is never cut off.
pub(crate) fn on_leave(app: &AppHandle, rejoined: impl Fn() -> bool + Send + 'static) {
    if !load(app).close_on_leave {
        return;
    }
    std::thread::spawn(move || {
        let mut sys = sysinfo::System::new();
        let mut quiet = 0;
        while quiet < QUIET_SECONDS {
            std::thread::sleep(std::time::Duration::from_secs(1));
            sys.refresh_all();
            let players: Vec<u32> = sys
                .processes_by_exact_name(std::ffi::OsStr::new("RobloxPlayerBeta.exe"))
                .map(|p| p.pid().as_u32())
                .collect();
            if rejoined() || players.is_empty() {
                return;
            }
            quiet = if in_use(&players) { 0 } else { quiet + 1 };
        }
        for p in sys.processes_by_exact_name(std::ffi::OsStr::new("RobloxPlayerBeta.exe")) {
            p.kill();
        }
    });
}
