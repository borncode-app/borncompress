# Design Decisions

> Records notable design choices and their rationale.
> Add new entries at the top.

---

## 2026-12-30: Lower peak memory for large x264 encodes (1.6.1)

- **Decision**: Extend the existing `ffmpeg -hide_banner -i` probe (`get_video_info`) to parse the first video stream's `WIDTHxHEIGHT` (`parse_video_resolution`) and pass it in `EncodeOptions::resolution`. When x264 is used and `width × height > 1920 × 1080`, `build_ffmpeg_command` adds `-threads 8` before `-i` (decoder) and `-threads 12 -rc-lookahead 8` after `-b:v` (x264 encoder). At or below 1080p, when resolution is unknown, and for all NVENC commands, the argument list is byte-identical to before.
- **Why**: Measured with the shipped FFmpeg 9.1 on 4 s 3840×2160 clips (shipped defaults: 18 x264 threads, 20 rc-lookahead, auto decoder threads), baseline peak job commit was ~3.28 GB H.264 and ~3.57 GB HEVC 10-bit and could fail with `malloc of size 26453440 failed` when free commit was low. The caps lower peak commit by ~33% (H.264 2.18 GB, HEVC 2.39 GB) with VMAF mean change at most 0.16 and comparable wall time: 4K30 H.264 baseline 3.24–3.60 s vs capped 3.20–3.45 s in the final 6 runs (one earlier loaded run 4.04 s); 4K60 H.264 baseline 5.83–6.40 s vs capped 6.22–6.40 s in the final 3 runs (earlier loaded runs 6.68 and 7.07 s); 4K30 HEVC 10-bit baseline 4.51 s vs capped 4.93–4.99 s. Under a 2500 MiB Job Object memory limit the baseline failed for both H.264 and HEVC while the capped command completed. Encoder-only `-threads 12 -rc-lookahead 8` left 4K60 peak at 2306.8 MB (~29.6% lower, just above the 30% target), so the decoder cap of 8 was added to reach ~33%; lower decoder caps saved little extra memory and were slower on 4K60. `-threads 8`/`12`/`-rc-lookahead 8` are explicit so behavior does not depend on the host's core count.
- **Impact**: `native/crates/core/src/lib.rs` (`VideoInfo`, `get_video_info`, `parse_video_resolution`, `EncodeOptions::resolution`, `LARGE_*` constants, command builder), `native/crates/gui/src/main.rs` and `native/crates/cli/src/main.rs` (pass probed resolution), core unit tests for large/1080p/NVENC command arguments and resolution parsing. Updated `docs/integrations/ffmpeg.md`, `docs/features/compression-workflow.md`, `docs/reference/constants.md`, `docs/architecture/structure.md`. The benchmark used synthetic 4 s `testsrc2` clips and a local repro; real 4K camera/HDR sources and lower-core machines were not measured, and actual peak memory depends on FFmpeg build and decoder (e.g. AV1 `dav1d` thread behavior).

## 2026-12-30: Store lock errors and long-video busy feedback (1.6.1)

- **Decision**: `Install update` matches `ActivityLockError::Busy` and `Unavailable` separately: Busy keeps the `BornCompress is busy` InfoBar in the update banner; Unavailable shows `Couldn't install the update` / `Couldn't access the app data folder. Reinstall BornCompress.` there, keeps the pending update for retry and never installs without the exclusive lock. When the over-5-minute confirmation (`ConfirmClosed`) meets a busy lock or active install, the confirmation is discarded so the dialog closes and the busy InfoBar is visible; the selected input stays and `Compress to ~19MB` retries without choosing the video again. `begin_job` sets the busy InfoBar instead of returning silently if `may_start_job` blocks it.
- **Why**: The old `let Ok(lock) = ActivityLock::try_exclusive() else` treated an unopenable lock file as another window working, and re-inserting `pending` kept the `ContentDialog` covering the busy error; the early return in `begin_job` gave no feedback if reached.
- **Impact**: `native/crates/gui/src/main.rs`, `DESIGN.md`, `docs/features/entry-modes.md`, `docs/architecture/structure.md`, `docs/reference/ui-strings.md`, `docs/reference/constants.md`, GUI store unit test for the Busy/Unavailable mapping. Lock deletion/permission failure at runtime still needs manual verification.

## 2026-12-30: Store update notice survives multiple windows and appears on Trim (1.6.1)

- **Decision**: Show the closable `Updated to X.Y.Z` InfoBar on Trim too (above the video/command row like the update banner, with the video giving up the height) so a context-menu launch shows it, and keep it after the startup path is prefilled. Make `take_store_update_version(current)` consume only a record whose version differs from the running one, atomically under a `settings.lock` file lock and keeping other settings; a same-version record is never consumed and is cleared as stale only while holding the exclusive `activity.lock` (and only if still equal to the running version), so another window installing an update keeps its record. Failed/cancelled installs call `clear_store_update_version(version)`, which removes only that version's record, before releasing the exclusive install lock; a successful install keeps that lock until the window closes. All `settings.json` reads/writes serialize through `settings.lock`.
- **Why**: A second window of the old version starting during an install consumed/cleared `store_update_version`, and an unlocked stale cleanup could erase a record another window had just written; failed/cancelled cleanup after dropping the install lock could also erase a new attempt's record. Trim did not render the success InfoBar, and `set_input` on a startup path cleared the flag.
- **Impact**: `native/crates/core/src/lib.rs`, `native/crates/gui/src/main.rs`, `native/crates/gui/src/store_update.rs`, `DESIGN.md`, `docs/features/entry-modes.md`, `docs/architecture/structure.md`, `docs/reference/ui-strings.md`, `docs/reference/constants.md`, core tests for record once/pending/stale/clear semantics. MSI behavior unchanged; real multi-window Store update timing still needs a signed Store release check.

## 2026-12-29: Store uploads are manual until Partner Center API access works (1.6.0)

- **Decision**: Upload each new version to the Microsoft Store by hand in Partner Center, following `docs/store-upload-guide/index.html` (Thai, with screenshots). After the submission is in certification, publish the GitHub release from the workflow run's artifacts with `scripts\publish-release.ps1`.
- **Why**: In tag run `52517487471` (`v1.6.0`) the `store_submit` job fails with HTTP 403, so `publish` is skipped; a release must still reach both channels.
- **Impact**: 1.6.0 was submitted to the Store by hand on 2026-12-29 and published to GitHub with `publish-release.ps1` from run `52517487471`'s artifacts. The guide is linked from `docs/build/build-and-release.md`, `docs/_index.md` and `CLAUDE.md`/`AGENTS.md`; workflow code, scripts and Store secrets are unchanged.

## 2026-12-29: Microsoft Store update notices and 1.6.0 release (1.6.0)

- **Decision**: The Store build (`--features store`, built by `installer\build-store.ps1`) prepares its once-per-launch Store update check entirely on the UI thread inside `context.run_window`: `StoreContext.GetDefault()`, `IInitializeWithWindow.Initialize(HWND)`, `GetAppAndOptionalStorePackageUpdatesAsync()` and a completion handler that only signals a channel. A worker only waits for the 10-second timeout; the UI thread reads `Status`/`GetResults` on success or cancels/drops the operation on timeout, so every COM object is created and dropped on the UI apartment (no `Apartment` initialization, no worker COM). Failures/timeouts are silent in release builds (debug-only logging). When updates exist the banner shows `Update available` with `Install update` / `Later` (no target version: the API does not expose one); it stays visible on `Screen::Working` with `Install update` disabled via `may_start_update`, while the MSI/GitHub build layout is unchanged. Store compression cannot start while a Store install is active: `may_start_job` guards `begin_job` (the single compression-start guard; `Message::Compress` delegates to it) and `ConfirmClosed`, and the `Compress to ~19MB` button is disabled in the Store build. Compression and Store update install coordinate across windows through `%APPDATA%\BornCompress\activity.lock` using std file locks: every encoding window takes a shared lock (`File::try_lock_shared`) and a Store install takes an exclusive lock (`File::try_lock`). Closing the handle releases the lock, including after a crash, so two windows can compress at the same time while an install excludes compression (and another install). If the lock file cannot be opened, encoding continues without a lock and the Store install is refused. A second instance trying to encode while another installs, or trying to install while another encodes, gets `BornCompress is busy` / `Try again when the other window finishes.`; for `Install update` it appears in the update banner and the pending update is kept so the user can retry; on the Trim screen, where there is no separate error area, the same busy InfoBar appears inside the update banner. If the over-5-minute confirmation meets a busy lock, the pending job is kept and the close guard is rearmed so the user can retry; no job is lost. The shared encoding lock is released when encoding ends/cancels/fails and when the 5-minute question replaces `Screen::Working` (and reacquired on confirm); the exclusive install lock is released when the install ends. `Install update` checks `may_start_update`, runs the pure `store_flow(InstallRequested)` transition, takes the exclusive lock, records the running version in `%APPDATA%\BornCompress\settings.json` (`store_update_version`), and on the UI thread associates the window with `IInitializeWithWindow`, registers `RegisterApplicationRestart("--updated", RESTART_NO_CRASH | RESTART_NO_HANG)` immediately before `RequestDownloadAndInstallStorePackageUpdatesAsync` (no `RESTART_NO_PATCH`), attaches progress/completion handlers that only post messages, and keeps the operation in `CompressApp::store_operation` on the UI side. Progress maps `StorePackageUpdateStatus` through pure `StoreUpdateProgress` helpers: `Downloading update. NN%` until `Deploying` or progress ≥ 0.8, then `Installing update. NN%`; both phases show `Cancel` / `Cancelling...`, and `Cancel` calls `operation.Cancel()` with no fixed timeout while Windows consent dialogs are open; if `Cancel()` fails, `Cancelling...` is reset and `Cancel` is enabled again. Completion is read on the UI thread through `terminal_finish()` (including a race check): `Completed` closes the window only when not `Screen::Working` (if an encode is running the window stays open and the encode finishes); `Canceled` unregisters restart, clears the recorded version and returns to `Update available` for retry; failures unregister/clear and show type-specific copy (`LowBattery` → `Charge the battery and try again.`; `WiFiRecommended` → `Use Wi-Fi for this update.`; `WiFiRequired` → `Connect to Wi-Fi to install this update.`; `Other`/unknown → `Check your connection, or update from the Microsoft Store.`) with state detail and `HRESULT 0x...` under `Details` when an HRESULT is known. The Store build shows `Updated to X.Y.Z` on any launch when a recorded pre-update version exists and differs from `APP_VERSION`, then clears the record; if the recorded version matches the running version, no message is shown and the stale record is cleared too (a later install records again). The `--updated` argument is still accepted; the MSI/GitHub build is unchanged. The Store GUI `store` feature adds only `windows = "=0.101.0"` features `Foundation_Collections`, `Services_Store`, `Win32_System_Recovery`, `Win32_UI_Shell` (std file locks need no extra Windows feature); all crate pins stay `=0.101.0`. Store builds cfg-gate GitHub update check/download/msiexec, `--update-failed` and star requests/count; `installer\test-store.ps1` scans the packaged `BornCompress.exe` for forbidden updater and simulation strings (`latest.json`, `api.github.com/repos/`, `msiexec`, updater helper names, `--update-failed`, simulation env vars) in UTF-8/ASCII and UTF-16LE and fails if any remain; every updater string is present in the MSI build's exe and every simulation string in the debug Store build's exe. Debug Store builds accept `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1|available|simulate` (fake progress ending `Canceled`), `error` (fake progress ending `Other` with HRESULT `0x80070005`) and `installing` (holds `Installing update... NN%` until `Cancel`), plus legacy `BORNCODE_STORE_UPDATE_SIMULATE`; release builds compile out the variable, simulation code and strings. Each version now needs `release-notes/<version>.md`; `release.yml` fails early in `version` if it is missing/empty, runs both default and `--features store` workspace tests, and the `publish` job passes that file as the GitHub notes (with the MIT/GPL statement kept). Version bumped to 1.6.0 across `native/Cargo.toml`, `Cargo.lock`, `AppxManifest.xml`, docs and release records; `release-notes/1.6.0.md` records the release.
- **Why**: Microsoft requires Store update requests on the UI thread with an owner window and documents consent dialogs, `Canceled` on decline, and `PackageDownloadProgress` 0.0–0.8 download / 0.8–1.0 install; keeping all COM objects and terminal reads on the UI apartment avoids cross-apartment lifetime/drop hazards, and a worker only waiting on the channel removes the fixed timeout that would abort a consent dialog. Cancellation (including resetting on a failed cancel), phase-specific labels, type-specific error copy with an HRESULT detail, working-screen guards with a crash-safe shared/exclusive cross-instance file lock, visible busy messages with retained pending update/job, and a recorded-version check for `Updated` cover the review findings without inventing a Store target version or touching MSI behavior. The release-notes file keeps GitHub notes factual and versioned (including measured sizes and the lean FFmpeg GPL v2+ notice/source pointer) instead of ad-hoc workflow strings, and scanning the packaged Store exe enforces that no GitHub updater or simulation code leaks into release. Debug simulation enables UI screenshots on a development machine, while release builds exclude it.
- **Impact**: The notice first ships in 1.6.0, so it cannot announce 1.6.0 itself; it first helps when the Store release after 1.6.0 becomes available, prompting users on 1.6.0 to update. The MSI/GitHub behavior is unchanged. Docs updated: `README.md`, `docs/features/entry-modes.md`, `docs/architecture/structure.md`, `docs/reference/ui-strings.md`, `docs/reference/constants.md`, `docs/build/build-and-release.md`, `docs/testing/testing-strategy.md`, `docs/project/overview.md`, `DESIGN.md`, `AGENTS.md`/`CLAUDE.md`. A package-identity probe (`Invoke-CommandInDesktopPackage ... -PreventBreakaway` on the installed 1.5.15 package) observed `GetResults` `S_OK` with `update_count=0` and `ErrorCode` `0x00000000` on both STA UI and MTA worker threads; without `-PreventBreakaway` the probe had no package identity and got `0x803F6101`. The real Store check/install, consent dialogs, Windows close/restart, download/install progress and every runtime error state still require a signed Store package and a newer Store release (manual checklist); they cannot be proven with an unpackaged build or a local simulation. No tag, Store submission or GitHub release is part of this change.

---

## 2026-12-29: Split-colour Comfortaa wordmark

- **Decision**: Give the Comfortaa SemiBold 600 outlined wordmark the two original-banner fills: `Born` `#FFFFFF` on dark (`borncompress-logo.svg`, `borncompress-banner.svg`) and `#2D4799` on light (`borncompress-light.svg`); `Compress` `#A5B4FC` on dark and `#5865F2` on light. The wordmark group has two filled `<path>` elements (`Born` and `Compress`) with the exact combined Comfortaa 600 geometry, `fill-rule="nonzero"` and no stroke; the Balanced Blurple B mark, transforms, canvas sizes, banner rays/icon and all other layout stay unchanged. Regenerate the four brand PNGs and `installer/assets/hero.bmp` through `installer/make-art.ps1`; keep the DESIGN.md overlapping-contours and `r n m e` join/counter check. This supersedes the single-fill wordmark colour wording in the Comfortaa entry below; its geometry, nonzero fill and overlap rules remain.
- **Why**: The owner chose the split colours of the original banner with the Blurple B mark kept, using the Balanced Blurple accents `#A5B4FC` dark / `#5865F2` light for `Compress`.
- **Impact**: Brand SVG/PNG/BMP artwork, docs and `docs/demo/` screenshots only; no UI code, icons or version changes. All 25 `docs/demo/` screenshots were later retaken with the new brand: 16 live captures (14 app screens + 2 Explorer context menus) and 9 actual read-only Windows Installer UI Preview captures of the new v1.5.15 MSI (not live install captures); no pixels were repainted or fabricated.

## 2026-12-29: Comfortaa SemiBold 600 wordmark

- **Decision**: Rebuild the BornCompress wordmark from real Comfortaa SemiBold 600 outlines (Google Fonts `ofl/comfortaa/Comfortaa[wght].ttf`, OFL 1.1, instanced at `wght=600` with fontTools) in the canonical BornCode path space (56.8165 px em at 1000 upem, glyph origin `(148.998324, 368)`, baseline `y=368`, pure horizontal advances with no kerning or tracking), exact casing `BornCompress` (capital `B` and `C` only). It is one filled path with `fill-rule="nonzero"` (not `evenodd`, which cuts Comfortaa's overlapping glyph joins at `r`, `n`, `m`, `e` into stray holes; see the overlapping-contours check in DESIGN.md) and one fill per variant: `#FFFFFF` on dark (`borncompress-logo.svg`, `borncompress-banner.svg`) and `#2D4799` on light (`borncompress-light.svg`), replacing the traced BornCode letters plus custom stroked Compress and the two-tone `#f4f8ff` / `#A5B4FC` fills. Mark transforms, canvas sizes, the Balanced Blurple mark palette, banner rays/compress icon and all other layout details stay unchanged; logo and light groups keep `translate(71.97 -270.21)` (ink `x=226.65..662.66`, baseline `97.79`) and the banner group keeps `translate(50.97 -291.21)` inside `translate(19 22) scale(.4)`. Regenerate `borncompress-logo.png` / `borncompress-light.png` at 1360x302 (transparent, mark rim 0.25), `borncompress-banner.png` at 1236x264, `borncompress-banner-412.png` at 412x88, and `installer/assets/hero.bmp` through `installer/make-art.ps1`; the full rule is in DESIGN.md. This supersedes the wordmark details (path data, `Compress` accent and `Born` fill) in the palette entry below; that entry's mark colours and layout decisions remain.
- **Why**: The owner required the BornCompress wordmark to use the same Comfortaa SemiBold 600 typography as the BornCode white-on-dark reference, with a single white wordmark on dark and a single dark-indigo wordmark on light. The generated outlines match the reference `Born`/`BornCode` glyph advances and bounds (within 0.01 px) and the mark stays the approved three-layer B.
- **Impact**: Brand SVG/PNG/BMP assets, documentation and `docs/demo/` screenshots only; icons (mark only), UI strings, code, version and pending product work are retained. All 25 `docs/demo/` screenshots were later retaken with the new brand: 16 live captures (14 app screens + 2 Explorer context menus) and 9 actual read-only Windows Installer UI Preview captures of the new v1.5.15 MSI (not live install captures); no pixels were repainted or fabricated.

## 2026-12-29: Balanced Blurple product palette

- **Decision**: Recolour the BornCompress mark and product accents to the owner-approved **Balanced Blurple** palette (variant B): apex `#A5B4FC` → `#8B96F8` with edge `#F7F8FF`, middle `#8994F7` → `#6D78F3` with edge `#E5E8FE`, base `#7983F5` → `#5865F2` with edge `#C9CEFC`; product accents deep `#5865F2`, light `#A5B4FC`. In `assets/brand/borncompress-icon`, `borncompress-logo`, `borncompress-light` and `borncompress-banner` (SVG) only the mark's 6 gradient stops and 3 edge colours change; polygons, gradient coordinates, transforms, viewBox/dimensions and wordmark path data stay unchanged. The old accent `#a5d8ff` (Compress wordmark and banner accent) and the old light-blue decorative rays/strokes `#97C4EA` outside the mark gradients become `#A5B4FC` with their opacities kept. The `Born` wordmark keeps `#f4f8ff`, the light wordmark keeps `#2D4799`, and backgrounds keep `#05132E` → `#101F42`. Regenerate the raster outputs from the updated SVGs at the same sizes and optical-size rule (0.25-unit edge at 48 px and up, 0.5 below): the four brand PNGs plus `borncompress-banner-412.png`, `borncompress.ico` (16, 20, 24, 32, 40, 48, 64 and 256 px, same small-size fill and placement), `shell_extension/Assets/Square150x150Logo.png`, `Square44x44Logo.png`, and `installer/assets/hero.bmp` through `make-art.ps1`. BornCode's corporate A1 mark/favicon is untouched; this applies to BornCompress only.
- **Why**: The owner chose variant B from the review preview; the corporate BornCode brand stays on A1, and the wordmarks, geometry and layout stay as they were so this is a pure palette change. The optical-size rule still gives large rasters a fine rim and small icons a bolder one.
- **Impact**: Brand artwork and docs only; no UI strings, code, installer script or version bump. All 25 `docs/demo/` screenshots were later retaken with the new brand: 16 live captures (14 app screens + 2 Explorer context menus) and 9 actual read-only Windows Installer UI Preview captures of the new v1.5.15 MSI (not live install captures); no pixels were repainted or fabricated.


## 2026-12-29: Bugs found during Store certification

- **Decision**: A bug found while a version is in Store certification is handled by severity. An ordinary bug waits for certification to finish, then the fix releases to GitHub and the Microsoft Store together from one new tag. A serious bug, meaning the app does not start, compression does not work, user files are damaged, or there is a security vulnerability, has the maintainer cancel the pending Store submission by hand in Partner Center and then releases the fix to both channels together from one new tag, because the pending version has the same bug and would reach Store users. If a serious bug's submission cannot be cancelled or the Store has a problem, the maintainer may explicitly order GitHub first for that release, each time, with the Store following as soon as its queue is free; it is never automatic. Automation never cancels or deletes a submission; manual cancellation in Partner Center is a maintainer action. The GitHub-first steps in `docs/build/build-and-release.md` use the existing workflow and local `scripts\publish-release.ps1` example; rerunning the failed job to submit the saved MSIX to the Store must happen within 30 days of the run's start. Artifacts remain downloadable for GitHub's default 90-day retention, so after day 30 the maintainer can download `store-msix` and upload it by hand in Partner Center. When a rerun is used, `publish` then fails red because `scripts\publish-release.ps1` refuses the already published release, although both channels have the version.
- **Why**: An ordinary bug does not justify cancelling a Store submission, while a serious bug in a version in certification would ship broken to Store users if left running, so the submission is cancelled and the fix released to both channels together. When Store cancellation or the Store queue blocks that, an explicit per-release decision can put the GitHub fix out first without making GitHub-first automatic. Neither release script may delete or replace a submission; only a maintainer can cancel it in Partner Center. The rerun's red `publish` is the draft-first publish script correctly refusing to modify a published release, not a failed Store submission.
- **Impact**: Documented in `docs/build/build-and-release.md` under **Bugs found during Store certification**, summarized in `README.md`, and referenced from `AGENTS.md`/`CLAUDE.md`; no code, workflow or version change. With today's workflow and scripts, rerunning failed jobs to submit to the Store is limited to 30 days after the run's start; the run's artifacts remain downloadable for GitHub's 90-day public-repository default (`release.yml` and `lean-ffmpeg.yml` set no `retention-days`), so after day 30 the maintainer downloads `store-msix` and uploads it by hand in Partner Center until the artifacts expire at day 90. Existing recovery text now says automation never deletes, cancels or replaces a submission while a maintainer may cancel an in-certification submission by hand for a serious bug.

---

## 2026-12-29: One tag releases GitHub installer and Microsoft Store package

- **Decision**: Every `v*` release ships both the GitHub MSI and the Microsoft Store MSIX from the same commit and the same verified lean `ffmpeg.exe`. The `version` job fails early if `AZURE_AD_TENANT_ID`, `AZURE_AD_APPLICATION_CLIENT_ID`, `AZURE_AD_APPLICATION_SECRET` or `SELLER_ID` is missing (listing only missing names, never values) and exposes those secrets only to the steps that need them. One `build` job verifies the lean artifacts/notices, runs workspace tests, builds the MSI and Store MSIX, runs `installer\test-store.ps1`, generates `latest.json`, attests the MSI and uploads artifacts with `overwrite: true`. `store_submit` uses `microsoft/microsoft-store-apppublisher@cc9910a8d59f2eb55cbb83df0a3800cf3b5300e0` (`v1.4`) with CLI `v0.4.5` and `scripts\publish-store.ps1`; `publish` runs after it and uses draft-first `scripts\publish-release.ps1`. All external workflow actions are pinned to 40-character commit SHAs (including `dtolnay/rust-toolchain` at its `stable` branch commit). The Store package ships `installer\licenses\FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt` plus `FFmpeg-notice.txt` naming `https://github.com/borncode-app/borncompress/releases/tag/v<version>` and `.../download/v<version>/BornCompress-FFmpeg-source.zip` instead of `GPL-3.0.txt`/gyan.dev; `installer\test-store.ps1` checks identity, version, full-trust manifest, rejects `unvirtualizedResources`/`AllowExternalContent`, restricts capabilities to `rescap:Capability Name="runFullTrust"`, notices, source pointer and the packaged lean GPL v2+ `ffmpeg.exe`. `scripts\publish-store.ps1` reads the MSIX version and leaf file name, streams CLI progress while capturing output without echoing the JSON (which contains a SAS `FileUploadUrl`), calls `msstore apps get 9PMWXT7BL0XF` and `msstore submission get 9PMWXT7BL0XF` to report pending submission status and each package entry's version, file name and `FileStatus`, ignores `PendingDelete` entries, exits 0 without submitting only when an accepted (`PreProcessing`, `Certification`, `PendingPublication`, `Publishing`, `Published` or `Release`; a matching `CommitStarted` pending submission is polled every 30 s up to 10 min, re-checking the submission ID each poll, until it leaves `CommitStarted`) pending or last-published submission has a remaining package matching the local version or, when its version is blank, the exact leaf file name `BornCompress-<version>-x64.msix`, and otherwise stops on a different version, an uncommitted draft (`PendingCommit`/`Draft`) or `CommitFailed` (with errors), or on still-`CommitStarted` at the poll limit with a re-run-in-a-few-minutes message; uncommitted and failed submissions never skip even if a package matches, a person may delete an uncommitted or failed draft by hand in Partner Center after reviewing it, but automation never deletes a submission and leaves certification submissions untouched. Only after those checks does it call `msstore publish <msix> --appId 9PMWXT7BL0XF --uploadTimeout 300` (which waits only for `CommitStarted` commit processing, not certification). Docs cover one-time Entra/Partner Center setup, four secrets and expiry, Store-first/certification timing, the GitHub source link needing completion before certification ends, checking screenshot captions/"What's new" after the first automated Store submission, failure recovery including manual draft deletion and idempotent reruns, and the one-off emergency job uploading artifacts `lean-ffmpeg` and `lean-ffmpeg-source`.
- **Why**: A release must not leave the GitHub installer ahead of the Store or leave one channel missing. Store submission first makes a Store failure block GitHub; separate jobs let **Re-run failed jobs** resume a failed GitHub publish without resubmitting to the Store. The CLI's automatic pending-submission deletion must never run against a version still in certification, and a failed upload's draft needs a human check rather than automatic replacement. Package matching (any non-`PendingDelete` entry with the exact version, or a blank-version entry with the exact leaf file name) makes a Store-accepted submission idempotent for reruns; `CommitStarted` is not treated as accepted because it can still end in `CommitFailed`, so a matching pending `CommitStarted` is polled until it changes or the limit stops the run; it is a check-then-submit guard, not a hard duplicate guarantee against concurrent Partner Center actions. The rule must ignore `PendingDelete` entries and fall back to the leaf file name because `msstore` v0.4.5 updates a submission by keeping the old package as `PendingDelete` and adding the new one as `PendingUpload` with a blank version and `FileName` set to the local file name. Store artifacts need the same lean GPL v2+ binary and corresponding-source pointer as the MSI, and the fresh GitHub Actions workflow must fail fast without echoing credentials.
- **Impact**: `release.yml` has `version` -> `lean_ffmpeg` -> `build` -> `store_submit` -> `publish`; job permissions are scoped (`build` gets attestation/id-token, only `publish` gets contents write). Store certification completes after the GitHub release appears; the workflow does not poll or wait. GitHub Actions run `52409009121` passed the lean build, notice check, artifact handoff, workspace tests and MSI build; the version/secret gate, attestation, Store steps and publishing still need a real tag run. The `ci/lean-trial` branch is pushed at `377f574` (GitHub Actions run `52414727427`, in progress; no result is claimed) and merges the finished release work with `build-store.ps1`/`test-store.ps1` plus a pinned Store action setup and `msstore --version` check without secrets, reconfigure or submission; the prepared patch lives under `.superpowers/sdd/lean-trial/`. No version bump; published `1.5.15` remains the stock GPL v3 MSI and the existing live Store package.

---

## 2026-12-29: Draft-first release publish, recovery path and lean release checks

- **Decision**: `scripts\publish-release.ps1` refuses a tag that already has a published release, creates an explicit draft when none exists or resumes a leftover draft, uploads `BornCompress-Setup.msi`, `latest.json` and `BornCompress-FFmpeg-source.zip` with `gh release upload --clobber`, verifies the exact non-empty asset list, publishes with `gh release edit --draft=false`, and verifies the published list; it checks every `gh` exit code and keeps the `BornCompress <version>` title, generated notes and MIT/GPL notes text. `release.yml` starts with a small `version` job needed by both `lean_ffmpeg` and `release`; `lean-ffmpeg.yml` exposes `source_sha256` and `release.yml` verifies it like `ffmpeg_sha256`; the lean build runs `scan-notice-sources.py --check` and `make-notices.py` and fails if `installer/licenses` differs. Both artifact uploads use `overwrite: true`. `tools/lean-ffmpeg/build.sh` fails if installed GCC (`gcc-14` `14.2.0-19`), gcc-mingw-w64 (`27`) or mingw-w64 (`12.0.0-5`) package versions differ from the `make-source-bundle.py` pins, and the Dockerfile apt step retries up to five times. Urgent-release recovery (re-run failed jobs; one-off pinned reuse of the last good lean MSI-extracted `ffmpeg.exe` + source zip, only once a lean release exists; fix workflow and bump the patch version) is documented in `docs/build/build-and-release.md`.
- **Why**: `gh release create` publishes after uploading but without a separate verification point, and a published release must never be exposed with missing assets or clobbered on retry. A leftover draft must be recoverable, and a wrong tag or out-of-date notice/package version must fail early. Published `1.5.15` still has the stock GPL v3 build, so the lean path applies from the next release.
- **Impact**: Release tags get a version gate before build/publish, both lean artifacts are hash-verified, notice drift fails the lean workflow, and publish is draft-first and idempotent for drafts but refuses published tags. The trial branch workflow (not on this branch) reuses the same checks without publishing; local verification used a stub `gh` covering no release, leftover draft, already published, and upload failure. GitHub Actions run `52409009121` passed the lean build, notice check, artifact handoff, workspace tests and MSI build (including the clean-runner MSI/sparse-package build); the release version/secret gate, attestation, Store steps and publishing still need a real tag run.

## 2026-12-29: Lean FFmpeg release switch, corresponding source and notice reproducibility

- **Decision**: The release workflow calls the reusable lean FFmpeg workflow (`workflow_call` and manual `workflow_dispatch`) to build the lean GPL v2+ `ffmpeg.exe` with default `ENABLE_SMALL=1`; the build job exposes its `ffmpeg_sha256`, uploads the `lean-ffmpeg` and `lean-ffmpeg-source` artifacts, and smoke-tests the binary on Windows. The release job checks the tag/version, downloads and SHA-256-verifies `ffmpeg.exe`, copies it to the repo root, verifies `corresponding-source\BornCompress-FFmpeg-source.zip`, then runs the preserved notice preflight, tests, packaging, MSI build, `latest.json`, attestation and publish; the source zip is uploaded next to the MSI. `tools/lean-ffmpeg/make-source-bundle.py` builds the deterministic source zip from the five upstream archives and eight pinned Debian snapshot files (verifying SHA-256s and `.dsc` `Checksums-Sha256` blocks), and `verify-source-bundle.ps1` checks it in release. Notice generation now shares `notice_common.py` (all five archive hashes, widened license/attribution regex, verbatim C/`//`/`;` extractor), verifies the three `build/lean/mingw-doc/` files, extracts them via `extract-mingw-doc.sh` called by `build.sh`, tees `build.log`, and regenerates `notice-sources.txt` with `scan-notice-sources.py`. `installer\build-msi.ps1 -ShellStageDir` validates only the three binary/package files, checks the MSIX `AppxManifest.xml` `<Identity Version>` against the MSI version (`$Version.0` for X.Y.Z), and copies the helper scripts from `installer\shell\`.
- **Why**: The stock FFmpeg 9.1 essentials build is ~105 MiB and GPL v3, and the notice preflight rejected it; the lean GPL v2+ binary is ~19 MiB and needs reproducible notices and complete corresponding source at release. Shared scanner/generator code plus pinned hashes prevent silently missing attribution notices (eight FFmpeg files and dav1d's `filmgrain_common.asm` were added). Validating a prebuilt shell stage before clearing `installer\out` avoids stale/wrong-version packages, and keeping workflow permissions minimal prevents write access from leaking into build/test jobs.
- **Impact**: From the next release, release tags use the lean binary; published `1.5.15` still contains the stock GPL v3 build and has no lean corresponding-source bundle. From the next release, `BornCompress-FFmpeg-source.zip` (~119 MiB) is published as an extra release asset, while the in-app updater still reads `latest.json` and downloads only the MSI. GitHub Actions run `52409009121` passed `workflow_call`/build/test/artifact transfer/notice check/workspace tests/MSI build; attestation, Store steps and release publishing still need a real tag run. `make-notices.py` verifies all pinned archives and `mingw-doc` inputs before writing; the installer still carries 49 files (two notice files).

## 2026-12-29: Lean FFmpeg build and GPL handling

- **Decision**: Build a smaller FFmpeg 9.1 (`--enable-small`, static, limited codecs) with `tools/lean-ffmpeg/`; its GPL version 2 or later binary is accompanied by `FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt` next to `ffmpeg.exe`. The release workflow verifies the bundled binary against the notices (`ffmpeg -L` must report GPL version 2 or later, `ffmpeg -version` must report FFmpeg 9.1 with the expected configuration flags) before packaging. README states only that BornCompress is MIT and includes FFmpeg as a separate program under the GNU General Public License.
- **Why**: The stock FFmpeg 9.1 essentials build is about 105 MiB and GPL v3; the lean candidate is about 19-32 MiB with the same app encode paths. Shipping it requires accurate component and embedded-source notices, a matching GPL v2+ binary and its corresponding source.
- **Impact**: The release switch is implemented by the 2026-12-29 release-switch entry above (`.github/workflows/release.yml` calls the reusable lean workflow, verifies the artifacts and uploads the source zip). The installer carries 49 files (two notice files added).

---
## 2026-12-28: BornCode A1 mark rebrand

- **Decision**: Replace the app mark with the approved BornCode "A1 / BornCode" three-layer triangle from the published master [borncode-mark-color.svg](https://borncode.app/assets/brand/borncode-mark-color.svg) (apex `#97C4EA` → `#62A5DF`, middle `#8BB0DF` → `#4F87CE`, base `#7788C2` → `#314BA3`, 0.5-unit round edges on a transparent 16 x 16 viewBox). Every SVG in `assets/brand/` embeds the published gradients and polygons verbatim, scaled only with a `transform`, at the published 0.5 stroke. App-side optical sizing thins the rim to 0.25 units for raster outputs at 48 px and up (brand PNGs, `.ico` 48/64/256 px, `Square150x150Logo.png`, `hero.bmp` via the logo PNG) while 16-40 px `.ico` frames and `Square44x44Logo.png` keep 0.5. Update `assets/brand/borncompress-icon`, `borncompress-logo`, `borncompress-light` and `borncompress-banner` (SVG + PNG), `borncompress.ico` (16, 20, 24, 32, 40, 48, 64 and 256 px; no margin, 16-32 px fill about 90% of the height), the shell-extension square logos, `docs/demo/` screenshots (title-bar/menu icons, installer hero and the trim demo frame's mark patched at their existing positions), and `installer/assets/hero.bmp` through `make-art.ps1`. Banner and installer hero use the BornCode dark tokens surface `#05132E` to band `#101F42`. Wordmarks and layouts stay as they were.
- **Why**: The BornCode A1 mark is the approved company logo; the published SVG is the single source for its geometry, gradients and edge, and [borncode.app/DESIGN.md](https://borncode.app/DESIGN.md) is the single source of truth for its colours and tokens. The old wide glossy pyramid and the navy `#182232` / `#245281` palette are retired.
- **Impact**: Brand artwork and `docs/demo/` screenshots only; no UI strings, behavior or version bump.

---

## Microsoft Store draft for 1.5.15

Build a separate full MSIX with the Partner Center identity. An isolated Cargo
target keeps the Store startup behavior out of MSI releases. A distinct COM
class resolves the app beside its packaged DLL to avoid opening the MSI copy.
See [[docs/build/build-and-release]].

---

## 2026-12-28: Taller icon at small sizes (1.5.15)

- **Decision**: `borncompress.ico` has no empty margin. At 16, 24 and 32 px the mark is stretched to 90% of the height; from 48 px it keeps its real proportions.
- **Why**: The mark is 1.6 times wider than tall and had a margin, so it covered 14 x 9 px in the right-click menu and looked smaller than its neighbours. Removing the margin alone gives 16 x 10 px.
- **Impact**: Only the `.ico` changes; the brand PNG and SVG files keep the original shape.

## 2026-12-28: Attest the installer and fetch FFmpeg from GitHub

- **Decision**: The release workflow signs a build provenance attestation for the MSI with `actions/attest` before publishing. It downloads FFmpeg from the `GyanD/codexffmpeg` GitHub release instead of gyan.dev.
- **Why**: A virus scan doesn't show where a file came from; the attestation ties the MSI to this repository and commit. The first 1.5.14 build failed because gyan.dev answered 503.
- **Impact**: Applies to versions after 1.5.14. The FFmpeg archive and its SHA-256 are the same. An attestation is not a Windows code signature, so SmartScreen is unaffected.

## 2026-12-28: Number repeated outputs (1.5.14)

- **Decision**: In the GUI an automatic output name that is taken becomes `{stem}_compressed_19mb_2.mp4`, then `_3`. The name is checked again when compression starts. A name picked in the Save dialog is used as is, because Windows already asked about replacing it.
- **Why**: Cutting several parts from one video replaced the earlier result without asking. A user lost clips this way.
- **Impact**: `free_output_path` in core does the numbering. The CLI has no trim and keeps writing the documented fixed name, so scripts that read it still work, and it still replaces an existing file.

## 2026-12-28: Star count from borncode.app (1.5.13)

- **Decision**: The app reads `stars` from `https://borncode.app/api/downloads` and asks the GitHub API only when that fails. The 6-hour cache stays.
- **Why**: GitHub allows 60 anonymous API requests an hour per IP address. With the limit used up, a new install showed no count. The website already keeps the download count this way.
- **Impact**: Keep the URL and its `stars` field working for released versions.

## 2026-12-28: Registry menu on Windows 10 (1.5.13)

- **Decision**: On builds below 22000 the MSI writes `SystemFileAssociations\.<ext>\shell\BornCompress` for the 15 video extensions, and `register-shell.ps1` removes the sparse package instead of adding it.
- **Why**: Windows 10 puts the packaged command above `Play` and moves the bold default from `Play` to `Open with`. The manifest has no position setting. The registry command sits below `Play` and leaves the default alone.
- **Impact**: Windows 11 keeps the packaged menu. Keep the extensions in `BornCompress.wxs`, `AppxManifest.xml` and `CompressVideoExtension.cpp` the same.

## 2026-12-28: Delay-load the Windows 11 package API (1.5.13)

- **Decision**: `build.rs` links the GUI with `/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll`.
- **Why**: `windows-reactor` imports `TryCreatePackageDependency` and `AddPackageDependency`, which Windows 10 does not have, so the exe stopped with `Entry Point Not Found`. The self-contained app never calls them.
- **Impact**: Windows 11 behavior is unchanged. When `windows-reactor` is upgraded, check `dumpbin /imports` for new Windows 11-only functions.

## 2026-12-27: Feedback form without an account (1.5.12)

- **Decision**: `Feedback` in the bottom row opens `borncode.app/feedback` with the app name and version. The form, bot check (Cloudflare Turnstile), storage and Discord notification live in the website repository.
- **Why**: GitHub Issues needs an account. A webhook or token inside the app would be public, because the source is, and the web form can change without an app release.
- **Impact**: The app sends nothing itself and passes no file names or paths. Releases up to 1.5.11 have no button. Keep the URL and its `app` and `v` parameters working for released versions.

## 2026-12-27: Remove Fast mode (1.5.12)

- **Decision**: Fast mode (720p, 30 fps) is gone from the window, the CLI (`--fast`) and the environment (`BORNCOMPRESS_FAST`, `BORNCODE_FAST`).
- **Why**: With NVENC it took 3.3 s against 3.1 s for the default and scored VMAF 90.3 against 98.0. It cost quality without saving time on the gaming PCs the app is made for.
- **Impact**: The CLI ignores unknown `--` options, so scripts that still pass `--fast` keep working at full resolution. The window with a video chosen is 40 px shorter.

## 2026-12-27: Playhead as a cut marker, Space anywhere in Trim (1.5.11)

- **Decision**: Dragging a handle no longer moves the playhead; the handle snaps to it within 8 px, and the video returns to the playhead's frame on release. The playhead shows its time. Space and a click on the video play and pause. Space no longer presses the focused button in Trim; Enter does.
- **Why**: A user looked for the end of a clip with the playhead, then lost that spot when dragging the handle, and couldn't see its time. Space did nothing after clicking the video or the track.
- **Impact**: WinUI drops the focus on clicks outside controls and on moving the window, and keys then never reach the screen. The Play button takes the focus back through `Message::TrimFocus`. A plain click on the title bar without moving the window still loses it. Version 1.5.11.

## 2026-12-27: Update banner on the Trim screen (1.5.11)

- **Decision**: The Trim screen shows the same update banner as the main window, above the command row. The window keeps its size and the video shrinks.
- **Why**: The right-click menu opens straight into Trim, so people who only start the app that way never saw an update. The banner arrives about a second after opening; growing the window would override a size the user set and could move the track during a drag.
- **Impact**: The banner is the last child of its grid, because inserting it before the video would recreate the `SwapChainPanel` and drop the picture. Version 1.5.11.

## 2026-12-27: Check for updates through latest.json (1.5.10)

- **Decision**: The update check downloads `releases/latest/download/latest.json` from github.com. The release API is asked only when that file can't be read. `BORNCOMPRESS_UPDATE_FEED` now points to a `latest.json`, without the fallback.
- **Why**: GitHub allows 60 anonymous API requests an hour per IP address. With the limit used up, the app showed no update and no error. People behind one shared address could run into it.
- **Impact**: The star count stays on the API with its 6-hour cache. 1.5.9 and older still check through the API. Version 1.5.10.

## 2026-12-27: Rename the repository to borncompress (1.5.10)

- **Decision**: The GitHub repository moves from `borncode-app/discord-video-compressor` to `borncode-app/borncompress`. The README states that the app is not affiliated with Discord. The shell package name `DiscordVideoCompressor.ShellExtension` and its certificate subject stay.
- **Why**: "Discord" is a trademark, and a repository name that starts with it can look official. Saying what the app is for ("share it on Discord") stays. Renaming the shell package would register a second package next to the old one and need a migration.
- **Impact**: Versions up to 1.5.9 check for updates under the old name and depend on GitHub's redirect. Never create another repository named `discord-video-compressor` in this account: that ends the redirect. Version 1.5.10.

## 2026-12-27: Copy button and saving next to the video (1.5.9)

- **Decision**: The Done screen has an Accent `Copy` button that puts the output on the clipboard as a file. `Same folder as the video` under `Save to` overrides the remembered folder without erasing it, disables `Change`, and is itself remembered.
- **Why**: Pasting into Discord is the usual next step. The remembered folder applied to every later video, with no way back to saving beside the source.
- **Impact**: Changing the checkbox resets a custom output name to the default, so a name chosen for one folder can't overwrite a file in the other. Version 1.5.9.
## 2026-12-27: GitHub link with the live star count (1.5.8)

- **Decision**: Every screen except Trim shows a rounded GitHub button at the bottom right with the repository name and its star count. The count is cached in `settings.json` and refreshed at most every 6 hours. 1.5.7 was never published; its changes ship in 1.5.8.
- **Why**: GitHub allows 60 anonymous requests an hour per IP address, shared with the update check. Asking for the count on every launch would use up twice as many, and people on a shared connection could miss updates.
- **Impact**: The count can be up to 6 hours old, and is hidden until the first successful request. Version 1.5.8.

## 2026-12-27: Setup runs its scripts without console windows (1.5.7)

- **Decision**: The MSI runs its PowerShell scripts through `WixQuietExec64` instead of starting `powershell.exe` directly.
- **Why**: Each install or update flashed three console windows for about 0.1 s, because the console opens before `-WindowStyle Hidden` applies. Showing the script output in the installer was not needed; it goes to the MSI log.
- **Impact**: Measured on real installs: three console windows before, none after, for update, clean install and uninstall. `remove-per-user.ps1` restarts itself hidden, because it has to outlive setup. The cleanup of a real per-user 1.4.1 install was not retested. Version 1.5.7.

## 2026-12-27: Link the C runtime and close the dialog before the window (1.5.7)

- **Decision**: `.cargo/config.toml` sets `+crt-static` for the Windows target, and `package.ps1` rejects an exe that imports `VCRUNTIME140.dll`. `close_guard.rs` closes an open `ContentDialog` before the window.
- **Why**: Both exes needed `VCRUNTIME140.dll`, which Windows does not include and the MSI did not install. Bundling the DLL would add a file to keep updated. Closing the window with the dialog open crashed in `Microsoft.ui.xaml.dll` every time (also in 1.5.6), sometimes leaving a process without a window; windows-reactor has no close hook.
- **Impact**: The import tables no longer list the runtime; not tested on a clean Windows. 20 of 20 closes with the dialog open ended without a crash. Version 1.5.7.

## 2026-12-27: The app reopens after an update and shows the result (1.5.7)

- **Decision**: The MSI reopens the app after a `/passive` upgrade (`--updated`, `Updated to X.Y.Z`). A copy of the CLI in `%TEMP%` runs msiexec, and reopens the old version if it fails (`--update-failed=<code>`). The main window shows the version at the bottom left.
- **Why**: The app closed for the update and nothing came back, so success, failure and a refused permission prompt looked the same. The MSI handles success because an update is started by the old version, and users of 1.5.6 would otherwise not see the result of their next update. A Windows notification was rejected because it is easy to miss.
- **Impact**: Failures are reported for updates started from 1.5.7 or later. `BornCompress-cli.exe` has an internal `--install-update <msi> <app>` argument. Tested through `Install update` on a real install: 1.5.6 to 1.5.7 reopened the app with the message, and refusing the permission prompt reopened 1.5.7 with the error (code 1603). The reopened window was behind others, so the app now raises it once. Version 1.5.7.
## 2026-12-27: Updates install in place and roll back (1.5.6)

- **Decision**: `MajorUpgrade` runs `afterInstallExecute`: new files are written over the old version, then the old product is removed, in one transaction. `REINSTALLMODE=amus` writes every file. The menu is registered after the old product is gone, and `trust-shell.ps1` removes certificates of earlier builds. Every update uses this path; there is no separate full-uninstall mode.
- **Why**: The WiX default removes the old version before the transaction starts. A 1.5.5 build made to fail while copying left the machine with no app. Writing only changed files was tried first, but MSI skipped files it considered user-edited, and `ffmpeg.exe` is exposed to the same rule. A per-release full-uninstall switch was rejected because users can skip that release.
- **Impact**: A failed update keeps the old version working. An update took 5 to 7 s in testing and the download size is unchanged. 1.5.5 and older remove their own menu when upgraded, so a failure in the last step over them leaves the new menu package. Version 1.5.6.
## 2026-12-27: 19 MB hard limit and release hooks (1.5.5)

- **Decision**: `EncodeJob::run` checks every result against 19,000,000 bytes. A larger one is encoded again: NVENC falls back to x264, then x264 lowers its bitrate, up to 4 attempts. The bitrate target goes from 18.2 to 17.5, the copy limit from 19.5 MiB to 19 MB, and NVENC uses `-multipass fullres`. Tracked hooks in `.githooks` run `scripts/check-release.ps1`.
- **Why**: The app reported success without checking the size. 19.5 MiB is 20.4 million bytes, which is over 20 MB in decimal units. On a 70 s 1080x1920 clip, multipass took NVENC from 19.20 to 18.43 million bytes for 1.4 s more, which avoids a retry. The hooks exist because this work started on a 1.4.4 checkout while 1.5.4 was already published.
- **Impact**: Closes the NVENC overshoot limitation; an oversized first result costs a second encode. Each clone enables the hooks once with `git config core.hooksPath .githooks`. Every release needs an entry here and under Versioning in `docs/build/build-and-release.md`. Version 1.5.5.
## 2026-12-27: Launch through Explorer, title bar icon and remembered Trim volume (1.5.4)

- **Decision**: The context menu extension asks the desktop's Explorer process to start `BornCompress.exe` (`IShellWindows` -> `IShellDispatch2::ShellExecute`), with `ShellExecuteW` as fallback. The title bar shows the BornCompress icon. The Trim bar has a volume slider next to Mute, and level and mute are saved in `settings.json`.
- **Why**: 1.5.2 did not fix the gray taskbar icon. The installed 1.5.3 process still had package identity, because children of the packaged COM surrogate (`dllhost`) inherit it whatever the manifest's `Executable` says. The 1.5.2 check used a stand-in launcher instead of the registered command and missed this. Explorer has no package identity, so neither does the app it starts. `window_frame` draws a title bar without an icon, so the app now builds its own `TitleBar`. An inline slider was chosen over a flyout, which closed at times during testing and hid the control.
- **Impact**: Settings writes now merge into the existing file. Volume only affects the preview, never the compressed file. Version 1.5.4.

## 2026-12-27: Show in folder passes a raw Explorer argument (1.5.3)

- **Decision**: Build `/select,"<output path>"` and pass it through `std::os::windows::process::CommandExt::raw_arg` to `explorer.exe`.
- **Why**: Passing `/select,<path>` as a normal Rust `Command` argument makes the standard quoting wrap the whole token as `"/select,<path>"` when the path contains spaces; Explorer then ignores the selection and opens Documents. Quoting only the path matches what Explorer expects and selects the output in its real folder.
- **Impact**: `explorer_select_arg` is unit-tested with spaced and Thai paths; CLI and compression logic unchanged. Version 1.5.3.

## 2026-12-27: Unpackaged context-menu launch and remembered Save-to folder (1.5.2)

> The launch part did not work and is superseded by 1.5.4.

- **Decision**: Point the sparse MSIX `<Application Executable>` at `BornCompress-cli.exe` (with `AppListEntry="none"`) instead of `BornCompress.exe`, so the context menu's `ShellExecuteW` on `BornCompress.exe` starts it unpackaged. Persist the folder of any output path chosen in the GUI's Save dialog to `%APPDATA%\BornCompress\settings.json` and use it for new inputs and later runs when the folder still exists.
- **Why**: Launching `BornCompress.exe` through the sparse package gives it package identity, so Windows ignores the window icon (`AppWindow.SetIcon`) and draws the gray placeholder taskbar icon because the package has no app list entry/logo resolution. Unpackaged launch uses the embedded window icon (blue pyramid). Users who pick a Save-to folder expect subsequent outputs (and the Save dialog) to default there instead of next to every source file.
- **Impact**: `default_output_path(input, output_dir)` takes an optional remembered folder; `load_default_output_dir()` / `remember_output_dir()` live in core; CLI passes `None` (still writes next to the input). Changing the package's Application Executable does not affect COM server registration; the context menu still opens the app on Trim. Version 1.5.2.

## 2026-12-27: 19MB-only target, 9MB preset removed (1.5.1)

- **Decision**: Make ~19MB the only output size. `TARGET_FILESIZE_MB` is 18.2 MB, `COPY_MAX_BYTES` is 20,447,232 (19.5 MiB), outputs are `{stem}_compressed_19mb.mp4`, and the primary button, window error and context menu read ~19MB / 19 MB. Remove `TargetSize`, the GUI `Output size` radio group and the CLI `--19mb` flag; the GUI window returns to 460 × 384.
- **Why**: Owner direction while 1.5.0 (dual ~9MB / ~19MB) was rolling out: keep only the ~19MB target for Discord's 20 MB free upload limit and remove the old 9MB option that leaves half the allowance unused.
- **Impact**: Supersedes the 1.5.0 optional ~19MB entry. GUI/CLI always target 18.2 MB and copy/remux untrimmed inputs up to 19.5 MiB. `shell_extension/CompressVideoExtension.cpp`, `installer/BornCompress.wxs` and `AppxManifest.xml` descriptions switch to ~19MB; the legacy `CompressTo9MB` registry cleanup keys stay. Version 1.5.1.

## 2026-12-27: Optional ~19MB output size for Discord's 20 MB free limit

- **Decision**: Add `TargetSize { Mb9 (default), Mb19 }` to `borncompress-core`. `Mb19` targets 18.2 MB and copies/remuxes untrimmed inputs up to 19.5 MiB; its output is `{stem}_compressed_19mb.mp4`. The GUI adds an `Output size` radio group (~9MB / ~19MB) whose selection updates an untouched default output name and the primary button label; the CLI adds `--19mb`; `BornCompress.exe` accepts `--19mb` too. Both modes keep Fast mode, the 5-minute warning and 128 kbps AAC.
- **Why**: Discord raised its free upload limit from 10 MB to 20 MB in August 2026 (Discord Help Center), so the original ~9MB target leaves half the allowance unused. An 18.2 MB target keeps a 1.8 MB margin under 20 MB, mirroring the 8.2 MB target under 10 MB. Keeping ~9MB as the default avoids changing existing output names and still serves tighter caps.
- **Impact**: `EncodeOptions.target_mb` receives `TargetSize::target_mb()`; `should_copy_source()` takes a `TargetSize`; `default_output_path(input, target)` moves to core for both GUI and CLI. The MSIX context menu still registers one verb (`Compress to ~9MB`) that opens ~9MB mode; switch Output size on the main screen for ~19MB. Version 1.5.0.

## 2026-12-27: Desktop shortcut restored for MSI installs

- **Decision**: The per-user MSI creates a `BornCompress` shortcut on the Desktop alongside the Start Menu shortcut, and keeps the standard uninstall entry in Settings > Apps plus the installer maintenance page.
- **Why**: The old Inno Setup installer created a Desktop icon and an uninstall entry; the MSI rewrite only created the Start Menu shortcut, so upgrades had no icon on the Desktop.
- **Impact**: `installer/BornCompress.wxs` gains a `DesktopShortcut` component; uninstall removes both shortcuts. Version bumped to 1.4.1 for the release/auto-update path.

## 2026-12-27: FFmpeg 9.1 compatibility and 8-bit output (1.4.4)

- **Decision**: Pin the release workflow's FFmpeg to 9.1 essentials (SHA-256 checked), replace `-vsync 0` with `-fps_mode passthrough`, and always pass `-pix_fmt yuv420p`.
- **Why**: Release 1.4.3 bundled the then-latest FFmpeg 9.1, which removed `-vsync`; every non-Fast encode failed with `Unrecognized option 'vsync'`. Separately, 10-bit/HDR inputs fail `h264_nvenc` on the probe-passing GTX 1650 because NVENC H.264 takes only 8-bit here; forcing `yuv420p` fixes it.
- **Impact**: 1.4.4 works with both the older local 2025-08 FFmpeg and 9.1, including 10-bit 1080p and 4K60 8-bit inputs. Dist grows to ~163.6 MB and the MSI to ~49.1 MB because FFmpeg 9.1 is larger. Release builds no longer track unpinned FFmpeg releases.

## 2026-12-27: The per-machine MSI removes per-user copies itself

- **Decision**: After `InstallFinalize`, the MSI starts `remove-per-user.ps1` as the user without waiting. It uninstalls per-user products with our UpgradeCode, then deletes shortcuts that pointed at the removed copy. The context menu reads `HKLM` before `HKCU`.
- **Why**: Windows Installer's `FindRelatedProducts` skips products in the other install context, so 1.4.1 to 1.4.2 left two copies and duplicate shortcuts. A nested uninstall cannot run inside the MSI transaction, and the shared shortcut components keep the old `.lnk` files alive.
- **Impact**: Fixed in 1.4.3, including machines that already have both copies.

## 2026-12-27: Per-machine MSI with bundled sparse shell package

- **Decision**: The MSI is per-machine (`Program Files\BornCompress`, Public Desktop, All Users Start Menu, UAC) and builds/signs/registers the sparse MSIX context-menu package itself. The signer certificate is trusted in `LocalMachine\TrustedPeople` by an elevated MSI action and removed on uninstall.
- **Why**: Windows 11's main right-click menu only shows packaged `IExplorerCommand` entries, and the AppX deployment service will not trust a self-signed certificate placed only in `CurrentUser\Root` or `TrustedPeople`. A per-user MSI therefore showed no menu at all on a clean install, while a real trusted code-signing certificate is not available yet. This matches the old Inno Setup behaviour (admin install + desktop icon + uninstall entry).
- **Impact**: UAC prompt on install, uninstall and auto-update (`msiexec /passive`); install path and CLI examples move to `C:\Program Files\BornCompress`; 46 installed files (39 dist + `CompressVideoExtension.dll` + `shell\` helpers/package); the sparse package is ~19 KB instead of a 23 MB full MSIX. Uninstall removes package, cert, app, both shortcuts and registry keys. Version 1.4.2.

## 2026-12-27: Right-click opens the Trim screen

- **Decision**: `BornCompress.exe <path>` now selects the file and opens Trim instead of starting compression. The context menu calls the same command.
- **Why**: A right-click on a clip usually means choosing the part to keep. Trim already offers Play, Reset, Apply and Cancel; Cancel leaves the clip selected for a direct compress.

## 2026-12-27: Own installer screens instead of WixUI

- **Decision**: Replace `WixUI_InstallDir` with dialogs in `installer/Ui.wxs`. Installing is one click; there are no license or folder pages. Allow same-version upgrades and set `MSIFASTINSTALL=3`.
- **Why**: The stock pages showed placeholder license text and black titles over dark artwork. MIT needs no acceptance, and the per-user folder is fixed.
- **Impact**: `hero.bmp` replaces `banner.bmp` and `dialog.bmp`. No restore point is made during install. Files that FFmpeg cannot read are no longer copied as a finished result, even when they are small enough to skip encoding.

## 2026-12-27: Real video playback and Photos-style Trim screen

- **Decision**: Replace the preview frame, 9-frame filmstrip and Start/End sliders with a Trim screen modelled on the layout of Windows Photos: video, one bar with play, track with two handles and playhead, and mute. Play the source with `Windows.Media.Playback.MediaPlayer` in frame-server mode, copied into a D3D11 composition swap chain on `SwapChainPanel`.
- **Why**: Choosing a cut needs motion and sound, not stills. `windows-reactor` has no `MediaPlayerElement`, but the system player needs no bundled runtime. Only the layout idea comes from Photos; no Microsoft code or assets are used.
- **Impact**: New `gui/src/trim.rs` and `gui/src/player.rs`; new pinned `windows` =0.101.0 dependency. Formats without a Windows decoder (FLV, for example) fall back to FFmpeg stills with Play disabled. This replaces the filmstrip and slider parts of the 2026-12-26 entry.

## 2026-12-26: BornCompress rebrand, native trim, auto-update, per-user MSI

- **Decision**: Rebrand to **BornCompress** using the `assets/brand/borncompress-*` art (icon embedded in `BornCompress.exe`; MSI/MSIX logos and installer BMPs updated). Add a native WinUI 3 Trim screen (frame preview + 9-frame filmstrip + native Start/End sliders) that applies `-ss`/`-t` inside the same FFmpeg compression pass instead of making an intermediate clip. Drop FFmpeg/FFprobe dependency to a single `ffmpeg.exe` (duration is parsed from `ffmpeg -i` metadata). Add a launch-only GitHub Releases update check via WinHTTP: compare the app version with `latest` release, show an inline banner, download `BornCompress-Setup.msi`, verify SHA-256 from `latest.json`, start `msiexec /passive` and exit. Replace Inno Setup with a WiX 3.11 per-user MSI (`installer/BornCompress.wxs`) installing to `%LOCALAPPDATA%\BornCompress` with HKCU video-only menu keys, Start Menu shortcut, `RemoveFolder` cleanup, and no elevation prompt. Add `.github/workflows/release.yml` on `v*` tags that tests, stages, builds the MSI, writes `latest.json` and publishes the GitHub Release. Prune runtime locales to `en-us` and drop the unused WebView2 core DLL; stage 39 files / 152 MB, MSI 45.6 MB.
- **Why**: The Photos-style scrubbing timeline needs a media player control that windows-reactor 0.101 does not expose; the filmstrip + preview frame + sliders give precise native trimming with the same single-pass encode as before. Trimming a 2-minute clip to 10 seconds then compresses only the 10-second clip (no 5-minute warning for short selections). Per-user MSI removes UAC friction and installs/updates cleanly without admin; keeping FFmpeg as the only bundled binary cuts ~98 MB from the package; removing ffprobe also simplifies discovery/error copy (`FFmpeg is missing`). The release workflow keeps the app and the GitHub release/update manifest in lockstep.
- **Impact**: `TrimRange` was added to `borncompress-core` and threaded through `build_ffmpeg_command`, GUI trim state/workers, and trim tests; CLI remains untrimmed. `ffprobe.exe` is no longer copied or bundled; `get_video_duration` parses `Duration:` from ffmpeg stderr. Env vars are now `BORNCOMPRESS_ENCODER`, `BORNCOMPRESS_FAST`, `BORNCOMPRESS_THEME`, `BORNCOMPRESS_UPDATE_FEED` (legacy `BORNCODE_*` still accepted). Crate/package names and binaries renamed to `borncompress-*` / `BornCompress.exe` / `BornCompress-cli.exe`. Shell extension resolves the installed exe from `HKCU\Software\BornCompress\InstallDir` with a `%LOCALAPPDATA%\BornCompress` fallback; `register.reg`/`unregister.reg` removed. Version bumped to 1.4.0; MSIX manifest 1.4.0.0. Known limitation unchanged: NVENC can overshoot 10 MB on long low-bitrate inputs.

---

## 2026-12-26: Rust + WinUI 3 (windows-reactor) rewrite

- **Decision**: Replace Python/Tkinter/PyInstaller with a Rust workspace: `crates/core` (logic + FFmpeg runner), `crates/gui` (`windows-reactor = 0.101.0`, WinUI 3, self-contained runtime, binary name `app.exe`), `crates/cli` (`app-cli.exe`), and `crates/bench`. The GUI is one window with an Idle → Working → Done state machine, in-place progress, inline InfoBar errors, and a ContentDialog for the over-5-minute warning. Right-click launches `app.exe <path>`, which pre-fills the file and auto-starts. App copy was cut back to remove botsplaining (tagline, status prefix, success dialogs, copy/remux explanations). The progress parser port and its 43 recorded cases moved into core tests.
- **Why**: The Tk app could not feel native on Windows 11 and needed a Python + PyInstaller bundle; a prototype of the Rust WinUI 3 build opened its window in ~90–120 ms (first launch ~425 ms; staged `dist\app.exe` ~300–340 ms) versus Tk ~390 ms and the PyInstaller exe ~1.4 s. Keeping one language removes the PyO3 bridge and the Python test/runtime stack.
- **Impact**: `app.py`, pytest tests, `VideoCompressor9MB.spec`, `requirements*.txt`, `pytest.ini`, the PyO3 parser crate and Python bench script were removed (bench ported to Rust). `native\package.ps1` stages `dist\` with runtime DLLs, `app.exe`, `app-cli.exe`, assets and FFmpeg; Inno Setup sources `dist\*`. MSIX manifest bumped to `1.3.0.0`. `windows-reactor` is pinned because it is a preview API. CLI over-5-minute prompt is now a console `[y/N]` prompt with `--yes` for scripts. `BORNCODE_THEME` is a hidden QA knob for light/dark screenshots. Known limitation carried over: NVENC can overshoot 10 MB on long low-bitrate inputs; `BORNCODE_ENCODER=x264` avoids it.

---

## 2026-12-07: Auto NVENC, Fast mode, and copy the already-small

- **Decision**: Select `h264_nvenc` when a one-frame test encode succeeds, otherwise `libx264 -preset faster`. Add an opt-in Fast mode (720p / 30 fps) in the GUI and `--fast` in the CLI. Inputs at or below 9.5 MiB are copied (MP4) or remuxed (`-c copy`) without re-encoding. Use the final BornCode logo with the play mark.
- **Why**: The encoder is the real speed lever; measured 3.03x for NVENC p1 and 3.1x with Fast mode versus the old medium preset. A file already under the Discord limit does not need a lossy pass at all. The Rust parser only removes progress-loop overhead.
- **Impact**: NVENC output can slightly overshoot 8.2 MB (benchmark 8.48 MB) but stays under 10 MB. `BORNCODE_ENCODER=nvenc|x264` overrides detection; `BORNCODE_FAST=1` enables Fast mode for right-click runs. Copy path bypasses the 5-minute warning because there is no encode.

---

## 2026-12-06: BornCode rebrand, English UI, and `faster` preset

- **Decision**: Rebrand the app as **BornCode Compress** (logo, icon, colours, installer, MSIX assets), switch all UI/CLI strings to English, and change the x264 preset from `medium` to `faster`. The Explorer item stays the short, functional `Compress to ~9MB` so the menu stays compact.
- **Why**: The brand kit is the product identity; the UI is now English-only for a wider audience. The encode benchmark (20 s 1080p, 8.2 MB target) measured `faster` at 1.46x the speed of `medium` with the same VMAF (92.8 vs 92.9), so it is a free win. NVENC is ~3x faster but needs a supported GPU and overshoots the 8.2 MB target.
- **Impact**: `format_duration()` replaces the Thai formatter; tests and docs use English strings. `dist/app.exe` embeds the logo assets. The MSIX package version is `1.0.4.0`. `bench/encode_bench.py` records the preset/NVENC comparison.

---

## 2026-12-06: Video-only context menu and 5-minute warning

- **Decision**: The Explorer command is registered only for video extensions (MSIX `ItemType` per extension, Inno Setup `SystemFileAssociations\video`, manual `register.reg` per extension), never under `*`. The C++ `GetState()` returns `ECS_HIDDEN` unless every selected item is a video. Videos longer than 5 minutes (`MAX_WARN_DURATION_SECONDS = 300`) ask Yes/No before compression in GUI, CLI, and right-click modes.
- **Why**: A `*` registration made "Compress to ~9MB" appear on documents, folders, and programs. Long videos cannot reach ~8.2 MB without a large quality drop and take much longer to encode, so the user should decide before the process starts.
- **Impact**: Old `*` registry keys must be removed on upgrade. The bitrate validation still runs before the warning, so an impossible video still fails fast with the existing Thai error instead of asking.

## 2026-12-06: Rust port of parse_ffmpeg_time

- **Decision**: Move the per-line FFmpeg progress parser to Rust (`rust/parse-ffmpeg-time-rs`, PyO3) with rust-anything. `app.py` loads it from the generated enable block (moved above `if __name__ == "__main__"` so the running app uses it too) and falls back to Python when the module is absent.
- **Why**: It is the only CPU work the app does while FFmpeg runs. rust-anything recorded 43 cases, `gate` passes, and the report measures 2.6x (1.3 µs → 502 ns per call, bridge included). Overall compression time stays FFmpeg-bound.
- **Impact**: PyInstaller now bundles `_native.pyd`; rebuild with `rust-anything build` after changing `port.rs`. The `.pyd` is git-ignored, so a fresh clone falls back to Python until built.

---

## 2026-07-11: Shared progress popup with thread-safe UI updates

- **Decision**: Extract `build_ffmpeg_command()` (validate + build FFmpeg args) and `show_compress_progress()` (progress window) as shared functions for GUI and CLI modes, still inside app.py. The FFmpeg-reading thread only writes to shared state; widgets update from the main thread via `after()` polling.
- **Why**: The duplicated popup caused a real bug — CLI/right-click mode skipped the too-long-video check and launched FFmpeg with a negative bitrate. The old code also updated Tkinter widgets from a background thread, violating the project's own thread-safety rule.
- **Impact**: CLI/right-click errors now show a dialog (users without a console see failures). Any popup change now happens in one place. app.py stays a single-file monolith.

## 2026-05-16: Obsidian-compatible documentation system

- **Decision**: Install a modular documentation system with hub-and-spoke architecture, migrating content from the monolithic AGENTS.md into focused docs.
- **Why**: AGENTS.md was 47KB — too large for a single AI context window. Modular docs let agents load only what they need. Wiki links enable Obsidian graph navigation.
- **Impact**: All AGENTS.md content is preserved across 10 focused docs. AGENTS.md removed after verification (Phase 4).

## 2026-03-15: 8.2 MB target size (not 10 MB)

- **Decision**: Target output is 8.2 MB, not the full 10 MB Discord Free Tier limit.
- **Why**: Bitrate calculations are approximate because FFmpeg uses variable bitrate encoding. A safety margin prevents output from exceeding the 10 MB hard limit. 8.2 MB was chosen as a practical balance between quality and reliability.
- **Impact**: Anyone tuning `TARGET_FILESIZE_MB` should not exceed ~9.0 MB without accepting risk of Discord rejection.

## 2026-03-15: Single-file architecture (app.py)

- **Decision**: All GUI, CLI, and compression logic lives in a single 282-line Python file.
- **Why**: The application is small enough that a single file is simpler than a package structure. Reduces packaging complexity for PyInstaller. No module imports to manage.
- **Impact**: The file has some code duplication (CLI mode duplicates the progress popup). This is an accepted tradeoff for simplicity.

## 2026-03-15: Tkinter over Qt or web frameworks

- **Decision**: Use Tkinter (Python built-in) for the GUI.
- **Why**: Tkinter requires no external dependencies. The GUI is simple (file pickers, buttons, progress bar). No need for the complexity of Qt or a web stack.
- **Impact**: UI styling is limited to Tkinter's capabilities. Cross-platform look-and-feel varies.

---

Related: [[CLAUDE]] | [[docs/_index]]
