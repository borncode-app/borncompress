# Compression Workflow

> How the app trims, calculates bitrate, runs FFmpeg, and tracks progress.

---

## Overview

`borncompress-core` takes an input video (optionally a selected trim range), calculates the video
bitrate for the **selected clip length** to stay under 19 MB, runs one FFmpeg pass with
`-ss`/`-t` when trimmed, and reports progress with a cancel button. Full-length files up to 19 MB
are copied or remuxed instead of encoded. The encoder is NVENC when available, otherwise x264
`faster` (with lower-memory thread and lookahead caps for 4K inputs above 2560×1440; 1440p is
unchanged from 1.6.0). Cancelling or closing
the window stops FFmpeg and removes the unfinished output.

## Context Snapshot

- Hard output limit: 19 MB (`MAX_OUTPUT_BYTES`), under Discord's 20 MB free limit; bitrate target 17.5; output named `{stem}_compressed_19mb.mp4` (the GUI adds `_2`, `_3` when it exists; the CLI replaces it)
- Single-pass encode; trimming happens in the same pass (`-ss` before `-i`, `-t` after `-i`)
- Encoder: NVENC p1 when available, x264 `faster` fallback; `-pix_fmt yuv420p` converts 10-bit/HDR sources to 8-bit H.264
- Large x264 (probed input above 2560×1440, 4K only): `-rc-lookahead 15` always, plus `-threads 8` before `-i` and/or `-threads 12` after `-b:v` only when they lower FFmpeg/x264 automatic thread counts for the available CPUs; 1440p (including 2560×1440 and 1440×2560), 1080p and NVENC commands are unchanged from 1.6.0
- Inputs ≤ 19 MB (`COPY_MAX_BYTES = 19_000_000`) and **no trim**: copy/remux once FFmpeg can read the duration (corrupt files report an error); a trimmed clip is always encoded
- H.264 video + AAC audio (128 kbps) in MP4
- `-fps_mode passthrough` for the source frame timing
- Bitrate calculation is approximate — output may vary 5–15%
- On very long, low-bitrate inputs NVENC may overshoot. Any result over 19 MB is deleted and encoded again: NVENC falls back to x264, x264 lowers its bitrate (4 attempts at most)

## When to Read This

### Trigger

- Modifying the bitrate calculation, trim handling, or FFmpeg command
- Debugging compression errors or quality issues
- Adding new compression parameters

### Read With

- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]] — FFmpeg discovery, duration probe, trim/frame extraction
- `docs/reference/constants.md` [[docs/reference/constants]] — tunable constants and their impact
- `docs/architecture/structure.md` [[docs/architecture/structure]] — state machine and threading

## Flow

### Step 0: Trim (GUI, optional)

The Trim screen probes the source duration and resolution (`ffmpeg -hide_banner -i` → `Duration: HH:MM:SS.ss` and the video stream FFmpeg selects without `-map`),
opens the file in the Windows media player and lets the user pick `start`/`end` by dragging handles
(0.1 s steps). Playback covers only the selection. Files Windows can't play fall back to FFmpeg still
frames. Applying a non-full range stores `TrimRange { start, end }` on the input; selecting another
input or applying the full range clears it.

### Step 1: Input Checks and Copy Fast Path

- `same_file_path(input, output)` rejects saving over the source.
- If **no trim** and `should_copy_source(input)`: `copy_or_remux` copies MP4 unchanged or remuxes
  other containers (`-c copy -movflags +faststart`). The limit is 19 MB (`COPY_MAX_BYTES`). If it
  fails, the flow falls through to encoding.

### Step 2: Duration and Resolution Probe

```rust
let video = get_video_info(&ffmpeg, input)?;
let source_duration = video.duration;
let resolution = video.resolution; // FFmpeg-selected input video stream
// Runs: ffmpeg -hide_banner -i <input> (exits 1, metadata on stderr)
// parse_duration_line() reads: Duration: HH:MM:SS.ss
// parse_video_resolution() reads: e.g. 3840x2160, scoring pixel count plus
// the 5_000_000 default-disposition bonus and skipping attached pictures
```

A trim range is clamped to the probed duration; `clip_duration = end - start`. The warning and
bitrate use `clip_duration`, so trimming a 10-minute video to 10 seconds skips the long-video
warning and encodes only the 10-second clip.

### Step 3: Bitrate

```text
target_total_kbps = (TARGET_FILESIZE_MB × 8 × 1024) ÷ clip_duration_seconds
video_kbps         = target_total_kbps - AUDIO_BITRATE_KBPS
```

**Example: 60-second clip** with the 17.5 target
```text
target_total = (17.5 × 8 × 1024) ÷ 60 = 2389.33 kbps
video_kbps   = 2389.33 - 128 = 2261.33 kbps   (command uses 2261k)
```

### Step 4: Validate

| Condition | Result |
|-----------|--------|
| `video_kbps <= 0` | `CoreError::TooLong` — GUI InfoBar `Video is too long for 19 MB`; CLI `ERR:` exit 2 |
| `video_kbps < 64` | CLI prints `[Warning] Very low video bitrate: … kbps` |
| `video_kbps >= 64` | Proceed |

| Duration | Video Bitrate | Quality |
|----------|--------------|---------|
| 30 sec | ~4,651 kbps | Very High |
| 1 min | ~2,261 kbps | Very High |
| 2 min | ~1,067 kbps | High |
| 5 min | ~350 kbps | Medium |
| 10 min | ~111 kbps | Low (above minimum) |
| 20 min | negative | Error (too long) |

### Step 5: Long-Video Confirmation

Order: probe duration → detect encoder → build/validate command → only then ask, using the selected
clip duration.

- GUI: `ContentDialog` `Compress a {format_duration(duration)} video?` / `Output may look softer.` /
  `Compress` + `Cancel` (default `Cancel`).
- CLI: over 5 minutes prompts `[y/N]` on a terminal; `--yes` skips; non-interactive without `--yes`
  declines and exits `1`.
- Copy/remux path returns before this check.

### Step 6: Execute and Track Progress

- `EncodeJob::run` calls `run_ffmpeg`, checks the file against `MAX_OUTPUT_BYTES` and retries when it is
  larger. Progress restarts at 0 on a retry. If no attempt fits, the output is removed and the run fails.
- `run_ffmpeg` spawns FFmpeg hidden (`CREATE_NO_WINDOW`), stdout null, stderr piped.
- Trimmed commands: `-ss <start>` before `-i`, `-t <duration>` right after the input file.
- Large x264 commands (input above 2560×1440, 4K only): `-rc-lookahead 15` always; `-threads 8`
  before `-i` only if automatic decoder threads exceed 8 and `-threads 12` after `-b:v` only if
  automatic x264 threads exceed 12 (omitted when CPU count is unknown); at or below 1440p (including
  2560×1440 and 1440×2560) and all NVENC commands are unchanged from 1.6.0.
- Progress lines (`time=HH:MM:SS.ms`) are parsed from stderr as they arrive; percent is sent when
  the integer changes. FFmpeg separates progress updates with `\r`, so the reader splits on `\r`
  and `\n`.
- GUI: indeterminate `ProgressBar` until the first timestamp, then determinate bar + percent label.
- Cancel sets `CancelFlag`; a watcher thread kills the child; partial output is removed with up to
  20 retries (100 ms apart).
- Returns `RunOutcome::Done { size_mb }`, `Cancelled`, or `Failed { code, details }`.

### Step 7: Result

- GUI: Done state shows filename, size (e.g. `4.82 MB`), `Copy` (file to the clipboard), `Open video`, `Show in folder` (Explorer `/select,"<path>"` via raw argument),
  `Compress another`.
- CLI: `OK: {path} ({size_mb:.2} MB)` or `OK (copied, no re-encode): …`.

## Key Files

| File | Role |
|------|------|
| `native/crates/core/src/lib.rs` | `TARGET_FILESIZE_MB`, `TrimRange`, bitrate, command builder, `default_output_path`, `load_default_output_dir` / `remember_output_dir`, `should_copy_source`, runner, parser, `extract_frame`, cleanup |
| `native/crates/gui/src/main.rs` | Workers, compression states, dialogs |
| `native/crates/gui/src/trim.rs` | Trim state, timeline and view |
| `native/crates/gui/src/player.rs` | Trim video playback |
| `native/crates/cli/src/main.rs` | Console flow (no trim flags) |
| `native/crates/core/tests/runner.rs` | Fake-FFmpeg integration tests |

## Configuration

See [[docs/reference/constants]].

| Constant | Default | Affects |
|----------|---------|---------|
| `MAX_OUTPUT_BYTES` | 19,000,000 | Hard output limit; larger results are re-encoded |
| `TARGET_FILESIZE_MB` | 17.5 | Bitrate target |
| `AUDIO_BITRATE_KBPS` | 128 | Audio quality vs. video budget |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Confirm before encoding long clips |
| `COPY_MAX_BYTES` | 19,000,000 | Copy/remux threshold (same as the output limit) |

## Troubleshooting

### "Video is too long for 19 MB"

The calculated video bitrate is ≤ 0 for the selected clip. Trim to a shorter range or lower the
audio bitrate.

### Compression runs twice

The first result was over 19 MB, usually NVENC on a long low-bitrate clip. Setting
`BORNCOMPRESS_ENCODER=x264` skips the NVENC attempt.

### Progress stays indeterminate

Check `parse_ffmpeg_time` and the `read_until(b'\r')` loop in `run_ffmpeg`, then run
`cargo test --workspace --manifest-path native\Cargo.toml`.

### Trim preview missing or "Couldn't read this video"

With Play disabled, Windows has no decoder for the file and stills come from FFmpeg (`extract_frame`). A failed probe sends `TrimFailed` and
returns to the selected-file state with an InfoBar; check the file is a valid video.

### Partial output left behind

Normal cancel/close paths call `remove_partial_output` (covered by tests). A force-killed process
cannot run cleanup.

---

Related: [[docs/integrations/ffmpeg]] | [[docs/reference/constants]] | [[docs/architecture/structure]] | [[docs/features/entry-modes]]
