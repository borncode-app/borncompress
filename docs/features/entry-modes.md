# Entry Modes

> How users invoke the app: the WinUI 3 window (with trim), the console CLI, the right-click context menu, and the launch-only update check.

---

## Overview

GUI and CLI both use `borncompress-core`. The GUI is a single window whose content changes with
state (Idle / Trim / Working / Done). The right-click menu launches `BornCompress.exe <path>`,
which prefills the file and opens the Trim screen. The launch update check runs once when the GUI
opens: GitHub for the MSI build, Microsoft Store for the Store build.

## Context Snapshot

- `BornCompress.exe` (window subsystem) is the GUI; `BornCompress-cli.exe` (console subsystem) is the CLI
- `BornCompress.exe <path>` - GUI pre-filled on the Trim screen (used by Explorer)
- `BornCompress-cli.exe <path> [--yes] [--help] [--version]`
- Env: `BORNCOMPRESS_ENCODER=nvenc|x264` (legacy `BORNCODE_*` still accepted);
  `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1` (debug Store build only, for UI screenshots)
- Closing the window or pressing `Cancel` stops FFmpeg and deletes the partial output

## When to Read This

- Adding a new entry mode or changing arguments
- Working on context menu, drag-drop, trim or update behaviour

### Read With

- `docs/architecture/structure.md` [[docs/architecture/structure]]
- `docs/integrations/shell-extension.md` [[docs/integrations/shell-extension]]
- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]

## Mode 1: GUI Application

**Triggered by:** running `BornCompress.exe` with no arguments, Start Menu shortcut, or dropping a file onto the exe.

**Flow:**
1. `CompressApp::create` finds `ffmpeg.exe` (`find_ffmpeg`); if absent, shows `FFmpeg is missing`.
2. A background thread checks for an update once: GitHub Releases in the MSI build, Microsoft Store
   in the Store build (see Auto-update).
3. If a path argument was passed: prefill input, default output, and open the Trim screen.
4. Empty state: `Choose video` (native Open dialog with the video filter) or drop a file anywhere in the window.
5. Selecting a file fills `Video`, `Save to` (`{stem}_compressed_19mb.mp4` next to the source, or in the folder last picked through Save to), `Trim` (`Full video` by default), and `Compress to ~19MB`. Picking another file clears the trim but keeps the remembered output folder.
6. **Trim** opens the Trim screen: video playback, a track with start/end handles (0.1 s steps) and playhead, mute and preview volume (remembered in `settings.json`), `Apply` / `Cancel` / `Reset`. Apply stores the range and returns to the selected state; the row shows e.g. `0:02.0 to 0:06.0` / `4.0 s`.
7. `Compress to ~19MB` probes, builds the plan (with `-ss`/`-t` when trimmed), copies/remuxes untrimmed files up to 19 MB, or starts FFmpeg.
8. Over 5 minutes of the **selected clip**: `ContentDialog` asks first; `Cancel` returns to the form.
9. Working: indeterminate → percentage + bar, `Cancel` / `Cancelling…`.
10. Done: filename, size, `Copy` (`CF_HDROP` file list, so Ctrl+V in Discord attaches the video), `Open video` (ShellExecuteW), `Show in folder` (`explorer.exe /select,"<path>"`), `Compress another`.
11. Errors show an `InfoBar` + collapsed `Details`.
12. Picking a path in the Save dialog remembers its folder in `%APPDATA%\BornCompress\settings.json`; later inputs and launches default there while the folder exists (a missing folder falls back next to the source). `Same folder as the video` (`save_beside_video`) saves next to each source instead and disables `Change`; the remembered folder is kept and used again when it is unchecked. Changing the checkbox resets the output name to the default.

**Key files:** `native/crates/gui/src/main.rs`, `native/crates/core/src/lib.rs`

## Mode 2: CLI

**Triggered by:** `BornCompress-cli.exe <path> [--yes]`.

1. `--help` prints usage (exit 1 without a path); `--version` prints `BornCompress 1.5.15`.
2. Find FFmpeg; missing → `FFmpeg not found`, exit 1.
3. Default output `{stem}_compressed_19mb.mp4` next to the input.
4. Full-length file ≤ 19 MB and copy/remux succeeds → `OK (copied, no re-encode): …`, exit 0.
5. Probe duration, detect encoder, build command (`trim = None`); too long/invalid → `ERR: …`, exit 2.
6. Low bitrate (< 64 kbps) → `[Warning] Very low video bitrate: … kbps`.
7. Over 5 minutes: `--yes` skips; terminal prompts `[y/N]`; non-interactive without `--yes` prints
   `Video is … long; pass --yes to compress it without prompting.` and exits 1.
8. Print `Encoder: NVENC` / `Encoder: x264`.
9. Success `OK: {path} ({size_mb:.2} MB)` exit 0; failure `ERR: …` exit 2.

Trimming is **GUI-only** for now (no CLI trim flags). The CLI shows no dialogs or message boxes.

**Key files:** `native/crates/cli/src/main.rs`

## Mode 3: Right-Click Context Menu

**Modern Windows 11 menu (sparse MSIX package, installed by the MSI):**
1. `shell_extension/build_msix.ps1` compiles the C++ `IExplorerCommand` DLL and packs/signs a sparse MSIX (manifest + logos only, ~19 KB).
2. `AppxManifest.xml` lists only video extensions (no `*`); `GetState()` hides the command unless every selected item is a video.
3. On click, `FindAppExe()` reads `InstallDir` from `HKLM` then `HKCU\Software\BornCompress`, falls back to `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`; it asks the desktop Explorer to run `BornCompress.exe "<file>"` (fallback: `ShellExecuteW`), which opens the Trim screen for that clip. Starting from Explorer keeps the app out of the package identity, so the taskbar shows the window icon.

**Installer registration:**
- The MSI (per-machine, UAC) installs app + `CompressVideoExtension.dll` + `shell\` to `C:\Program Files\BornCompress`.
- `TrustShell` trusts `BornCompressShell.cer` in `LocalMachine\TrustedPeople`; `RegisterShell` registers the sparse package for the user with `Add-AppxPackage -ExternalLocation` and removes the old HKCU registry menu fallback.
- Uninstall runs `UnregisterShell` (`Remove-AppxPackage`) and `UntrustShell` (`certutil -delstore`). On Windows 10 the MSI writes a registry command instead of registering the package; see [[docs/integrations/shell-extension]].

**Key files:** `shell_extension/CompressVideoExtension.cpp`, `shell_extension/AppxManifest.xml`, `installer/BornCompress.wxs`, `installer/shell/*.ps1`

## Auto-update (launch only)

- Triggered once in `CompressApp::create`; never polled periodically and not run by the CLI.
- The build chooses the update source: the MSI build uses GitHub Releases; the Store build
  (`Cargo.toml` `store` feature) uses Microsoft Store package updates only. The Store build
  contains no GitHub update check/download, no `msiexec` update path, no star count and no
  `--update-failed` handling.

### MSI / GitHub build

- Request: `GET https://github.com/borncode-app/borncompress/releases/latest/download/latest.json`
  with `User-Agent: BornCompress/1.5.15`. This is a plain download, so it doesn't use the API limit.
- If `latest.json` can't be read: `GET https://api.github.com/repos/borncode-app/borncompress/releases/latest`,
  then its `latest.json` or `.msi` asset.
- If the manifest `version` is newer than `CARGO_PKG_VERSION`: banner `Version X.Y.Z is available`
  with `Install update` and `Later`, on every screen except while compressing. The right-click menu opens
  straight into Trim, so the banner has to show there too.
- `Install update` downloads `msi_url` via WinHTTP to `%TEMP%\BornCompressUpdate\BornCompress-Setup.msi`,
  verifies size + SHA-256 against `latest.json`, then starts the installer and closes the window.
- `install_update` copies `BornCompress-cli.exe` to `%TEMP%\BornCompressUpdate\BornCompress-update.exe`, so it
  does not lock the install folder, and runs it as `--install-update <msi> <app>`. It runs
  `msiexec /i <msi> /passive /norestart` and waits. If the copy can't start, msiexec runs directly.
- Success: the MSI starts `BornCompress.exe --updated`, which shows `Updated to X.Y.Z`. The MSI does this
  because the running version is the old one, so it also works for updates from 1.5.6 and older per-machine
  versions.
- Failure or refused permission: the helper starts `BornCompress.exe --update-failed=<msiexec code>`, which
  shows `Couldn't install the update` with the code under `Details`. Exit codes 0, 1641 and 3010 are success.
- In both cases the app raises its window once, without taking the focus: Windows leaves a window opened by a
  background process behind the current one.
- Offline, draft/prerelease, or neither source readable: silently ignored.
- The star count of the GitHub link uses `stars` from `GET https://borncode.app/api/downloads` (website repository, asks GitHub every 15 minutes), then `GET https://api.github.com/repos/borncode-app/borncompress`,
  at most every 6 hours. GitHub allows 60 anonymous requests an hour per IP address, shared with the update check's fallback.
- `BORNCOMPRESS_UPDATE_FEED` overrides the `latest.json` URL for QA/testing and turns the API fallback off.

### Microsoft Store build

- Launch check: `create` asks the UI thread for the window handle, then a worker thread initializes
  COM, calls `StoreContext.GetDefault()` and
  `GetAppAndOptionalStorePackageUpdatesAsync()` with a 10-second timeout. All failures, including
  offline, missing Store install or package identity, API errors and timeout, are silent. The UI
  never blocks. The Store rate-limits this API (one check per 30 minutes, ten per 24 hours); the
  launch-only call fits.
- When the Store returns updates, the banner shows `Update available` with `Install update` and
  `Later` on the same screens as the GitHub banner. No version number is shown because the Store
  update API does not expose the target version. The banner is hidden while compressing and trim
  export (`Screen::Working`); `InstallUpdate` also checks `may_start_update` before starting.
- `Install update` runs on the UI thread: it associates the window through
  `IInitializeWithWindow`, calls `RegisterApplicationRestart("--updated", RESTART_NO_CRASH |
  RESTART_NO_HANG)`, and calls `RequestDownloadAndInstallStorePackageUpdatesAsync` with the pending
  updates. Windows shows the download and install permission dialogs. Progress from
  `StorePackageUpdateStatus.PackageDownloadProgress` (0.0–0.8 download, 0.8–1.0 install) is
  clamped, rounded and shown in the existing `Downloading update… NN%` progress UI.
- Outcomes: `Completed` closes the window; if Windows closes the app to install an update that needs
  a restart, it reopens the updated app with `--updated` (shows `Updated to X.Y.Z`). `Canceled`
  (including declining either Windows consent dialog) returns to the `Update available` banner and
  keeps the pending updates for a retry. Low battery,
  Wi-Fi recommended/required, other errors and unexpected states clear the pending update and show
  the InfoBar `Couldn't install the update` with `Check your connection, or update from the
  Microsoft Store.` and the state-specific reason under `Details`.
- Restart registration follows Microsoft's documented behavior: the app is restarted
  automatically when an update requires it, but the system only restarts an app that has been
  running for at least 60 seconds.
- Debug builds with `--features store` support
  `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1` (`available`/`simulate` also work; legacy
  `BORNCODE_STORE_UPDATE_SIMULATE`) to show `Update available` without the Store API. Clicking
  `Install update` plays short fake progress and returns to the banner. The variable is compiled
  out of release builds.
- The notice first ships in 1.6.0, so it cannot announce 1.6.0 itself: it first helps when the
  Store release after 1.6.0 is available, prompting users on 1.6.0 to update.

## File Selection

### GUI
- Input filter: `*.mp4;*.mkv;*.avi;*.mov;*.webm;*.m4v;*.wmv;*.flv;*.ts;*.mts;*.m2ts;*.mpg;*.mpeg;*.3gp;*.ogv` plus All files.
- Output naming: `{stem}_compressed_19mb.mp4` in the input folder or the folder last picked through Save to, with `_2`, `_3` added while that name is taken (checked again when compression starts); Save dialog normalizes the extension to `.mp4`.
- Drag-drop accepts the first dropped file; ignored while not Idle.

### CLI / context menu
- Any path FFmpeg can read; output is `{stem}_compressed_19mb.mp4` next to the input (the CLI ignores the GUI's remembered Save-to folder).

## Supported Video Formats

| Format | Extension |
|--------|-----------|
| MPEG-4 | `.mp4` `.m4v` |
| Matroska | `.mkv` |
| AVI | `.avi` |
| QuickTime | `.mov` |
| WebM | `.webm` |
| Others | `.wmv` `.flv` `.ts` `.mts` `.m2ts` `.mpg` `.mpeg` `.3gp` `.ogv` |

Output is always `.mp4`.

## Troubleshooting

### "FFmpeg is missing"

Place `ffmpeg.exe` beside `BornCompress.exe` (the MSI installs it) or make it available on `PATH`.
See [[docs/integrations/ffmpeg]].

### Update banner never appears

MSI build: check the repo has a non-draft, non-prerelease GitHub Release newer than the app
version with a `latest.json` asset (or an `.msi` asset as fallback). The release workflow creates
both.

Store build: the banner appears only when Microsoft Store reports an update for the installed
package (after publishing there can be a delay before it is recognized). Any Store/API/package
identity failure, or being offline, is silently ignored. For UI testing without a Store update,
run a debug build with `--features store` and `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1`.

### Context menu not appearing

See [[docs/integrations/shell-extension]]. Common causes: the package or certificate is missing
(reinstall the MSI), an old legacy `HKLM` key from the Inno Setup build is still present, or
Explorer needs a restart after a manual registration.

---

Related: [[docs/architecture/structure]] | [[docs/features/compression-workflow]] | [[docs/integrations/shell-extension]]
