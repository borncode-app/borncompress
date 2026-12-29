# FFmpeg Integration

> How BornCompress discovers, uses, and troubleshoots the single `ffmpeg.exe` binary.

---

## Overview

FFmpeg is the video engine. **Only `ffmpeg.exe` is required** — `ffprobe` was removed in 1.4.0:
duration comes from `ffmpeg -hide_banner -i <input>` metadata output, and the same binary renders
trim still frames (`-frames:v 1`), probes NVENC, remuxes small files, and encodes.

## Context Snapshot

- Required binary: one `ffmpeg.exe` from the lean GPL v2+ MinGW build (~19 MiB stripped), built by
  `tools/lean-ffmpeg/` and committed at the repo root (`19,942,912` bytes, SHA-256
  `02ddaf7e5a589457275b546622d64f365b7f31607e762b08df86daf71b03cf2a` for v1.6.1). Published
  `1.5.15` still contains the stock GPL v3 build; 1.6.0 was the first release shipping the lean
  binary. Each FFmpeg change replaces the committed binary and adds about 19 MB to the repository.
- Pinning: `tools/lean-ffmpeg/ffmpeg-pin.txt` stores the binary SHA-256 plus the matching
  corresponding-source SHA-256 and immutable release asset URL (`v1.6.1` asset for the current
  binary: SHA-256 `79878a8e3660f7a947de3d56ed5ebb56d0b4ae00a3cd999de2525ab5a34190d6`,
  `124,437,919` bytes). `scripts/check-release.ps1` rejects a commit whose committed/staged
  `ffmpeg.exe` blob does not match the pin.
- Shipping (from 1.6.0): the manual `Lean FFmpeg` workflow builds new binaries when FFmpeg changes;
  every release verifies the committed `ffmpeg.exe` against the pin, downloads and validates the
  pinned corresponding-source asset before Store, then `native/package.ps1` copies that binary into
  `dist\` for the MSI and Store MSIX. Both packages bundle
  `installer\licenses\FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt` (the Store package also
  points at the release's `BornCompress-FFmpeg-source.zip`). The source bundle is uploaded next to
  the MSI by the release `publish` job.
- Discovery: `borncompress_core::find_ffmpeg` in `native/crates/core/src/lib.rs`
- Commands: `build_ffmpeg_command`, `copy_or_remux`, `run_ffmpeg`, `extract_frame`

## When to Read This

- Changing FFmpeg command construction, trim, frame extraction, or discovery
- Debugging FFmpeg errors or installer size

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/reference/constants.md` [[docs/reference/constants]]

## Setup

- The lean `ffmpeg.exe` is already committed at the repo root; a fresh clone needs no extra FFmpeg
  download for local builds (`native\package.ps1` copies it to `dist\`).
- To change FFmpeg, use the manual `Lean FFmpeg` workflow and follow [Updating ffmpeg.exe](#updating-ffmpegexe)
  below; never commit a new binary without its matching source asset, pin and notices.
- The app finds `ffmpeg.exe` beside `BornCompress.exe` (installed by the MSI) or on `PATH`.

## Path Discovery

`find_ffmpeg() -> Option<PathBuf>`:

| Priority | Location | Check |
|----------|----------|-------|
| 1 | Directory of the running executable (`current_exe().parent()`) | `ffmpeg.exe` exists (`find_ffmpeg_beside`) |
| 2 | System PATH | `ffmpeg -version` succeeds; returns bare `ffmpeg` |

`None` shows `FFmpeg is missing` in the GUI (or `FFmpeg not found`, exit 1, in the CLI).

## Usage

### Duration and resolution (`get_video_info`)

```text
ffmpeg -hide_banner -i <input>
```

FFmpeg exits 1 (no output given) and prints stream metadata to stderr. `get_video_info()` returns
`VideoInfo { duration, resolution }`: `parse_duration_line()` reads the first
`Duration: HH:MM:SS.ss` (returns `None` for `N/A`), and `parse_video_resolution()` selects the video
stream FFmpeg would pick without `-map`: only trimmed `Stream #` video lines inside an `Input #`
section are considered, `(attached pic)` is skipped, and lines are scored like FFmpeg 9.1
`map_auto_video` (`width * height + 5_000_000` when the disposition is `default`); codec hex tags
such as `0x31637661` are ignored. `get_video_duration()` returns just the duration. The tail of
stderr is used as the error detail if no duration is found.

### Encoding (x264 fallback)

```text
ffmpeg -y [-ss START] [-threads 8] -i <input> [-t DURATION]
  -c:v libx264 -preset faster -b:v <video_kbps>k [-threads 12] -rc-lookahead 15
  -fps_mode passthrough -pix_fmt yuv420p
  -c:a aac -b:a 128k
  <output>
```

When the probed video is larger than 2560×1440 (4K only, including portrait and cropped 4K such as
3840×1600; 2560×1440 and 1440×2560 stay unchanged from 1.6.0) and x264 is used, `-rc-lookahead 15`
is always added (preset `faster` defaults to lookahead 20). Lookahead 15 was chosen from the 60 s 4K test: mean VMAF
drop 0.06 vs old (lookahead 8: 0.95) at 2424.7 MB peak commit vs 3324.9 MB old (-27%); lookahead 8
and 10 are kept only as rejected comparison rows in [[docs/reference/constants]]. The thread caps
only ever lower FFmpeg/x264 automatic values, using the CPU count from
`std::thread::available_parallelism()` (omitted when unknown):
`-threads 8` before `-i` only when FFmpeg's automatic decoder threads are above 8, and `-threads 12`
after `-b:v` only when x264's automatic threads are above 12. FFmpeg 9.1 uses
`min(cpus + 1, 16)` for frame decoding and `min(min(cpus, ceil(height / 16)) + 1, 16)` for slice
decoding; x264 uses `min(cpus * 3 / 2, max(1, ceil(height / 16) / 2))` (integer division,
frame threads, not sliced). 1440p (including 2560×1440 and 1440×2560), 1080p, unknown-resolution and
NVENC commands are byte-identical to 1.6.0. See [[docs/reference/constants]].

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

## Lean FFmpeg Build (from 1.6.0)

`tools/lean-ffmpeg/` builds the standalone Windows x64 `ffmpeg.exe` with MinGW-w64 and static
libraries. From 1.6.0 it is the GPL v2+ binary bundled in BornCompress releases; published
`1.5.15` still contains the stock GPL v3 build and has no lean corresponding-source zip. The lean
build output is `dist\lean\ffmpeg.exe`; the exact binary shipped in releases is committed at the
repo root. Releases never build FFmpeg: the workflow verifies the committed `ffmpeg.exe` against
`tools/lean-ffmpeg/ffmpeg-pin.txt`, downloads the pinned corresponding-source asset and verifies its
SHA-256 and contents before Store submission, then stages and packages the committed binary.

### Workflow and artifacts

`.github/workflows/lean-ffmpeg.yml` is a manual `workflow_dispatch` workflow only (no `workflow_call`
or outputs). It has `contents: read` permissions. The build job runs on Ubuntu, builds the pinned
Docker image, runs `tools/lean-ffmpeg/make-source-bundle.py` (before the container build so the
runner owns the cache/output directories), runs `build.sh` using those cached upstream archives,
then runs `scan-notice-sources.py --check` and `make-notices.py` and fails if `installer/licenses`
differs from the committed notices. It uploads two artifacts with `overwrite: true` and
`if-no-files-found: error`:

- `lean-ffmpeg` — `dist/lean/ffmpeg.exe`
- `lean-ffmpeg-source` — `dist/BornCompress-FFmpeg-source.zip`

The Windows test job downloads `lean-ffmpeg` into `dist/lean` and runs
`tools/lean-ffmpeg/smoke-test.ps1 -Ffmpeg dist/lean/ffmpeg.exe`. Build and test timeouts are 60 and
15 minutes. The corresponding-source zip (built by `tools/lean-ffmpeg/make-source-bundle.py`, about
119 MiB) contains `README.md`, `SHA256SUMS.txt`, the `tools/lean-ffmpeg/` build/notice files
(`THIRD-PARTY.md`, `smoke-test.ps1`, `verify-source-bundle.ps1` and the build/notice/scan scripts),
both `installer/licenses/` notices, the five pinned upstream archives and eight pinned Debian
snapshot source files. `verify-source-bundle.ps1` checks the downloaded asset in the release build
job before `store_submit` and again in the `publish` job.

### Updating ffmpeg.exe

New binaries never ship with an old source bundle. Always publish and pin the matching source asset
before committing a new binary, on any non-`v*` release tag so the release workflow does not start.
The repository grows by roughly 19 MB for each FFmpeg change because the binary is versioned in
Git.

1. Run the manual **Lean FFmpeg** workflow on `main` (**Actions -> Lean FFmpeg -> Run workflow**)
   and wait for both `build` and `test` to pass. The clean-build notice check fails if
   `installer/licenses` would differ.
2. Download both artifacts from that run: `lean-ffmpeg` (`ffmpeg.exe`) and `lean-ffmpeg-source`
   (`BornCompress-FFmpeg-source.zip`). Record the SHA-256 of both files and verify the zip with
   `pwsh tools/lean-ffmpeg/verify-source-bundle.ps1 -Path <zip>`.
3. Publish the source zip as a GitHub release asset named `BornCompress-FFmpeg-source.zip` on a
   new immutable tag that does not start with `v` (for example `ffmpeg-9.1-<build>`), e.g.
   `gh release create ffmpeg-9.1-<build> <zip> --title "FFmpeg source <build>" --notes "..."`.
   Wait for the asset to be publicly downloadable and verify its SHA-256. Do not replace an asset
   already pinned by a shipped binary and do not use a `v*` tag (that triggers `release.yml`).
4. Copy the downloaded `ffmpeg.exe` to the repo root, update
   `tools/lean-ffmpeg/ffmpeg-pin.txt` (`FFMPEG_SHA256`, `SOURCE_SHA256`, `SOURCE_URL`), and include
   any notice changes from the clean build (`scan-notice-sources.py` then `make-notices.py` if the
   committed notices did not already match). Commit the binary, pin and notices together in one
   commit. `scripts/check-release.ps1` (pre-commit hook) verifies the staged binary blob against
   `FFMPEG_SHA256`.
5. Release normally with the next `vX.Y.Z` tag. `release.yml` verifies the pin, downloads and
   verifies the pinned source asset, smoke-tests the binary and builds both packages before Store
   submission.

**CI status:** GitHub Actions run `52409009121` passed the earlier lean workflow build, clean-build
notice check, artifact handoff, Windows smoke test, workspace tests and MSI build. Tag run
`52593908442` (`v1.6.1`) built the committed binary, passed every job including `version`,
attestation, `store_submit` (first successful automatic Store submission, accepted on 2026-12-29
UTC) and `publish`, and published the v1.6.1 source asset; that run used the previous reusable
workflow. The current pin-based `release.yml` (no FFmpeg build job) has local validation only until
the next tag run. `workflow_dispatch` workflows only appear once the workflow file is on the
default branch.

### Local build and clean-clone notice regeneration

```powershell
docker build --platform linux/amd64 -t born-lean-ffmpeg-builder -f tools/lean-ffmpeg/Dockerfile tools/lean-ffmpeg
docker run --rm --name born-lean-task1 -v "${PWD}:/work" -w /work -e JOBS=4 born-lean-ffmpeg-builder bash tools/lean-ffmpeg/build.sh
python tools/lean-ffmpeg/scan-notice-sources.py   # --check verifies without writing
python tools/lean-ffmpeg/make-notices.py
pwsh tools/lean-ffmpeg/smoke-test.ps1 -Ffmpeg dist/lean/ffmpeg.exe
```

- To rebuild from the corresponding source zip, extract `BornCompress-FFmpeg-source.zip` and follow
  its `README.md`: copy the five archives from `sources/` into `build/lean/` under the names
  `ffmpeg.tar.xz`, `dav1d.tar.gz`, `nv.tar.gz`, `x264.tar.gz`, `zlib.tar.gz`, then run the same Docker
  build and `docker run` commands.
- `build.sh` calls `extract-mingw-doc.sh` (which copies the three Debian copyright/license files into
  `build/lean/mingw-doc/`) and tees its full output to `build/lean/build.log`. It also fails before
  building if the installed GCC (`gcc-14` `14.2.0-19`), gcc-mingw-w64 (`27`) or mingw-w64
  (`12.0.0-5`) package source versions differ from the `make-source-bundle.py` pins. `make-notices.py`
  verifies the SHA-256 of all five archives and the three `mingw-doc` files before writing; run
  `extract-mingw-doc.sh` inside the container if you only need to refresh those docs.
  `scan-notice-sources.py` derives the compiled file sets from `build/lean/` and writes
  `tools/lean-ffmpeg/notice-sources.txt`; rerun both after a clean build or source change and check
  the resulting notice diff.
- Base image: `debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979`;
  apt is pinned to the matching `snapshot.debian.org` timestamp `20261218T000000Z` (`debian` and
  `debian-security` URLs) and retries the apt update/install step up to five times. `build.sh` prints
  the compiler, binutils, mingw-w64, nasm and meson versions.
- FFmpeg `9.1` tarball, `dav1d` `6c7bee685677fd997a431302be4fea8ea4017606` (1.5.5), `x264`
  `31e19f92f00c7003fa115047ce50978bc98c3a0d`, `nv-codec-headers`
  `88fee5c37318c991a8762d423530f91681e32e3a`, `zlib` `da607da739fa6047df13e66a2af6b8bec7c2a498`
  (1.3.2); `build.sh` and `make-notices.py` pin and verify every archive's SHA-256. Component
  licenses and the pinned Debian source hashes are listed in `tools/lean-ffmpeg/THIRD-PARTY.md`.
- `ENABLE_SMALL` controls FFmpeg's `--enable-small` size optimization (default `1`; `ENABLE_SMALL=0`
  omits it and writes `dist\lean-fast\ffmpeg.exe`). From 1.6.0, the release uses the
  default `ENABLE_SMALL=1` because the smaller binary keeps the MSI and update download small;
  `--enable-small` favors size over speed and may cost decode performance, and no speed comparison
  is recorded here.
- The container mounts only the repository worktree; dependencies are installed inside the container.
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
  `tools/lean-ffmpeg/THIRD-PARTY.md`; from 1.6.0 the installer and Store package ship
  `FFMPEG-COPYING.GPLv2.txt` and `THIRD-PARTY-NOTICES.txt` next to `ffmpeg.exe`, and the release
  publishes the corresponding-source zip next to the MSI.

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
