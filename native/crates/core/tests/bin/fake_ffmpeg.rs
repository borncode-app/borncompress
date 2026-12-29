//! Tiny stand-in for FFmpeg used by the integration tests.

use std::env;
use std::fs;
use std::io::Write;
use std::process;
use std::thread;
use std::time::Duration;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|arg| arg == "-version") {
        println!("fake ffmpeg");
        return;
    }
    // Duration probe: ffmpeg -hide_banner -i <input>
    if args.len() == 4 && args[1] == "-hide_banner" && args[2] == "-i" {
        match read_duration(&args[3]) {
            Some(duration) => {
                let hours = (duration / 3600.0).floor() as u32;
                let minutes = ((duration % 3600.0) / 60.0).floor() as u32;
                let seconds = duration % 60.0;
                eprintln!(
                    "Input #0, mov,mp4, from '{}':\n  Duration: {hours:02}:{minutes:02}:{seconds:05.2}, start: 0.0, bitrate: 100 kb/s",
                    args[3]
                );
                if let Some(resolution) = read_resolution(&args[3]) {
                    eprintln!(
                        "  Stream #0:0[0x1](und): Video: h264 (avc1 / 0x31637661), yuv420p, {resolution}, 30 fps"
                    );
                }
                process::exit(1);
            }
            None => {
                eprintln!("Invalid data found when processing input");
                process::exit(1);
            }
        }
    }
    // NVENC one-frame probe.
    if args.iter().any(|arg| arg == "lavfi") {
        process::exit(0);
    }
    let Some(output) = args.last() else {
        process::exit(1);
    };
    let input = args
        .windows(2)
        .find(|pair| pair[0] == "-i")
        .map(|pair| pair[1].clone());
    let content = input
        .as_deref()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    if content.contains("LOG_ARGS")
        && let Some(path) = &input
        && let Ok(mut file) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{path}.args.log"))
    {
        let mut line = args.join("\t");
        line.push('\n');
        let _ = file.write_all(line.as_bytes());
    }
    // Single-frame extraction for the trim view (jpg output).
    if args
        .windows(2)
        .any(|pair| pair[0] == "-frames:v" && pair[1] == "1")
    {
        if content.contains("FAIL") {
            eprintln!("Error opening output file: Permission denied");
            process::exit(1);
        }
        fs::write(output, b"fake-jpeg").unwrap();
        return;
    }
    let is_remux = args
        .windows(2)
        .any(|pair| pair[0] == "-c" && pair[1] == "copy");
    if content.contains("FAIL") {
        eprintln!("Error opening output file: Permission denied");
        process::exit(1);
    }
    if is_remux {
        fs::write(output, b"remuxed").unwrap();
        return;
    }
    let duration = read_duration(input.as_deref().unwrap_or("")).unwrap_or(10.0);
    if content.contains("SLEEP") {
        fs::write(output, b"partial").unwrap();
        let steps = 60;
        for step in 0..=steps {
            let seconds = duration * f64::from(step) / f64::from(steps);
            eprint!("frame={step} time={seconds:.2}\r");
            let _ = std::io::stderr().flush();
            thread::sleep(Duration::from_millis(50));
        }
        fs::write(output, b"fake encoded output").unwrap();
        return;
    }
    for (step, fraction) in [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().enumerate() {
        let seconds = duration * fraction;
        eprint!("frame={step} time={seconds:.2}\r");
        let _ = std::io::stderr().flush();
        thread::sleep(Duration::from_millis(5));
    }
    // `NVENC_FACTOR=` / `X264_FACTOR=` size the output relative to the requested bitrate.
    let key = if args.iter().any(|arg| arg == "h264_nvenc") {
        "NVENC_FACTOR="
    } else {
        "X264_FACTOR="
    };
    let factor = content
        .lines()
        .find_map(|line| line.strip_prefix(key)?.trim().parse::<f64>().ok());
    if let Some(factor) = factor {
        let kbps = bitrate(&args, "-b:v") + bitrate(&args, "-b:a");
        let file = fs::File::create(output).unwrap();
        file.set_len((kbps * 125.0 * duration * factor) as u64)
            .unwrap();
        return;
    }
    fs::write(output, b"fake encoded output").unwrap();
}

fn bitrate(args: &[String], flag: &str) -> f64 {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .and_then(|pair| pair[1].trim_end_matches('k').parse().ok())
        .unwrap_or(0.0)
}

fn read_duration(path: &str) -> Option<f64> {
    let content = fs::read_to_string(path).ok()?;
    for line in content.lines() {
        if let Some(value) = line.strip_prefix("DURATION=") {
            return value.trim().parse::<f64>().ok();
        }
    }
    None
}

fn read_resolution(path: &str) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    content
        .lines()
        .find_map(|line| line.strip_prefix("RESOLUTION="))
        .map(|value| value.trim().to_string())
}
