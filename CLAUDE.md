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
| Version | 1.5.15 |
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
| Rebuilding lean FFmpeg, notices or source bundle | `docs/integrations/ffmpeg.md` (Lean FFmpeg Build), `tools/lean-ffmpeg/`, `docs/build/build-and-release.md` |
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
├── .github/workflows/release.yml # Tag v* -> leans on lean FFmpeg, verifies artifacts, tests, package, MSI, latest.json, source zip, GitHub Release
├── .github/workflows/lean-ffmpeg.yml # Reusable/manual lean FFmpeg build, source bundle + smoke test
├── tools/lean-ffmpeg/           # Lean MinGW ffmpeg.exe build, notices/scan, source bundle + smoke test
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
│   ├── testing/testing-strategy.md # Rust tests + manual checklist
│   ├── reference/
│   │   ├── constants.md         # Tunable constants and Discord limits
│   │   └── ui-strings.md        # English UI string reference
│   └── demo/                    # README screenshots
├── native/
│   ├── Cargo.toml               # Workspace (version 1.5.15): core, gui, cli, bench
│   ├── package.ps1              # cargo build + stage lean dist/
│   └── crates/
│       ├── core/                # Compression logic, FFmpeg runner, trim, update, WinHTTP
│       ├── gui/                 # windows-reactor app -> BornCompress.exe
│       ├── cli/                 # Console CLI -> BornCompress-cli.exe
│       └── bench/               # encode-bench developer tool
├── installer/
│   ├── BornCompress.wxs         # Per-machine WiX MSI source
│   ├── build-msi.ps1            # Downloads WiX 3.11, validates shell stage, builds MSI
│   ├── Ui.wxs                   # Installer pages
│   ├── make-art.ps1             # Renders assets/hero.bmp from the logo
│   ├── licenses/                # FFmpeg GPL text and third-party notices for ffmpeg.exe
│   ├── shell/                   # MSI helper scripts: trust cert + register sparse MSIX
│   └── assets/                  # hero.bmp
├── shell_extension/             # Windows COM shell extension (C++) + MSIX script
├── .githooks/                   # pre-commit / pre-push release checks (core.hooksPath)
├── scripts/check-release.ps1    # Version, release-note and outdated-checkout checks
├── scripts/publish-release.ps1  # Draft-first GitHub Release publish + asset verification
├── assets/brand/                # borncompress logo, icon, banner (replaces old brand)
├── dist/                        # Staged runnable app (gitignored)
├── DESIGN.md                    # BornCompress design system
├── CLAUDE.md / AGENTS.md        # This hub
├── decisions.md                 # Design decisions log
├── README.md                    # User-facing documentation
└── LICENSE                      # MIT License
```

---

## Quick Commands

Store draft: `pwsh -File installer/build-store.ps1` creates an unsigned full
MSIX for Partner Center. See [[docs/build/build-and-release]] for release checks.

```powershell
.\native\package.ps1                                  # build workspace + stage dist/
.\installer\build-msi.ps1                             # -> installer\out\BornCompress-Setup.msi
native\target\release\BornCompress.exe                # run GUI (or dist\BornCompress.exe)
native\target\release\BornCompress-cli.exe "video.mp4" # CLI (--yes / --version)
cargo test --workspace --manifest-path native\Cargo.toml
cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench
```

---

## Working Rules

1. **English-only UI, no botsplaining** - all user-facing strings are English; no filler captions, no narration of controls, no disclaimers. Check [[docs/reference/ui-strings]] and `DESIGN.md`.
2. **FFmpeg only** - no ffprobe. Use `borncompress_core::find_ffmpeg` and handle the missing case (GUI InfoBar, CLI message + exit 1).
3. **Core owns the rules** - bitrate, trim args, command building, copy threshold, long-video threshold, progress/duration parsing, frame extraction, update logic and cleanup live in `crates/core`; GUI and CLI call them.
4. **Output never exceeds 19 MB** - Discord's free limit is 20 MB (raised from 10 MB in August 2026). Encode through `EncodeJob::run`, which re-encodes anything over `MAX_OUTPUT_BYTES`; keep the constants in `crates/core`, see [[docs/reference/constants]].
5. **windows-reactor is pinned** - `=0.101.0` is a preview API with no MediaPlayerElement; trim plays video through `MediaPlayer` frame-server mode into a `SwapChainPanel` (`gui/src/player.rs`), with FFmpeg stills as fallback. Keep UI code thin; blocking work stays on worker threads and returns through `ComponentCompletion`; UI updates only on the UI thread.
6. **Version + release stay in sync** - `native/Cargo.toml` is the single version source (`1.5.15`); tags are `vX.Y.Z` and must match it; the release workflow uploads `BornCompress-Setup.msi` + `latest.json` + `BornCompress-FFmpeg-source.zip` for the in-app updater and corresponding-source compliance.
7. **Check the published version first** - run `git fetch --tags` and `git status` before changing code; this checkout can be behind releases made elsewhere. The next version follows the newest tag on GitHub. Record every release under Versioning in [[docs/build/build-and-release]] and in `decisions.md` with the version in the heading. `.githooks` enforces this; enable it once per clone with `git config core.hooksPath .githooks`.
8. **Lean FFmpeg, notices and source bundle** - from the next release, releases ship the lean GPL v2+ `ffmpeg.exe` built by the reusable/manual `lean-ffmpeg.yml` workflow; published `1.5.15` still contains the stock GPL v3 build. The release verifies the binary and source-bundle SHA-256 outputs, and the lean build fails if clean-build notices differ from `installer/licenses`. `make-notices.py` verifies all pinned archives and `build/lean/mingw-doc/` SHA-256s before writing; `scan-notice-sources.py` derives `notice-sources.txt`; `make-source-bundle.py` pins Debian snapshot sources and `.dsc` checksums; `build.sh` checks installed GCC/gcc-mingw-w64/mingw-w64 package versions against those pins. Regenerate both notices and manifest after a clean build, and keep the source bundle outside `dist/` (package.ps1 wipes `dist/`). See [[docs/integrations/ffmpeg]] and `tools/lean-ffmpeg/THIRD-PARTY.md`.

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

### Testing
- [[docs/testing/testing-strategy]] - cargo tests, fake FFmpeg, update/trim tests, manual checklist

### Reference
- [[docs/reference/constants]] - tunable constants, impact analysis, Discord limits
- [[docs/reference/ui-strings]] - English UI string reference table

---

## Key Warnings

- **English-only UI, no botsplaining** - see [[docs/reference/ui-strings]] and `DESIGN.md`
- **FFmpeg required but not in repo** - single `ffmpeg.exe` (stock GPL v3 in published `1.5.15`; lean GPL v2+ from the next release); see [[docs/integrations/ffmpeg]]
- **From the next release, lean FFmpeg is the shipped GPL v2+ binary** - `tools/lean-ffmpeg/` builds it into `dist\lean\ffmpeg.exe` via the reusable/manual `.github/workflows/lean-ffmpeg.yml`; release downloads and SHA-256-verifies it and the source zip, copies `ffmpeg.exe` to repo root for `package.ps1`/MSI, and uploads the corresponding-source zip. GitHub Actions workflow has not yet run on GitHub; local container validation exists; see [[docs/integrations/ffmpeg]]
- **Release publish is draft-first** - `scripts/publish-release.ps1` refuses an already published tag, creates/resumes a draft, uploads and verifies the three assets, then publishes; urgent-release recovery is in [[docs/build/build-and-release]]
- **Notices are generated and hash-checked** - `make-notices.py` verifies all five archive SHA-256s and the three `build/lean/mingw-doc/` files before writing; `build.sh` calls `extract-mingw-doc.sh` and tees `build/lean/build.log`; regenerate with `scan-notice-sources.py` then `make-notices.py`; `THIRD-PARTY.md` records the widened regex, attribution rescan and counts
- **Corresponding source bundle** - `make-source-bundle.py` creates deterministic `dist\BornCompress-FFmpeg-source.zip` from pinned upstream + Debian snapshot archives (verifies `.dsc` hashes); `verify-source-bundle.ps1` checks it in release; it stays in `corresponding-source\` (not `dist\`) and uploads next to the MSI; updater still reads only `latest.json` + MSI
- **Installer `-ShellStageDir`** - validates three shell artifacts and MSIX `AppxManifest.xml` `<Identity Version>` (`$Version.0` for X.Y.Z) before clearing `installer\out`; helper scripts always come from `installer\shell\`
- **Bitrate formula is approximate** - output may vary; see [[docs/reference/constants]]
- **NVENC can overshoot on long low-bitrate inputs** - `EncodeJob::run` retries with x264 when the result is over 19 MB; see [[docs/reference/constants]]
- **Context menu is video-only** - never register under `*`; see [[docs/integrations/shell-extension]]
- **Windows 10 has its own menu and link step** - the MSI writes a registry menu below build 22000, and `gui/build.rs` delay-loads a Windows 11-only API; see [[docs/integrations/shell-extension]] and [[decisions]]
- **Videos over 5 minutes ask first** - based on the selected trim duration; GUI `ContentDialog`, CLI console prompt / `--yes`
- **Trim is GUI-only** - CLI has no trim flags yet; trim adds `-ss`/`-t` to the same FFmpeg encode
- **Closing the window or cancelling must stop FFmpeg and delete the partial output** - verified via worker join on drop and cleanup tests
- **Auto-update runs on launch only** - GitHub `releases/latest` → `latest.json` → `BornCompress-Setup.msi` (SHA-256 verified, per-machine `msiexec /passive`; Windows shows UAC)
- **The app reopens after an update** - the MSI (`ReopenApp`, only `/passive` upgrades) opens it with `--updated`; a temp copy of the CLI waits for msiexec and opens it with `--update-failed=<code>` on failure. Don't make both do the same case; see [[docs/features/entry-modes]]
- **Updates install in place and roll back** - keep `MajorUpgrade Schedule="afterInstallExecute"`, `REINSTALLMODE=amus` and the menu registration after `RemoveExistingProducts`; see [[docs/build/build-and-release]]
- **Context-menu launch must stay unpackaged** - the extension runs in a packaged `dllhost` surrogate and its child processes inherit that package identity, which gives a gray placeholder taskbar icon. `LaunchFromExplorer` starts the app through the desktop Explorer instead; `ShellExecuteW` is only the fallback. The manifest's `Executable` does not affect this. Verify by invoking the registered command, not by launching the exe
- **GUI settings** - `%APPDATA%\BornCompress\settings.json` remembers the last Save-to folder, the `Same folder as the video` checkbox and the Trim volume; write through `update_settings` so one setting never erases another. The CLI ignores it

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
