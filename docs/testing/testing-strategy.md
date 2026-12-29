# Testing Strategy

> Rust unit and integration tests for core logic, plus the manual UI/installer checklist.

---

## Overview

The workspace tests run without real FFmpeg: a small `fake-ffmpeg` binary stands in for `ffmpeg.exe`
and behaves based on the input file's content. `cargo test --workspace` covers bitrate math, trim
command construction, duration/progress parsing (43 recorded cases), the FFmpeg runner (progress,
cancel, failure cleanup), copy/remux, frame extraction, update manifest/version parsing, WinHTTP
release-check and MSI download (against a local TCP server), pure Store update state/progress/
finish/failure/flow/`may_start_update`/`may_start_job` helpers and the atomic Store update version
record (take-once, pending-lock guard, version-scoped clear) plus `settings.lock`, the ~19MB
target/copy threshold, resolution parsing and large-x264 command caps, and CLI argument parsing.
The Store update API itself requires a packaged Store install and a real available update, so it
is verified manually (see Manual Checks), not in unit tests.

## Context Snapshot

- **71 default / 73 Store tests**: 47 core unit + 13 core integration + 8 GUI unit (+2 Store-only GUI tests) + 3 CLI argument tests
- Core unit tests: `native/crates/core/src/lib.rs`, `native/crates/core/src/update.rs`
- Core integration tests: `native/crates/core/tests/runner.rs` with `tests/bin/fake_ffmpeg.rs`
- Update tests spin up a `TcpListener` on `127.0.0.1` and exercise WinHTTP check/download/SHA-256;
  Store tests cover every `StorePackageUpdateState` including unknown raw values, progress
  clamping/rounding and the `Deploying`/≥0.8 installing phase switch, failure copy and HRESULT
  details, the pure `store_flow` transitions (install while compressing, cancel then retry, late
  progress after completion, completion while working), `may_start_update`/`may_start_job`, the
  shared/exclusive `activity.lock` file lock (two shared holders, exclusive conflicts in both
  directions, release on drop, unavailable path), and the recorded `store_update_version` setting
  (a differing version is taken once and keeps other settings, a same-version record survives while
  another window holds the exclusive install lock; stale cleanup takes a shared activity lock (it
  coexists with encoder shared locks and is blocked by an installer's exclusive lock), concurrent takes
  produce one winner, and `clear_store_update_version(version)` removes only its own version)
- GUI, MSI, the Store API flow and the shell extension are verified manually (screenshots, UI
  Automation, msiexec, a packaged Store update)

## When to Read This

- Writing new tests or changing core/FFmpeg/update logic
- Adding GUI features or changing UI copy

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/reference/constants.md` [[docs/reference/constants]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]

## Running Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
cargo test --workspace --features store --manifest-path native\Cargo.toml
cargo test -p borncompress-core --manifest-path native\Cargo.toml -- --nocapture
cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml
cargo clippy --workspace --all-targets --features store --manifest-path native\Cargo.toml
```

## Test Layout

```text
native/crates/core/src/lib.rs            # unit tests: bitrate, commands, trim, duration/progress, copy, cleanup
native/crates/core/src/update.rs         # version/manifest parsing, local WinHTTP check + download, Store state/finish/progress/failure/flow/guard tests
native/crates/gui/src/main.rs            # startup args, explorer args; store feature gates Store update messages/flow
native/crates/gui/src/store_update.rs    # Store-only UI-thread check/request/cancel, restart registration; debug simulation
native/crates/core/tests/cases.jsonl     # 43 recorded parse_ffmpeg_time cases
native/crates/core/tests/runner.rs       # integration tests with fake-ffmpeg
native/crates/core/tests/bin/fake_ffmpeg.rs
native/crates/cli/src/main.rs            # arg parsing + default output names
```

### Fake FFmpeg

Behaviour comes from the input file content (parallel-safe, no env vars):

- Duration probe (`-hide_banner -i <input>`, 3 args): prints `Duration: HH:MM:SS.ss` from
  `DURATION=65.04` in the file and, when `RESOLUTION=WxH` is present, a `Video:` stream line with
  that size; exits 1 like real FFmpeg; unknown file exits 1 with invalid-data stderr
- `-version` → succeeds; `lavfi` NVENC probe → exits 0
- `-frames:v 1` frame extraction → writes `fake-jpeg` (fails with `FAIL`)
- encode → emits `time=…\r` progress (0/25/50/75/100 %), writes fake output
- `LOG_ARGS` → appends each invocation's arguments (tab-separated) to `<input>.args.log`, so retry tests can inspect both the NVENC and x264 commands
- `SLEEP` → creates partial output early and emits progress for 3 s (cancel test)
- `FAIL` → `Permission denied` on stderr, exit 1
- `-c copy` remux → writes a small file

### What Is Covered

| Area | Tests |
|------|-------|
| Bitrate formula / ranges / formatting | `bitrate_matches_python_examples`, `bitrate_ranges_by_duration`, `formats_durations` |
| Target / output name / settings / activity lock | `existing_outputs_get_the_next_free_number`, `target_and_output_name` (17.5 target, 19 MB output and copy limit, `_compressed_19mb.mp4`), `activity_lock_shares_encoders_and_excludes_updates` (two shared locks succeed, exclusive refused while shared held, shared refused while exclusive held, released on drop, unavailable path), `settings_remember_output_dir_and_fallback` (saved folder, missing folder fallback, bad JSON), `settings_keep_volume_and_output_dir_together`, `saving_beside_the_video_keeps_the_remembered_folder`, `trim_volume_levels_and_mute` |
| Store update record | `settings_remember_pending_store_update_version` (differing version taken once, same-version stale cleared, version-scoped clear keeps other settings), `old_version_window_keeps_pending_update_record`, `stale_store_update_clears_while_encoder_shared_lock_held`, `store_update_record_is_consumed_once_across_windows` |
| GUI helpers | `explorer_select_argument_quotes_only_the_path` (`Show in folder` raw argument for spaced and Thai paths), `drop_files_holds_one_wide_path` (clipboard file list), Store-only `shared_encode_lock_blocks_only_for_busy_or_install` (busy/install block, unavailable continues), `install_lock_errors_distinguish_busy_and_unavailable` (Busy/Unavailable copy mapping) |
| Progress parser (43 cases) | `parses_progress_times`, `string_cases_match_the_python_recording` |
| Duration parsing / ffmpeg-only probe | `parses_ffmpeg_duration_lines`, `video_duration_reads_ffmpeg_output`, `video_info_reads_duration_and_resolution`, `parses_video_resolution_from_ffmpeg_metadata`, `video_resolution_picks_highest_pixel_count_in_input_section`, `video_resolution_prefers_default_disposition_like_ffmpeg`, `video_resolution_ignores_title_output_and_attached_picture`, `video_resolution_skips_attached_picture_and_hex_tags` |
| Command builder incl. trim | `build_command_x264_structure`, `build_command_nvenc_structure`, `build_command_rejects_too_long_video`, `build_command_accepts_custom_target_and_audio` (trim `-ss`/`-t` + clip bitrate), `build_command_large_x264_limits_threads_and_lookahead`, `large_x264_caps_only_lower_automatic_threads` (2/4/6/8/12/16/unknown CPUs and height clamps), `build_command_large_x264_lookahead_always_and_threads_only_when_lowering`, `large_x264_limits_apply_only_to_4k_x264` (1080p/1440p/portrait 1440p/unknown unchanged, 4K/portrait/cropped 4K capped, NVENC unchanged) |
| Discovery / encoder | `finds_ffmpeg_beside_executable`, `encoder_override_skips_detection`, `nvenc_probe_success_selects_nvenc` |
| Copy/remux/cleanup | `copy_threshold_and_mp4_copy` (19 MB limit), `failed_remux_removes_partial_output`, `remove_partial_handles_missing_and_existing_files`, `remux_uses_fake_ffmpeg_and_cleans_up_on_failure` |
| Runner | `run_ffmpeg_reports_progress_and_output_size`, `run_ffmpeg_cancel_kills_child_and_removes_partial`, `run_ffmpeg_failure_removes_partial_and_keeps_details` |
| 19 MB limit | `normal_nvenc_overshoot_fits_without_a_retry`, `oversized_nvenc_output_is_retried_with_x264` (4K: NVENC has no thread/lookahead limits, x264 retry has decoder 8, encoder 12, lookahead 15), `oversized_x264_output_is_retried_at_a_lower_bitrate`, `output_that_cannot_fit_fails_and_is_removed` |
| Frame extraction | `extract_frame_writes_preview_and_reports_failures` |
| Trim geometry / video fit | `timeline_round_trips_and_clamps`, `timeline_survives_missing_size_and_duration`, `snap_matches_displayed_tenths_and_keeps_exact_end`, `fit_letterboxes_and_pillarboxes` |
| Update (GitHub) | `parses_and_compares_versions`, `parses_manifest_and_rejects_incomplete`, `update_check_reads_release_and_manifest`, `download_verifies_checksum_and_reports_progress`, `restart_codes_count_as_installed` |
| Update (Store pure logic) | `store_update_maps_every_state_progress_and_failure`, `store_update_failure_copy_matches_each_cause`, `store_update_progress_switches_to_installing_at_deploying_or_eighty_percent`, `store_update_flow_covers_compress_cancel_retry_late_progress_and_working_completion` |
| CLI args / names | `parses_positional_and_flags`, `help_and_version_flags`, `default_output_names` (`_compressed_19mb.mp4`) |

## Manual Checks

Run `dist\BornCompress.exe` after `.\native\package.ps1`:

- [ ] Empty state: `Choose video` focused; Enter opens the native picker with the Video filter.
- [ ] Right-click a video in Explorer → BornCompress opens on the Trim screen for that clip and the taskbar and title bar show the BornCompress icon. Use the real menu (or invoke the registered COM command): launching the exe directly does not exercise the package surrogate.
- [ ] Pick a file → `Video`, `Save to` (`{stem}_compressed_19mb.mp4`), `Trim` rows show; button reads `Compress to ~19MB`; tooltips show full path.
- [ ] Save to: choose a folder once and restart the app; a new input defaults to `{stem}_compressed_19mb.mp4` in that folder (`%APPDATA%\BornCompress\settings.json`). Deleting the folder makes the next input fall back next to the source.
- [ ] `Same folder as the video`: checking it shows the source folder and disables `Change`, also after a restart; unchecking it returns to the remembered folder.
- [ ] Change save location normalizes the extension to `.mp4`.
- [ ] Drop a video on the window → selects it.
- [ ] Trim: the video plays with sound; dragging a handle shows that frame and updates the times;
      Play stops at the end handle; arrow keys move a focused handle; resizing keeps the aspect
      ratio; a rotated phone video is upright; an FLV shows stills with Play disabled. Apply shows the range on the main screen; Compress output has
      the selected duration (`ffmpeg -hide_banner -i out.mp4` shows e.g. `Duration: 00:00:04.00`).
- [ ] Trim volume: the slider changes loudness while playing, 0 shows the mute icon, moving it unmutes; level and mute survive closing the app right after a change.
- [ ] Trim > 5 minutes on a long source asks the dialog; a short trim of a long source does not.
- [ ] `Reset` + Apply clears the trim; Cancel keeps the previous trim.
- [ ] Untrimmed file ≤ 19 MB → Done with copy result; trimmed or larger files encode to ~18 MB.
- [ ] CLI: writes `_compressed_19mb.mp4` (~18 MB on a long 1080p clip) and copies an untrimmed 10–19 MB file.
- [ ] Cancel during encode returns to the form with no partial file.
- [ ] Close the window during encode → app exits fast, no `ffmpeg.exe` child, no partial output.
- [ ] Over-5-minute untrimmed video → `ContentDialog`; Cancel returns to form; closing the window while it is open exits without an `Application Error` event.
- [ ] Invalid/corrupt input → `Couldn't read this video` InfoBar + `Details`.
- [ ] Done: `Copy` shows `Copied`; Ctrl+V in Discord attaches the video, also after BornCompress is closed.
- [ ] Done: `Open video`, `Show in folder` (opens the output folder with the file selected, including paths with spaces), `Compress another`.
- [ ] Light/dark (`BORNCOMPRESS_THEME=light|dark` QA override) and long Thai/Unicode paths.
- [ ] Trim: Space plays and pauses right after opening and after clicking the video, the track and moving the
      window; on a focused button it doesn't press it. A dragged handle leaves the playhead and lands on it.
- [ ] Update (MSI build): with `BORNCOMPRESS_UPDATE_FEED` pointing to a mock `latest.json`, banner shows
      `Version X is available`; `Install update` downloads, verifies SHA-256, launches msiexec and
      closes; a bad checksum shows the update error InfoBar.
- [ ] Update (Store UI, debug build): build/run `cargo run --manifest-path native\Cargo.toml -p borncompress-gui --features store`
      with `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1`; the banner shows `Update available` with no version and
      `Install update` / `Later`; `Install update` shows `Downloading update. NN%` then
      `Installing update. NN%` (from `Deploying` or progress ≥ 0.8) with `Cancel`/`Cancelling...`, and
      Cancel returns to the banner; a failed `Cancel()` resets `Cancelling...` and re-enables Cancel;
      `Later` hides it until restart; on `Screen::Working` the banner stays visible with `Install update`
      disabled and a simulated install cannot start while compressing; `BORNCOMPRESS_STORE_UPDATE_SIMULATE=error`
      shows `Couldn't install the update` with `Details` including `HRESULT 0x80070005`; `installing` holds
      `Installing update. NN%` until Cancel. Two Store windows can compress at the same time through shared
      `%APPDATA%\BornCompress\activity.lock` file locks; one compressing while another tries to install is
      refused with `BornCompress is busy` in the update banner (including on Trim, keeping the pending
      update for retry after the encode ends); one installing while another tries to compress is refused
      with the busy InfoBar; an over-5-minute confirmation blocked by a busy lock closes its dialog so
      the busy InfoBar is visible and the selected video can retry; an unopenable lock file shows the
      app data folder error in the update banner and keeps the update available. The release Store exe
      must not contain the simulate env vars or forbidden updater strings
      (`test-store.ps1` scans every list entry in UTF-8 and UTF-16; updater strings are present in the MSI
      build's exe and simulation strings in the debug Store build's exe).
- [ ] Store package-identity probe (read-only, never call the install request): run a throwaway probe under
      the installed package identity with `Invoke-CommandInDesktopPackage -AppId CompressVideo
      -PreventBreakaway` (without `-PreventBreakaway` the child has no package identity and
      `GetResults` fails with `0x803F6101`); on the installed 1.5.15 package, `GetAppAndOptionalStorePackageUpdatesAsync`
      completed with `ErrorCode` `0x00000000` and `GetResults` `S_OK`, `update_count=0` on both an STA UI
      thread and an MTA worker thread. Back up and restore `%APPDATA%\BornCompress\settings.json` and close
      only processes the probe started.
- [ ] Store real update (manual, requires signed Store package in a private audience/flight and a newer
      Store version): install the signed package, confirm no banner when offline/no update and no crash;
      with the newer version available, launch shows `Update available`; `Install update` shows Windows
      download/install consent, `Downloading update. NN%` then `Installing update. NN%`, and `Cancel`
      calls `operation.Cancel()` with no timeout while consent dialogs are open; a failed `Cancel()`
      resets `Cancelling...`; declining or cancelling returns to the banner; completing closes the app
      unless compressing, and `Updated to X.Y.Z` appears on any launch (including a context-menu
      launch on Trim) when the recorded pre-update version exists and differs (also when Windows does
      not restart the app itself), then clears the record once; a same-version record stays while
      another window holds the install lock, and stale cleanup takes a shared activity lock so an
      installer's exclusive lock prevents it while encoder shared locks do not
      (Microsoft restarts an app registered for restart only if it ran at least 60 seconds);
      low-battery/Wi-Fi/other failures show type-specific copy with `Details` and an `HRESULT` for
      other errors; two windows can compress together, and a second instance trying to compress
      during install (or install during compression) gets `BornCompress is busy` (in the update banner
      on Trim) with its pending update kept; when the over-5-minute confirmation meets a busy lock the
      dialog closes so the busy InfoBar is visible and the selected video can retry; an unopenable
      lock file shows `Couldn't install the update` / `Couldn't access the app data folder. Try again.`
      in the update banner and keeps the update available for retry. Also verify the Store check is silent with no package identity (unpackaged
      debug build without the simulate env var) and that the Store package still lists only the
      `runFullTrust` capability.
- [ ] Store release builds: verify the Store exe has no GitHub update strings (`latest.json`,
      `api.github.com/repos/`), `msiexec`, updater helper names, `--update-failed` or simulation env
      vars (UTF-8 and UTF-16; `installer\test-store.ps1` scans the packaged exe), and the MSI exe has no
      Store API/`RegisterApplicationRestart`/debug-simulate strings; see
      `docs\build\build-and-release.md`.
- [ ] MSI: run elevated (`msiexec /i installer\out\BornCompress-Setup.msi /passive` and accept UAC)
      installs 49 files to `C:\Program Files\BornCompress`, Public Desktop + All Users Start Menu
      shortcuts, uninstall entry, `HKLM\Software\BornCompress\InstallDir`, signer cert in
      `LocalMachine\TrustedPeople`, sparse shell package `1.6.1.0` registered; Windows 11 main
      right-click menu shows **Compress to ~19MB** and opens Trim. Uninstall removes folder,
      shortcuts, package, cert and registry keys.
- [ ] Compress on FFmpeg 9.1 succeeds; 10-bit/HDR source encodes to 8-bit H.264.
- [ ] No console window appears during install, update or uninstall.
- [ ] Update result: accept the UAC prompt → the app reopens on top of other windows, not elevated, with `Updated to X.Y.Z`;
      refuse it → the old version reopens with `Couldn't install the update`. No `BornCompress-update.exe`
      keeps running. A normal installer run does not open the app by itself.
- [ ] MSI with UI: install, open from the last page, repair, uninstall while the app runs, and cancel
      during copying (nothing may remain in `C:\Program Files\BornCompress`).
- [ ] If the installer changed: upgrade from the latest published MSI and compare every installed file with
      `dist\`; then make an upgrade fail after `InstallFiles` and confirm the old version is intact.
- [ ] Upgrade from the published 1.4.1 (per-user) MSI: one uninstall entry, one app folder and one set of
      shortcuts remain.
- [ ] Auto-update on a per-machine install shows the UAC prompt, installs the new MSI, and keeps
      desktop shortcut + context menu working.
- [ ] Sparse shell package builds and signs; registration + unregistration leave no package or
      certificate behind.

## CI

`.github/workflows/release.yml` runs on every `v*` tag. A small `version` job checks the four
Microsoft Store secrets are present (without printing values), checks the tag against
`native/Cargo.toml` and requires `release-notes/<version>.md` to exist and be non-empty;
`build`, `store_submit` and `publish` need it. The `build` job checks out the repo, verifies the
committed lean `ffmpeg.exe` against `FFMPEG_SHA256` in `tools/lean-ffmpeg/ffmpeg-pin.txt`, downloads
the pinned corresponding-source asset URL, verifies its `SOURCE_SHA256` and runs
`verify-source-bundle.ps1` before uploading it as the `corresponding-source` artifact (a download or
verification failure stops before Store). It then runs `tools/lean-ffmpeg/smoke-test.ps1`,
`cargo test --workspace --manifest-path native\Cargo.toml` and
`cargo test --workspace --features store --manifest-path native\Cargo.toml`, stages the app, builds
the MSI and the Store MSIX (`installer\build-store.ps1` + `test-store.ps1`), generates `latest.json`,
attests the MSI and uploads the build artifacts. `test-store.ps1` also extracts the packaged
`BornCompress.exe` and fails if it contains forbidden GitHub updater, msiexec or simulation strings
in UTF-8/ASCII or UTF-16LE. `store_submit` installs the pinned Microsoft Store CLI action,
configures credentials, runs `scripts\publish-store.ps1` and submits before GitHub. The script reads
the MSIX version and leaf file name, reports the pending submission's status and package entries
(file name, `FileStatus`, version) via `msstore apps get` + `msstore submission get`, ignores
`PendingDelete` entries, and exits 0 without submitting only when an accepted pending or
last-published submission has a remaining package matching the local version or, when its version
is blank, the exact leaf file name `BornCompress-<version>-x64.msix`. A matching pending submission
still in `CommitStarted` is polled every 30 seconds for up to 10 minutes (re-checking the
submission ID each poll) until it becomes accepted, fails/other status, or the limit is reached; a
non-matching `CommitStarted` stops immediately. It stops on other pending versions or drafts, and
uncommitted or failed submissions never skip even if a package matches (a person may delete an
uncommitted or `CommitFailed` draft by hand in Partner Center after checking it; automation never
deletes). It lets `msstore publish` run only after those checks and is not a hard duplicate
guarantee against concurrent Partner Center actions. `publish` downloads `corresponding-source`,
re-verifies the source bundle against the pin and MSI/latest.json consistency, reads
`release-notes/<version>.md` as the release notes, then runs draft-first
`scripts\publish-release.ps1` (which refuses published tags and verifies all three assets before
and after publishing). Store certification continues after the workflow succeeds.
`scripts/check-release.ps1` also rejects a staged/committed `ffmpeg.exe` blob whose SHA-256 does
not match the pin. GitHub Actions run `52409009121` passed the earlier lean build, smoke test,
artifact handoff, clean-build notice check, workspace tests and MSI build. Tag run `52593908442`
(`v1.6.1`) passed every job, including the first automatic Store submission (accepted on
2026-12-29 UTC) and the GitHub publish, using the previous FFmpeg-rebuild workflow. The current
pin-based release workflow has local validation only until the next tag run. Published `1.5.15`
still contains the stock GPL v3 build; 1.6.0 was the first release using the lean build. For
per-PR CI, add a workflow running the same commands on `windows-latest` with
`dtolnay/rust-toolchain` pinned to a commit; GUI/MSI smoke tests need a Windows desktop session and
stay manual.

`.github/workflows/lean-ffmpeg.yml` is manual only (`workflow_dispatch`; no `workflow_call`,
outputs or release dependency). It builds the lean `ffmpeg.exe` and corresponding-source zip, runs
`scan-notice-sources.py --check` and `make-notices.py` and fails if `installer/licenses` differs,
and uploads both artifacts with `overwrite: true`. It is run only when changing FFmpeg; see
`docs/integrations/ffmpeg.md` for the publish-source-before-binary procedure. Its Windows test job
runs `tools/lean-ffmpeg/smoke-test.ps1` on `windows-latest`, and the release `build` job runs the
same smoke test on the committed binary. The CI smoke step passes only `-Ffmpeg`, so 10-bit HEVC,
VP9, AV1 (default decoder and `libdav1d`) and MPEG-4/MP3 sample coverage only runs when stock FFmpeg
is available (`-StockFfmpeg`), and the full multi-second NVENC encode only runs when an NVIDIA GPU
is available (otherwise a recognized missing-driver/GPU probe skips it). The corrupted-sample check
requires the uncorrupted original to decode cleanly first and the corrupted copy to fail as a
decode error.

---

Related: [[docs/features/compression-workflow]] | [[docs/reference/constants]] | [[docs/integrations/ffmpeg]] | [[docs/build/build-and-release]]
