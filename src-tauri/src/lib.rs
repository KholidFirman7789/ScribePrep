use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

const PART_SECONDS: f64 = 29.0 * 60.0 + 50.0;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

mod srt;

#[derive(Default)]
struct AppState {
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoInfo {
    path: String,
    file_name: String,
    duration_seconds: f64,
    part_count: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PartPreview {
    index: usize,
    start_seconds: f64,
    duration_seconds: f64,
    file_name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StartResponse {
    job_id: String,
    output_dir: String,
    parts: Vec<PartPreview>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    job_id: String,
    part_index: usize,
    total_parts: usize,
    processed_seconds: f64,
    duration_seconds: f64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FinishedEvent {
    job_id: String,
    success: bool,
    cancelled: bool,
    output_dir: String,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SrtOffsetRow {
    part_number: u32,
    srt_file_name: Option<String>,
    mp3_file_name: Option<String>,
    duration_ms: Option<u64>,
    offset_ms: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SrtMergePreview {
    rows: Vec<SrtOffsetRow>,
    missing_part_numbers: Vec<u32>,
    warnings: Vec<String>,
    ready: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SrtMergeResult {
    output_path: String,
    part_count: usize,
    subtitle_count: usize,
    watermark_count: usize,
}

fn bundled_tool(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let path = app
        .path()
        .resource_dir()
        .map_err(|error| error.to_string())?
        .join("resources")
        .join(name);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!(
            "File alat {name} tidak ditemukan di dalam aplikasi."
        ))
    }
}

fn inspect_video_inner(app: &AppHandle, path: &str) -> Result<VideoInfo, String> {
    let video_path = Path::new(path);
    if !video_path.is_file() {
        return Err("File video tidak ditemukan.".into());
    }
    let allowed = ["mp4", "mkv", "mov", "avi", "webm"];
    let extension = video_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !allowed.contains(&extension.as_str()) {
        return Err("Pilih video MP4, MKV, MOV, AVI, atau WEBM.".into());
    }

    let ffprobe = bundled_tool(app, "ffprobe.exe")?;
    let output = Command::new(ffprobe)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(video_path)
        .output()
        .map_err(|error| format!("Gagal menjalankan FFprobe: {error}"))?;
    if !output.status.success() {
        return Err("Durasi video tidak bisa dibaca. Pastikan file tidak rusak.".into());
    }
    let duration_seconds = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .map_err(|_| "Durasi video tidak valid.".to_string())?;
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Err("Video tidak memiliki durasi yang valid.".into());
    }

    let file_name = video_path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("video")
        .to_string();
    let part_count = (duration_seconds / PART_SECONDS).ceil().max(1.0) as usize;
    Ok(VideoInfo {
        path: path.to_string(),
        file_name,
        duration_seconds,
        part_count,
    })
}

fn index_part_files(
    paths: &[String],
    expected_extension: &str,
) -> Result<BTreeMap<u32, String>, String> {
    let mut indexed = BTreeMap::new();
    for path in paths {
        let file = Path::new(path);
        if !file.is_file() {
            return Err(format!("File tidak ditemukan: {path}"));
        }
        let extension = file
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if !extension.eq_ignore_ascii_case(expected_extension) {
            return Err(format!(
                "File harus berformat .{expected_extension}: {path}"
            ));
        }
        let part_number = srt::part_number_from_path(path)?;
        if indexed.insert(part_number, path.clone()).is_some() {
            return Err(format!(
                "Ada lebih dari satu file {expected_extension} untuk part {part_number}."
            ));
        }
    }
    Ok(indexed)
}

fn probe_audio_duration_ms(app: &AppHandle, path: &str) -> Result<u64, String> {
    let ffprobe = bundled_tool(app, "ffprobe.exe")?;
    let output = Command::new(ffprobe)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .output()
        .map_err(|error| format!("Gagal menjalankan FFprobe untuk {path}: {error}"))?;
    if !output.status.success() {
        return Err(format!("Durasi MP3 tidak bisa dibaca: {path}"));
    }
    let seconds = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("Durasi MP3 tidak valid: {path}"))?;
    if !seconds.is_finite() || seconds < 0.0 || seconds * 1000.0 > u64::MAX as f64 {
        return Err(format!("Durasi MP3 di luar rentang: {path}"));
    }
    Ok((seconds * 1000.0).round() as u64)
}

fn build_srt_preview(
    app: &AppHandle,
    srt_paths: &[String],
    mp3_paths: &[String],
) -> Result<SrtMergePreview, String> {
    if srt_paths.is_empty() {
        return Err("Pilih setidaknya satu file SRT.".into());
    }
    if mp3_paths.is_empty() {
        return Err("Pilih file MP3 part untuk menghitung offset.".into());
    }
    let srt_files = index_part_files(srt_paths, "srt")?;
    let mp3_files = index_part_files(mp3_paths, "mp3")?;
    let max_part = srt_files
        .keys()
        .chain(mp3_files.keys())
        .copied()
        .max()
        .ok_or_else(|| "Tidak ada file part yang dipilih.".to_string())?;
    if max_part > 10_000 {
        return Err("Nomor part terlalu besar untuk dipreview.".into());
    }

    let mut durations = BTreeMap::new();
    for (number, path) in &mp3_files {
        durations.insert(*number, probe_audio_duration_ms(app, path)?);
    }

    let mut rows = Vec::with_capacity(max_part as usize);
    let mut missing_part_numbers = Vec::new();
    let mut warnings = Vec::new();
    for part_number in 1..=max_part {
        let srt_path = srt_files.get(&part_number);
        let mp3_path = mp3_files.get(&part_number);
        if srt_path.is_none() && mp3_path.is_none() {
            missing_part_numbers.push(part_number);
            warnings.push(format!(
                "Part {part_number} tidak ditemukan (SRT dan MP3 sama-sama hilang)."
            ));
        } else if srt_path.is_none() {
            warnings.push(format!("SRT part {part_number} belum dipilih."));
        } else if mp3_path.is_none() {
            warnings.push(format!("MP3 part {part_number} belum dipilih."));
        }

        let mut offset_ms = Some(0u64);
        for previous_part in 1..part_number {
            offset_ms = offset_ms.and_then(|current| {
                durations
                    .get(&previous_part)
                    .and_then(|duration| current.checked_add(*duration))
            });
        }
        if srt_path.is_some() && offset_ms.is_none() {
            warnings.push(format!(
                "Offset SRT part {part_number} belum bisa dihitung karena durasi MP3 part sebelumnya tidak tersedia."
            ));
        }
        rows.push(SrtOffsetRow {
            part_number,
            srt_file_name: srt_path.map(|path| {
                Path::new(path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
            mp3_file_name: mp3_path.map(|path| {
                Path::new(path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
            duration_ms: durations.get(&part_number).copied(),
            offset_ms,
        });
    }
    let ready = !srt_files.is_empty()
        && srt_files
            .keys()
            .all(|number| rows[*number as usize - 1].offset_ms.is_some());
    Ok(SrtMergePreview {
        rows,
        missing_part_numbers,
        warnings,
        ready,
    })
}

#[tauri::command]
fn preview_srt_merge(
    app: AppHandle,
    srt_paths: Vec<String>,
    mp3_paths: Vec<String>,
) -> Result<SrtMergePreview, String> {
    build_srt_preview(&app, &srt_paths, &mp3_paths)
}

fn unique_srt_output_path(first_srt_path: &str) -> Result<PathBuf, String> {
    let parent = Path::new(first_srt_path)
        .parent()
        .ok_or_else(|| "Folder output SRT tidak bisa ditentukan.".to_string())?;
    for suffix in 1..=9999 {
        let name = if suffix == 1 {
            "transkrip_gabungan.srt".to_string()
        } else {
            format!("transkrip_gabungan_{suffix}.srt")
        };
        let path = parent.join(name);
        if !path.exists() {
            return Ok(path);
        }
    }
    Err("Tidak bisa menentukan nama file SRT output.".into())
}

#[tauri::command]
fn merge_srt_parts(
    app: AppHandle,
    srt_paths: Vec<String>,
    mp3_paths: Vec<String>,
    remove_watermark: bool,
) -> Result<SrtMergeResult, String> {
    let preview = build_srt_preview(&app, &srt_paths, &mp3_paths)?;
    if !preview.ready {
        return Err("Offset belum lengkap. Pilih MP3 untuk setiap part sebelumnya.".into());
    }
    let mut parts = Vec::with_capacity(srt_paths.len());
    for row in preview
        .rows
        .iter()
        .filter(|row| row.srt_file_name.is_some())
    {
        let path = srt_paths
            .iter()
            .find(|path| {
                srt::part_number_from_path(path)
                    .map(|number| number == row.part_number)
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("File SRT part {} tidak ditemukan.", row.part_number))?;
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("File SRT tidak bisa dibaca ({path}): {error}"))?;
        parts.push((row.part_number, row.offset_ms.unwrap_or_default(), contents));
    }
    let merged = srt::merge_parts(&parts, remove_watermark)?;
    let subtitle_count = merged
        .content
        .split("\r\n\r\n")
        .filter(|block| !block.is_empty())
        .count();
    let output_path = unique_srt_output_path(&srt_paths[0])?;
    fs::write(&output_path, merged.content)
        .map_err(|error| format!("File SRT gabungan tidak bisa disimpan: {error}"))?;
    Ok(SrtMergeResult {
        output_path: output_path.to_string_lossy().into_owned(),
        part_count: parts.len(),
        subtitle_count,
        watermark_count: merged.watermark_count,
    })
}

#[tauri::command]
fn inspect_video(app: AppHandle, path: String) -> Result<VideoInfo, String> {
    inspect_video_inner(&app, &path)
}

fn output_directory(video_path: &Path, base_name: &str) -> Result<PathBuf, String> {
    let parent = video_path
        .parent()
        .ok_or_else(|| "Folder video tidak bisa ditentukan.".to_string())?;
    for suffix in 1..=9999 {
        let folder_name = if suffix == 1 {
            format!("{base_name}_audio_parts")
        } else {
            format!("{base_name}_audio_parts_{suffix}")
        };
        let candidate = parent.join(folder_name);
        if !candidate.exists() {
            fs::create_dir(&candidate)
                .map_err(|error| format!("Folder output tidak bisa dibuat: {error}"))?;
            return Ok(candidate);
        }
    }
    Err("Tidak bisa membuat folder output baru.".into())
}

fn run_part(
    app: AppHandle,
    ffmpeg: PathBuf,
    input: PathBuf,
    output: PathBuf,
    job_id: String,
    part_index: usize,
    total_parts: usize,
    start_seconds: f64,
    duration_seconds: f64,
    cancelled: Arc<AtomicBool>,
) -> Result<(), String> {
    let mut child = Command::new(ffmpeg)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-ss"])
        .arg(format!("{start_seconds:.3}"))
        .arg("-i")
        .arg(input)
        .arg("-t")
        .arg(format!("{duration_seconds:.3}"))
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-b:a",
            "64k",
            "-c:a",
            "libmp3lame",
            "-progress",
            "pipe:1",
            "-nostats",
        ])
        .arg(output.as_os_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("FFmpeg tidak bisa dimulai: {error}"))?;

    let stdout = child.stdout.take().expect("stdout piped");
    let (line_tx, line_rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });
    let stderr = child.stderr.take().expect("stderr piped");
    let stderr_tail = Arc::new(Mutex::new(String::new()));
    let stderr_copy = Arc::clone(&stderr_tail);
    let stderr_reader = thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Ok(mut tail) = stderr_copy.lock() {
                *tail = line.chars().take(500).collect();
            }
        }
    });

    let mut processed_seconds = 0.0;
    let status = loop {
        if cancelled.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&output);
            return Err("Dibatalkan".into());
        }
        while let Ok(line) = line_rx.try_recv() {
            if let Some(value) = line.strip_prefix("out_time_ms=") {
                if let Ok(microseconds) = value.parse::<f64>() {
                    processed_seconds = (microseconds / 1_000_000.0).clamp(0.0, duration_seconds);
                    let _ = app.emit(
                        "conversion-progress",
                        ProgressEvent {
                            job_id: job_id.clone(),
                            part_index,
                            total_parts,
                            processed_seconds,
                            duration_seconds,
                        },
                    );
                }
            } else if line == "progress=end" {
                processed_seconds = duration_seconds;
            }
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("Gagal membaca proses FFmpeg: {error}"))?
        {
            break status;
        }
        thread::sleep(Duration::from_millis(120));
    };
    let _ = stderr_reader.join();
    if status.success() {
        let _ = app.emit(
            "conversion-progress",
            ProgressEvent {
                job_id,
                part_index,
                total_parts,
                processed_seconds: duration_seconds.max(processed_seconds),
                duration_seconds,
            },
        );
        Ok(())
    } else {
        let detail = stderr_tail
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default();
        let _ = fs::remove_file(&output);
        if detail.is_empty() {
            Err(format!("FFmpeg gagal pada part {part_index}."))
        } else {
            Err(format!("Part {part_index}: {detail}"))
        }
    }
}

#[tauri::command]
fn start_conversion(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<StartResponse, String> {
    let video = inspect_video_inner(&app, &path)?;
    let input = PathBuf::from(&path);
    let base_name = input
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("audio")
        .to_string();
    let output_dir = output_directory(&input, &base_name)?;
    let ffmpeg = match bundled_tool(&app, "ffmpeg.exe") {
        Ok(path) => path,
        Err(error) => {
            let _ = fs::remove_dir(&output_dir);
            return Err(error);
        }
    };
    let part_count = video.part_count;
    let parts = (0..part_count)
        .map(|offset| {
            let start_seconds = offset as f64 * PART_SECONDS;
            let duration_seconds = (video.duration_seconds - start_seconds).min(PART_SECONDS);
            PartPreview {
                index: offset + 1,
                start_seconds,
                duration_seconds,
                file_name: format!("{base_name}_part{}.mp3", offset + 1),
            }
        })
        .collect::<Vec<_>>();
    let job_id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string();
    let cancellation = Arc::new(AtomicBool::new(false));
    let jobs = Arc::clone(&state.jobs);
    if let Ok(mut map) = jobs.lock() {
        map.insert(job_id.clone(), Arc::clone(&cancellation));
    }

    let app_thread = app.clone();
    let id_thread = job_id.clone();
    let output_thread = output_dir.clone();
    let parts_thread = parts.clone();
    thread::spawn(move || {
        let mut workers = Vec::new();
        for part in parts_thread.iter().cloned() {
            let app_part = app_thread.clone();
            let ffmpeg_part = ffmpeg.clone();
            let input_part = input.clone();
            let output_part = output_thread.join(&part.file_name);
            let job_part = id_thread.clone();
            let cancel_part = Arc::clone(&cancellation);
            workers.push(thread::spawn(move || {
                run_part(
                    app_part,
                    ffmpeg_part,
                    input_part,
                    output_part,
                    job_part,
                    part.index,
                    part_count,
                    part.start_seconds,
                    part.duration_seconds,
                    cancel_part,
                )
            }));
        }
        let mut first_error = None;
        for worker in workers {
            match worker.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) if error != "Dibatalkan" && first_error.is_none() => {
                    first_error = Some(error)
                }
                Err(_) if first_error.is_none() => {
                    first_error = Some("Worker FFmpeg berhenti mendadak.".into())
                }
                _ => {}
            }
        }
        let was_cancelled = cancellation.load(Ordering::Relaxed);
        if was_cancelled {
            let _ = fs::remove_dir_all(&output_thread);
        }
        let _ = app_thread.emit(
            "conversion-finished",
            FinishedEvent {
                job_id: id_thread.clone(),
                success: first_error.is_none() && !was_cancelled,
                cancelled: was_cancelled,
                output_dir: output_thread.to_string_lossy().into_owned(),
                error: first_error,
            },
        );
        if let Ok(mut map) = jobs.lock() {
            map.remove(&id_thread);
        }
    });

    Ok(StartResponse {
        job_id,
        output_dir: output_dir.to_string_lossy().into_owned(),
        parts,
    })
}

#[tauri::command]
fn cancel_conversion(state: State<'_, AppState>, job_id: String) -> Result<(), String> {
    let jobs = state
        .jobs
        .lock()
        .map_err(|_| "Status proses tidak tersedia.")?;
    if let Some(flag) = jobs.get(&job_id) {
        flag.store(true, Ordering::Relaxed);
        Ok(())
    } else {
        Err("Proses tidak ditemukan atau sudah selesai.".into())
    }
}

#[tauri::command]
fn open_output_folder(path: String) -> Result<(), String> {
    if !Path::new(&path).is_dir() {
        return Err("Folder output tidak ditemukan.".into());
    }
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Folder tidak bisa dibuka: {error}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            inspect_video,
            start_conversion,
            cancel_conversion,
            open_output_folder,
            preview_srt_merge,
            merge_srt_parts
        ])
        .run(tauri::generate_context!())
        .expect("error while running PotongAudio");
}
