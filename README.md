# Luna

A Roblox client for Windows in the style of Bloxstrap / Voidstrap, built with Tauri 2, React, TypeScript and Rust.

```
pnpm install
pnpm tauri dev
```

## Features
- **Launcher**: Luna downloads and updates Roblox itself (MD5-checked) into `%LOCALAPPDATA%\Luna\Versions`, with version pinning, file verification and reinstall.
- **Accounts**: save several accounts on this PC, pick one to launch with, add notes, pin them, and see Robux and friend counts.
- **Look**: fonts, skyboxes (including saved sets), dark textures, themes and colour palettes.
- **FastFlags**: presets, a flag list and saved profiles. Roblox only honours locally set flags on its allowlist.
- **While playing**: window title and icon, a join card with the server location, server history, and Discord Rich Presence.
- **Games**: the most-played games, six per page; click one to join with the selected account.
- **Extras**: start up to five programs with Roblox, and optionally close Roblox after leaving a game and staying idle for 60 seconds.
- **Fleasion**: while it is running, Luna pauses Skybox, Font, Dark textures and file repair.

UI languages: English and Korean. `src/locales/en.ts` and `ko.ts` must have the same keys.

## Layout
- `src/`: React UI. `src-tauri/src/`: Rust backend.
- `bootstrap.rs` installs Roblox. `activity.rs` and `logparse.rs` follow the Roblox log; if Roblox changes its log format, fix the patterns there.
- `winbrand.rs` sets the window title and icon. `rpc.rs` is Discord (set `DISCORD_APP_ID`; art asset `luna` is the corner badge).
- `tools/genpal.py` generates `src/styles/palettes.css` and `src/palettes.ts`.
- `src/patchNotes.json` holds the in-app patch notes. Add an entry before releasing, or the build fails.

## Releasing
Updates are published through GitHub Releases. The header comment of `.github/workflows/release.yml` has the full steps. One-time setup:

```
npm run tauri signer generate -- -w %USERPROFILE%\.tauri\luna.key
node scripts/setup-updater.mjs OWNER/REPO
```

Each release:

```
git push origin HEAD
git tag v0.4.2
git push origin v0.4.2
```

The tag name becomes the build version. GitHub Actions builds, signs and publishes it.
