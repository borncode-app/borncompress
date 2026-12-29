# Constants and Configuration

> Tunable constants, FFmpeg parameters, Discord limits, and their impact.

---

## Overview

Tunable values live at the top of `native/crates/core/src/lib.rs`. Changing one affects output
size, quality, or prompts for both the GUI and the CLI.

## Context Snapshot

- Rust constants in `native/crates/core/src/lib.rs`
- GUI/CLI share everything through `borncompress-core`
- Single output target: at most 19 MB, for Discord's 20 MB free upload limit
- Env vars: `BORNCOMPRESS_ENCODER=nvenc|x264`, `BORNCOMPRESS_THEME=light|dark`,
  `BORNCOMPRESS_UPDATE_FEED=<latest.json url>` (QA override),
  `BORNCOMPRESS_STORE_UPDATE_SIMULATE=1|available|simulate|error|installing` (debug Store build
  only; `error` plays fake progress then a simulated other failure with HRESULT, `installing` holds
  the installing state until Cancel; legacy `BORNCODE_STORE_UPDATE_SIMULATE`), legacy
  `BORNCODE_ENCODER` still accepted
- Store update check timeout is 10 seconds (`CHECK_TIMEOUT` in `native/crates/gui/src/store_update.rs`); Store install has no fixed timeout while Windows consent dialogs are open
- Cross-instance activity lock: `%APPDATA%\BornCompress\activity.lock`, a std file lock where encoders take a shared lock (`try_lock_shared`) and a Store install takes an exclusive lock (`try_lock`); closing the handle releases it, including after a crash; if the file cannot be opened encoding continues and `Install update` is refused with `Couldn't install the update` / `Couldn't access the app data folder. Reinstall BornCompress.` (kept for retry), distinct from the busy InfoBar when another window holds a conflicting lock
- CLI flags: `--yes`, `--help`, `--version`
- GUI settings: `%APPDATA%\BornCompress\settings.json` remembers the last Save-to folder (`default_output_dir`), whether to save next to the video instead (`save_beside_video`) and the Trim preview volume (`trim_volume` 0-100, default 100; `trim_muted`); it also caches the repository star count for 6 hours (`github_stars`, `github_stars_checked`) and, in the Store build only, records the pre-update version (`store_update_version`) before a Store update install (cleared once after the `Updated to` notice, on failed/cancelled installs; a same-version record is cleared as stale only when no exclusive install lock is held). Reads and writes serialize through `settings.lock` in the same folder

## When to Read This

- Changing target size, audio bitrate, quality thresholds or prompt duration
- Debugging bitrate/overshoot issues

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]

## Core Constants

| Constant | Default | Purpose |
|----------|---------|---------|
| `MAX_OUTPUT_BYTES` | 19,000,000 (19 MB) | Hard output limit; larger results are re-encoded |
| `TARGET_FILESIZE_MB` | 17.5 | Bitrate target |
| `AUDIO_BITRATE_KBPS` | 128 | Constant audio bitrate |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Ask before encoding clips over 5 minutes |
| `COPY_MAX_BYTES` | 19,000,000 (`MAX_OUTPUT_BYTES`) | Untrimmed inputs at/below this are copied/remuxed |
| `LARGE_FRAME_PIXELS` | 1920×1080 | x264 memory caps apply above this pixel count |
| `LARGE_X264_DECODER_THREADS` | `"8"` | Decoder thread cap for large x264 |
| `LARGE_X264_ENCODER_THREADS` | `"12"` | x264 thread cap for large x264 |
| `LARGE_X264_LOOKAHEAD` | `"8"` | x264 `-rc-lookahead` cap for large x264 |

`default_output_path(input)` names the default output `{stem}_compressed_19mb.mp4` next to the input.

### Speed selection

`detect_h264_encoder()` runs one 256×144 frame through `h264_nvenc` (15 s timeout); success selects
NVENC (`-preset p1 -rc vbr -tune hq -multipass fullres`), failure/timeout falls back to `libx264 -preset faster`.
`BORNCOMPRESS_ENCODER=nvenc|x264` forces detection off. `-pix_fmt yuv420p` forces 8-bit H.264 output (10-bit/HDR inputs encode for
NVENC and Discord playback). `should_copy_source(input)` skips encoding only when there is no trim
range and the file is at or below `COPY_MAX_BYTES`.

### Warning threshold

`MAX_WARN_DURATION_SECONDS = 300` (5 minutes). Order: copy check (untrimmed) → probe duration →
detect encoder → build/validate command → ask, using the **selected clip duration**. The GUI shows a
`ContentDialog` (`Compress a {duration} video?` / `Output may look softer.` / `Compress` + `Cancel`);
the CLI prompts `[y/N]` unless `--yes` and declines when non-interactive. The untrimmed copy/remux
fast path returns before asking.

### Why 19 MB, with a 17.5 target?

Discord's Free Tier limit went from 10 MB to 20 MB on 13 August 2026
([File Attachments FAQ](https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ)).
19,000,000 bytes is under 20 MB whether a MB is counted as 1,000,000 or 1,048,576 bytes.

The bitrate formula multiplies by 1024 while FFmpeg's `k` is 1000, so a 17.5 target aims for about
17.9 million bytes. That leaves about 6% for overshoot before `EncodeJob::run` has to encode again.

### Tuning Guide

| Change | Effect | Risk |
|--------|--------|------|
| `TARGET_FILESIZE_MB` → 18.0 | ~3% higher video bitrate | More clips need a second encode |
| `TARGET_FILESIZE_MB` → 16.0 | Fewer second encodes | Softer long clips |
| `AUDIO_BITRATE_KBPS` → 64 | More video budget | Poor audio |
| `AUDIO_BITRATE_KBPS` → 256 | Better audio | Less video budget |

### Impact Analysis by Duration

```text
30 s:   (17.5 × 8 × 1024) ÷ 30   = 4779 kbps total → 4651 kbps video → Very High
60 s:   (17.5 × 8 × 1024) ÷ 60   = 2389 kbps total → 2261 kbps video → Very High
120 s:  (17.5 × 8 × 1024) ÷ 120  = 1195 kbps total → 1067 kbps video → High
300 s:  (17.5 × 8 × 1024) ÷ 300  =  478 kbps total →  350 kbps video → Medium
600 s:  (17.5 × 8 × 1024) ÷ 600  =  239 kbps total →  111 kbps video → Low (above minimum)
1200 s: (17.5 × 8 × 1024) ÷ 1200 =  119 kbps total →   -9 kbps video → ERROR (too long)
```

With Trim, duration is the selected clip length, not the source length: a 10-minute source trimmed
to 10 s uses the 10 s row (~14,200 kbps video).

## FFmpeg Parameters

| Parameter | Value | Purpose | Alternatives |
|-----------|-------|---------|--------------|
| `-c:v` (fallback) | `libx264` | H.264 codec | `libx265` (smaller, less compatible) |
| `-preset` (fallback) | `faster` | Speed/quality balance | `ultrafast`, `veryfast`, `medium` |
| `-c:v` (GPU) | `h264_nvenc` | GPU encode when probe succeeds | force x264 with env override |
| `-preset` (GPU) | `p1` | Fastest NVENC preset | `p5`, `p7` slower/better quality |
| `-multipass` (GPU) | `fullres` | Keeps NVENC closer to the target size | omit: faster, more retries |
| `-ss` / `-t` | trim range | Single-pass trim (`-ss` before `-i`, `-t` after) | — |
| `-fps_mode` | `passthrough` | Passthrough frame timing | — |
| `-pix_fmt` | `yuv420p` | Force 8-bit H.264 output (10-bit/HDR-safe) | — |
| `-c:a` | `aac` | AAC audio (MP4 standard) | `libmp3lame` |
| `-b:a` | `128k` | Audio bitrate | `64k`, `256k` |
| `-threads` (large x264 decoder) | `8` before `-i` | Caps decoder frame threads above 1080p | — |
| `-threads` (large x264 encoder) | `12` after `-b:v` | Caps x264 frame threads above 1080p | — |
| `-rc-lookahead` (large x264) | `8` | Cuts lookahead frame memory above 1080p | — |
| `-y` | flag | Overwrite output silently | — |

### Large x264 memory caps

`EncodeOptions::resolution` (from `get_video_info`) selects the caps only when x264 is used and
`width × height > 1920 × 1080`. The command adds `-threads 8` before `-i` and `-threads 12
-rc-lookahead 8` after `-b:v`; 1080p and NVENC commands are byte-identical to before.

Measured with the shipped FFmpeg 9.1 on 4-second 3840×2160 clips (peak job commit, wall time, VMAF):

| Clip | Baseline | Large x264 | Result |
|------|----------|------------|--------|
| 4K30 H.264 | 3276.5–3278.8 MB, 3.24–3.60 s, VMAF 96.94 | 2180.7–2182.9 MB, final runs 3.20–3.45 s, VMAF 96.79 | −33.4% memory, −0.15 VMAF |
| 4K60 H.264 | 3276.3–3279.0 MB, 5.83–6.40 s, VMAF 92.67 | 2180.5–2182.7 MB, final runs 6.22–6.40 s, VMAF 92.71 | −33.4% memory, +0.03 VMAF |
| 4K30 HEVC 10-bit | 3571.7 MB, 4.51 s, VMAF 95.90 | 2391.5–2391.7 MB, 4.93–4.99 s, VMAF 95.84 | −33.0% memory, −0.06 VMAF |

Under a 2500 MiB Job Object memory limit the baseline command failed to allocate (`exit -542398533`)
for both H.264 and HEVC, while the capped command completed (peak 2182.6 MB and 2391.7 MB).

### Known limitation: NVENC overshoot on long low-bitrate clips

NVENC does not honour very low `-b:v` targets well. When a long low-bitrate
clip comes out over 19 MB, `EncodeJob::run` encodes it again with x264. `BORNCOMPRESS_ENCODER=x264`
skips the NVENC attempt. Measured in the earlier ~9MB mode: a 5 min 10 s
640×360 input targeting ~88 kbps video produced ~211 kbps (11.82 MB total), past its 10 MB cap.

## Discord Limits

| Tier | Upload Limit | Video Recommendation |
|------|-------------|---------------------|
| Free | 20 MB (10 MB before August 2026) | H.264, AAC, MP4 (this tool, at most 19 MB) |
| Nitro Basic | 50 MB | More headroom for quality |
| Nitro | up to 1 GB | No meaningful compression needed |

This tool targets the Free Tier.

## Common Mistakes

- **Calling `run_ffmpeg` directly for an encode** — skips the 19 MB check; use `EncodeJob::run`
- **Lowering `AUDIO_BITRATE_KBPS` below 64** — audio becomes hard to understand
- **Removing the `MIN_VIDEO_BITRATE_KBPS` check** — long clips get near-zero quality silently
- **Using NVENC for very long low-bitrate clips** — see overshoot note

---

Related: [[docs/features/compression-workflow]] | [[docs/integrations/ffmpeg]] | [[docs/architecture/structure]]
