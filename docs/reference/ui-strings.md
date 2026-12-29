# UI Strings

> English UI text used by the app, the CLI, and the Windows context menu.
> Sources of truth: `native/crates/gui/src/main.rs`, `native/crates/cli/src/main.rs`.

---

## Context Snapshot

- All user-facing strings are English (see `.claude/rules/ui-language.md`)
- Brand name: **BornCompress**; window title: **BornCompress**; version 1.6.1
- Output files use `{name}_compressed_19mb.mp4`, then `_2`, `_3` in the GUI when it exists
- Copy is deliberately minimal: no helper paragraphs, no status prefixes, no success dialogs,
  no explanation of internal copy/remux behavior

## Main Window (`native/crates/gui/src/main.rs`)

| String | Where | Context |
| --- | --- | --- |
| `BornCompress` | `window_frame` | Window title |
| `v{version}` | Bottom left, except Trim | e.g. `v1.6.1` |
| `borncode-app/borncompress` + star count | Bottom right, except Trim | Opens the repository; count as `33` or `1.2k`, hidden until known. Automation name `{repo} on GitHub, {count} stars` |
| `Feedback` | Next to the version, except Trim | Opens `https://borncode.app/feedback?app=borncompress&v={version}` |
| `Couldn't open the feedback page` / `Go to borncode.app/feedback.` | Error InfoBar | The browser could not be opened |
| `Couldn't open GitHub` / `Go to github.com/{repo}.` | Error InfoBar | The browser could not be opened |
| `Drop a video here` | Empty state | Drop affordance (drop works anywhere in the window) |
| `Choose video` | Empty state button | Opens the video picker |
| `Video` | Selected state label | Source row |
| `Save to` | Selected state label | Output row (`{name}_compressed_19mb.mp4` next to the source or in the remembered Save-to folder); picking a folder remembers it |
| `Same folder as the video` | Checkbox under `Save to` | Saves next to the source and disables `Change save location`; remembered |
| `Trim` | Selected state label + button | Trim row; button opens the trim screen |
| `Full video` | Trim row title | No trim applied |
| `{start} to {end}` | Trim row title | e.g. `0:02.0 to 0:06.0` |
| `{seconds:.1} s` | Trim row subtitle | e.g. `4.0 s` |
| `Change` | Row buttons | Automation names `Change video`, `Change save location`; trim button is `Trim video` |
| `Unknown size` | Source subtitle | Metadata missing |
| `Compress to ~19MB` | Primary button | Starts compression |
| `Compressing` | Working heading | |
| `{percent}%` | Working state | Hidden until first FFmpeg timestamp |
| `Cancel` / `Cancelling…` | Working button | Cancels FFmpeg; disabled while cancelling |
| `{size:.2} MB` | Done state | Result size |
| `Copy` / `Copied` | Done button | Puts the output file on the clipboard; `Copied` for 2 s |
| `Open video` | Done button | Shell-open output |
| `Show in folder` | Done button | Explorer `/select,"<path>"` on output (works when the path has spaces) |
| `Compress another` | Done button | Clears selection and returns to empty state |

## Trim Screen

| String | Context |
| --- | --- |
| `Trim` | Screen heading |
| `{m:ss.t}` | Start time (left), end time (right) and playhead time (above the playhead), e.g. `0:39.5` |
| `{seconds:.1} s` | Selected duration, e.g. `10.0 s` |
| `Apply` | Accent button; stores the range (the whole video clears it) |
| `Cancel` | Leaves Trim without changing the selection |
| `Reset` | Subtle button; selects the whole video again |
| `Play` / `Pause`, `Mute` / `Unmute` | Automation names of the icon buttons |
| `Volume` | Automation name of the volume slider |
| `Trim start, {m:ss.t}` / `Trim end, {m:ss.t}` | Automation names of the handles |

## Confirmation Dialog

| String | Context |
| --- | --- |
| `Compress a {duration} video?` | `ContentDialog` title, e.g. `Compress a 5 min 10 sec video?` (uses selected clip duration) |
| `Output may look softer.` | Dialog body |
| `Compress` | Primary button |
| `Cancel` | Close button (default) |

## Update Banner (launch check)

| String | Context |
| --- | --- |
| `Version {version} is available` | Newer GitHub Release found (MSI build only) |
| `Update available` | Microsoft Store update found (Store build only; no version because the Store API does not expose a target version); also shown on Working with `Install update` disabled; a busy InfoBar appears inside the banner when an install is refused and the pending update is kept for retry |
| `Install update` | Button; MSI build downloads MSI, verifies SHA-256, runs msiexec and closes; Store build requests download/install from Microsoft Store (Windows shows consent dialogs), closes on completion when not Working, and is disabled while Working in the Store build |
| `Later` | Subtle button; dismisses until next launch |
| `Downloading update… {percent}%` | MSI download progress; Store download progress before `Deploying` or progress ≥ 0.8 (`PackageDownloadProgress` 0–1) |
| `Installing update… {percent}%` | Store progress from `Deploying` or progress ≥ 0.8 through completion |
| `Cancel` / `Cancelling…` | Store progress banner button; calls `operation.Cancel()`, disabled while cancelling; a failed cancel resets `Cancelling…` and re-enables `Cancel` |
| `Couldn't install the update` | Error InfoBar title in both builds |
| `Check your connection, or download the installer from GitHub.` | MSI build error InfoBar message |
| `Check your connection, or update from the Microsoft Store.` | Store build error InfoBar message for `OtherError` or unknown states |
| `Charge the battery and try again.` | Store build error InfoBar message for `LowBattery` |
| `Use Wi-Fi for this update.` | Store build error InfoBar message for `WiFiRecommended` |
| `Connect to Wi-Fi to install this update.` | Store build error InfoBar message for `WiFiRequired` |
| `Details` | Expander header for the raw error |
| `Updated to {version}` | Success InfoBar after the MSI installer, or on any Store launch when a recorded pre-update version exists and differs from `APP_VERSION` (also shown on Trim; the record is then cleared once; no message when it matches, and a same-version record is cleared as stale only while holding a shared `activity.lock` (an installer's exclusive lock prevents it; encoders' shared locks do not)) |
| `Try again, or download the installer from GitHub.` | MSI build error InfoBar after setup failed or permission was refused |
| `Windows Installer error {code}` | `Details` of that MSI failure |
| `Battery level is too low.` | Store `Details` when the update state is `ErrorLowBattery` |
| `Wi-Fi is recommended for this update.` | Store `Details` when the update state is `ErrorWiFiRecommended` |
| `Wi-Fi is required to install this update.` | Store `Details` when the update state is `ErrorWiFiRequired` |
| `The Microsoft Store couldn't install the update.` | Store `Details` for `OtherError` or an unknown state when no HRESULT is known |
| `The Microsoft Store couldn't install the update. HRESULT 0x{code}.` | Store `Details` for a generic Store/request error with an HRESULT |
| `BornCompress is busy` / `Try again when the other window finishes.` | Error InfoBar title/message when another window holds the conflicting shared/exclusive `activity.lock` file lock; for `Install update` it appears in the update banner (also on Trim) and the pending update is kept for retry; when the over-5-minute confirmation meets a busy lock the dialog closes so this InfoBar is visible, the selected video stays and `Compress to ~19MB` retries |
| `Couldn't access the app data folder. Try again.` | Store build error InfoBar message under `Couldn't install the update` inside the update banner (also on Trim) when `activity.lock` cannot be opened; the update stays available for retry and is not installed without the lock |

## Errors (`InfoBar` title / message; raw details under `Details`)

| Title | Message |
| --- | --- |
| `FFmpeg is missing` | `Reinstall BornCompress to restore it.` |
| `Couldn't open the file picker` | `Try again.` |
| `Couldn't read this video` | `Choose a different file.` |
| `Video is too long for 19 MB` | `Compress a shorter clip.` |
| `Couldn't save the output` | `Choose another save location.` |
| `Compression failed` | `Try another video, or check Details.` |
| `Couldn't start compression` | `Reinstall BornCompress if this keeps happening.` |
| `Couldn't open the video` | `Use Show in folder instead.` |
| `Couldn't copy the video` | `Use Show in folder instead.` |
| `Couldn't open the folder` | `Open Explorer and find the file there.` |
| `BornCompress is busy` | `Try again when the other window finishes.` |

Other UI text: `Details` (Expander header), `Close` (InfoBar close).

## File Dialogs (`windows-pickers`)

| String | Context |
| --- | --- |
| `Choose video` | Open dialog title; filter `Video (*.mp4;*.mkv;*.avi;*.mov;*.webm;*.m4v;*.wmv;*.flv;*.ts;*.mts;*.m2ts;*.mpg;*.mpeg;*.3gp;*.ogv)` plus All files |
| `Save output` | Save dialog title; filter `MP4 video (*.mp4)` plus All files; default extension `mp4`; suggested name follows the selected output size |

## Drop Target

| String | Context |
| --- | --- |
| `Compress video` | Caption shown while dragging a file over the window |

## CLI (`native/crates/cli/src/main.rs`)

| String | Context |
| --- | --- |
| `BornCompress CLI` / `Usage: BornCompress-cli <video> [--yes]` | `--help` and missing argument |
| `--yes` / `--version` | Usage help lines |
| `BornCompress {version}` | `--version` |
| `FFmpeg not found` | Missing dependency, exit 1 |
| `[Warning] Very low video bitrate: {kbps:.2} kbps` | Below 64 kbps |
| `Video is {duration} long; pass --yes to compress it without prompting.` | Over 5 minutes, non-interactive |
| `Video is {duration} long (over 5 min). Compress anyway? [y/N]` | Terminal prompt |
| `Cancelled: user declined a video over 5 minutes` | Declined / non-interactive, exit 1 |
| `Encoder: NVENC` / `Encoder: x264` | Before encoding |
| `OK: {path} ({mb:.2} MB)` | Success, exit 0 |
| `OK (copied, no re-encode): {path} ({mb:.2} MB)` | Untrimmed input ≤ 19 MB, exit 0 |
| `Compression cancelled` | Cancelled run, exit 1 |
| `ERR: {error}` | Failure, exit 2 |

## Windows Context Menu / Installer

| String | Source | Context |
| --- | --- | --- |
| `Compress to ~19MB` | `shell_extension/CompressVideoExtension.cpp`, `installer/BornCompress.wxs` | Menu item |
| `BornCompress: compress a video to ~19MB for Discord` | `shell_extension/CompressVideoExtension.cpp` | Tooltip |
| `BornCompress` | `installer/BornCompress.wxs`, `AppxManifest.xml` | Product / app display name |
| `BornCompress — compress videos to ~19MB for Discord` | `installer/BornCompress.wxs` | MSI summary description (metadata, not in-app copy) |
| `Compress videos to ~19MB` | `installer/BornCompress.wxs` | Start Menu/Desktop shortcut description |

### Installer pages (`installer/Ui.wxs`)

| String | Context |
| --- | --- |
| `Install BornCompress` / `Version {version}` / `Install` / `Cancel` | First page |
| `Installing BornCompress` / `Uninstalling BornCompress` | Progress |
| `BornCompress is ready` / `Open BornCompress` / `Close` | Installed |
| `BornCompress is installed` / `Repair` / `Uninstall` | Maintenance |
| `BornCompress was uninstalled` | Uninstalled |
| `Close BornCompress to continue` / `Close and continue` / `Try again` / `Ignore` | App still running |
| `Cancel setup?` / `Cancel setup` / `Continue` | Cancel confirmation |
| `Setup was cancelled` / `Nothing was changed.` | Cancelled |
| `Setup didn't finish` / `Nothing was changed. Run setup again.` | Failed |

## Removed Strings (do not reintroduce)

- `Compress videos for Discord • Right-click on Windows 11` (header tagline)
- `Status: Ready`, `Status: …` prefixes, `Status: Already under 10 MB — copying…`
- `BornCode • …` / `BornCode Compress` branding, success message boxes, `Copied without re-encoding.`
- `Please choose both a source and an output file.`
- Separate Tk progress window strings
- `BornCode Video Compressor (~9MB)` / `BornCode Video Compressor`
- `FFmpeg/ffprobe not found` (no ffprobe anymore)
- `Fast mode (720p, 30 fps)` (removed)

---

Related: [[CLAUDE]] | [[docs/features/entry-modes]] | [[docs/reference/constants]] | [[README]] | [[DESIGN]]
