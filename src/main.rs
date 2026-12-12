//! x#of5minuteclips: drop a video in, get clips of at most 5 minutes out.
//!
//! The video is cut with ffmpeg using stream copy, so nothing is re-encoded.
//! Without re-encoding a video can only be cut on a keyframe, so ffprobe lists
//! the keyframes first and every cut goes on the last keyframe at or before the
//! 5 minute mark. That way no clip is ever longer than 5 minutes.
//! Clips are written to a `<name>_clips` folder next to the original file.

#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Length of each clip in seconds.
const CLIP_SECONDS: u32 = 300;

fn main() -> eframe::Result {
    // Files passed as arguments are split without opening a window.
    // This also makes "drag a file onto the .exe" work on Windows.
    let files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|a| !a.to_string_lossy().starts_with("-psn_"))
        .map(PathBuf::from)
        .collect();
    if !files.is_empty() {
        let mut failed = false;
        for file in &files {
            match split(file) {
                Ok(done) => println!("{} -> {}", done.summary(), done.dir.display()),
                Err(e) => {
                    eprintln!("{}: {e}", file.display());
                    failed = true;
                }
            }
        }
        std::process::exit(if failed { 1 } else { 0 });
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([380.0, 220.0])
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "x#of5minuteclips",
        options,
        Box::new(|_| Ok(Box::<App>::default())),
    )
}

#[derive(Default)]
struct State {
    busy: bool,
    text: String,
}

#[derive(Default)]
struct App {
    state: Arc<Mutex<State>>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        let busy = self.state.lock().unwrap().busy;
        if !dropped.is_empty() && !busy {
            self.state.lock().unwrap().busy = true;
            let state = self.state.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                run_batch(&dropped, &state, &ctx);
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.centered_and_justified(|ui| {
                let state = self.state.lock().unwrap();
                let text = if state.busy {
                    state.text.clone()
                } else if hovering {
                    "Drop it".to_string()
                } else if state.text.is_empty() {
                    "Drop a video here".to_string()
                } else {
                    format!("{}\n\nDrop another video", state.text)
                };
                ui.label(egui::RichText::new(text).size(18.0));
            });
        });
    }
}

/// Splits every dropped file, one after another, and keeps the window text up to date.
fn run_batch(files: &[PathBuf], state: &Arc<Mutex<State>>, ctx: &egui::Context) {
    let mut results = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let name = display_name(file);
        state.lock().unwrap().text = if files.len() == 1 {
            format!("Splitting {name}...")
        } else {
            format!("Splitting {name}...\n({} of {})", i + 1, files.len())
        };
        ctx.request_repaint();

        results.push(match split(file) {
            Ok(done) => {
                open_folder(&done.dir);
                format!("{name}: {}", done.summary())
            }
            Err(e) => format!("{name}: {e}"),
        });
    }

    let mut state = state.lock().unwrap();
    state.text = results.join("\n");
    state.busy = false;
    ctx.request_repaint();
}

/// Result of splitting one video.
struct Split {
    dir: PathBuf,
    clips: usize,
    /// Clips over 5 minutes. Only happens when the video itself has no
    /// keyframe for more than 5 minutes, so there is nowhere to cut.
    over: usize,
}

impl Split {
    fn summary(&self) -> String {
        match self.over {
            0 => clip_count(self.clips),
            n => format!(
                "{}, {n} over 5:00 (the video has no place to cut there)",
                clip_count(self.clips)
            ),
        }
    }
}

/// Picks where to cut. Each cut is the last keyframe at or before 5 minutes
/// after the previous cut, so every clip is 5 minutes or less. If there is no
/// keyframe in that window, the next keyframe after it is used instead and
/// that clip is counted as over.
fn plan_cuts(keyframes: &[f64], duration: f64, clip: f64) -> (Vec<f64>, usize) {
    let mut cuts = Vec::new();
    let mut over = 0;
    let mut last = 0.0;
    // A tiny tolerance so a keyframe sitting right on the 5:00 mark still counts.
    let eps = 0.0005;
    while duration - last > clip + eps {
        let limit = last + clip + eps;
        let next = keyframes
            .iter()
            .copied()
            .rev()
            .find(|&k| k > last + eps && k <= limit)
            .or_else(|| {
                over += 1;
                keyframes.iter().copied().find(|&k| k > limit)
            });
        match next {
            Some(k) => {
                cuts.push(k);
                last = k;
            }
            None => break, // no keyframe left: the rest is one clip
        }
    }
    (cuts, over)
}

/// Video length and keyframe times in seconds, measured from the start of the
/// video the same way ffmpeg counts when it writes the clips.
fn probe(input: &Path) -> Result<(Vec<f64>, f64), String> {
    let output = command(&tool_path("ffprobe"))
        .args(["-v", "error", "-select_streams", "V:0"])
        .args(["-show_entries", "format=start_time,duration:packet=pts_time,flags"])
        .args(["-of", "compact=p=0:nk=0"])
        .arg(input)
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "ffprobe is not installed, it comes with ffmpeg (see the README)".to_string()
            }
            _ => format!("could not run ffprobe ({e})"),
        })?;
    if !output.status.success() {
        return Err("could not read this file, is it a video?".into());
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let field = |line: &str, key: &str| -> Option<String> {
        line.split('|')
            .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=').map(str::to_string))
    };
    let mut keyframes = Vec::new();
    let (mut start, mut duration) = (0.0, 0.0);
    for line in text.lines() {
        if line.contains("flags=") {
            let key = field(line, "flags").is_some_and(|f| f.starts_with('K'));
            if let (true, Some(t)) = (key, field(line, "pts_time").and_then(|t| t.parse().ok())) {
                keyframes.push(t);
            }
        } else {
            if let Some(v) = field(line, "start_time").and_then(|v| v.parse().ok()) {
                start = v;
            }
            if let Some(v) = field(line, "duration").and_then(|v| v.parse().ok()) {
                duration = v;
            }
        }
    }
    if keyframes.is_empty() || duration <= 0.0 {
        return Err("could not find the video in this file".into());
    }
    let mut keyframes: Vec<f64> = keyframes.iter().map(|k| k - start).collect();
    keyframes.sort_by(|a, b| a.total_cmp(b));
    Ok((keyframes, duration))
}

/// Cuts `input` into clips of at most 5 minutes.
fn split(input: &Path) -> Result<Split, String> {
    if input.is_dir() {
        return Err("that is a folder, drop a video file".into());
    }
    if !input.is_file() {
        return Err("file not found".into());
    }

    let input = &std::path::absolute(input).map_err(|e| e.to_string())?;
    let stem = input
        .file_stem()
        .ok_or("bad file name")?
        .to_string_lossy()
        .to_string();
    let ext = output_extension(input);
    let (keyframes, duration) = probe(input)?;
    let (cuts, over) = plan_cuts(&keyframes, duration, CLIP_SECONDS as f64);
    let dir = input.with_file_name(format!("{stem}_clips"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create folder ({e})"))?;

    // ffmpeg reads % in the output name as a pattern, so a literal % must be doubled.
    // ffmpeg runs inside the output folder so the folder's own name needs no escaping.
    let pattern = format!("{}_%03d.{ext}", stem.replace('%', "%%"));
    let started = SystemTime::now();

    // segment_times cuts on the first keyframe at or after each time. Each time
    // is a keyframe already, moved a hair earlier so rounding can never skip it.
    let times = if cuts.is_empty() {
        format!("{}", duration + 1.0) // one clip, no cut
    } else {
        cuts.iter()
            .map(|c| format!("{:.6}", (c - 0.001).max(0.0)))
            .collect::<Vec<_>>()
            .join(",")
    };

    let output = command(&tool_path("ffmpeg"))
        .current_dir(&dir)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(input)
        // 0:V = real video streams only (skips cover art), 0:a? = audio if there is any.
        .args(["-map", "0:V", "-map", "0:a?", "-c", "copy"])
        .args(["-f", "segment", "-segment_times", &times])
        .args(["-segment_start_number", "1", "-reset_timestamps", "1"])
        .arg(pattern)
        .output();

    let output = match output {
        Ok(output) => output,
        Err(e) => {
            let _ = std::fs::remove_dir(&dir); // only removes the folder if it is empty
            return Err(match e.kind() {
                std::io::ErrorKind::NotFound => "ffmpeg is not installed (see the README)".into(),
                _ => format!("could not run ffmpeg ({e})"),
            });
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no details")
            .trim();
        let _ = std::fs::remove_dir(&dir); // only removes the folder if it is empty
        return Err(format!(
            "could not split this file, is it a video? (ffmpeg: {detail})"
        ));
    }

    let prefix = format!("{stem}_");
    let suffix = format!(".{ext}");
    Ok(Split {
        clips: count_new_clips(&dir, &prefix, &suffix, started),
        dir,
        over,
    })
}

/// Clips keep the original extension. A few extensions confuse ffmpeg's
/// format guessing, so those fall back to mp4.
fn output_extension(input: &Path) -> String {
    match input
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
    {
        Some(ext) if ext == "m4v" => "mp4".into(),
        Some(ext) if !ext.is_empty() => ext,
        _ => "mp4".into(),
    }
}

fn clip_count(count: usize) -> String {
    if count == 1 {
        "1 clip".into()
    } else {
        format!("{count} clips")
    }
}

/// Counts the clips in `dir` written since `started`.
fn count_new_clips(dir: &Path, prefix: &str, suffix: &str, started: SystemTime) -> usize {
    let cutoff = started - Duration::from_secs(2);
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.starts_with(prefix) && name.ends_with(suffix)
                })
                .filter(|e| {
                    e.metadata()
                        .and_then(|m| m.modified())
                        .map(|t| t >= cutoff)
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// Finds ffmpeg or ffprobe. One sitting next to the app wins (the Windows
/// download ships both). Then the usual Homebrew spots, because apps opened
/// from Finder do not get the shell PATH. Then whatever is on PATH.
fn tool_path(tool: &str) -> PathBuf {
    let name = if cfg!(windows) {
        format!("{tool}.exe")
    } else {
        tool.to_string()
    };
    if let Some(bundled) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
    {
        if bundled.is_file() {
            return bundled;
        }
    }
    for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let path = Path::new(dir).join(&name);
        if path.is_file() {
            return path;
        }
    }
    name.into()
}

fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash
    }
    cmd
}

fn open_folder(dir: &Path) {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";
    let _ = Command::new(opener).arg(dir).spawn();
}
