# Build and Release

> Build the Rust app, stage a lean `dist\`, build the per-machine MSI with its context menu package, and publish a release.

---

## Microsoft Store package

Run `pwsh -File installer\build-store.ps1` with the x64 Windows SDK, C++ build
tools and the verified lean `ffmpeg.exe` in the repository root. It builds the
GUI with `--features store` into `native\target\store`, compiles the packaged
COM server with `BORNCOMPRESS_STORE`, writes the unsigned full MSIX to
`installer\out\BornCompress-<version>-x64.msix` for Partner Center product
`9PMWXT7BL0XF`, and runs `installer\test-store.ps1` against it. Store staging is
isolated under `native\target\store`; do not run two Store builds concurrently.
The same tag's release workflow builds the MSI and this Store MSIX together and
submits the MSIX to the Store automatically (`store_submit`; v1.6.1 in run
`52593908442` on 2026-12-29 UTC was the first successful automatic submission).
If `store_submit` fails, the fallback manual upload steps are in the
[Store upload guide](../store-upload-guide/index.html) (Thai, with screenshots).

The Store package keeps the Partner Center identity `BornCode.BornCompress` /
`CN=369F316D-294F-4334-91DE-2A537C3D1DC1`, workspace version `<version>.0`, a
full-trust desktop entry and its own COM class `50CDFC35-0245-41B7-9346-AD24B7C6688D`
(no MSI shell class or `*` menu entry). Its manifest sets `Properties/DisplayName`
and `VisualElements/@DisplayName` to `Born Compress`; the sparse MSI shell manifest
keeps `BornCompress`. It ships the lean FFmpeg notices
`installer\licenses\FFMPEG-COPYING.GPLv2.txt` and
`installer\licenses\THIRD-PARTY-NOTICES.txt` instead of `GPL-3.0.txt`, plus
`FFmpeg-notice.txt` pointing to
`https://github.com/borncode-app/borncompress/releases/tag/v<version>` and
`.../releases/download/v<version>/BornCompress-FFmpeg-source.zip` (no gyan.dev
pointer). Store builds omit the CLI, never contact GitHub for updates, never run
`msiexec`, and disable the GitHub star count; only the Microsoft Store handles
updates. On launch, the Store build prepares the Store update check on the UI thread inside
`context.run_window`: `StoreContext.GetDefault()`, `IInitializeWithWindow.Initialize(HWND)`,
`GetAppAndOptionalStorePackageUpdatesAsync()` and a completion handler that only signals a
channel. A worker only waits for the 10-second timeout; the UI thread reads `Status`/`GetResults`
or cancels and drops the operation on timeout, and all COM objects are created and dropped on the
UI apartment. All failures and timeouts are silent in release builds (debug-logged only in debug
builds). With updates, the banner shows `Update available` with `Install update` / `Later` (no
version number: the Store API does not expose the target version) and stays visible on
`Screen::Working` with `Install update` disabled. Compression is blocked while a Store install is
active (`may_start_job` in `begin_job` only, disabled `Compress to ~19MB` button, `ConfirmClosed`
guard). Compression and Store update install coordinate across windows through
`%APPDATA%\BornCompress\activity.lock` using std file locks: every encoding window takes a shared
lock (`File::try_lock_shared`) and a Store install takes an exclusive lock (`File::try_lock`).
Closing the handle releases the lock, including after a crash, so two windows can compress at the
same time while an install excludes compression (and another install). If the lock file cannot be
opened, encoding continues without a lock; `Install update` shows `Couldn't install the update` /
`Couldn't access the app data folder. Try again.` in the update banner, keeps the
update available for retry and does not install without the lock. A second instance trying to
encode while another installs, or trying to install while another encodes, gets `BornCompress is
busy` / `Try again when the other window finishes.`; for `Install update` it appears in the update
banner and the pending update is kept so the user can retry; on the Trim screen, where there is no
separate error area, the same busy InfoBar appears inside the update banner. If the over-5-minute
confirmation meets a busy lock or active local install, the confirmation closes so the busy InfoBar
is visible; the selected video stays and `Compress to ~19MB` retries without choosing it again.
`begin_job` also shows the busy InfoBar when `may_start_job` blocks it. `Install update` checks
`may_start_update`,
records the running version in settings (`store_update_version`), associates the window with
`IInitializeWithWindow` on the UI thread, registers
`RegisterApplicationRestart("--updated", RESTART_NO_CRASH | RESTART_NO_HANG)` immediately before
`RequestDownloadAndInstallStorePackageUpdatesAsync` (no `RESTART_NO_PATCH`), and keeps the
operation on the UI side; Windows shows its consent dialogs and there is no fixed timeout while
they are open. Progress uses `Downloading update. NN%` until `Deploying` or progress ≥ 0.8, then
`Installing update. NN%`, with a `Cancel` / `Cancelling...` button that calls `operation.Cancel()`;
if `Cancel()` fails, `Cancelling...` is reset and the `Cancel` button is enabled again. Completion
is read on the UI thread: `Completed` closes only when not `Screen::Working` (an encode running
during completion finishes and the window stays open) and keeps the exclusive install lock until
the window closes; `Canceled` unregisters restart, clears the recorded version while still holding
the lock and returns to `Update available` for retry; failures unregister, clear the recorded
version while still holding the lock, and show `Couldn't install the update` with type-specific
copy (`LowBattery`: `Charge the battery and try again.`; `WiFiRecommended`: `Use Wi-Fi for this
update.`; `WiFiRequired`: `Connect to Wi-Fi to install this update.`; `Other`/unknown: `Check your
connection, or update from the Microsoft Store.`) and `Details` including `HRESULT 0x...` for
other errors. The Store build shows `Updated to X.Y.Z` on any launch (and on Trim) when a recorded
pre-update version exists and differs from `APP_VERSION`, then clears the record once; if the
recorded version matches the running version, no message is shown, the record stays while another
window holds the exclusive install lock; stale cleanup takes a shared activity lock, so an
installer's exclusive lock prevents it while encoder shared locks do not. Settings reads/writes
serialize through `settings.lock`, and failed/cancelled cleanup calls
`clear_store_update_version(version)` so it removes only its own version's record before dropping
the lock. MSI behavior is unchanged.
Microsoft documents that automatic restart only happens if the app ran for at least 60 seconds
before closing. The `store` feature adds only the extra `windows` features
(`Foundation_Collections`, `Services_Store`, `Win32_System_Recovery`, `Win32_UI_Shell`) to the GUI;
all existing crate pins stay `=0.101.0`. The Store manifest needs no new capability:
`test-store.ps1` already restricts capabilities to exactly
`rescap:Capability Name="runFullTrust"`, which covers these full-trust package update APIs. The
notice first ships in 1.6.0, so it first helps when the Store release after 1.6.0 becomes available
(prompting users on 1.6.0 to update). Debug builds with `--features store` accept
`BORNCOMPRESS_STORE_UPDATE_SIMULATE=1|available|simulate|error|installing` (legacy
`BORNCODE_STORE_UPDATE_SIMULATE`) for UI screenshots and fake states without the Store API;
release builds have no simulation code or env-var string.

`installer\test-store.ps1` checks the Store identity and both `Born Compress`
display names, workspace package version, full-trust manifest, Store COM class,
absence of installer files and
`GPL-3.0.txt`, fails if `unvirtualizedResources` or `AllowExternalContent` is
present, restricts manifest capabilities to exactly `rescap:Capability
Name="runFullTrust"` (also sufficient for the Store update APIs; no new capability
was added), checks both notices byte-for-byte against
`installer\licenses` and the release/source pointer for that version, extracts
`BornCompress.exe` and fails if it contains `latest.json`, the GitHub API URL piece
`api.github.com/repos/`, `msiexec`, updater helper names, `--update-failed` or the debug
simulation env vars in UTF-8/ASCII or UTF-16LE, and extracts and runs the packaged
`ffmpeg.exe` to require GPL v2 or later, FFmpeg 9.1, the pinned lean configuration
flags (including `--enable-gpl`, `--enable-libx264`, `--enable-libdav1d`,
`--enable-zlib`, `--enable-ffnvcodec`, `--enable-nvenc`) and no
`--enable-version3` or `--enable-nonfree`.

Before certification, verify the matching FFmpeg and dependency source
distribution, publish the reviewed [privacy policy](../../PRIVACY.md), and test
a signed install on a clean Windows desktop: launch, right-click a video, trim,
encode, cancel, uninstall, and check coexistence with MSI.

### One-time Microsoft Store setup

Complete these once for the repository (based on Microsoft's guide
[Publish app updates to Microsoft Store with GitHub Actions](https://learn.microsoft.com/en-us/windows/apps/publish/msstore-dev-cli/github-actions)):

1. Register as a Windows app developer in Partner Center. The product must be
   live and free; GitHub Actions update operations currently support free
   products only. `9PMWXT7BL0XF` is live and free.
2. Link a Microsoft Entra tenant to the Partner Center account (Partner Center
   **Account settings > Organization profile > Tenants**, or create one there).
3. Register an application in Microsoft Entra ID (Entra admin center
   **Identity > Applications > App registrations**). Copy the Directory
   (tenant) ID and Application (client) ID.
4. In Partner Center, open **Account settings > User management > Microsoft
   Entra applications**, add that app registration, and assign the **Manager**
   role.
5. In the app registration, open **Certificates & secrets**, create a client
   secret, and copy its value immediately (it is shown once).
6. Add these four repository secrets under GitHub **Settings > Secrets and
   variables > Actions**:
   - `AZURE_AD_TENANT_ID` — Entra Directory (tenant) ID
   - `AZURE_AD_APPLICATION_CLIENT_ID` — app registration Application (client) ID
   - `AZURE_AD_APPLICATION_SECRET` — the client secret value
   - `SELLER_ID` — Partner Center Seller ID / Publisher ID (numeric; the CLI
     parses it as an integer)
7. Record the client secret expiry. Nothing detects expiry automatically: an
   expired secret makes `msstore reconfigure` fail the Store job. Before it
   expires, create a new client secret in Entra, update
   `AZURE_AD_APPLICATION_SECRET` in GitHub, and remove the old secret after a
   successful release. The workflow never prints these values and passes them
   only to the version-check and `msstore reconfigure` steps.

After the first automated Store submission, check its listing in Partner Center:
the package workflow copies listing metadata from the previous submission and does
not edit Store metadata, so review the screenshot captions and **What's new** text
and correct them in Partner Center (or with a metadata submission) if needed. The
Store listing title (`listings.<language>.baseListing.title`) is a copied listing
field, not the package `DisplayName`; the [submission API](https://learn.microsoft.com/en-us/windows/uwp/monetize/manage-app-submissions)
clones the last published submission (including listings) and `msstore` `v0.4.5`
only sets `BaseListing.Title` when `submission.Listings` is empty, so changing the
manifest does not rename an existing listing. To use `Born Compress` there, reserve
the name and select it on the Store listing page by hand; see
[Manage app name reservations for MSIX app](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/manage-app-name-reservations).

## Prerequisites

| Tool | Purpose |
| --- | --- |
| Rust 1.95+ (`x86_64-pc-windows-msvc`) | Builds `BornCompress.exe`, `BornCompress-cli.exe`, tests, bench |
| Visual Studio Build Tools (MSVC cl.exe + linker, located via `vswhere`) | Link Rust binaries and compile `CompressVideoExtension.dll` |
| Windows SDK (`rc.exe`, `MakeAppx.exe`, `SignTool.exe`) | Embed the app icon/version; pack and sign the sparse context-menu package |
| `ffmpeg.exe` at repo root | Committed lean GPL v2+ binary, verified against `tools/lean-ffmpeg/ffmpeg-pin.txt`; copied to `dist\` and bundled in the MSI and Store MSIX (no ffprobe) |
| PowerShell 5.1+ | `native\package.ps1`, `installer\build-msi.ps1`, `shell_extension\build_msix.ps1` |
| Inno Setup | **No longer used** (replaced by MSI) |

Pinned preview crates: `windows-reactor`, `windows-pickers`, `windows-sys` all `=0.101.0`. Upgrade
deliberately and rerun the UI checklist.

## 1. Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
cargo test --workspace --features store --manifest-path native\Cargo.toml
```

64 default / 65 Store tests (the `store` feature keeps the same pure tests, adds one GUI lock-error
mapping test, and builds the Store-gated GUI): 40 core unit (bitrate, target/output name, settings
and the atomic Store update version record, shared/exclusive activity lock, trim command, duration
and resolution parsing, large-x264 command caps, 43 recorded `parse_ffmpeg_time` cases,
copy/cleanup, update manifest/version + local WinHTTP check/download, and 5 pure Store tests
covering every state, progress/failure copy, progress phase switch and UI transitions including
compress-while-installing, cancel/retry, late progress and completion while working), 13 core
integration tests with `fake-ffmpeg`, 8 GUI unit tests (+1 with `store`), 3 CLI argument tests. The
release workflow runs both the default and `--features store` test commands. The real Store API check/install, consent dialogs, restart
and runtime error states require a packaged Store install and a real available update; see the
manual checklist in `docs\testing\testing-strategy.md`.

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
- Output: **39 files**; 1.6.0 ships the lean FFmpeg (about 19 MB), which makes the size much smaller
  than the stock FFmpeg 9.1 payload shipped in 1.5.15 (about 105 MB; runtime + apps about 58 MB).
  Rounded 1.6.0 sizes are in `release-notes/1.6.0.md` and `README.md`.
- `.cargo\config.toml` links the C runtime statically (`+crt-static`), because Windows does not ship
  `VCRUNTIME140.dll` and the MSI does not install it. `package.ps1` stops if an exe still needs it. Cargo
  reads this file from the current directory upwards, so build from inside the repository.
- `native\crates\gui\build.rs` delay-loads `api-ms-win-appmodel-runtime-l1-1-5.dll`. `windows-reactor` imports
  two functions from it that Windows 10 does not have, and a normal import stops the exe from starting there.
- `native\crates\gui\build.rs` embeds the BornCompress icon and version (`1.6.1.0`, read from
  `CARGO_PKG_VERSION`) via `rc.exe`; warns and skips if `rc.exe` is absent.

## 3. Build the MSI (`installer\build-msi.ps1`)

```powershell
.\installer\build-msi.ps1
```

- Reads the version from `native\Cargo.toml` (`1.6.1`) or takes `-Version`.
- Calls `native\package.ps1` if `dist\BornCompress.exe` is missing (`-SkipPackage` to forbid).
- Downloads WiX Toolset 3.11 binaries to `installer\.tools\wix311` on first use (pinned SHA-256
  `2C1888D5D1DBA377FC7FA14444CF556963747FF9A0A289A3599CF09DA03B9E2E`).
- Copies `installer\licenses\FFMPEG-COPYING.GPLv2.txt` and `installer\licenses\THIRD-PARTY-NOTICES.txt`
  into `$DistDir`, so both install next to `ffmpeg.exe`.
- Calls `shell_extension\build_msix.ps1 -Version` unless `-ShellStageDir <dir>` is passed (reuses an
  already built and signed shell stage for local verification):
  - compiles `CompressVideoExtension.dll` (`build_cpp.bat` locates MSVC via `vswhere`, static `/MT`)
  - creates/reuses a self-signed `CN=DiscordVideoCompressor` certificate (`.pfx`/`.cer` are gitignored).
    On a clean runner neither file exists, so it creates a fresh self-signed code-signing certificate
    in `Cert:\CurrentUser\My`, exports a temporary `.pfx` (password `temp`) and `.cer`, and puts the
    certificate subject in the manifest `Publisher`; no repository certificate or secret is used
  - stages only `AppxManifest.xml` + logos and packs a ~19 KB sparse package (`MakeAppx /nv`)
  - signs it with `SignTool /fd SHA256` using that temporary `.pfx`; the generated `.cer` is staged
    and trusted by the installer's `TrustShell` action on the target machine
  - with `-ShellStageDir`, validates before clearing `installer\out` that the folder contains
    `CompressVideoExtension.dll`, `BornCompressShell.msix` and `BornCompressShell.cer` (helper scripts
    are not required from the prebuilt folder), reads `AppxManifest.xml` `<Identity Version>` from
    the MSIX with .NET `ZipFile`/disposal and requires `$Version.0` when `$Version` is X.Y.Z (or
    `$Version` otherwise), throwing on a mismatch or missing manifest/version; staging copies only
    those three artifacts from `-ShellStageDir` and copies the five helper scripts from
    `installer\shell\`
- Stages `installer\out\shell`: `CompressVideoExtension.dll` (goes to the app root),
  `BornCompressShell.msix`, `BornCompressShell.cer`, `register-shell.ps1`,
  `unregister-shell.ps1`, `trust-shell.ps1`, `untrust-shell.ps1`, `remove-per-user.ps1`.
- Generates `installer\out\Files.wxs` (deterministic IDs, one component per file plus the root
  shell DLL and the `shell\` folder) and compiles `installer\BornCompress.wxs` + `Ui.wxs`.
- Output: `installer\out\BornCompress-Setup.msi` (embedded CAB, mszip; **49 files** installed,
  including the two FFmpeg license/notice files; size is dominated by `ffmpeg.exe`).
- Per-machine MSI (`InstallScope=perMachine`, `Platform=x64`; Windows shows UAC):
  - installs to `C:\Program Files\BornCompress`
  - All Users Start Menu shortcut `BornCompress` and Public Desktop shortcut `Born Compress`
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
    the old version before the transaction starts, so a failure left no app at all. The desktop shortcut
    component has its own registry KeyPath so renaming it gives a new component GUID; the old component
    removes `BornCompress.lnk` while the new component installs `Born Compress.lnk`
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

## 4. Releasing (GitHub and Microsoft Store)

`.github/workflows/release.yml` runs on tags `v*` with top-level `contents: read`; each job
requests only the permissions it needs. One tag releases both the GitHub MSI and the Microsoft Store
MSIX from the same commit, the same committed lean `ffmpeg.exe` verified against
`tools/lean-ffmpeg/ffmpeg-pin.txt`, and the same pinned corresponding-source asset. 1.6.0 shipped
the lean GPL v2+ FFmpeg build; published `1.5.15` still contains the stock GPL v3 build. Releases
do not rebuild FFmpeg (the manual `Lean FFmpeg` workflow does that only when FFmpeg changes; see
**Lean FFmpeg release and corresponding source** and `docs/integrations/ffmpeg.md`).

1. The small `version` job (`contents: read`) first checks that all four Microsoft Store repository
   secrets are present and non-blank, listing only missing names and never values. It then checks that
   tag `vX.Y.Z` matches `[workspace.package].version` in `native/Cargo.toml`, exposes the `version`
   output, and requires `release-notes/<version>.md` to exist and be non-empty. A missing secret,
   wrong tag or missing/empty release-notes file fails before any build or publish work. `build`,
   `store_submit` and `publish` need it.
2. The `build` job (`needs: version`, `contents: read`, `id-token: write`, `attestations: write`; no
   contents write) checks out the repository and immediately verifies the committed
   `ffmpeg.exe` SHA-256 against `FFMPEG_SHA256` in `tools/lean-ffmpeg/ffmpeg-pin.txt` (64 lowercase
   hex characters; mismatch or missing binary throws). It then parses `SOURCE_SHA256` and
   `SOURCE_URL` from the same pin, checks the URL is a
   `https://github.com/borncode-app/borncompress/releases/download/<tag>/BornCompress-FFmpeg-source.zip`
   asset URL, downloads it to `corresponding-source/BornCompress-FFmpeg-source.zip` (outside `dist`,
   which `native\package.ps1` recreates), verifies its SHA-256 case-insensitively and runs
   `tools\lean-ffmpeg\verify-source-bundle.ps1 -Path corresponding-source\BornCompress-FFmpeg-source.zip`
   (exact entry list, non-empty entries, `SHA256SUMS.txt` coverage and every hash). Any download or
   verification failure stops the build before `store_submit`. The verified bundle is uploaded as
   the `corresponding-source` artifact (`overwrite: true`, `if-no-files-found: error`) for the
   `publish` job.
3. The build job then sets up Rust, runs `tools\lean-ffmpeg\smoke-test.ps1 -Ffmpeg .\ffmpeg.exe`,
   runs the notice/license preflight (`ffmpeg.exe -L` must report GNU GPL version 2 or later, not
   version 3; `ffmpeg.exe -hide_banner -version` must report FFmpeg 9.1 with `--enable-gpl`,
   `--enable-libx264`, `--enable-libdav1d`, `--enable-zlib`, `--enable-ffnvcodec` and
   `--enable-nvenc` and without `--enable-version3`; both notice files must exist), then runs
   `cargo test --workspace` and `cargo test --workspace --features store` ->
   `native\package.ps1` -> `installer\build-msi.ps1 -SkipPackage` -> `installer\build-store.ps1`.
   The runner has MSVC and the Windows SDK, so the C++ shell DLL and sparse package are
   built/signed with a fresh self-signed cert each run and the separate Store COM DLL and full MSIX
   are packed from the same commit and committed binary (the `.pfx`/`.cer` files are gitignored; see
   section 3). `installer\test-store.ps1` runs inside `build-store.ps1` and again as an explicit
   workflow step. Both packages must build and pass their checks before any job publishes anywhere.
   All external actions are pinned to 40-character commit SHAs with comments; `dtolnay/rust-toolchain`
   is pinned to its `stable` branch commit (the action has no moving version tag), and all artifact
   uploads use `overwrite: true`.
4. Generate `installer\out\latest.json`:
   ```json
   {"version":"1.6.1","tag":"v1.6.1","msi_url":"https://github.com/borncode-app/borncompress/releases/download/v1.6.1/BornCompress-Setup.msi","sha256":"…","size":…}
   ```
5. Attest the MSI with `actions/attest` (pinned to a commit) in the build job, which records that this
   workflow built it from the tagged commit. Check with
   `gh attestation verify <msi> -R borncode-app/borncompress`. 1.5.14 and older have no attestation.
   The build job uploads `release-msi`, `release-latest-json`, `store-msix` and `corresponding-source`
   artifacts.
6. The `store_submit` job (`needs: [version, build]`, `contents: read`; no contents write) downloads
   `store-msix`, verifies it again with `installer\test-store.ps1`, installs
   `microsoft/microsoft-store-apppublisher` pinned to commit
   `cc9910a8d59f2eb55cbb83df0a3800cf3b5300e0` (`v1.4`) with CLI `v0.4.5`, and calls
   `msstore reconfigure` in a step that alone receives the four Store secrets as environment
   variables. It then runs `scripts\publish-store.ps1` for product `9PMWXT7BL0XF`:
   - The script reads the package version from the MSIX `AppxManifest.xml` and the package's leaf
     file name from its path, then calls `msstore apps get 9PMWXT7BL0XF` and, when a pending or
     last published submission exists, `msstore submission get 9PMWXT7BL0XF` to read its `Status`
     and each `ApplicationPackages[]` entry's `Version`, `FileName` and `FileStatus`. It reports
     the submission status and package summary (file name, `FileStatus` and version) and streams
     CLI progress while capturing output without echoing the JSON (which contains a SAS
     `FileUploadUrl`).
   - Package matching ignores entries with `FileStatus` `PendingDelete`. When CLI `v0.4.5`
     `msstore publish` updates an existing submission, it marks the old package `PendingDelete`
     and adds the new package as `PendingUpload` with a blank version and `FileName` set to the
     local file's leaf name. A remaining package matches when its `Version` equals the local
     package version, or, when its `Version` is blank, when its leaf `FileName` equals the
     submitted package's leaf file name (`BornCompress-<version>-x64.msix`).
   - If a pending submission is already in an accepted state (`PreProcessing`, `Certification`,
     `PendingPublication`, `Publishing`, `Published` or `Release`) and any remaining package
     matches the local package, the script exits 0 without calling `msstore publish`. The same
     matching rule against an accepted last published submission skips an already published
     package, including when that submission also lists older packages. Uncommitted and failed
     submissions never skip, even if a package matches.
   - If a matching pending submission is still `CommitStarted`, the script polls
     `msstore submission get` every 30 seconds for up to 10 minutes (the interval and limit are
     script parameters for local testing). Every poll re-checks that the returned submission ID still
     matches the pending submission ID; a submission that moves from pending to last published
     with the same ID is followed without a false failure. Once the status leaves
     `CommitStarted`, an accepted status with a matching package skips with exit 0;
     `CommitFailed` or any other status stops with the status, error and manual-delete messages
     above; if it is still `CommitStarted` at the limit, the script stops and says to re-run in a
     few minutes. A non-matching `CommitStarted` pending submission stops immediately without
     polling. The 30-minute `store_submit` job timeout leaves at least 20 minutes after the
     maximum 10-minute poll for the remaining steps and `msstore publish`.
   - If a pending submission has an accepted status but no remaining package matches, the script
     stops with the status and package summary (file name, `FileStatus` and version) reported. A
     pending uncommitted draft (`PendingCommit`/`Draft`) or `CommitFailed` also stops with its
     status (and errors); a person may review it in Partner Center and delete an uncommitted or
     `CommitFailed` draft by hand, but automation never deletes or replaces a submission.
     Automation leaves submissions in certification untouched.
   - CLI `v0.4.5` `msstore publish` would automatically delete an existing pending submission when
     a last-published submission exists, so it runs only after these checks. The check is not a hard
     guarantee against a concurrent Partner Center action between the check and submission.
   - Otherwise it calls `msstore publish <msix> --appId 9PMWXT7BL0XF --uploadTimeout 300`. The CLI
     polls only commit-processing status (`CommitStarted`) and exits 0 once the submission is
     committed; it does not wait for certification. The Store submission is committed before the
     GitHub release job starts. Certification finishes later in Partner Center, so the new version
     reaches the Store after the GitHub release appears; the workflow does not wait or poll for
     certification.
7. The `publish` job (`needs: [version, build, store_submit]`, `contents: write`) downloads
    `release-msi`, `release-latest-json` and `corresponding-source`, re-verifies the source bundle
    SHA-256 against the pin and its entries, and checks the MSI matches `latest.json` (version,
    SHA-256, size).
    Then `scripts\publish-release.ps1` publishes the GitHub release without ever exposing an
    incomplete asset list (checked against the `gh` 2.103.2 manual): it refuses a tag that already has
    a published release, creates an explicit draft if none exists (or resumes a leftover draft),
    uploads `BornCompress-Setup.msi`, `latest.json` and
    `corresponding-source\BornCompress-FFmpeg-source.zip` with `gh release upload --clobber`,
    verifies the draft asset list has exactly the three non-empty files, publishes with
    `gh release edit --draft=false`, and verifies the published asset list. It keeps the title
    `BornCompress <version>`, generated notes, and the content of `release-notes/<version>.md` as the
    release notes (that file carries the MIT/GPL notes text). The extra source asset does not change
    the updater: it still reads `latest.json` and downloads only the MSI.
    If this GitHub `publish` job fails after the Store submission, finish it before Store
    certification ends: the Store package's `FFmpeg-notice.txt` points at
    `releases/download/v<version>/BornCompress-FFmpeg-source.zip` for this release, so the link
    would be broken until the GitHub release is published.

The app reads `https://github.com/borncode-app/borncompress/releases/latest/download/latest.json`
on launch (falls back to the release API: `latest.json`, then tag + any `.msi` asset), compares versions,
downloads and SHA-256-verifies the MSI, runs `msiexec /i <msi> /passive /norestart` through a helper, and closes. The MSI reopens the app after a
successful update; the helper reopens it after a failed one. Because
the MSI is per-machine, Windows shows the administrator permission prompt for the update.

Release steps for maintainers:

```powershell
# 0. once per clone: git config core.hooksPath .githooks
# 1. configure the four Store secrets once (see One-time Microsoft Store setup)
# 2. git fetch --tags; the new version follows the newest published tag, not the local files
# 3. bump native/Cargo.toml (and Cargo.lock), shell_extension/AppxManifest.xml, AGENTS.md and CLAUDE.md
# 4. record the version under Versioning below and in a decisions.md heading ending in (X.Y.Z)
# 5. if changing FFmpeg: update ffmpeg.exe, tools/lean-ffmpeg/ffmpeg-pin.txt and notices first
#    (see docs/integrations/ffmpeg.md; source asset must already be published)
# 6. write release-notes/<version>.md (required by the version job and used as the GitHub release notes)
#    and release-notes/<version>-store.txt (plain-text Store "What's new", <=1500 chars, no GitHub download links)
git commit -am "chore: release v1.6.1"
git tag v1.6.1
git push origin main --tags
# 7. store_submit runs automatically; if it fails, use Store and GitHub failure recovery and the
#    fallback docs/store-upload-guide/index.html; if publish fails after Store, finish GitHub before
#    Store certification ends
```

### Store and GitHub failure recovery

- **Store job fails before the submission commits:** nothing was published anywhere. Fix the cause
  (for example, an expired client secret or validation error) and use **Re-run failed jobs**; the
  successful `build` work is reused and only the failed `store_submit` and downstream `publish` rerun.
- **Failed upload left an uncommitted draft:** `publish-store.ps1` reports the pending submission's
  status (`PendingCommit`/`Draft`) and exits nonzero without calling `msstore publish` or deleting
  anything. Check the draft in Partner Center; after reviewing it, a person may delete the uncommitted
  draft by hand, then use **Re-run failed jobs**. A `CommitFailed` draft is reported with its errors
  and handled the same way: review it in Partner Center, then a person may delete the failed draft by
  hand and rerun. Automation never deletes a submission.
- **Previous Store version still in certification:** `publish-store.ps1` reports the pending
  submission's status and package summary and stops when no remaining package matches the local
  package (for example, only the previous version is left); the GitHub release job does not run.
  For a normal release waiting behind the earlier version, wait for Partner Center to finish
  certification and clear the pending submission, then use **Re-run failed jobs**. Automation never
  deletes, cancels, or replaces a submission. If a bug was found during certification, follow
  **Bugs found during Store certification**: an ordinary bug waits for certification to finish and
  then ships the fix to both channels together; a serious bug has the maintainer cancel the pending
  submission by hand in Partner Center before the fix goes to both channels together; GitHub-first
  is only by explicit maintainer order when the submission cannot be cancelled or the Store has a
  problem.
- **Store committed but the Store job reported failure:** check Partner Center before retrying. If
  the pending submission (or last published submission) has an accepted state (`PreProcessing`,
  `Certification`, `PendingPublication`, `Publishing`, `Published` or `Release`; a matching
  `CommitStarted` pending submission is allowed to settle first and is polled until it changes or
  10 minutes pass) and a remaining package matching the local package (this exact version, or a
  blank version with leaf file name `BornCompress-<version>-x64.msix`; `PendingDelete` entries are
  ignored), the Store accepted the package. First download the run's `release-msi`,
  `release-latest-json` and `corresponding-source` artifacts and finish the GitHub release by running
  `scripts\publish-release.ps1` locally with `GH_TOKEN` from the repository root:
  ```powershell
  $RunId = '<run-id>'
  $Version = '<version>'
  $Tag = "v$Version"
  $Work = Join-Path $env:TEMP "borncompress-release-$Version"
  $env:GH_TOKEN = '<github-token>'
  New-Item -ItemType Directory -Force -Path "$Work\installer\out" | Out-Null
  New-Item -ItemType Directory -Force -Path "$Work\corresponding-source" | Out-Null
  gh run download $RunId -R borncode-app/borncompress -n release-msi -D "$Work\installer\out"
  gh run download $RunId -R borncode-app/borncompress -n release-latest-json -D "$Work\installer\out"
  gh run download $RunId -R borncode-app/borncompress -n corresponding-source -D "$Work\corresponding-source"
  $Msi = "$Work\installer\out\BornCompress-Setup.msi"
  $ManifestPath = "$Work\installer\out\latest.json"
  $SourceBundle = "$Work\corresponding-source\BornCompress-FFmpeg-source.zip"
  .\tools\lean-ffmpeg\verify-source-bundle.ps1 -Path $SourceBundle
  $Manifest = Get-Content -LiteralPath $ManifestPath -Raw | ConvertFrom-Json
  $MsiHash = (Get-FileHash -LiteralPath $Msi -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($Manifest.version -ne $Version) { throw "latest.json version $($Manifest.version) does not match $Version" }
  if ($Manifest.tag -ne $Tag) { throw "latest.json tag $($Manifest.tag) does not match $Tag" }
  if ($Manifest.sha256 -ne $MsiHash) { throw "latest.json sha256 does not match the MSI" }
  if ([int64]$Manifest.size -ne (Get-Item -LiteralPath $Msi).Length) { throw "latest.json size does not match the MSI" }
  .\scripts\publish-release.ps1 -Tag $Tag -Version $Version -Notes "BornCompress is MIT licensed. BornCompress includes FFmpeg as a separate program under the GNU General Public License." -Assets @($Msi, $ManifestPath, $SourceBundle)
  ```
  Rerunning only the GitHub `publish` job (`gh run view <run-id> --json jobs --jq '.jobs[] |
  [.name, .databaseId] | @tsv'`, then `gh run rerun --job <publish-database-id>`) may be skipped by
  GitHub when a dependency failed. Alternatively, **Re-run failed jobs** runs
  `store_submit` again; `publish-store.ps1` sees the matching accepted package and exits 0 without
  submitting, then `publish` continues. This idempotency covers the case where the Store accepted
  the package but the job died before exiting. If the script reports a different version by
  mistake, a person must confirm the actual version in Partner Center first; after confirming it,
  the same local `scripts\publish-release.ps1` route can finish the GitHub release without
  resubmitting. If the pending submission is actually a different version, a draft or
  `CommitFailed`, handle that state as above instead of retrying blindly.
- **Store committed but GitHub publishing failed:** `store_submit` already succeeded, so **Re-run
  failed jobs** reruns only `publish`; it does not submit to the Store again. You can also download
  the run artifacts and run `scripts\publish-release.ps1` locally with `GH_TOKEN`.
  `scripts\publish-release.ps1` resumes a leftover draft or refuses an already-published tag.
  Finish this GitHub publish before Store certification ends: the Store package's
  `FFmpeg-notice.txt` points at `releases/download/v<version>/BornCompress-FFmpeg-source.zip`, so
  delaying past certification would leave a broken corresponding-source link until the release
  appears.
- **Store certification fails after the workflow succeeds:** the GitHub release already exists and
  is not modified. If the failed or canceled submission is still pending in Partner Center
  (`CertificationFailed`, `PreProcessingFailed`, `PublishFailed`, `ReleaseFailed`, `Canceled`,
  `CommitFailed` or an uncommitted draft), a person must review and clear/delete it in Partner
  Center before tagging a new version; `publish-store.ps1` stops on it and automation never deletes
  it. After clearing it, fix the issue, bump the patch version, record it, and tag a new version.
  Never reuse or overwrite a published tag.
- **Do not use Re-run all jobs:** the intended retry is **Re-run failed jobs**. The accepted
  package-match check (including a matching `CommitStarted` pending submission polled to
  settlement) avoids resubmitting a package already accepted for this release, but it is not a hard
  guarantee against concurrent Partner Center actions and never replaces or deletes a pending
  submission; re-running all jobs also rebuilds everything unnecessarily.

### Bugs found during Store certification

When a bug is found in a version that is still in Store certification:

1. **Ordinary bug:** Wait for certification to finish, then release the fix to GitHub and the
   Microsoft Store together from one new tag, as usual. Do not cancel the pending submission.
2. **Serious bug:** A serious bug means the app does not start, compression does not work, user
   files are damaged, or there is a security vulnerability. The maintainer cancels the pending
   submission by hand in Partner Center, then releases the fix to both channels together from one
   new tag. The pending version has the same bug and would otherwise reach Store users. Automation
   never cancels or deletes a submission; this cancellation is a manual maintainer action.
3. **Serious bug that cannot be cancelled, or a Store problem:** The maintainer may explicitly
   order GitHub first for that release, each time. This is never automatic, and the Store follows
   as soon as its queue is free. With the current workflow and scripts:
   - Tag the new version as usual. `build` finishes and uploads `corresponding-source`,
     `release-msi`, `release-latest-json` and `store-msix`. `store_submit` then stops on the
     existing pending submission (`publish-store.ps1` never deletes or replaces it), so `publish`
     does not run. `.github/workflows/release.yml` sets no `retention-days`, so the artifacts stay
     downloadable for [GitHub Actions' default retention](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/remove-workflow-artifacts),
     90 days for this public repository. Re-running the run or its jobs is only allowed
     [within 30 days of the run's start](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs).
   - Publish the GitHub release from those artifacts with the local `scripts\publish-release.ps1`
     example in **Store committed but the Store job reported failure** above, using this run's
     `RunId` and `Version`.
   - When the Store queue is free and the pending submission has cleared, rerun the failed job on
     that same run within 30 days of the run's start (`gh run rerun <run-id> --failed`, or
     **Re-run failed jobs** in GitHub). `store_submit` downloads the saved `store-msix` and submits
     the same version's MSIX to the Store. `publish` then reruns as a dependent job,
     `scripts\publish-release.ps1` refuses the already published release
     (`Release <tag> is already published; refusing to modify a published release`), and the run
     shows red even though both channels now have the version. That red `publish` job is expected;
     do not rerun or delete the published release.
   - If more than 30 days have passed since the run started, GitHub no longer allows a rerun.
     Until the artifacts expire at 90 days, download `store-msix` from the run and upload that
     MSIX to the Store by hand in Partner Center.

## Lean FFmpeg release and corresponding source

From 1.6.0, the release uses the lean GPL v2+ FFmpeg build from `tools/lean-ffmpeg/` instead of
downloading the stock GPL v3 essentials build. Published `1.5.15` still contains the stock GPL v3
build; it has no lean `ffmpeg.exe` and no corresponding-source zip. From this change onward the exact
lean binary shipped in v1.6.1 (`19,942,912` bytes, SHA-256
`02ddaf7e5a589457275b546622d64f365b7f31607e762b08df86daf71b03cf2a`, built by tag run
`52593908442`) is committed at the repo root. `tools/lean-ffmpeg/ffmpeg-pin.txt` pins it to
`BornCompress-FFmpeg-source.zip` (SHA-256
`79878a8e3660f7a947de3d56ed5ebb56d0b4ae00a3cd999de2525ab5a34190d6`, `124,437,919` bytes, the
v1.6.1 release asset). Each FFmpeg change adds about 19 MB to the repository.

Releases do not rebuild FFmpeg. The `build` job verifies the committed `ffmpeg.exe` against
`FFMPEG_SHA256`, checks that `SOURCE_URL` is a `borncode-app/borncompress` release asset URL and
downloads it, verifies `SOURCE_SHA256`, runs `verify-source-bundle.ps1`, uploads it as the
`corresponding-source` artifact, smoke-tests the binary and runs the preserved notice preflight,
`cargo test`, `native\package.ps1`, `installer\build-msi.ps1 -SkipPackage`, `installer\build-store.ps1`,
`latest.json` and `actions/attest`. A source-asset download or verification failure stops the run
before `store_submit`. The same verified committed `ffmpeg.exe` goes into the MSI and the Store
MSIX; the source bundle stays in `corresponding-source\` (not `dist\`) and is uploaded next to the
MSI and `latest.json` after `store_submit` and `publish` succeed. The existing preflight (`ffmpeg -L`
reports GPL version 2 or later; `ffmpeg -version` reports FFmpeg 9.1 with the libraries in the
notices) passes for the lean binary, and `installer\test-store.ps1` repeats the binary check on the
Store MSIX's extracted `ffmpeg.exe`.

The manual `Lean FFmpeg` workflow (`workflow_dispatch` only; no `workflow_call`) is used only when
changing FFmpeg. It builds `dist/lean/ffmpeg.exe` and `dist/BornCompress-FFmpeg-source.zip`, checks
clean-build notices, smoke-tests the binary on Windows and uploads the `lean-ffmpeg` and
`lean-ffmpeg-source` artifacts. To update the shipped binary, follow **Updating ffmpeg.exe** in
`docs/integrations/ffmpeg.md` (also summarized at the top of `.github/workflows/lean-ffmpeg.yml`):
publish the new source zip as an immutable non-`v*` release asset first, then replace `ffmpeg.exe`,
update `tools/lean-ffmpeg/ffmpeg-pin.txt` and any regenerated notices in one commit;
`scripts/check-release.ps1` rejects a staged/committed binary that does not match the pin. Never
ship a new binary with an old source bundle.

### Automatic corresponding-source bundle

`python tools/lean-ffmpeg/make-source-bundle.py` (run by the manual `Lean FFmpeg` workflow before
`build.sh`, so the runner user owns `build/lean` and `dist`; the container then reuses the verified
upstream archives) downloads missing sources with retries into a cache under `build/lean/`, verifies
every pinned SHA-256, parses each Debian `.dsc` `Checksums-Sha256` block to assert its archive hashes
agree with the pins, and writes `dist/BornCompress-FFmpeg-source.zip` atomically with fixed
timestamps and sorted entries (about 119 MiB). The release `build` job downloads that zip from the
pinned release asset URL and validates its hash and entries before Store; `publish` uploads the same
file next to the MSI. It contains:

- `README.md` (rebuild/smoke-test/notice instructions) and `SHA256SUMS.txt` (sha256sum-compatible
  list for every other file)
- `tools/lean-ffmpeg/` build/tool files: `build.sh`, `Dockerfile`, `THIRD-PARTY.md`,
  `extract-mingw-doc.sh`, `make-notices.py`, `make-source-bundle.py`, `notice-sources.txt`,
  `notice_common.py`, `scan-notice-sources.py`, `smoke-test.ps1`, `verify-source-bundle.ps1`
- `installer/licenses/FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt`
- the five upstream archives under `sources/`: `ffmpeg-9.1.tar.xz`,
  `x264-31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz`,
  `dav1d-6c7bee685677fd997a431302be4fea8ea4017606.tar.gz`,
  `nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a.tar.gz`,
  `zlib-da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz`
- the eight Debian snapshot files under `sources/` (from snapshot `20261218T000000Z`):
  - `gcc-14_14.2.0.orig.tar.gz`
    `e162a5ef3f0077ecae598c6556908d2ab80841532df3398072a96a6df6e6aa29`
  - `gcc-14_14.2.0-19.debian.tar.xz`
    `31cbab4bafa48aa1c540497bd8098cbcf98e673778f927651ed944709f687781`
  - `gcc-14_14.2.0-19.dsc`
    `7db1e202cce66617e9134a662c877a3a773de5b612fd52179815877e0ecfb847`
  - `gcc-mingw-w64_27.tar.xz`
    `c1bf57cbe5f952ee5a7fa8b3e91dd031474e5ce61f468628f48b00e5bcbe8e30`
  - `gcc-mingw-w64_27.dsc`
    `492f2ba821e43a3d40817841bd32caa5d49673fe66921bf5ba9c8b81c391dfea`
  - `mingw-w64_12.0.0.orig.tar.bz2`
    `cc41898aac4b6e8dd5cffd7331b9d9515b912df4420a3a612b5ea2955bbeed2f`
  - `mingw-w64_12.0.0-5.debian.tar.xz`
    `27513ca9c5730bc58eadda089022979b40fa1a5c05893ca3e339345d8c832dba`
  - `mingw-w64_12.0.0-5.dsc`
    `534adcd192d222180ebdda13c8efa9270dcc94a560739944e8d91ea8b3f85ea1`

`make-source-bundle.py --verify <zip>` and `tools/lean-ffmpeg/verify-source-bundle.ps1 -Path <zip>`
(the release verifier) reject a missing zip, missing/empty/unexpected entries, missing
`SHA256SUMS.txt`, any expected file not listed in `SHA256SUMS.txt`, or any SHA-256 mismatch. The
upstream URLs are in `make-source-bundle.py` and `build.sh`; the Debian files come from
`http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/`. `build.sh` fails before
building if the installed GCC (`gcc-14` `14.2.0-19`), gcc-mingw-w64 (`27`) or mingw-w64 (`12.0.0-5`)
package source versions differ from the `make-source-bundle.py` pins; keep the constants in sync.

### Urgent releases and recovery

- **Temporary outage (GitHub Actions or network):** re-run the failed jobs of the same workflow run
  (`gh run rerun <run-id> --failed` or **Re-run failed jobs** in GitHub). The Store job stays before
  the GitHub release; `publish-store.ps1` reports pending submission status and package entries and
  skips only when an accepted pending or last-published submission (with a matching `CommitStarted`
  pending submission polled until it settles) has a non-`PendingDelete` package matching the local
  version (or a blank version's leaf file name); it never deletes or replaces a submission and has a
  check-then-submit race window. The publish script resumes a leftover draft or refuses to touch an
  already published release. Do not delete the tag or create a second release; see **Store and
  GitHub failure recovery** above.
- **Long outage (build container or upstream sources unavailable):** releases no longer build
  FFmpeg or fetch upstream sources, so a build-container outage does not affect app releases; the
  committed `ffmpeg.exe` is already in the tag. The `build` job still downloads the pinned
  corresponding-source asset from GitHub. If that asset is missing or unreachable, restore the
  exact file at its pinned release URL (its SHA-256 must equal `SOURCE_SHA256` in
  `tools/lean-ffmpeg/ffmpeg-pin.txt`) or fix GitHub connectivity before rerunning. Do not rebuild
  FFmpeg for a release and do not add inputs, toggles or a configuration system for this path.
  Changing FFmpeg itself requires the manual `Lean FFmpeg` workflow; if Docker or upstream sources
  are unavailable, defer the FFmpeg update (app releases continue with the committed binary and
  pinned source asset).
- **Broken workflow:** fix the workflow in a commit, bump the patch version (for example `1.6.0`
  to `1.6.1`) with the normal version files, `Versioning`, `decisions.md` and
  `release-notes/<version>.md` updates, then tag and push the new version. Never reuse or overwrite
  a failed tag or published release; the publish script stops with a clear error if a published
  release already exists for the tag.

### Clean developer build and CI status

From a clean clone, rebuild with Docker (`docker build --platform linux/amd64 -t
born-lean-ffmpeg-builder -f tools/lean-ffmpeg/Dockerfile tools/lean-ffmpeg`, then `docker run --rm
-v "${PWD}:/work" -w /work -e JOBS=4 born-lean-ffmpeg-builder bash tools/lean-ffmpeg/build.sh`),
or extract the corresponding-source zip and follow its `README.md`. To regenerate notices after that
build run `python tools/lean-ffmpeg/scan-notice-sources.py` and `python tools/lean-ffmpeg/make-notices.py`
(see `docs/integrations/ffmpeg.md`). The Dockerfile apt step retries up to five times.

GitHub Actions run `52409009121` passed the earlier lean `workflow_call` build, clean-build notice
check, artifact handoff, Windows smoke test, workspace tests and MSI build. Tag run `52517487471`
(`v1.6.0`) passed `version`, `lean_ffmpeg`, and `build`, but `store_submit` failed with HTTP 403, so
`publish` was skipped and both the Store upload and the GitHub publish were done by hand. Tag run
`52593908442` (`v1.6.1`) passed every job — `version` (secret and release-notes gate),
`lean_ffmpeg` build/test (the source of the committed `ffmpeg.exe` above), `build` (both test
configurations, `build-store.ps1`, `test-store.ps1`, `latest.json`, attestation and artifacts),
`store_submit` (automatic Microsoft Store submission, accepted on 2026-12-29 UTC) and `publish`
(draft-first GitHub release with the MSI, `latest.json` and `BornCompress-FFmpeg-source.zip`). The
pin-based `release.yml` (no FFmpeg build job) was validated locally; the next tag run is its first
end-to-end GitHub and Store run.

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
- `AppxManifest.xml` version is `1.6.1.0`; bump it with each release. Built artifacts
  (`staging/`, `.msix`, `mapping.txt`, certs) are gitignored.
- The installed helpers under `shell\` are `register-shell.ps1`, `unregister-shell.ps1`,
  `trust-shell.ps1`, `untrust-shell.ps1` (deferred custom actions) and `remove-per-user.ps1`.
  `register.reg`/`unregister.reg` no longer exist.

## Release Checklist

- [ ] **Lean FFmpeg and source:** `scripts/check-release.ps1` accepts the committed `ffmpeg.exe` against `tools/lean-ffmpeg/ffmpeg-pin.txt`; `FFMPEG_SHA256`, `SOURCE_SHA256` and `SOURCE_URL` match the binary and corresponding-source release asset; the release `build` job verifies pin/source hash and `verify-source-bundle.ps1` before Store; preflight passes (`-L` reports GPL version 2 or later; `-version` reports FFmpeg 9.1 with the configuration flags in the notices); the draft-first release publishes the source zip next to the MSI. When FFmpeg changes, the manual `Lean FFmpeg` workflow passed its clean-build notice check and the source asset was published before the binary/pin/notices commit. (GitHub run `52593908442` for `v1.6.1` passed every job, including automatic Store submission and GitHub publish, using the old inherent-rebuild workflow; the pin-based workflow's first tag run is still pending.)
- [ ] `cargo test --workspace --manifest-path native\Cargo.toml` passes; `cargo test --workspace --features store` also passes
- [ ] `cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml` and with `--features store` are clean
- [ ] `.\native\package.ps1` succeeds (expect 39 files)
- [ ] `.\installer\build-msi.ps1` succeeds (49 files installed); elevated install/uninstall is clean; click through install, maintenance and uninstall
- [ ] `.\installer\build-store.ps1` succeeds and `.\installer\test-store.ps1 installer\out\BornCompress-<version>-x64.msix` passes with the lean `ffmpeg.exe`; package version, manifest capability/restriction checks, both notices, release/source pointer, packaged exe forbidden-string scan (UTF-8 and UTF-16) and GPL v2+ binary check pass
- [ ] Smoke test `dist\BornCompress.exe` (empty, pick/drop, trim + apply + compress to ~19MB, Save to remembered across restart, copy path, Done `Show in folder` selects the output in its real folder even when the path has spaces, cancel, close mid-encode, long warning, error details, light/dark, update banner with local feed)
- [ ] Store build: debug build with `--features store` and `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1|error|installing` shows `Update available` / fake download and install progress / error with `Details` / return to banner, the notice stays on Working with `Install update` disabled, and compression is blocked while installing; two windows compress at the same time (shared lock); one compressing while another tries to install is refused with the busy message in the update banner (also on Trim) and succeeds on retry after the encode ends; one installing while another tries to compress is refused with the busy InfoBar; release `native\target\store\release\BornCompress.exe` has no `latest.json`, `api.github.com/repos/`, `msiexec`, `BornCompress-update`, `BornCompressUpdate`, `BornCompress-Setup.msi`, `--update-failed`, `BORNCOMPRESS_STORE_UPDATE_SIMULATE` or `BORNCODE_STORE_UPDATE_SIMULATE` strings in UTF-8 or UTF-16 (each updater string was found in the MSI build's exe and each simulation string in the debug Store build's exe); MSI `native\target\release\BornCompress.exe` has no Store API/`RegisterApplicationRestart` strings
- [ ] Store real update (manual, requires Store package in a private audience/flight and a newer Store version): launch shows `Update available`; `Install update` shows Windows consent dialogs, `Downloading update. NN%` then `Installing update. NN%`, and `Cancel`/`Cancelling...` is available with no timeout during dialogs; pressing `Cancel` or declining returns to the banner; a failed `Cancel()` resets `Cancelling...`; complete closes the app (unless compressing) and `Updated to X.Y.Z` appears on any launch (also on Trim) when the recorded pre-update version differs (also when Windows does not restart the app itself), then clears the record once; no message when the recorded version matches, with the record kept while another window holds the install lock and stale cleanup taking a shared `activity.lock` (rather than an exclusive one) so it conflicts with an installer but not encoders; low-battery/Wi-Fi/other errors show type-specific copy with `Details`/`HRESULT`; two windows can compress together, while a second instance trying to install during compression or compress during install gets the busy message (in the update banner on Trim) and keeps its pending update for retry; a busy long-video confirmation closes so the busy InfoBar is visible and the selected video can retry; an unopenable lock file shows the app data folder error in the update banner and keeps the update available; no banner/crash offline or without package identity; Store manifest still only `runFullTrust`
- [ ] Smoke test `dist\BornCompress-cli.exe` (copy path, encode, `--yes`, `--version`, error codes)
- [ ] `cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench` if encoding changed
- [ ] MSIX version bumped with the app; elevated install trusts the cert, registers the sparse package, the Windows 11 right-click menu shows **Compress to ~19MB**, and clicking it opens Trim with the BornCompress icon in the taskbar (no gray placeholder)
- [ ] Store secrets configured once (see **One-time Microsoft Store setup**) and client secret expiry recorded
- [ ] After the Store submission, screenshot captions and **What's new** text checked in Partner Center and corrected if needed
- [ ] Store listing title checked in Partner Center: `listings.<language>.baseListing.title` is copied from the last submission, not read from package `DisplayName` ([submission API](https://learn.microsoft.com/en-us/windows/uwp/monetize/manage-app-submissions); [`msstore` v0.4.5](https://github.com/microsoft/msstore-cli/blob/v0.4.5/MSStore.CLI/Helpers/IStorePackagedAPIExtensions.cs)); to show **Born Compress** in the Store, reserve the name and edit the listing by hand ([name reservations](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/manage-app-name-reservations))
- [ ] README/DESIGN screenshots refreshed if the UI changed
- [ ] `release-notes/<version>.md` exists, is non-empty and has been reviewed; `release-notes/<version>-store.txt` is plain text within 1500 characters with no GitHub download links and is ready to paste into Partner Center **What's new**
- [ ] Tag `vX.Y.Z` equal to `Cargo.toml` version; release workflow checks the release notes, verifies the committed `ffmpeg.exe` pin and pinned source asset, builds MSI + Store MSIX and uploads artifacts, submits to the Store automatically first and publishes MSI + latest.json + `BornCompress-FFmpeg-source.zip` to GitHub with the notes file. If `store_submit` fails, use Store and GitHub failure recovery and the fallback [Store upload guide](../store-upload-guide/index.html); if GitHub publish fails after Store submission, finish it before Store certification ends
- [ ] Scan the MSI downloaded from the GitHub Release (not a local build) on virustotal.com; add the real result, link and screenshot to the release notes, including any detections. README holds only the steps, no per-version results

## Release hooks

`scripts/check-release.ps1` compares the repository with the tags on GitHub.

- `.githooks/pre-commit` rejects a commit when `main` is behind `origin/main`, when the version is older
  than the newest published tag, when the version differs between `Cargo.toml`, `Cargo.lock`,
  `AppxManifest.xml`, `AGENTS.md` and `CLAUDE.md`, when the version has no entry under Versioning
  and in `decisions.md`, or when the committed/staged `ffmpeg.exe` blob SHA-256 does not match
  `FFMPEG_SHA256` in `tools/lean-ffmpeg/ffmpeg-pin.txt`. Offline, it compares with local tags.
- `.githooks/pre-push` runs the same checks on the tagged commit, and requires the tag to match the version
  and be newer than every published tag.

## Versioning

`1.6.1` - Large x264 encodes (4K only, above 2560×1440; 1440p unchanged from 1.6.0) always add `-rc-lookahead 15`; decoder/encoder thread caps (8/12) still only lower automatic counts. On a 60 s 4K test on a 12-thread PC, peak commit was 2424.7 MB vs 3324.9 MB old (-27%) with mean VMAF -0.060 (lookahead 8 and 10 were rejected comparisons; PCs with fewer threads save less, about 6-9% at 2/4/6/8 CPUs); on a 2 s 4K test the new command used less peak memory than old at 2/4/6/8 CPUs (old 12-CPU run skipped), and under a 2500 MiB Job Object limit old failed while new completed. The Microsoft Store build now shows `Updated to X.Y.Z` on right-click and Trim launches and keeps it across windows, reports busy vs app-data lock errors correctly, keeps the busy message visible with the long-video prompt, and coordinates compression/install through `activity.lock`; these Store notice fixes apply to updates made from 1.6.1 onward. The MSI/GitHub build changes only the large-x264 settings. Release notes: `release-notes/1.6.1.md`, Store text: `release-notes/1.6.1-store.txt`. Released on 2026-12-29 UTC: GitHub Actions run `52593908442` passed every job, submitted v1.6.1 to the Microsoft Store automatically (the first successful automatic `store_submit`, since accepted) and published the GitHub release; the lean GPL v2+ `ffmpeg.exe` built by that run is now committed at the repo root.

`1.6.0` - The Microsoft Store build checks Microsoft Store updates at launch, shows `Update available`, installs with progress and cancel, reports per-type errors with `Details`/`HRESULT`, and shows `Updated to X.Y.Z` on any launch when a recorded pre-update version differs; it never contacts GitHub for updates or shows the star count. The notice first ships in 1.6.0, so it first helps when the Store release after 1.6.0 is available. The MSI/GitHub build is unchanged. Ships the lean GPL v2+ FFmpeg build (about 19 MB instead of about 105 MB), with notices and corresponding source, a 25 MB MSI (down from 50 MB in 1.5.15) and a 31 MB Store package (down from 62 MB), plus new brand artwork. Release notes now live in `release-notes/<version>.md`, with Store "What's new" text in `release-notes/<version>-store.txt`. (Store real-update verification is still a manual desktop check.) 1.6.0 was submitted to the Store by hand on 2026-12-29 (the workflow's `store_submit` step returned HTTP 403), then published to GitHub with `scripts\publish-release.ps1` from run `52517487471`'s artifacts.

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
