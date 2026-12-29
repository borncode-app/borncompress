# App Architecture

> Rust workspace: a shared core library, a WinUI 3 GUI (`windows-reactor`), a console CLI, and a benchmark tool.

---

## Overview

All compression rules live in `crates/core`. The GUI (`crates/gui`, binary `BornCompress.exe`) is a
thin windows-reactor component with a single-window state machine plus a Trim screen; the CLI
(`crates/cli`, binary `BornCompress-cli.exe`) prints to the console. The WinUI 3 runtime is staged
self-contained beside the executables by `windows-reactor-setup` and copied into `dist\` by
`native/package.ps1`.

## Context Snapshot

- Workspace members: `borncompress-core`, `borncompress-gui`, `borncompress-cli`, `borncompress-bench`
- Pinned crates: `windows = "=0.101.0"`, `windows-reactor = "=0.101.0"`, `windows-pickers = "=0.101.0"`, `windows-sys = "=0.101.0"`
- GUI screens: `Idle` → `Trim` (optional) → `Working` → `Done`; `ContentDialog` for over-5-minute
  confirmation; `InfoBar` for errors; launch-only update banner (GitHub in the MSI build, Microsoft
  Store in the `store`-feature build)
- Worker threads stream events through `ComponentCompletion<Message>`; UI only updates on the UI thread
- `Drop for CompressApp` cancels the worker, joins it and removes trim temp files before the process exits

## When to Read This

- Changing the app structure, threading, trim, update or entry modes
- Locating a function before editing it

Read with:

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/features/entry-modes.md` [[docs/features/entry-modes]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]
- `DESIGN.md` [[DESIGN]]

## Code Structure

```text
native/
├── Cargo.toml                       # workspace version 1.6.1, release profile (thin LTO, strip)
├── package.ps1                      # cargo build --release + lean dist\
└── crates/
    ├── core/                        # borncompress-core (library)
    │   ├── src/lib.rs
    │   │   ├── constants / Encoder / TrimRange / CoreError
    │   │   ├── calculate_video_bitrate, format_duration
    │   │   ├── parse_ffmpeg_time, parse_duration_line, parse_video_resolution (FFmpeg-selected stream)
    │   │   ├── find_ffmpeg / find_ffmpeg_beside / probe_binary
    │   │   ├── get_video_info / get_video_duration (ffmpeg -i metadata, no ffprobe), available_cpus
    │   │   ├── detect_h264_encoder(_with) + cache + NVENC probe
    │   │   ├── build_ffmpeg_command(..., trim) -> CommandPlan (large-x264 caps above 2560×1440, 4K only)
    │   │   ├── should_copy_source, default_output_path, load_default_output_dir / remember_output_dir, load_save_beside_video / remember_save_beside_video, TrimVolume, load_trim_volume / remember_trim_volume, copy_or_remux, remove_partial_output
    │   │   ├── EncodeJob, CancelFlag, run_ffmpeg, extract_frame
    │   │   └── env_flag (BORNCOMPRESS_* with legacy BORNCODE_* fallback)
    │   ├── src/update.rs            # latest.json check, release API fallback, WinHTTP download, SHA-256, msiexec; pure Store state/finish/progress and may_start_update helpers
    │   └── tests/                   # cases.jsonl (43 parser cases), runner.rs, bin/fake_ffmpeg.rs
    ├── gui/                         # borncompress-gui -> BornCompress.exe
    │   ├── build.rs                 # self-contained runtime + rc.exe icon/version from CARGO_PKG_VERSION
    │   ├── Cargo.toml               # store feature adds Store/WinRT/Recovery/Shell windows features only for Store builds
    │   └── src/main.rs              # CompressApp, update states, workers, pickers, dialogs
    │   ├── src/store_update.rs      # store feature only: Store check, UI-thread request, progress, restart, debug simulation
    │   ├── src/trim.rs              # TrimState, timeline geometry, Trim view
    │   └── src/player.rs            # MediaPlayer frame server -> D3D11 swap chain
    ├── cli/                         # borncompress-cli -> BornCompress-cli.exe
    │   └── src/main.rs              # args (--yes/--help/--version), console prompt, exit codes
    └── bench/                       # borncompress-bench -> encode-bench.exe
        └── src/main.rs              # x264/NVENC/copy benchmark -> bench/RESULTS.md
```

## GUI State Machine

```text
   Empty ──choose/drop──► Idle (source + optional Trim range)
                            │  Trim                    │ Compress
                            ▼                          ▼
                         Trim screen ──Apply──► Idle  Working (indeterminate → percent)
                            │ Cancel                  │ NeedsConfirm (>5 min selected clip)
                            └──────────► Idle         ▼
                                                ContentDialog ──Primary──► Working
   Done ──Compress another──► Empty                   └ Cancel ──► Idle
```

- **Worker events**: `Progress(u32)`, `Done { output, size_mb }`, `NeedsConfirm { duration, command, output }`,
  `Cancelled`, `Failed { kind, details }`.
- **Probe / command**: `get_video_info` reads duration and resolution from the single
  `ffmpeg -hide_banner -i` probe (only input-section `Stream #` video lines, skipping
  `(attached pic)`, scored by pixel count plus the 5,000,000 default-disposition bonus like FFmpeg
  9.1 `map_auto_video`); GUI and CLI pass `resolution` and `available_cpus()` in `EncodeOptions`,
  and `build_ffmpeg_command` adds `-rc-lookahead 15` always plus `-threads 8`/`-threads 12` only
  when FFmpeg/x264 automatic thread counts are higher for 4K x264 above 2560×1440 (unknown CPU
  count omits both thread flags; 1440p including 2560×1440 and 1440×2560, 1080p and NVENC commands
  are unchanged from 1.6.0).
- **Trim**: `OpenTrim` spawns `trim_prepare_worker` (probe, then `Player::open`). `Player` runs
  `Windows.Media.Playback.MediaPlayer` in frame-server mode; its events arrive on worker threads and
  copy each frame into a swap chain (behind a mutex) shown by a `SwapChainPanel`. A 33 ms `TrimTick`
  timer runs only while playing. Seeks are coalesced: only the latest request waits. When the player
  can't open the file, `refresh_frame` debounces 160 ms and extracts a still with FFmpeg
  (`TrimPreviewReady`, guarded by session + generation). Apply stores `TrimRange` on the app; the
  FFmpeg command gets `-ss`/`-t` and the bitrate/warning use the selected duration.
- **Update (shared states)**: `UpdateState` is `Failed(UpdateFailure)` in both builds, with
  `Downloading { percent }`/`Available(UpdateInfo)` only in the MSI build and
  `StoreAvailable`/`StoreInstalling { progress, cancelling }` only in the Store build.
  `UpdateFailure` carries the InfoBar message and `Details` text. Store UI transitions use the pure
  `store_flow` helper (`None`/`Available`/`Installing`/`Failed`), and `may_start_job` blocks
  compression while installing.
- **Update (MSI / GitHub build, `cfg(not(feature = "store"))`)**: on `create`, a background thread
  calls `check_for_update(APP_VERSION)`. A newer release shows `UpdateState::Available`;
  `InstallUpdate` checks `may_start_update` (not `Screen::Working`), downloads via WinHTTP to
  `%TEMP%\BornCompressUpdate\BornCompress-Setup.msi`, verifies SHA-256, then `install_update`
  starts a copy of the CLI that runs `msiexec /i … /passive /norestart`, and the window closes. The
  MSI (success) or the CLI copy (failure) reopens the app; `Startup.update` carries the result.
- **Update (Store build, `cfg(feature = "store")`)**: on `create`, `context.run_window` obtains the
  real HWND on the UI thread and calls `StoreContext.GetDefault()`,
  `IInitializeWithWindow.Initialize(HWND)` and
  `GetAppAndOptionalStorePackageUpdatesAsync()` there, attaching a completion handler that only
  signals a channel; `StoreCheck` keeps the context/operation on the UI side. A worker only waits
  for the 10-second timeout; the UI thread reads `Status`/`GetResults` or cancels on timeout, and
  all context/operation objects are created and dropped on the UI thread. Failures/timeouts are
  silent in release and debug-logged only in debug builds. Available updates set
  `StoreUpdate` (context + updates) and `UpdateState::StoreAvailable` (`Update available`, no
  version because the API does not provide a target version). `InstallUpdate` checks
  `may_start_update`, runs `store_flow(InstallRequested)` and takes an exclusive std file lock on
  `%APPDATA%\BornCompress\activity.lock`; encoding takes a shared lock on the same file, so two
  windows compress at once while an install excludes compression and another install. Closing the
  handle releases the lock, including after a crash; if the file cannot be opened, encoding
  continues and `Install update` shows `Couldn't install the update` / `Couldn't access the app
  data folder. Try again.` in the update banner, keeping the update available for retry;
  `ActivityLockError::Busy` keeps the busy InfoBar instead. `context.run_window` then runs
  on the UI thread:
  `IInitializeWithWindow`, records `store_update_version` in settings, calls
  `RegisterApplicationRestart("--updated", RESTART_NO_CRASH | RESTART_NO_HANG)` immediately before
  building an `IIterable<StorePackageUpdate>` and calling
  `RequestDownloadAndInstallStorePackageUpdatesAsync`, attaching progress and completion handlers.
  The operation stays in `CompressApp::store_operation` on the UI side, so the progress banner's
  `Cancel` button calls `operation.Cancel()` and the completion handler's message reads
  `Status`/`GetResults`/`OverallState` on the UI thread; no worker runs COM and there is no fixed
  timeout during consent dialogs. Progress maps `StorePackageUpdateStatus.PackageDownloadProgress`
  through `StoreUpdateState::progress` into `StoreUpdateProgress` (`Downloading update…` until
  `Deploying` or ≥0.8, then `Installing update…`). The progress banner and `Cancel` button appear
  on idle/done/Trim/Working; the Store `Update available` banner stays on Working with
  `Install update` disabled. `Completed` closes only when not Working and keeps the exclusive
  install lock until the window closes. The Store build shows `Updated to X.Y.Z` on any launch
  when the recorded pre-update version exists and differs from `APP_VERSION`, then clears the
  record once (the notice also renders on Trim above the command row); a matching version shows
  no message, keeps the record while another window holds the exclusive install lock, and clears
  it as stale only while holding a shared activity lock (encoders' shared locks coexist;
  an installer's exclusive lock prevents cleanup). Settings access serializes through
  `settings.lock`; failed/cancelled installs clear the record while still holding the install
  lock. `--updated` is still accepted. `Canceled` unregisters restart/clears the recorded
  version and returns to `StoreAvailable`; failure states unregister/clear, show per-state messages
  and HRESULT in `Details` for other errors, and clear the pending update. If `Cancel()` fails,
  `Cancelling...` is reset and Cancel is enabled again. Compression is blocked while installing
  (`may_start_job` in `begin_job` and `ConfirmClosed`, disabled button); a conflicting shared or
  exclusive file lock produces the busy InfoBar, with the pending update kept and shown in the
  update banner on Trim. If the over-5-minute confirmation meets a busy lock, the confirmation
  closes so the busy InfoBar is visible and the selected video can be submitted again; the start
  path in `begin_job` also shows the busy InfoBar when blocked. GitHub update check/download/msiexec,
  `StarsLoaded`/star requests and `--update-failed` are cfg-gated out of this build; Store
  modules/features are cfg-gated out of the MSI build.
- **Cancellation**: `CancelFlag` is an `Arc<AtomicBool>` watched by a helper thread in `run_ffmpeg`;
  it kills the child and the worker removes the partial output before emitting `Cancelled`.
- **Close with the dialog open**: WinUI crashes if the window closes while a `ContentDialog` is open.
  `close_guard.rs` subclasses the window, turns that `WM_CLOSE` into `CloseRequested`, and the app closes the
  dialog first and the window 400 ms later.
- **Window close**: `CompressApp::drop` marks the flag and joins the compression worker (which
  cleans up) before the process exits.

## Threading Rules

- `update` and `view` run on the UI thread; keep them quick.
- Picker requests go through `windows_pickers::…::request(context, …)`, not modal calls inline.
- Background work uses `std::thread` with `context.completion()`. Progress callbacks clone the
  `ComponentCompletion`; no UI object is touched off-thread.
- Store Windows Runtime objects and calls (`StoreContext`, `IInitializeWithWindow`,
  `GetAppAndOptionalStorePackageUpdatesAsync`, `RequestDownloadAndInstallStorePackageUpdatesAsync`,
  progress/completion handlers) are created and dropped on the UI thread inside
  `context.run_window` / message handlers; the launch-check worker only waits on a channel for the
  timeout and the completion/progress callbacks only post messages. `RegisterApplicationRestart`
  runs on the UI thread immediately before the install request.
- FFmpeg stderr is read with `read_until(b'\r')` and split on both `\r` and `\n`.

## Key Files

| File | Role |
| --- | --- |
| `native/crates/core/src/lib.rs` | Compression rules, trim args, FFmpeg runner, duration/progress parser, frame extraction, settings and `ActivityLock` shared/exclusive file lock |
| `native/crates/core/src/update.rs` | GitHub release check, manifest parsing, WinHTTP download, SHA-256, install; pure Store state/finish/progress, `store_flow`, `may_start_update` and `may_start_job` helpers |
| `native/crates/gui/src/main.rs` | WinUI 3 window, states, trim UI, shared update banner, pickers, drag-drop |
| `native/crates/gui/src/store_update.rs` | Store-build-only UI-thread check/request, progress/cancel, restart registration, debug simulation |
| `native/crates/gui/build.rs` | Stages runtime, embeds BornCompress icon/version resource |
| `native/crates/cli/src/main.rs` | `BornCompress-cli.exe` |
| `native/package.ps1` | Build and stage `dist\` (39 files; FFmpeg payload) |
| `installer/BornCompress.wxs`, `installer/build-msi.ps1`, `installer/shell/` | Per-machine MSI (WiX 3.11); builds + registers the sparse MSIX context menu package |
| `installer/build-store.ps1`, `installer/test-store.ps1` | Full Store MSIX (separate identity/COM class, lean notices and source pointer); validates package, scans packaged `BornCompress.exe` for forbidden updater/simulation strings in UTF-8 and UTF-16, and validates packaged `ffmpeg.exe` |
| `.github/workflows/lean-ffmpeg.yml` | Manual `workflow_dispatch` lean FFmpeg build + source bundle; clean-build notice check; test job smoke-tests `ffmpeg.exe`; used only when changing FFmpeg |
| `.github/workflows/release.yml` | Tag `v*` -> secret/version/release-notes gate, verifies committed `ffmpeg.exe` against `tools/lean-ffmpeg/ffmpeg-pin.txt`, downloads/validates pinned source bundle before Store, runs smoke test + default + Store-feature tests, builds MSI + Store MSIX, submits Store automatically first, then draft-first GitHub Release using `release-notes/<version>.md` |
| `tools/lean-ffmpeg/ffmpeg-pin.txt` | Binary SHA-256, matching corresponding-source SHA-256 and pinned release asset URL; checked by `scripts/check-release.ps1` and the release workflow |
| `scripts/publish-store.ps1` | Reads package version and leaf file name, reports pending submission status and package entries (file name, `FileStatus`, version), ignores `PendingDelete` entries, polls a matching `CommitStarted` pending submission every 30 s for up to 10 min until it settles, skips an accepted pending or last-published submission with a remaining package matching the version or blank-version leaf file name, stops on other pending/draft/failed states without deleting anything, submits the MSIX with the pinned CLI, and waits only for commit processing (not certification) |
| `scripts/publish-release.ps1` | Refuses published tags, resumes drafts, uploads + verifies all three assets, publishes, verifies published assets |
| `shell_extension/` | C++ `IExplorerCommand` DLL + sparse MSIX packaging |

---

Related: [[docs/features/compression-workflow]] | [[docs/features/entry-modes]] | [[docs/integrations/ffmpeg]] | [[docs/integrations/shell-extension]] | [[DESIGN]]
