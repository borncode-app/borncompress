<div align="center">

<img src="assets/brand/borncompress-banner.svg" width="420" alt="BornCompress">

# BornCompress

**Trim a video, compress it to ~19MB, share it on Discord.**

A native app for Windows 10 and 11, built with Rust and WinUI 3.

[![Latest GitHub release](https://img.shields.io/github/v/release/borncode-app/borncompress?label=release)](https://github.com/borncode-app/borncompress/releases/latest)
[![Latest MSI downloads from GitHub releases](https://img.shields.io/github/downloads/borncode-app/borncompress/latest/BornCompress-Setup.msi?label=latest%20MSI%20downloads)](https://github.com/borncode-app/borncompress/releases/latest)
[![License: MIT](https://img.shields.io/github/license/borncode-app/borncompress?label=license)](LICENSE)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)](#install)

<a href="https://apps.microsoft.com/detail/9PMWXT7BL0XF"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="205" height="56" alt="Get it from Microsoft Store"></a>
<a href="https://github.com/borncode-app/borncompress/releases/latest/download/BornCompress-Setup.msi"><img src="assets/brand/borncompress-msi-download.svg" width="205" height="56" alt="Download BornCompress-Setup.msi for Windows"></a>

[What's new](#whats-new-in-160) · [Install](#install) · [Use](#use) · [Command line](#command-line) · [Build](#build)

<img src="docs/demo/app-compress.gif" width="760" alt="Compressing a 35.9 second holiday clip in BornCompress: the 538.3 MB video is trimmed to 30 seconds and compressed to a 17.82 MB file ready to share.">

</div>

## What's new in 1.6.0

<div align="center">
<img src="docs/demo/borncompress-1.6.0.svg" width="760" alt="BornCompress 1.6.0: half the download size. Logo refresh from v1.5.15 to v1.6.0. Download sizes, old to new: BornCompress-Setup.msi 50 MB to 25 MB (−50%), Microsoft Store (.msix) 62 MB to 31 MB (−51%), ffmpeg.exe 105.5 MB to 19.0 MB (−82%), BornCompress.exe 3.89 MB to 3.80 MB (−2%). Percentages from actual bytes; sizes rounded. In-app Microsoft Store updates; pixel-identical frames across 8 tested formats.">
</div>

Smaller downloads, in-app Microsoft Store updates, and a new logo. See the [1.6.0 release notes](release-notes/1.6.0.md) for the full list.

<div align="center">
<img src="docs/demo/borncompress-features.svg" width="760" alt="BornCompress features: a 19 MB output cap that re-encodes anything larger; trimming with handles, playhead snapping and preview; NVIDIA NVENC hardware encoding on supported GPUs with x264 otherwise; videos encoded locally and never uploaded; Compress to ~19MB in the Windows Explorer right-click menu for videos; and automatic Windows light and dark themes.">
</div>

## Install

BornCompress is free on the Microsoft Store for Windows 10 and Windows 11. It installs and
updates through the Store and adds **Compress to ~19MB** to the right-click menu for videos.
The Store version checks the Store for updates when it opens and can install them from the app;
the update notice in 1.6.0 first helps when the next Store version is available.

Get it from the [Microsoft Store](https://apps.microsoft.com/detail/9PMWXT7BL0XF).

### Installer from GitHub

Works on Windows 10 and Windows 11. Windows 10 needs version 1.5.13 or newer.

Download [`BornCompress-Setup.msi`](https://github.com/borncode-app/borncompress/releases/latest/download/BornCompress-Setup.msi)
and open it. It installs to `C:\Program Files\BornCompress` (Windows asks for administrator permission
once), includes FFmpeg, and adds the right-click command.

Compressing works the same as before. The installer and Store package include FFmpeg's license
notices; the matching corresponding source is published with the release.

| 1. Install | 2. Wait a moment | 3. Open |
| :---: | :---: | :---: |
| ![Install page](docs/demo/installer-welcome.png) | ![Installing](docs/demo/installer-progress.png) | ![Ready](docs/demo/installer-done.png) |

You get a Start menu shortcut, a desktop shortcut, the app, and **Compress to ~19MB** in the
right-click menu for video files.

<a id="check-it-for-viruses-yourself"></a>

### Check your download

<details>
<summary>Verify the file hash, build record, and virus scan</summary>

GitHub calculates the SHA-256 of every file on the
[release page](https://github.com/borncode-app/borncompress/releases/latest) and shows it next to the file.
Run this in PowerShell and compare. If a single byte of the file changes, the hash changes too.

```powershell
Get-FileHash "$HOME\Downloads\BornCompress-Setup.msi"
```

Versions after 1.5.14 also carry a signed record that GitHub built the installer from this repository's code.
Check it with the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify "$HOME\Downloads\BornCompress-Setup.msi" -R borncode-app/borncompress
```

To scan it for viruses, upload the file to [VirusTotal](https://www.virustotal.com/gui/home/upload).
Our own scan result is on the release page.

</details>

The installer isn't signed with a paid Windows certificate, so SmartScreen may still show a warning.

### Repair or uninstall

Open the same installer again, or uninstall from *Settings > Apps > Installed apps*. Uninstalling
removes the app, the Start menu and desktop shortcuts, the right-click command, and its signing
certificate.

<details>
<summary>Screenshots, cancelled setup, and failed setup</summary>

| Repair or uninstall | App still open | Uninstalled |
| :---: | :---: | :---: |
| ![Repair or uninstall](docs/demo/installer-maintenance.png) | ![Close the app to continue](docs/demo/installer-in-use.png) | ![Uninstalled](docs/demo/installer-removed.png) |

| Confirm cancel | Cancelled | Failed |
| :---: | :---: | :---: |
| ![Confirm cancel](docs/demo/installer-cancel-confirm.png) | ![Cancelled](docs/demo/installer-cancelled.png) | ![Failed](docs/demo/installer-failed.png) |

Cancelling or failing setup undoes everything it had copied.

</details>

> If you have the older **BornCode Compress**, uninstall it first. The new installer can't remove it.

## Use

### 1. Choose a video

Drop a file on the window or click **Choose video**. The result is saved next to the original as
`{name}_compressed_19mb.mp4` unless you change it. If that file already exists, the next one ends in `_2`, then `_3`.

A folder picked through **Save to** becomes the default output folder for later runs. Check
**Same folder as the video** to save next to each original instead; uncheck it to go back to your folder.

| Start | Video chosen |
| :---: | :---: |
| ![Empty window](docs/demo/app-empty.png) | ![Video chosen](docs/demo/app-selected.png) |

### 2. Trim it (optional)

Click **Trim**, drag the two handles around the part you want, and press play to check it with sound.
To cut at an exact spot, pause there and drag a handle to the playhead; it snaps into place.
**Apply** keeps the selection. The original file is never changed.

| Trim | Selection applied |
| :---: | :---: |
| ![Trim screen](docs/demo/app-trim.png) | ![Trimmed selection](docs/demo/app-trimmed.png) |

| Key | On a trim handle |
| --- | --- |
| `Left` / `Right` | Move 0.1 s |
| `Shift` + `Left` / `Right` | Move 1 s |
| `Home` / `End` | Jump to the limit |

`Space` or a click on the video plays and pauses.

### 3. Compress

Click **Compress to ~19MB**. Cancelling or closing the window stops the work and deletes the
unfinished file.

| Compressing | Done |
| :---: | :---: |
| ![Compressing](docs/demo/app-progress.png) | ![Done](docs/demo/app-done.png) |

Click **Copy**, then press Ctrl+V in Discord to attach the video.

An untrimmed video that is 19 MB or smaller is copied
without re-encoding.

### Output size

Results never exceed 19 MB, which fits Discord's 20 MB free upload limit (raised from 10 MB in August
2026). A result that comes out larger is compressed again.

### From the right-click menu

**Compress to ~19MB** opens the clip on the Trim screen. It only appears on video files.
On Windows 10 it sits below **Play**.

<img src="docs/demo/context-menu-video.png" width="300" alt="Compress to ~19MB in the Windows 11 right-click menu">

### Messages you may see

<details>
<summary>Longer than 5 minutes, too long to fit, and unreadable file</summary>

| Longer than 5 minutes | Too long to fit | Unreadable file |
| :---: | :---: | :---: |
| ![Long video question](docs/demo/app-long.png) | ![Video too long](docs/demo/app-too-long.png) | ![Unreadable video](docs/demo/app-error.png) |

Trimming solves the first two.

</details>

### Updates

The installer from GitHub checks GitHub for a new version, and at times borncode.app or GitHub for the star count, when it opens and only then. The Microsoft Store version updates through the Store, can install a Store update from the app when one is available, and does not check GitHub when it opens. A new version also shows on the Trim screen. See the [privacy policy](https://borncode.app/borncompress-privacy).

| Update available | Downloading | Updated |
| :---: | :---: | :---: |
| ![Update available](docs/demo/app-update.png) | ![Downloading an update](docs/demo/app-update-download.png) | ![Updated](docs/demo/app-updated.png) |

The download is checked against its published SHA-256 before it runs. Installing an update asks for
administrator permission once, then the app reopens. If the update fails, the old version reopens and
says so.

### Releases and serious bugs

New versions go to GitHub and the Microsoft Store together; the Store version appears later because Microsoft certifies it first.
If a serious bug (the app does not start, compression does not work, files are damaged, or there is a security vulnerability) turns up during certification, the Store submission is cancelled and the fix goes to both channels together.
If it cannot be cancelled or the Store has a problem, the fix may go to GitHub first, by explicit decision each time, with the Store following as soon as it can.
See the [release guide](docs/build/build-and-release.md#bugs-found-during-store-certification).

### Light theme

The app follows the Windows theme.

| Trim | Main window |
| :---: | :---: |
| ![Trim in light theme](docs/demo/app-trim-light.png) | ![Main window in light theme](docs/demo/app-trimmed-light.png) |

## Command line

`BornCompress-cli.exe` is installed in `C:\Program Files\BornCompress`. It has no trim option.

```powershell
$cli = "C:\Program Files\BornCompress\BornCompress-cli.exe"
& $cli "C:\Videos\clip.mkv"
& $cli --yes "C:\Videos\long.mp4"    # don't ask about videos over 5 minutes
```

The CLI writes `{name}_compressed_19mb.mp4` next to the source. Exit codes: `0` success, `1`
cancelled or FFmpeg missing, `2` failed.

## Good to know

- **Formats:** `.mp4` `.m4v` `.mkv` `.avi` `.mov` `.webm` `.wmv` `.flv` `.ts` `.mts` `.m2ts` `.mpg` `.mpeg` `.3gp` `.ogv`.
  Formats Windows can't play, such as FLV, show still frames in Trim instead of playback.
- **Encoder:** NVENC when the graphics card supports it, otherwise x264.

Encoding a 20-second 1080p clip on a Ryzen 5 5600 with a GTX 1650, measured in 1.5.4 with that
version's older FFmpeg build (not re-measured for 1.6.0):

| Encoder | Time | VMAF | Size |
| --- | ---: | ---: | ---: |
| NVENC (default) | 3.1 s | 98.0 | 17.90 MB |
| x264 (no NVENC) | 8.0 s | 82.8 | 17.37 MB |

## Build

You need Rust 1.95+, MSVC Build Tools, the Windows SDK, and `ffmpeg.exe` in the repo root.
See [FFmpeg Integration](docs/integrations/ffmpeg.md) for getting the lean `ffmpeg.exe` (run the
Lean FFmpeg workflow and download the `lean-ffmpeg` artifact, or build it locally with Docker).

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
.\native\package.ps1         # app in dist\
.\installer\build-msi.ps1    # installer\out\BornCompress-Setup.msi
```

The installer script downloads WiX Toolset 3.11 the first time it runs, and builds the C++ context
menu extension plus its small signed MSIX package. To rebuild and register the context menu
manually against an installed copy, run from an elevated PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install
```

### Release

1. Run `git config core.hooksPath .githooks` once per clone. The hooks reject an outdated checkout and a
   wrong or unrecorded version.
2. Set the version in `native/Cargo.toml` and record it in the
   [release notes](docs/build/build-and-release.md#versioning) and `decisions.md`, and write
   `release-notes/<version>.md` (used as the GitHub release notes).
3. Push a matching tag, such as `v1.6.0`.

The [release workflow](.github/workflows/release.yml) tests and builds both the GitHub installer and
the Microsoft Store package from the same commit and FFmpeg binary, submits to the Store first, then
publishes the installer with the `latest.json` file that the app's update check reads.

More detail is in the [documentation](docs/_index.md) and the [design guide](DESIGN.md).

## Feedback

[Send feedback](https://borncode.app/feedback?app=borncompress) without an account, or press **Feedback** in the app.

## License

BornCompress is [MIT](LICENSE).

BornCompress includes FFmpeg as a separate program under the GNU General Public License.

BornCompress is not affiliated with or endorsed by Discord Inc. Discord is a trademark of Discord Inc.
