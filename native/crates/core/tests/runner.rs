use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use borncompress_core::{
    CancelFlag, EncodeJob, EncodeOptions, Encoder, MAX_OUTPUT_BYTES, RunOutcome,
    build_ffmpeg_command, copy_or_remux, detect_h264_encoder, extract_frame, get_video_duration,
    get_video_info, run_ffmpeg,
};

fn fake_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fake-ffmpeg"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "borncompress-it-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_input(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn video_duration_reads_ffmpeg_output() {
    let dir = temp_dir("duration");
    let input = write_input(&dir, "clip.mp4", "DURATION=65.04\n");
    let duration = get_video_duration(&fake_bin(), &input).unwrap();
    assert!((duration - 65.04).abs() < 1e-9);
    let bad = write_input(&dir, "bad.mp4", "not a video");
    assert!(get_video_duration(&fake_bin(), &bad).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn video_info_reads_duration_and_resolution() {
    let dir = temp_dir("video-info");
    let input = write_input(&dir, "clip.mp4", "DURATION=65.04\nRESOLUTION=3840x2160\n");
    let info = get_video_info(&fake_bin(), &input).unwrap();
    assert!((info.duration - 65.04).abs() < 1e-9);
    assert_eq!(info.resolution, Some((3840, 2160)));
    let plain = write_input(&dir, "plain.mp4", "DURATION=10\n");
    let info = get_video_info(&fake_bin(), &plain).unwrap();
    assert!((info.duration - 10.0).abs() < 1e-9);
    assert_eq!(info.resolution, None);
    let bad = write_input(&dir, "bad.mp4", "not a video");
    assert!(get_video_info(&fake_bin(), &bad).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nvenc_probe_success_selects_nvenc() {
    let dir = temp_dir("probe");
    let fake = dir.join("ffmpeg-probe.exe");
    // Copy the fake beside the test so cache keys stay unique per temp path.
    fs::copy(fake_bin(), &fake).unwrap();
    assert_eq!(detect_h264_encoder(&fake), Encoder::Nvenc);
    assert_eq!(
        detect_h264_encoder(&fake),
        Encoder::Nvenc,
        "second call uses the cache"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_reports_progress_and_output_size() {
    let dir = temp_dir("progress");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\n");
    let output = dir.join("out.mp4");
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let percents = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&percents);
    let cancel = CancelFlag::new();
    let outcome = run_ffmpeg(&plan.command, &output, 10.0, &cancel, move |percent| {
        seen.lock().unwrap().push(percent);
    });
    match outcome {
        RunOutcome::Done { size_mb } => {
            let expected = fs::metadata(&output).unwrap().len() as f64 / (1024.0 * 1024.0);
            assert!((size_mb - expected).abs() < 1e-9);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    let percents = percents.lock().unwrap().clone();
    assert_eq!(percents, vec![0, 25, 50, 75, 100]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_cancel_kills_child_and_removes_partial() {
    let dir = temp_dir("cancel");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\nSLEEP\n");
    let output = dir.join("out.mp4");
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let cancel = CancelFlag::new();
    let cancel_worker = cancel.clone();
    let output_worker = output.clone();
    let handle = thread::spawn(move || {
        run_ffmpeg(&plan.command, &output_worker, 10.0, &cancel_worker, |_| {})
    });
    // Wait until the fake has created the partial output.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !output.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(output.exists(), "fake should have started writing");
    // Give the stderr reader a moment to receive progress lines.
    thread::sleep(Duration::from_millis(120));
    cancel.cancel();
    let outcome = handle.join().unwrap();
    assert!(matches!(outcome, RunOutcome::Cancelled), "{outcome:?}");
    assert!(!output.exists(), "partial output must be removed");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_failure_removes_partial_and_keeps_details() {
    let dir = temp_dir("failure");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\nFAIL\n");
    let output = dir.join("out.mp4");
    fs::write(&output, b"partial").unwrap();
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let cancel = CancelFlag::new();
    let outcome = run_ffmpeg(&plan.command, &output, 10.0, &cancel, |_| {});
    match outcome {
        RunOutcome::Failed { code, details } => {
            assert_eq!(code, Some(1));
            assert!(
                details.to_ascii_lowercase().contains("permission denied"),
                "details: {details}"
            );
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(!output.exists());
    let _ = fs::remove_dir_all(&dir);
}

fn run_sized_job(
    name: &str,
    encoder: Encoder,
    content: &str,
    resolution: Option<(u32, u32)>,
    cpus: Option<usize>,
) -> (RunOutcome, Option<u64>, usize, Vec<Vec<String>>) {
    let dir = temp_dir(name);
    let input = write_input(&dir, "clip.mp4", &format!("DURATION=60\n{content}\n"));
    let log_path = format!("{}.args.log", input.display());
    let output = dir.join("out.mp4");
    let job = EncodeJob {
        ffmpeg: fake_bin(),
        input,
        output: output.clone(),
        duration: 60.0,
        options: EncodeOptions {
            encoder,
            resolution,
            cpus,
            ..EncodeOptions::default()
        },
        trim: None,
    };
    let mut runs = 0;
    let outcome = job.run(&CancelFlag::new(), |percent| {
        runs += usize::from(percent == 0);
    });
    let bytes = fs::metadata(&output).ok().map(|meta| meta.len());
    let commands = fs::read_to_string(&log_path)
        .unwrap_or_default()
        .lines()
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect();
    let _ = fs::remove_dir_all(&dir);
    (outcome, bytes, runs, commands)
}

#[test]
fn normal_nvenc_overshoot_fits_without_a_retry() {
    let (outcome, bytes, runs, _) =
        run_sized_job("fits", Encoder::Nvenc, "NVENC_FACTOR=1.055", None, None);
    assert!(matches!(outcome, RunOutcome::Done { .. }), "{outcome:?}");
    assert!(bytes.unwrap() <= MAX_OUTPUT_BYTES);
    assert_eq!(runs, 1);
}

#[test]
fn oversized_nvenc_output_is_retried_with_x264() {
    let (outcome, bytes, runs, commands) = run_sized_job(
        "nvenc-over",
        Encoder::Nvenc,
        "NVENC_FACTOR=2\nX264_FACTOR=1\nLOG_ARGS",
        Some((3840, 2160)),
        Some(12),
    );
    assert!(matches!(outcome, RunOutcome::Done { .. }), "{outcome:?}");
    assert!(bytes.unwrap() <= MAX_OUTPUT_BYTES);
    assert_eq!(runs, 2);
    assert_eq!(commands.len(), 2);
    let nvenc = &commands[0];
    let x264 = &commands[1];
    assert!(nvenc.contains(&"h264_nvenc".to_string()));
    assert!(!nvenc.contains(&"-threads".to_string()));
    assert!(!nvenc.contains(&"-rc-lookahead".to_string()));
    assert!(x264.contains(&"libx264".to_string()));
    let input_index = x264.iter().position(|arg| arg == "-i").unwrap();
    let threads: Vec<usize> = x264
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| (arg == "-threads").then_some(index))
        .collect();
    assert_eq!(threads.len(), 2);
    assert_eq!(x264[threads[0] + 1], "8");
    assert!(threads[0] < input_index);
    assert_eq!(x264[threads[1] + 1], "12");
    assert!(threads[1] > input_index);
    let lookahead = x264.iter().position(|arg| arg == "-rc-lookahead").unwrap();
    assert_eq!(x264[lookahead + 1], "15");
    assert!(lookahead > input_index);
}

#[test]
fn oversized_x264_output_is_retried_at_a_lower_bitrate() {
    let (outcome, bytes, runs, _) =
        run_sized_job("x264-over", Encoder::X264, "X264_FACTOR=1.5", None, None);
    assert!(matches!(outcome, RunOutcome::Done { .. }), "{outcome:?}");
    assert!(bytes.unwrap() <= MAX_OUTPUT_BYTES);
    assert_eq!(runs, 2);
}

#[test]
fn output_that_cannot_fit_fails_and_is_removed() {
    let (outcome, bytes, _, _) =
        run_sized_job("never-fits", Encoder::X264, "X264_FACTOR=1000", None, None);
    assert!(matches!(outcome, RunOutcome::Failed { .. }), "{outcome:?}");
    assert_eq!(bytes, None);
}

#[test]
fn remux_uses_fake_ffmpeg_and_cleans_up_on_failure() {
    let dir = temp_dir("remux");
    let input = write_input(&dir, "clip.mkv", "data");
    let output = dir.join("out.mp4");
    assert!(copy_or_remux(&fake_bin(), &input, &output));
    assert_eq!(fs::read(&output).unwrap(), b"remuxed");

    let failing = write_input(&dir, "fail.mkv", "FAIL");
    let failing_output = dir.join("fail.mp4");
    assert!(!copy_or_remux(&fake_bin(), &failing, &failing_output));
    assert!(!failing_output.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extract_frame_writes_preview_and_reports_failures() {
    let dir = temp_dir("frame");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\n");
    let output = dir.join("frame.jpg");
    assert!(extract_frame(&fake_bin(), &input, 2.5, &output, "scale=960:540").is_ok());
    assert_eq!(fs::read(&output).unwrap(), b"fake-jpeg");
    let bad = write_input(&dir, "bad.mp4", "FAIL\n");
    assert!(
        extract_frame(
            &fake_bin(),
            &bad,
            1.0,
            &dir.join("bad.jpg"),
            "scale=960:540"
        )
        .is_err()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encode_plan_uses_x264_command_with_fake_binaries() {
    let dir = temp_dir("plan");
    let input = write_input(&dir, "clip.mp4", "DURATION=60\n");
    let output = dir.join("out.mp4");
    let options = EncodeOptions {
        encoder: Encoder::X264,
        ..EncodeOptions::default()
    };
    let plan = build_ffmpeg_command(&fake_bin(), &input, &output, 60.0, &options, None).unwrap();
    let args: Vec<String> = plan
        .command
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert!(args.contains(&"libx264".to_string()));
    assert_eq!(args.last().unwrap(), &output.to_string_lossy().into_owned());
    let _ = fs::remove_dir_all(&dir);
}
