# Build and Release

> Build the Rust app, stage a lean `dist\`, build the per-machine MSI with its context menu package, and publish a release.

---

## Prerequisites

| Tool | Purpose |
| --- | --- |
| Rust 1.95+ (`x86_64-pc-windows-msvc`) | Builds `BornCompress.exe`, `BornCompress-cli.exe`, tests, bench |
| Visual Studio Build Tools (MSVC cl.exe + linker, located via `vswhere`) | Link Rust binaries and compile `CompressVideoExtension.dll` |
| Windows SDK (`rc.exe`, `MakeAppx.exe`, `SignTool.exe`) | Embed the app icon/version; pack and sign the sparse context-menu package |
| `ffmpeg.exe` in repo root | Copied to `dist\` and bundled in the MSI (no ffprobe) |
| PowerShell 5.1+ | `native\package.ps1`, `installer\build-msi.ps1`, `shell_extension\build_msix.ps1` |
| Inno Setup | **No longer used** (replaced by MSI) |

Pinned preview crates: `windows-reactor`, `windows-pickers`, `windows-sys` all `=0.101.0`. Upgrade
deliberately and rerun the UI checklist.

## 1. Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
```

43 tests: 23 core unit (bitrate, target/output name, settings, trim command, duration parsing, 43 recorded
`parse_ffmpeg_time` cases, copy/cleanup, update manifest/version + local WinHTTP check/download), 12 core
integration tests with `fake-ffmpeg`, 5 GUI unit tests, 3 CLI argument tests.

## 2. Stage the app (`native\package.ps1`)

```powershell
.\native\package.ps1
```

- Runs `cargo build --release --workspace` unless `-SkipBuild`.
- Recreates `dist\` with 39 files:
  - `BornCompress.exe`, `BornCompress-cli.exe`
  - self-contained Windows App Runtime files staged by `windows-reactor-setup`, pruned to keep only
    `en-us` locale files and `Microsoft.UI.Xaml` assets; `Microsoft.Web.WebView2.Core.dll` dropped
  - `assets\brand\borncompress.ico`
  - `ffmpeg.exe` only (no `ffprobe.exe`)
- Excludes `*.pdb`, `*.d`, `*.rlib`, `fake-ffmpeg.exe`, `encode-bench.exe` and other `.exe` files.
- Current output: **39 files, ~163.6 MB** (FFmpeg 9.1 is ~105.5 MiB; runtime + apps ~58 MB).
- `.cargo\config.toml` links the C runtime statically (`+crt-static`), because Windows does not ship
  `VCRUNTIME140.dll` and the MSI does not install it. `package.ps1` stops if an exe still needs it. Cargo
  reads this file from the current directory upwards, so build from inside the repository.
- `native\crates\gui\build.rs` delay-loads `api-ms-win-appmodel-runtime-l1-1-5.dll`. `windows-reactor` imports
  two functions from it that Windows 10 does not have, and a normal import stops the exe from starting there.
- `native\crates\gui\build.rs` embeds the BornCompress icon and version (`1.5.15.0`, read from
  `CARGO_PKG_VERSION`) via `rc.exe`; warns and skips if `rc.exe` is absent.

## 3. Build the MSI (`installer\build-msi.ps1`)

```powershell
.\installer\build-msi.ps1
```

- Reads the version from `native\Cargo.toml` (`1.5.15`) or takes `-Version`.
- Calls `native\package.ps1` if `dist\BornCompress.exe` is missing (`-SkipPackage` to forbid).
- Downloads WiX Toolset 3.11 binaries to `installer\.tools\wix311` on first use (pinned SHA-256
  `2C1888D5D1DBA377FC7FA14444CF556963747FF9A0A289A3599CF09DA03B9E2E`).
- Copies `installer\licenses\FFMPEG-COPYING.GPLv2.txt` and `installer\licenses\THIRD-PARTY-NOTICES.txt`
  into `$DistDir`, so both install next to `ffmpeg.exe`.
- Calls `shell_extension\build_msix.ps1 -Version` unless `-ShellStageDir <dir>` is passed (reuses an
  already built and signed shell stage for local verification):
  - compiles `CompressVideoExtension.dll` (`build_cpp.bat` locates MSVC via `vswhere`, static `/MT`)
  - creates/reuses a self-signed `CN=DiscordVideoCompressor` certificate (`.pfx`/`.cer` are gitignored)
  - stages only `AppxManifest.xml` + logos and packs a ~19 KB sparse package (`MakeAppx /nv`)
  - signs it with `SignTool` (`/fd SHA256`)
- Stages `installer\out\shell`: `CompressVideoExtension.dll` (goes to the app root),
  `BornCompressShell.msix`, `BornCompressShell.cer`, `register-shell.ps1`,
  `unregister-shell.ps1`, `trust-shell.ps1`, `untrust-shell.ps1`, `remove-per-user.ps1`.
- Generates `installer\out\Files.wxs` (deterministic IDs, one component per file plus the root
  shell DLL and the `shell\` folder) and compiles `installer\BornCompress.wxs` + `Ui.wxs`.
- Output: `installer\out\BornCompress-Setup.msi` (**~49.4 MB**, embedded CAB, mszip; **49 files**
  installed, including the two FFmpeg license/notice files).
- Per-machine MSI (`InstallScope=perMachine`, `Platform=x64`; Windows shows UAC):
  - installs to `C:\Program Files\BornCompress`
  - All Users Start Menu shortcut and Public Desktop shortcut `BornCompress`
  - standard uninstall entry in *Settings > Apps > Installed apps* (also `Repair` / `Uninstall` in
    the installer maintenance page)
  - `HKLM\Software\BornCompress\InstallDir`; `FindAppExe()` checks it before HKCU and falls back to
    `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`
  - the PowerShell scripts run through `WixQuietExec64` (`WixUtilExtension`), so no console window opens and
    their output goes to the MSI log. Starting `powershell.exe` directly flashes a window even with
    `-WindowStyle Hidden`
  - custom actions after the files are written and any older version is removed:
    - `TrustShell` (deferred, no impersonation/SYSTEM): `certutil -f -addstore TrustedPeople` for
      `BornCompressShell.cer` in the machine TrustedPeople store, then drops certificates of earlier builds
    - `RegisterShell` (deferred, impersonated user): removes an old package, then on Windows 11 runs
      `Add-AppxPackage -Path <msix> -ExternalLocation "C:\Program Files\BornCompress"`, and removes
      the old HKCU menu-key fallback
    - `RemovePerUser` (immediate, user, after `InstallFinalize`; the script hands over to a hidden copy of itself so setup does not wait): uninstalls per-user
      1.4.1 and older, which `MajorUpgrade` skips, then deletes shortcuts that pointed at that copy
    - uninstall runs `UnregisterShell` (`Remove-AppxPackage`) then `UntrustShell`
      (`certutil -delstore TrustedPeople <thumbprint>`); both are skipped when a newer version is upgrading
  - `RemoveFolder` entries for the install dir and every subfolder so uninstall leaves nothing
  - removes old HKCU `*` menu keys on install
  - installer UI: own dialogs in `installer\Ui.wxs` over `installer\assets\hero.bmp`; rerun
    `installer\make-art.ps1` if the logo changes
  - `MajorUpgrade Schedule="afterInstallExecute"`: an update writes the new files over the old ones and then
    removes the old product, in one transaction. A failure restores the old version. The WiX default removes
    the old version before the transaction starts, so a failure left no app at all
  - `REINSTALLMODE=amus`: writes every file. The default skips unversioned files such as `ffmpeg.exe` when
    their timestamps look edited, which happens after any remove-and-reinstall, and never replaces a
    runtime DLL with an older one
  - `AllowSameVersionUpgrades`: a rebuilt MSI with the same version replaces the installed copy
  - `ReopenApp` runs last, after an upgrade with `/passive` (`UILevel = 3`), and starts
    `BornCompress.exe --updated`. The full installer has its own `Open BornCompress` button
  - `MSIFASTINSTALL=3`: no restore point, so a fresh install takes about 2 s instead of 10 s
- Light suppresses `ICE38`, `ICE40` (`REINSTALLMODE` is set on purpose), `ICE91`, `ICE61`; `ICE64` is NOT suppressed - directories are listed in
  `RemoveFolder`.
- Verified (elevated `msiexec /i ... /passive`, UAC accepted):
  - installs 47 files to `C:\Program Files\BornCompress`, creates Public Desktop + All Users Start
    Menu shortcuts, trusts the package cert in `LocalMachine\TrustedPeople`, registers sparse
    package `1.5.6.0`, and the Windows 11 right-click menu shows **Compress to ~19MB**
  - upgrading over a per-user 1.4.1 install leaves one copy, one set of shortcuts and one uninstall entry
  - 1.5.5 to 1.5.6, 1.4.2 to 1.5.6 and 1.5.6 to a newer build: all 47 files match the new build, with one
    uninstall entry, one certificate, working shortcuts and menu, and settings kept
  - a failure while copying or at the very end restores every file, the menu and the certificate. Exception:
    1.5.5 and older remove their own menu when upgraded, so a failure in the last step over them restores the
    app but leaves the new menu package
  - uninstall removes app folder, shortcuts, package, certificate and registry keys
  - `msiexec /a` extracts the staged file list (no ffprobe, no extra executables, only `en-us` locale)
- MSI size is dominated by `ffmpeg.exe`; `ffprobe.exe` (another ~98 MB) and 85 unused locale folders
  were removed from the payload.

## 4. Releasing (auto-update hook)

`.github/workflows/release.yml` runs on tags `v*`:

1. Verify the tag `vX.Y.Z` matches `[workspace.package].version` in `native/Cargo.toml`.
2. Download pinned FFmpeg 9.1 essentials (`ffmpeg-9.1-essentials_build.zip`, SHA-256
   `B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD`) from the
   `GyanD/codexffmpeg` GitHub release and copy `ffmpeg.exe` to the repo root.
   Before any packaging, the workflow verifies the binary against the bundled notices:
   `ffmpeg.exe -L` must report the GNU General Public License version 2 or later (not version 3),
   and `ffmpeg.exe -hide_banner -version` must report FFmpeg 9.1 with `--enable-gpl`,
   `--enable-libx264`, `--enable-libdav1d`, `--enable-zlib`, `--enable-ffnvcodec` and
   `--enable-nvenc` and without `--enable-version3`; both notice files must exist. The stock GPL v3
   essentials download currently fails this check, so no package is built until the lean switch
   lands (see the blocker below).
3. `cargo test --workspace` -> `native\package.ps1` -> `installer\build-msi.ps1 -SkipPackage`.
   The workflow runner has MSVC and the Windows SDK, so the C++ shell DLL and sparse package are
   built/signed with a fresh self-signed cert each run.
4. Generate `installer\out\latest.json`:
   ```json
   {"version":"1.5.15","tag":"v1.5.15","msi_url":"https://github.com/borncode-app/borncompress/releases/download/v1.5.15/BornCompress-Setup.msi","sha256":"…","size":47800000}
   ```
5. Attest the MSI with `actions/attest` (pinned to a commit), which records that this workflow built it from
   the tagged commit. Check with `gh attestation verify <msi> -R borncode-app/borncompress`. 1.5.14 and older
   have no attestation.
6. Create the GitHub Release if missing (`gh release create`, generated notes) and upload
   `BornCompress-Setup.msi` + `latest.json` (`gh release upload --clobber`).

The app reads `https://github.com/borncode-app/borncompress/releases/latest/download/latest.json`
on launch (falls back to the release API: `latest.json`, then tag + any `.msi` asset), compares versions,
downloads and SHA-256-verifies the MSI, runs `msiexec /i <msi> /passive /norestart` through a helper, and closes. The MSI reopens the app after a
successful update; the helper reopens it after a failed one. Because
the MSI is per-machine, Windows shows the administrator permission prompt for the update.

Release steps for maintainers:

```powershell
# 0. once per clone: git config core.hooksPath .githooks
# 1. git fetch --tags; the new version follows the newest published tag, not the local files
# 2. bump native/Cargo.toml, shell_extension/AppxManifest.xml, AGENTS.md and CLAUDE.md
# 3. record the version under Versioning below and in a decisions.md heading ending in (X.Y.Z)
git commit -am "chore: release v1.5.15"
git tag v1.5.15
git push origin main --tags
```

## Before the next release: lean FFmpeg, preflight blocker and corresponding source

The installed `FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt` describe the lean GPL v2+
FFmpeg build from `tools/lean-ffmpeg/`. `.github/workflows/release.yml` still downloads the stock
GPL v3 FFmpeg 9.1 essentials build. Its new preflight step (`ffmpeg -L` must report GPL version 2 or
later; `ffmpeg -version` must report FFmpeg 9.1 with the libraries in the notices) rejects that
binary before packaging. The release switch and the corresponding-source attachments must land
before the next release.

Corresponding source checklist for the lean build (attach these to the GitHub Release at the release
tag):

- [ ] `tools/lean-ffmpeg/build.sh` and `tools/lean-ffmpeg/Dockerfile` as of the release tag, with
      the other build inputs in `tools/lean-ffmpeg/` (`THIRD-PARTY.md`, `make-notices.py`,
      `notice-sources.txt`)
- [ ] FFmpeg 9.1: https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
      (SHA-256 `1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433`)
- [ ] x264 commit `31e19f92f00c7003fa115047ce50978bc98c3a0d`:
      https://github.com/mirror/x264/archive/31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz
      (SHA-256 `d053c9d86988d6bc78237ca5205865c5ddf99c98ef4cd9927eec8f6d388f6dd9`)
- [ ] dav1d 1.5.5 commit `6c7bee685677fd997a431302be4fea8ea4017606`:
      https://github.com/videolan/dav1d/archive/6c7bee685677fd997a431302be4fea8ea4017606.tar.gz
      (SHA-256 `725d0ebe5bd19316aaaeee84a170b0f6f3930fc7cf53fa0c5bbe3c86ba1c2b15`)
- [ ] zlib 1.3.2 commit `da607da739fa6047df13e66a2af6b8bec7c2a498`:
      https://github.com/madler/zlib/archive/da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz
      (SHA-256 `b9258cf6254e7f7c37f1cd61dba943a1c5ea3cff5718c789834dac359094f5f7`)
- [ ] nv-codec-headers commit `88fee5c37318c991a8762d423530f91681e32e3a`:
      https://github.com/FFmpeg/nv-codec-headers/archive/88fee5c37318c991a8762d423530f91681e32e3a.tar.gz
      (SHA-256 `a5f838f82e6208505102c2ce257673288846b18092f1f66368340b1338cd93f4`)
- [ ] MinGW runtime source packages from the pinned `snapshot.debian.org` timestamp
      `20261218T000000Z` (paths checked HTTP 200 at that snapshot; the archives themselves were not
      downloaded or hashed):
      - GCC 14.2.0 / `gcc-14` `14.2.0-19`, which builds libgcc:
        http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0.orig.tar.gz
        and
        http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0-19.debian.tar.xz
      - `gcc-mingw-w64` `27` packaging source:
        http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-mingw-w64/gcc-mingw-w64_27.tar.xz
      - `mingw-w64` `12.0.0-5` CRT source:
        http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0.orig.tar.bz2
        and
        http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0-5.debian.tar.xz

## 5. Windows 11 modern context menu (MSIX)

```powershell
# elevated PowerShell: trusts the cert in LocalMachine\TrustedPeople for manual testing
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install -RestartExplorer
```

- `shell_extension\AppxManifest.xml` is a **sparse package** manifest:
  `uap10:AllowExternalContent=true`, `uap10:RuntimeBehavior=win32App`,
  `uap10:TrustLevel=mediumIL`, capabilities `runFullTrust` + `unvirtualizedResources`.
  It lists only video extensions (no `*`); `GetState()` hides the command unless every selected
  item is a video.
- `MakeAppx /nv` packs only `AppxManifest.xml` + `Assets\Square150x150Logo.png` +
  `Assets\Square44x44Logo.png` (~19 KB); `BornCompress.exe` and `CompressVideoExtension.dll` come
  from the external install folder (`C:\Program Files\BornCompress`).
- `FindAppExe()` reads `InstallDir` from `HKLM` then `HKCU\Software\BornCompress`, then falls back to
  `%LOCALAPPDATA%\BornCompress\BornCompress.exe` and `C:\Program Files\BornCompress\BornCompress.exe`.
  On click it runs `BornCompress.exe "<file>"`, which opens the Trim screen for that clip.
- The extension starts the app through the desktop Explorer (`LaunchFromExplorer`), because children of
  the packaged COM surrogate inherit its package identity and get a gray placeholder taskbar icon.
- `AppxManifest.xml` version is `1.5.15.0`; bump it with each release. Built artifacts
  (`staging/`, `.msix`, `mapping.txt`, certs) are gitignored.
- The installed helpers under `shell\` are `register-shell.ps1`, `unregister-shell.ps1`,
  `trust-shell.ps1`, `untrust-shell.ps1` (deferred custom actions) and `remove-per-user.ps1`.
  `register.reg`/`unregister.reg` no longer exist.

## Release Checklist

- [ ] **Release blocker:** the bundled `ffmpeg.exe` passes the release preflight (`-L` reports GPL version 2 or later; `-version` reports FFmpeg 9.1 with the configuration flags in the notices), the lean switch has landed, and the corresponding-source checklist above (including `tools/lean-ffmpeg/build.sh` and `Dockerfile` at the release tag) is attached to the release
- [ ] `cargo test --workspace --manifest-path native\Cargo.toml` passes
- [ ] `cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml` is clean
- [ ] `.\native\package.ps1` succeeds (expect 39 files, ~163.6 MB)
- [ ] `.\installer\build-msi.ps1` succeeds (~49.4 MB, 49 files installed); elevated install/uninstall is clean; click through install, maintenance and uninstall
- [ ] Smoke test `dist\BornCompress.exe` (empty, pick/drop, trim + apply + compress to ~19MB, Save to remembered across restart, copy path, Done `Show in folder` selects the output in its real folder even when the path has spaces, cancel, close mid-encode, long warning, error details, light/dark, update banner with local feed)
- [ ] Smoke test `dist\BornCompress-cli.exe` (copy path, encode, `--yes`, `--version`, error codes)
- [ ] `cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench` if encoding changed
- [ ] MSIX version bumped with the app; elevated install trusts the cert, registers the sparse package, the Windows 11 right-click menu shows **Compress to ~19MB**, and clicking it opens Trim with the BornCompress icon in the taskbar (no gray placeholder)
- [ ] README/DESIGN screenshots refreshed if the UI changed
- [ ] Tag `vX.Y.Z` equal to `Cargo.toml` version; release workflow publishes MSI + latest.json
- [ ] Scan the MSI downloaded from the GitHub Release (not a local build) on virustotal.com; add the real result, link and screenshot to the release notes, including any detections. README holds only the steps, no per-version results

## Release hooks

`scripts/check-release.ps1` compares the repository with the tags on GitHub.

- `.githooks/pre-commit` rejects a commit when `main` is behind `origin/main`, when the version is older
  than the newest published tag, when the version differs between `Cargo.toml`, `Cargo.lock`,
  `AppxManifest.xml`, `AGENTS.md` and `CLAUDE.md`, or when the version has no entry under Versioning
  and in `decisions.md`. Offline, it compares with local tags.
- `.githooks/pre-push` runs the same checks on the tagged commit, and requires the tag to match the version
  and be newer than every published tag.

## Versioning

`1.5.15` - The app icon fills its space, so it is as large as its neighbours in the right-click menu.

`1.5.14` - Compressing the same video again no longer replaces the earlier result; the new file ends in `_2`, `_3` and so on.

`1.5.13` - Runs on Windows 10, where `Compress to ~19MB` sits below `Play` in the right-click menu. The star count comes
from borncode.app, so GitHub's request limit no longer hides it.

`1.5.12` - Fast mode is gone, and `Feedback` in the bottom row opens a form that needs no account.

`1.5.11` - Trim: `Space` or a click on the video plays and pauses, the playhead shows its time, and it stays in
place while a handle is dragged, which snaps to it. The Trim screen also shows a new version, so people who only
use the right-click menu see it.
`1.5.10` - The GitHub repository is now `borncode-app/borncompress`; the app's link, star count and update check use
the new name. Versions up to 1.5.9 reach it through GitHub's redirect. The update check reads `latest.json`
directly, so it still works when the IP address has used up its 60 GitHub API requests an hour.
`1.5.9` - `Copy` on the Done screen puts the video on the clipboard for pasting into Discord. `Same folder as the video` saves next to the original instead of the remembered folder.
`1.5.8` - The main window links to the GitHub repository and shows its star count at the bottom right.
Includes everything from 1.5.7.
`1.5.7` - Not published. The app reopens after an update and shows `Updated to X.Y.Z`, or `Couldn't install the update` if
setup failed or permission was refused (failures show from the next update on). The main window shows the
version at the bottom left. The C runtime is linked into the exes, so a clean Windows without
`VCRUNTIME140.dll` can start the app. Closing the window while the long-video question is open no longer
crashes. Setup no longer flashes PowerShell windows.
`1.5.6` - Updates install over the old version and roll back to it on failure, instead of uninstalling it
first. Every file is always replaced. Certificates of earlier builds are removed.
`1.5.5` - Results never exceed 19 MB: anything larger is compressed again. NVENC lands closer to the
target (`-multipass fullres`). Copy limit is 19 MB, down from 19.5 MiB. Release hooks check the version.

`1.5.4` - Context-menu launches go through Explorer, so the app has no package identity and the taskbar
shows its icon; icon in the title bar; Trim volume slider with remembered level and mute.
`1.5.3` - Fix Done → `Show in folder`: Explorer receives `/select,"<output path>"` as a raw
argument, so paths with spaces open the output folder with the file selected instead of Documents.
`1.5.2` - Sparse package Application Executable is `BornCompress-cli.exe` (meant to fix the gray taskbar
icon, which 1.5.4 does); the GUI remembers the last
Save-to folder in `%APPDATA%\BornCompress\settings.json`.
`1.5.1` - Remove the ~9MB preset and `Output size` selector: 19MB-only target (18.2 MB, 19.5 MiB copy
limit, `_compressed_19mb.mp4`), context menu and installer copy read ~19MB.
`1.5.0` - Optional ~19MB output size (`Output size` radio group, CLI `--19mb`) for Discord's 20 MB free
limit; ~9MB remains the default.
`1.4.4` - Pin bundled FFmpeg to 9.1 and replace removed `-vsync 0` with `-fps_mode passthrough`;
force 8-bit `-pix_fmt yuv420p` so 10-bit/HDR inputs encode.
`1.4.3` - MSI removes the per-user 1.4.1 (or older) copy and its shortcuts; the context menu prefers the
per-machine install.
`1.4.2` - Per-machine MSI builds and registers the sparse shell package, so Windows 11's main context
menu works after install; Desktop shortcut retained.
`1.4.1` - MSI adds a Desktop shortcut and keeps the per-user uninstall entry.
`1.4.0` - BornCompress rebrand, native trim screen, launch-only auto-update, per-user MSI, single
FFmpeg binary. Keep the workspace version in `native/Cargo.toml` as the single source of truth;
MSI `ProductVersion` and the app's update comparison read it from there.
