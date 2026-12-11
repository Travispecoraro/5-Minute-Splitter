//! x#of5minuteclips: drop a video in, get clips of at most 5 minutes out.
//!
//! The video is cut with ffmpeg using stream copy, so nothing is re-encoded.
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
                Ok((dir, count)) => println!("{} -> {}", clip_count(count), dir.display()),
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
            Ok((dir, count)) => {
                open_folder(&dir);
                format!("{name}: {}", clip_count(count))
            }
            Err(e) => format!("{name}: {e}"),
        });
    }

    let mut state = state.lock().unwrap();
    state.text = results.join("\n");
    state.busy = false;
    ctx.request_repaint();
}

/// Cuts `input` into clips and returns the output folder and the number of clips.
fn split(input: &Path) -> Result<(PathBuf, usize), String> {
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
    let dir = input.with_file_name(format!("{stem}_clips"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create folder ({e})"))?;

    // ffmpeg reads % in the output name as a pattern, so a literal % must be doubled.
    // ffmpeg runs inside the output folder so the folder's own name needs no escaping.
    let pattern = format!("{}_%03d.{ext}", stem.replace('%', "%%"));
    let started = SystemTime::now();

    let output = command(&ffmpeg_path())
        .current_dir(&dir)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(input)
        // 0:V = real video streams only (skips cover art), 0:a? = audio if there is any.
        .args(["-map", "0:V", "-map", "0:a?", "-c", "copy"])
        .args(["-f", "segment", "-segment_time", &CLIP_SECONDS.to_string()])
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
    Ok((
        dir.clone(),
        count_new_clips(&dir, &prefix, &suffix, started),
    ))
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

/// Finds ffmpeg. An ffmpeg sitting next to the app wins (the Windows download
/// ships one). Then the usual Homebrew spots, because apps opened from Finder
/// do not get the shell PATH. Then whatever is on PATH.
fn ffmpeg_path() -> PathBuf {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    if let Some(bundled) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
    {
        if bundled.is_file() {
            return bundled;
        }
    }
    for path in ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"] {
        if Path::new(path).is_file() {
            return path.into();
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
