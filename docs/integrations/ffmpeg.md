# FFmpeg Integration

> How BornCompress discovers, uses, and troubleshoots the single `ffmpeg.exe` binary.

---

## Overview

FFmpeg is the video engine. **Only `ffmpeg.exe` is required** — `ffprobe` was removed in 1.4.0:
duration comes from `ffmpeg -hide_banner -i <input>` metadata output, and the same binary renders
trim still frames (`-frames:v 1`), probes NVENC, remuxes small files, and encodes.

## Context Snapshot

- Required binary: one `ffmpeg.exe` (~100 MB; essentials or full build)
- Not committed; `native/package.ps1` copies repo-root `ffmpeg.exe` into `dist\`; MSI bundles it
- Discovery: `borncompress_core::find_ffmpeg` in `native/crates/core/src/lib.rs`
- Commands: `build_ffmpeg_command`, `copy_or_remux`, `run_ffmpeg`, `extract_frame`

## When to Read This

- Changing FFmpeg command construction, trim, frame extraction, or discovery
- Debugging FFmpeg errors or installer size

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/reference/constants.md` [[docs/reference/constants]]

## Setup

- Download FFmpeg 5.x+ for Windows (an essentials build is enough)
- Put `ffmpeg.exe` in the repo root for local builds (`native\package.ps1` copies it to `dist\`), or
  beside `BornCompress.exe`, or make it available on `PATH`

## Path Discovery

`find_ffmpeg() -> Option<PathBuf>`:

| Priority | Location | Check |
|----------|----------|-------|
| 1 | Directory of the running executable (`current_exe().parent()`) | `ffmpeg.exe` exists (`find_ffmpeg_beside`) |
| 2 | System PATH | `ffmpeg -version` succeeds; returns bare `ffmpeg` |

`None` shows `FFmpeg is missing` in the GUI (or `FFmpeg not found`, exit 1, in the CLI).

## Usage

### Duration (`get_video_duration`)

```text
ffmpeg -hide_banner -i <input>
```

FFmpeg exits 1 (no output given) and prints stream metadata to stderr. `parse_duration_line()` reads
the first `Duration: HH:MM:SS.ss` (returns `None` for `N/A`); the tail of stderr is used as the error
detail if no duration is found.

### Encoding (x264 fallback)

```text
ffmpeg -y [-ss START] -i <input> [-t DURATION]
  -c:v libx264 -preset faster -b:v <video_kbps>k
  -fps_mode passthrough -pix_fmt yuv420p
  -c:a aac -b:a 128k
  <output>
```

### Encoding (NVENC)

```text
ffmpeg -y [-ss START] -i <input> [-t DURATION]
  -c:v h264_nvenc -preset p1 -rc vbr -tune hq -multipass fullres -b:v <video_kbps>k
  -fps_mode passthrough -pix_fmt yuv420p
  -c:a aac -b:a 128k
  <output>
```

- Trim: `-ss <start>` before `-i`, `-t <clip_duration>` after `-i`; bitrate and the >5-minute check
  use `clip_duration`.
- `-pix_fmt yuv420p`: 8-bit H.264 output; converts 10-bit/HDR sources so NVENC and Discord-compatible
  playback work. `-vsync` was removed in FFmpeg 9.1; `-fps_mode` is the supported equivalent.

### Copy / remux (untrimmed inputs ≤ 19 MB)

- `.mp4` → `std::fs::copy`
- Other containers → `ffmpeg -y -hide_banner -loglevel error -i <input> -c copy -movflags +faststart <output>`
- On failure the partial output is removed and normal encoding runs.

### Trim frame extraction (`extract_frame`)

```text
ffmpeg -y -hide_banner -loglevel error -ss <time> -i <input>
  -frames:v 1 -vf <filter> -q:v 4 <frame.jpg>
```

- Used only when Windows can't play the source; otherwise the Trim screen plays the file itself.
- Filter: `scale=960:540:force_original_aspect_ratio=decrease`
- Extracted into `%TEMP%\borncompress-trim-<pid>-<session>\`; cleaned on leave/Drop.

### Progress parsing

- Child processes use `CREATE_NO_WINDOW`; stdin null, stderr piped.
- FFmpeg separates progress updates with `\r` and log lines with `\n`; `run_ffmpeg` reads with
  `read_until(b'\r')` and splits each chunk on `\n`.
- `parse_ffmpeg_time` converts `time=HH:MM:SS.ms` to seconds; the 43 recorded cases are in
  `native/crates/core/tests/cases.jsonl`.
- Last 8 KiB of stderr is kept as `details` (GUI `Details` / CLI `ERR:`).
- A watcher thread kills the child when `CancelFlag` is set; partial output is removed.

### NVENC probe

One 256×144 frame through `h264_nvenc` with a 15-second timeout; success selects NVENC, any failure
or timeout falls back to x264. Cached per FFmpeg path. Override: `BORNCOMPRESS_ENCODER=nvenc|x264`
(legacy `BORNCODE_ENCODER` accepted).

## Configuration

| Parameter | Default | Purpose |
|-----------|---------|---------|
| `-c:v` fallback | `libx264 -preset faster` | CPU H.264 |
| `-c:v` GPU | `h264_nvenc -preset p1 -rc vbr -tune hq -multipass fullres` | GPU H.264 |
| `-b:v` | `video_kbps` (truncated) | Target bitrate for selected clip |
| `-fps_mode` | `passthrough` | Passthrough timing |
| `-pix_fmt` | `yuv420p` | 8-bit H.264 output (10-bit/HDR converted) |
| `-c:a` / `-b:a` | `aac` / `128k` | Audio |
| `-y` | flag | Overwrite silently |
| `-ss` / `-t` | trim range | Only when a trim is applied |

## Gotchas

- **FFmpeg writes progress to stderr with `\r`** — not stdout/newlines.
- **`-y` overwrites silently**; the GUI passes a free name (`free_output_path`) or one confirmed in the Save dialog; the CLI replaces its fixed name.
- **VBR overshoots**: target 17.5; `EncodeJob::run` re-encodes any result over 19 MB
  (NVENC falls back to x264, then x264 lowers its bitrate).
- **No ffprobe**: don't reintroduce `ffprobe.exe` in packaging/scripts.
- **Unicode paths** are passed as `OsString` args, never lossy strings.
- **Reactor setup** stages unused WebView2 DLLs; `native\package.ps1` drops
  `Microsoft.Web.WebView2.Core.dll` and non-English locales.

## Lean Experimental Build (not shipped)

`tools/lean-ffmpeg/` builds an experimental standalone Windows x64 `ffmpeg.exe` with MinGW-w64
and static libraries. It is not wired into `package.ps1`, the MSI or releases; the candidate goes to
`dist\lean\ffmpeg.exe` and no binary is committed.

### Reproduction

```powershell
docker build --platform linux/amd64 -t born-lean-ffmpeg-builder -f tools/lean-ffmpeg/Dockerfile tools/lean-ffmpeg
docker run --rm --name born-lean-task1 -v "${PWD}:/work" -w /work born-lean-ffmpeg-builder bash tools/lean-ffmpeg/build.sh
pwsh tools/lean-ffmpeg/smoke-test.ps1 -Ffmpeg dist/lean/ffmpeg.exe
```

- Base image: `debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979`;
  apt is pinned to the matching `snapshot.debian.org` timestamp `20261218T000000Z` (`debian` and
  `debian-security` URLs). `build.sh` prints the compiler, binutils, mingw-w64, nasm and meson
  versions.
- FFmpeg `9.1` tarball, `dav1d` `6c7bee685677fd997a431302be4fea8ea4017606` (1.5.5), `x264`
  `31e19f92f00c7003fa115047ce50978bc98c3a0d`, `nv-codec-headers`
  `88fee5c37318c991a8762d423530f91681e32e3a`, `zlib` `da607da739fa6047df13e66a2af6b8bec7c2a498`
  (1.3.2); `build.sh` pins and verifies every archive's SHA-256. Component licenses are listed in
  `tools/lean-ffmpeg/THIRD-PARTY.md`.
- `ENABLE_SMALL` controls FFmpeg's `--enable-small` size optimization (default `1`; `ENABLE_SMALL=0`
  omits it and writes `dist\lean-fast\ffmpeg.exe`). `--enable-small` favors size over speed and may
  cost decode performance; no speed comparison is recorded here.
- The container mounts only the repository worktree; dependencies are installed inside the container.
  The Dockerfile and the manual workflow have **not** been run end to end in this trial: the pinned
  snapshot packages were verified by installing them in a container from the pinned base image and
  running `build.sh`; the workflow has not run. `workflow_dispatch` workflows only appear once the
  workflow file is on the default branch.
- Manual workflow `.github/workflows/lean-ffmpeg.yml` (`workflow_dispatch` only, separate from
  releases, test job timeout 15 minutes) reruns the same build on Ubuntu, uploads the artifact, and
  smoke-tests it on Windows.
- `smoke-test.ps1` generates short H.264 + AAC clips and tests progress, duration probe, x264/AAC
  encode, clean decode with `-xerror`, empty stderr and expected frame counts, a corrupted sample
  that must fail as a decode error after the uncorrupted original decodes cleanly, a Thai filename,
  MP4 remux, trim, JPEG preview, exact encoder allowlist, a full NVENC encode when the probe
  succeeds (skipped only on a recognized missing-driver/GPU probe result), feature lists and PE
  imports. Pass `-StockFfmpeg <full-ffmpeg.exe>` to also decode stock-generated HEVC (8-bit and
  10-bit), VP9, AV1 (default selection and `libdav1d`) and MPEG-4/MP3 samples. CI runs the smoke
  test with the lean artifact only: 10-bit/HEVC/VP9/AV1 samples are covered only when stock FFmpeg
  is available (`-StockFfmpeg`), and the full NVENC encode only when an NVIDIA GPU is available.

### What is kept

- Built-in decoders, demuxers, muxers and filters remain enabled; `zlib` supports compressed MP4/MOV.
  `lavfi` is the only input device and no output devices are built.
- AV1 software decoding via `dav1d`; H.264 via `libx264` (GPL, 8-bit only); NVENC via
  `h264_nvenc`/`ffnvcodec` (dynamic `nvEncodeAPI64.dll` at runtime); native AAC encoder; `mjpeg`
  encoder and `scale`/`color`/`lavfi` support for previews and the NVENC probe.
- Static link: imports only Windows system DLLs (`KERNEL32.dll`, `msvcrt.dll`, etc.).

### Limitations

- Experimental and unshipped; adoption needs release/packaging and GPL compliance work.
- Encoders are limited to `libx264`, `h264_nvenc`, `aac` and `mjpeg` (exact allowlist); there is no
  AV1/VP9/HEVC encoder, no other external codec library, no hardware decoding and no network
  protocols (`http`, `rtmp`, `tcp`, `prompeg`, etc.). There is also no bzip2 or LZMA support.
- `--disable-autodetect` does not build `libvmaf`, so `encode-bench` scoring needs the stock FFmpeg.
- Default null-output encoders (`wrapped_avframe`, `pcm_s16le`) are dropped, so `-f null -` needs an
  explicit allowed encoder (the NVENC probe already passes `-c:v h264_nvenc`).
- NVENC minimum driver: the lean build's `nv-codec-headers` (Video Codec SDK 13.0.19, NVENC API 13.0)
  report Windows driver 570.0 or newer (`570.0` in the lean binary); the stock 9.1 essentials binary
  reports `610.00` or newer.
- Only Windows x64 is built; the binary is stripped and much smaller than the stock essentials build
  (~19 MiB vs ~105 MiB), but decode speed and compatibility of every format are not exhaustively
  tested here. The GPL v2+ license and component notices are recorded in
  `tools/lean-ffmpeg/THIRD-PARTY.md`.

## Troubleshooting

### "FFmpeg is missing" / "FFmpeg not found"

| Cause | Solution |
|-------|----------|
| `ffmpeg.exe` absent beside `BornCompress.exe` | Put it in the app folder or run `native\package.ps1` |
| Not on PATH | Add the FFmpeg folder to PATH and restart the app |
| Installer incomplete | Reinstall `BornCompress-Setup.msi` |

### Staging/installer

- `native\package.ps1` warns if `ffmpeg.exe` is missing from the repo root.
- `installer\build-msi.ps1` needs `dist\` (calls `package.ps1` if missing) and downloads WiX 3.11 on
  demand into `installer\.tools\`.

---

Related: [[docs/features/compression-workflow]] | [[docs/reference/constants]] | [[docs/build/build-and-release]] | [[docs/architecture/structure]]
