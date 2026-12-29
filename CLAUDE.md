# BornCompress - Project Hub

> Central operational hub for AI agents working on this codebase.
> Full documentation: [[docs/_index]].
> Stable rules: `./.claude/rules/`.

---

## Identity

| Field | Value |
|-------|-------|
| Name | BornCompress |
| Type | Desktop utility (Windows 10/11, WinUI 3) |
| Stack | Rust 1.95+, windows-reactor 0.101 (WinUI 3), windows-pickers, windows-sys (Shell + WinHTTP), FFmpeg, WiX 3.11 MSI, C++ shell extension |
| Version | 1.6.1 |
| License | MIT |

---

## Read First

- `./.claude/rules/*` - stable rules (always apply)
- `docs/_index.md` [[docs/_index]] - full documentation map
- `docs/project/overview.md` [[docs/project/overview]] - project identity and context
- `README.md` [[README]] - user-facing introduction

---

## Task Routing

| Task | Read First |
|------|------------|
| Modifying compression / bitrate logic | `docs/features/compression-workflow.md` |
| Trim UI or FFmpeg trim args | `docs/features/compression-workflow.md`, `docs/features/entry-modes.md` |
| Adding or modifying UI strings (English) | `docs/reference/ui-strings.md`, `DESIGN.md` |
| Changing FFmpeg commands or path discovery | `docs/integrations/ffmpeg.md` |
| Changing `ffmpeg.exe`, rebuilding lean FFmpeg, notices or source bundle | `docs/integrations/ffmpeg.md` (Lean FFmpeg Build), `tools/lean-ffmpeg/`, `docs/build/build-and-release.md` |
| Auto-update / GitHub release workflow | `docs/build/build-and-release.md`, `docs/architecture/structure.md` |
| Installer (MSI) or MSIX shell extension | `docs/build/build-and-release.md`, `docs/integrations/shell-extension.md` |
| Writing tests | `docs/testing/testing-strategy.md` |
| Tuning constants or Discord limits | `docs/reference/constants.md` |
| Adding new entry mode or CLI behavior | `docs/features/entry-modes.md` |

---

## Directory Tree (Authoritative)

```text
borncompress/
├── .claude/rules/               # Stable rules (coding style, English UI, no botsplaining)
├── .github/workflows/release.yml # Tag v* -> secret/version gate, pin + pinned source verify, tests, MSI + Store MSIX, Store submit, GitHub Release
├── .github/workflows/lean-ffmpeg.yml # Manual (workflow_dispatch) lean FFmpeg build, source bundle + smoke test
├── tools/lean-ffmpeg/           # Lean MinGW ffmpeg.exe build, ffmpeg-pin.txt, notices/scan, source bundle + smoke test
├── release-notes/               # Per-version GitHub release notes (e.g. 1.6.1.md), read by release.yml
├── docs/
│   ├── _index.md                # Documentation navigation hub
│   ├── project/overview.md      # Project identity and context
│   ├── architecture/structure.md # Crates, state machine, threading, update
│   ├── features/
│   │   ├── compression-workflow.md  # Core compression + trim workflow
│   │   └── entry-modes.md       # GUI, CLI, context menu modes
│   ├── integrations/
│   │   ├── ffmpeg.md            # FFmpeg usage, trim, frame extraction, parameters
│   │   └── shell-extension.md   # Windows COM shell extension
│   ├── build/build-and-release.md # Cargo, package, MSI (WiX), release workflow, MSIX
│   ├── store-upload-guide/       # Fallback manual Microsoft Store upload guide (Thai, HTML + images)
│   ├── testing/testing-strategy.md # Rust tests + manual checklist
│   ├── reference/
│   │   ├── constants.md         # Tunable constants and Discord limits
│   │   └── ui-strings.md        # English UI string reference
│   └── demo/                    # README screenshots
├── native/
│   ├── Cargo.toml               # Workspace (version 1.6.1): core, gui, cli, bench
│   ├── package.ps1              # cargo build + stage lean dist/
│   └── crates/
│       ├── core/                # Compression logic, FFmpeg runner, trim, update, WinHTTP
│       ├── gui/                 # windows-reactor app -> BornCompress.exe
│       ├── cli/                 # Console CLI -> BornCompress-cli.exe
│       └── bench/               # encode-bench developer tool
├── installer/
│   ├── BornCompress.wxs         # Per-machine WiX MSI source
│   ├── build-msi.ps1            # Downloads WiX 3.11, validates shell stage, builds MSI
│   ├── build-store.ps1          # Unsigned full Store MSIX with lean notices + source pointer
│   ├── test-store.ps1           # Validates Store package, notices and packaged lean ffmpeg.exe
│   ├── Ui.wxs                   # Installer pages
│   ├── make-art.ps1             # Renders assets/hero.bmp from the logo
│   ├── licenses/                # FFmpeg GPL text and third-party notices for ffmpeg.exe
│   ├── shell/                   # MSI helper scripts: trust cert + register sparse MSIX
│   └── assets/                  # hero.bmp
├── shell_extension/             # Windows COM shell extension (C++) + MSIX script
├── .githooks/                   # pre-commit / pre-push release checks (core.hooksPath)
├── scripts/check-release.ps1    # Version, release-note, ffmpeg.exe-pin and outdated-checkout checks
├── scripts/publish-store.ps1    # Checks pending submission status, skips same committed version, submits MSIX (no cert wait)
├── scripts/publish-release.ps1  # Draft-first GitHub Release publish + asset verification
├── assets/brand/                # borncompress logo, icon, banner (replaces old brand)
├── dist/                        # Staged runnable app (gitignored)
├── ffmpeg.exe                   # Committed lean GPL v2+ FFmpeg (pinned in tools/lean-ffmpeg/ffmpeg-pin.txt; ~19 MB)
├── DESIGN.md                    # BornCompress design system
├── CLAUDE.md / AGENTS.md        # This hub
├── decisions.md                 # Design decisions log
├── README.md                    # User-facing documentation
└── LICENSE                      # MIT License
```

---

## Quick Commands

Store package: `pwsh -File installer\build-store.ps1` builds and verifies the unsigned full MSIX
for Partner Center. See [[docs/build/build-and-release]] for setup, release checks and recovery.

```powershell
.\native\package.ps1                                  # build workspace + stage dist/
.\installer\build-msi.ps1                             # -> installer\out\BornCompress-Setup.msi
native\target\release\BornCompress.exe                # run GUI (or dist\BornCompress.exe)
native\target\release\BornCompress-cli.exe "video.mp4" # CLI (--yes / --version)
cargo test --workspace --manifest-path native\Cargo.toml
cargo test --workspace --features store --manifest-path native\Cargo.toml
cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench
```

---

## Working Rules

1. **English-only UI, no botsplaining** - all user-facing strings are English; no filler captions, no narration of controls, no disclaimers. Check [[docs/reference/ui-strings]] and `DESIGN.md`.
2. **FFmpeg only** - no ffprobe. Use `borncompress_core::find_ffmpeg` and handle the missing case (GUI InfoBar, CLI message + exit 1).
3. **Core owns the rules** - bitrate, trim args, command building, copy threshold, long-video threshold, progress/duration parsing, frame extraction, update logic and cleanup live in `crates/core`; GUI and CLI call them.
4. **Output never exceeds 19 MB** - Discord's free limit is 20 MB (raised from 10 MB in August 2026). Encode through `EncodeJob::run`, which re-encodes anything over `MAX_OUTPUT_BYTES`; keep the constants in `crates/core`, see [[docs/reference/constants]].
5. **windows-reactor is pinned** - `=0.101.0` is a preview API with no MediaPlayerElement; trim plays video through `MediaPlayer` frame-server mode into a `SwapChainPanel` (`gui/src/player.rs`), with FFmpeg stills as fallback. Keep UI code thin; blocking work stays on worker threads and returns through `ComponentCompletion`; UI updates only on the UI thread. Keep `windows`, `windows-sys`, `windows-reactor` and `windows-pickers` pinned at `=0.101.0`; Store-only extra `windows` features belong under the GUI `store` Cargo feature so MSI builds do not import Store APIs.
6. **Version + release stay in sync** - `native/Cargo.toml` is the single version source (`1.6.1`); tags are `vX.Y.Z` and must match it; one tag builds and releases both the GitHub installer (`BornCompress-Setup.msi` + `latest.json` + `BornCompress-FFmpeg-source.zip`) and the Microsoft Store MSIX from the same committed lean `ffmpeg.exe` (verified against its pin) and pinned corresponding-source asset. Each version needs `release-notes/<version>.md`; the workflow fails early in the `version` job if it is missing or empty and reads it for the GitHub release notes.
7. **Check the published version first** - run `git fetch --tags` and `git status` before changing code; this checkout can be behind releases made elsewhere. The next version follows the newest tag on GitHub. Record every release under Versioning in [[docs/build/build-and-release]] and in `decisions.md` with the version in the heading. `.githooks` enforces this; enable it once per clone with `git config core.hooksPath .githooks`. `scripts/check-release.ps1` also rejects any commit whose committed/staged `ffmpeg.exe` blob does not match `tools/lean-ffmpeg/ffmpeg-pin.txt`.
8. **Lean FFmpeg, notices and source bundle** - 1.6.0+ ships the lean GPL v2+ `ffmpeg.exe` committed at the repo root; published `1.5.15` contains the stock GPL v3 build. `tools/lean-ffmpeg/ffmpeg-pin.txt` pins the binary SHA-256 and the corresponding-source SHA-256 and release asset URL. Release verifies the committed binary and downloads/validates the pinned source bundle before Store; it never rebuilds FFmpeg. The manual `workflow_dispatch` `lean-ffmpeg.yml` workflow builds a new binary/source bundle when FFmpeg changes; publish the source asset before replacing `ffmpeg.exe`, then update the pin and notices in one commit. Never ship a new binary with an old source bundle; each FFmpeg change adds about 19 MB to the repository. The lean workflow fails if clean-build notices differ from `installer/licenses`. `make-notices.py` verifies all pinned archives and `build/lean/mingw-doc/` SHA-256s before writing; `scan-notice-sources.py` derives `notice-sources.txt`; `make-source-bundle.py` pins Debian snapshot sources and `.dsc` checksums; `build.sh` checks installed GCC/gcc-mingw-w64/mingw-w64 package versions against those pins. Regenerate both notices and manifest after a clean build, and keep the source bundle outside `dist/` (package.ps1 wipes `dist/`). See [[docs/integrations/ffmpeg]] and `tools/lean-ffmpeg/THIRD-PARTY.md`.

---

## Doc Workflow

When creating or significantly modifying a feature:

1. Create or update the feature doc in `docs/features/` (or appropriate category)
2. Add wiki links in the doc's Related section
3. Add entry to the Documentation Map below
4. Update `docs/_index.md` if a new doc was created
5. Update `decisions.md` if a design choice was made

### Where to put docs

| Category | Path | When |
|----------|------|------|
| Feature workflow | `docs/features/` | New user-facing behavior |
| Architecture | `docs/architecture/` | Structural changes |
| Reference | `docs/reference/` | New constants, config options |
| Build/release | `docs/build/` | Build process changes |
| Integration | `docs/integrations/` | External tool changes |

---

## Documentation Map

### Project
- [[docs/project/overview]] - purpose, users, tech stack, resources
- [[DESIGN]] - BornCompress design system applied to this app

### Architecture
- [[docs/architecture/structure]] - crates, UI state machine, trim workers, update flow, threading

### Features
- [[docs/features/compression-workflow]] - bitrate calculation, trim, FFmpeg execution, progress tracking, troubleshooting
- [[docs/features/entry-modes]] - GUI, CLI, auto-update, and right-click context menu modes

### Integrations
- [[docs/integrations/ffmpeg]] - FFmpeg path discovery, duration probe, trim/frame extraction, parameters
- [[docs/integrations/shell-extension]] - Windows COM shell extension, build, install, registry

### Build
- [[docs/build/build-and-release]] - Cargo, `native/package.ps1`, WiX MSI, release workflow, MSIX, checklist
- [docs/store-upload-guide/index.html](docs/store-upload-guide/index.html) - fallback manual Microsoft Store upload guide (Thai, screenshots)

### Testing
- [[docs/testing/testing-strategy]] - cargo tests, fake FFmpeg, update/trim tests, manual checklist

### Reference
- [[docs/reference/constants]] - tunable constants, impact analysis, Discord limits
- [[docs/reference/ui-strings]] - English UI string reference table

---

## Key Warnings

- **English-only UI, no botsplaining** - see [[docs/reference/ui-strings]] and `DESIGN.md`
- **FFmpeg committed and pinned** - single lean GPL v2+ `ffmpeg.exe` at repo root (`19,942,912` bytes, SHA-256 `02ddaf7e5a589457275b546622d64f365b7f31607e762b08df86daf71b03cf2a` for v1.6.1; published `1.5.15` had the stock GPL v3 build); `tools/lean-ffmpeg/ffmpeg-pin.txt` binds it to `BornCompress-FFmpeg-source.zip` (SHA-256 `79878a8e3660f7a947de3d56ed5ebb56d0b4ae00a3cd999de2525ab5a34190d6`, v1.6.1 release asset). Each FFmpeg change adds about 19 MB to the repository; see [[docs/integrations/ffmpeg]]
- **Lean FFmpeg builds are manual; releases use the pin** - `.github/workflows/lean-ffmpeg.yml` is `workflow_dispatch` only (no `workflow_call`); run it only when changing FFmpeg, publish the source asset before replacing the binary, then update `ffmpeg.exe`, `ffmpeg-pin.txt` and notices in one commit. GitHub Actions `52409009121` passed the earlier lean workflow; tag run `52593908442` (`v1.6.1`) built the committed binary, passed every job (including `store_submit` and `publish`) and published the v1.6.1 source asset. The current pin-based workflow has local validation only until the next tag run; see [[docs/integrations/ffmpeg]]
- **Release publish is draft-first** - `scripts/publish-release.ps1` refuses an already published tag, creates/resumes a draft, uploads and verifies the three assets, then publishes; `release.yml` reads `release-notes/<version>.md` for the GitHub notes and fails early if missing/empty; urgent-release recovery is in [[docs/build/build-and-release]]
- **Store release ordering and setup** - the `version` job fails early if `AZURE_AD_TENANT_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET` or `SELLER_ID` is missing, never prints them, and passes them only to the steps that need them. The build job verifies the committed `ffmpeg.exe` against its pin, downloads and validates the pinned source bundle before Store, and builds MSI + Store MSIX from that binary; `store_submit` runs before the GitHub `publish` job. Run `52593908442` (`v1.6.1`) submitted to the Store automatically on 2026-12-29 UTC (first successful automatic submission; Store submission accepted); fallback manual upload guide is only for a `store_submit` failure. One-time Entra/Partner Center setup (tenant linked to Partner Center, app registration with Manager role, four secrets, secret expiry) and recovery are in [[docs/build/build-and-release]]
- **Store submissions are never replaced or deleted automatically** - `scripts/publish-store.ps1` reads the MSIX version and leaf file name, reports pending submission status and package entries (file name, `FileStatus`, version) from `msstore apps get` + `msstore submission get`, ignores `PendingDelete` entries, polls a matching `CommitStarted` pending submission every 30 s for up to 10 min (re-checking the ID each poll) until it settles, and exits 0 without submitting only when an accepted pending or last-published submission has a remaining package matching the local version or, when its version is blank, the exact leaf file name `BornCompress-<version>-x64.msix`; uncommitted and failed submissions never skip. Other pending submissions stop with their status (a person may delete an uncommitted or `CommitFailed` draft by hand in Partner Center after checking it). CLI `v0.4.5` `msstore publish` would delete a pending submission when a last-published submission exists, so it runs only after these checks; the check is not a hard duplicate guarantee against concurrent Partner Center actions. `msstore publish` waits only for commit processing, not certification; certification finishes later in Partner Center and the workflow does not poll
- **Store source link and listing metadata** - if the GitHub `publish` job fails after the Store submission, finish the GitHub release before Store certification ends because `FFmpeg-notice.txt` points at `releases/download/v<version>/BornCompress-FFmpeg-source.zip`. After the first automated Store submission, check the screenshot captions and "What's new" text in Partner Center; package submissions copy listing metadata
- **Store certification bug policy** - ordinary bugs wait for certification; serious bugs cancel the pending Store submission by hand; GitHub-first only by explicit order each time; see [[docs/build/build-and-release]]
- **Store package uses lean FFmpeg notices** - `installer/build-store.ps1` / `test-store.ps1` ship and verify `installer/licenses/FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt`, point `FFmpeg-notice.txt` at the version's GitHub release `BornCompress-FFmpeg-source.zip`, and check the packaged `ffmpeg.exe` is the lean GPL v2+ build; no `GPL-3.0.txt` or gyan.dev text. Store keeps its Partner Center identity, separate COM class, unchanged `rescap:Capability Name="runFullTrust"`-only manifest and Store-only update check (no GitHub update/star requests)
- **Store update notice** - Store build (`--features store`) prepares the launch check on the UI thread (`StoreContext.GetDefault`, `IInitializeWithWindow`, `GetAppAndOptionalStorePackageUpdatesAsync`, completion handler signals a channel); a worker only waits for the 10 s timeout, and the UI thread reads results or cancels on timeout; all check failures/timeouts are silent (failure reasons only debug-logged). Banner is `Update available` (no version; API has no target version); `Install update` is blocked while `Screen::Working` via `may_start_update`, and the banner stays visible on Working with Install disabled so Store builds show the notice while compressing. Compression cannot start while a Store install is active (`may_start_job` in `begin_job` only, Compress button disabled, `ConfirmClosed` guard). Compression and Store update install coordinate across windows through `%APPDATA%\BornCompress\activity.lock` using std file locks: every encoding window takes a shared lock (`File::try_lock_shared`) and a Store install takes an exclusive lock (`File::try_lock`); closing the handle releases the lock, including after a crash, so two windows can compress at the same time while an install excludes compression (and another install). If the lock file cannot be opened, encoding continues without a lock; `Install update` shows `Couldn't install the update` / `Couldn't access the app data folder. Try again.` in the update banner, keeps the update available for retry and does not install without the lock. A second instance trying to encode while another installs, or trying to install while another encodes, gets `BornCompress is busy` / `Try again when the other window finishes.`; for `Install update` it appears in the update banner and the pending update is kept so the user can retry; on the Trim screen, where there is no separate error area, the same busy InfoBar appears inside the update banner. If the over-5-minute confirmation meets a busy lock or active local install, the confirmation closes so the busy InfoBar is visible; the selected video stays and `Compress to ~19MB` retries without choosing it again. `begin_job` also shows the busy InfoBar when `may_start_job` blocks it. `Install update` takes the exclusive lock, records the running version in `settings.json` (`store_update_version`) and registers `RegisterApplicationRestart("--updated", RESTART_NO_CRASH | RESTART_NO_HANG)` immediately before `RequestDownloadAndInstallStorePackageUpdatesAsync` on the UI thread; the operation stays on the UI side for a progress Cancel button and no fixed timeout; if `Cancel()` fails, `Cancelling...` is reset and Cancel is enabled again. Progress uses `Downloading update… NN%` until `Deploying`/≥80% then `Installing update… NN%`; `Completed` closes only when not Working and keeps the exclusive install lock until the window closes, `Canceled` unregisters restart, clears the recorded version while still holding the lock and returns to `Update available` for retry; failures unregister, clear the recorded version while still holding the lock, and show type-specific messages (`LowBattery`, `WiFiRecommended`, `WiFiRequired`, `Other`) with HRESULT under `Details` for `Other`. The Store build shows `Updated to X.Y.Z` on any launch (and on Trim) when a recorded pre-update version exists and differs from `APP_VERSION`, then clears the record once; if the recorded version matches, no message is shown, the record stays while another window holds the exclusive install lock, and stale cleanup takes a shared `activity.lock` so an installer's exclusive lock prevents it while encoder shared locks coexist. Settings reads/writes serialize through `settings.lock`. `--updated` is still accepted; MSI unchanged. MSI build has no Store API/restart code; Store build has no GitHub update URLs, msiexec, `--update-failed` or star count (`installer\test-store.ps1` scans `BornCompress.exe` for `api.github.com/repos/` and the other updater/simulation strings in ASCII/UTF-8 and UTF-16; updater strings are present in the MSI build's exe and simulation strings in the debug Store build's exe). Debug Store builds accept `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1|available|simulate|error|installing` (legacy `BORNCODE_STORE_UPDATE_SIMULATE`; release excludes it). Notice first ships in 1.6.0 and first helps with the Store release after 1.6.0; see [[docs/features/entry-modes]] and [[docs/build/build-and-release]]
- **Notices are generated and hash-checked** - `make-notices.py` verifies all five archive SHA-256s and the three `build/lean/mingw-doc/` files before writing; `build.sh` calls `extract-mingw-doc.sh` and tees `build/lean/build.log`; regenerate with `scan-notice-sources.py` then `make-notices.py`; `THIRD-PARTY.md` records the widened regex, attribution rescan and counts
- **Corresponding source bundle** - `make-source-bundle.py` creates deterministic `dist\BornCompress-FFmpeg-source.zip` from pinned upstream + Debian snapshot archives (verifies `.dsc` hashes); the source SHA-256 and release asset URL are pinned in `tools/lean-ffmpeg/ffmpeg-pin.txt`; release downloads and validates that asset before Store, hands it to `publish` as the `corresponding-source` artifact, which uploads next to the MSI; updater still reads only `latest.json` + MSI
- **Installer `-ShellStageDir`** - validates three shell artifacts and MSIX `AppxManifest.xml` `<Identity Version>` (`$Version.0` for X.Y.Z) before clearing `installer\out`; helper scripts always come from `installer\shell\`
- **Bitrate formula is approximate** - output may vary; see [[docs/reference/constants]]
- **NVENC can overshoot on long low-bitrate inputs** - `EncodeJob::run` retries with x264 when the result is over 19 MB; see [[docs/reference/constants]]
- **Large x264 encodes only lower automatic threads and always cap lookahead** - when the probed input is above 2560×1440 (4K only, including portrait and cropped 4K such as 3840×1600) and x264 is used, the command always adds `-rc-lookahead 15`; it adds `-threads 8` before `-i` only when FFmpeg's automatic decoder threads are above 8 and `-threads 12` after `-b:v` only when x264's automatic threads are above 12, using `available_parallelism()` (unknown omits both, low CPU counts never raise threads). The resolution probe selects the FFmpeg-style best input video stream (pixel count plus 5,000,000 default-disposition bonus, skipping attached pictures). 1440p (including 2560×1440 and 1440×2560), 1080p, unknown resolution and NVENC commands are unchanged from 1.6.0; see [[docs/integrations/ffmpeg]] and [[docs/reference/constants]]
- **Context menu is video-only** - never register under `*`; see [[docs/integrations/shell-extension]]
- **Windows 10 has its own menu and link step** - the MSI writes a registry menu below build 22000, and `gui/build.rs` delay-loads a Windows 11-only API; see [[docs/integrations/shell-extension]] and [[decisions]]
- **Videos over 5 minutes ask first** - based on the selected trim duration; GUI `ContentDialog`, CLI console prompt / `--yes`
- **Trim is GUI-only** - CLI has no trim flags yet; trim adds `-ss`/`-t` to the same FFmpeg encode
- **Closing the window or cancelling must stop FFmpeg and delete the partial output** - verified via worker join on drop and cleanup tests
- **Auto-update runs on launch only** - MSI/GitHub build: GitHub `releases/latest` → `latest.json` → `BornCompress-Setup.msi` (SHA-256 verified, per-machine `msiexec /passive`; Windows shows UAC). Store build: Microsoft Store package update API only, never GitHub/msiexec
- **The app reopens after an update** - the MSI (`ReopenApp`, only `/passive` upgrades) opens it with `--updated`; a temp copy of the CLI waits for msiexec and opens it with `--update-failed=<code>` on failure. The Store build registers `RegisterApplicationRestart("--updated", RESTART_NO_CRASH | RESTART_NO_HANG)` immediately before requesting the Store update and unregisters on cancel/failure; it shows `Updated to X.Y.Z` on any launch (and on Trim) when the pre-update version recorded in settings exists and differs from `APP_VERSION`, then clears the record once; a matching version shows no message, keeps the record while another window holds the install lock, and clears it as stale only while holding a shared `activity.lock` (an installer's exclusive lock prevents it; encoder shared locks coexist) (Windows restarts only an app that ran at least 60 s). Don't make both do the same case; see [[docs/features/entry-modes]]
- **Updates install in place and roll back** - keep `MajorUpgrade Schedule="afterInstallExecute"`, `REINSTALLMODE=amus` and the menu registration after `RemoveExistingProducts`; see [[docs/build/build-and-release]]
- **Context-menu launch must stay unpackaged** - the extension runs in a packaged `dllhost` surrogate and its child processes inherit that package identity, which gives a gray placeholder taskbar icon. `LaunchFromExplorer` starts the app through the desktop Explorer instead; `ShellExecuteW` is only the fallback. The manifest's `Executable` does not affect this. Verify by invoking the registered command, not by launching the exe
- **GUI settings** - `%APPDATA%\BornCompress\settings.json` remembers the last Save-to folder, the `Same folder as the video` checkbox, the Trim volume and (Store build only) `store_update_version` recorded before a Store update install; settings reads/writes serialize through `settings.lock` and writes go through `update_settings` so one setting never erases another. The Store build also uses `%APPDATA%\BornCompress\activity.lock` for the shared/exclusive cross-instance file lock; failed/cancelled installs clear only their version's record before dropping the lock, a successful install keeps the lock until the window closes, and a same-version record is cleared as stale only while holding a shared activity lock (which conflicts with an installer's exclusive lock and coexists with encoders). The CLI ignores these files

---

## Definition of Done

- [ ] Change implemented with minimal scope
- [ ] Related docs updated when behavior changed
- [ ] Commit is scoped to one issue/change set
- [ ] `decisions.md` updated for lasting design choices
- [ ] `CLAUDE.md` updated to match current project state

---

## Session Closeout

At the end of each work session:

1. Update `CLAUDE.md` to match current project state
2. Update `decisions.md` with new stable decisions
3. Re-check Documentation Map and links

---

## Related

- [[docs/_index]] - documentation navigation
- [[README]] - user-facing intro
- `./.claude/rules/` - stable rules
- [[decisions]] - design decisions log
