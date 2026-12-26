#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use clipboard_rs::{Clipboard, ClipboardContext};
use i_slint_backend_winit::WinitWindowAccessor;
use interprocess::{
    local_socket::traits::{ListenerExt as _, Stream as _},
    TryClone,
};
mod ipc;
// #[cfg(not(target_os = "linux"))]
// use directories::ProjectDirs;
use directories::UserDirs;
// use directories::{BaseDirs, UserDirs};
use serde::Deserialize;
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

slint::include_modules!();

type SharedItems = Rc<RefCell<Vec<MediaItem>>>;
type SharedMediaModel = Rc<VecModel<MediaItem>>;
type SharedActivePath = Rc<RefCell<Option<String>>>;
type SharedFlag = Arc<AtomicBool>;
type SharedIgnoreUntil = Arc<Mutex<Option<Instant>>>;
type SharedPaths = Rc<RefCell<Vec<PathBuf>>>;
type RawEntry = (String, String);

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "avi", "webm", "mov", "flv", "wmv", "m4v", "ts", "mts", "m2ts", "vob", "ogv",
];
const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "opus", "m4a", "wav", "aac", "wma", "alac", "aiff", "ape", "mka",
];

#[derive(Deserialize)]
struct MpvPlaylistEntry {
    filename: Option<String>,
    title: Option<String>,
    current: Option<bool>,
}

fn config_dir_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".config"))
            })?;
        Some(base.join("mpv-playlist-manager"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        directories::BaseDirs::new().map(|dirs| dirs.config_dir().join("mpv-playlist-manager"))
    }
}

fn config_file_path(name: &str) -> Option<PathBuf> {
    Some(config_dir_path()?.join(name))
}

fn saved_playlist_path() -> PathBuf {
    if let Some(path) = config_file_path("last_playlist.m3u") {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        return path;
    }
    env::temp_dir().join("mpv-playlist-manager-last-playlist.m3u")
}

fn mpv_append_playlist_path() -> PathBuf {
    env::temp_dir().join("mpv-playlist-manager-append.m3u")
}

fn default_video_dir() -> PathBuf {
    UserDirs::new()
        .and_then(|dirs| dirs.video_dir().map(Path::to_path_buf))
        .or_else(|| {
            env::var_os("USERPROFILE")
                .or_else(|| env::var_os("HOME"))
                .map(PathBuf::from)
                .map(|home| home.join("Videos"))
        })
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| env::temp_dir()))
}

fn normalize_mpv_path(path: &str) -> String {
    let path = url::Url::parse(path)
        .ok()
        .filter(|url| url.scheme() == "file")
        .and_then(|url| url.to_file_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.strip_prefix("file://").unwrap_or(path).to_owned());

    #[cfg(windows)]
    {
        let cleaned = path.strip_prefix(r"\\?\").unwrap_or(&path);
        cleaned.replace('\\', "/").to_lowercase()
    }
    #[cfg(not(windows))]
    {
        path
    }
}

fn clipboard_entry_to_path(entry: String) -> PathBuf {
    if let Ok(url) = url::Url::parse(&entry) {
        if url.scheme() == "file" {
            if let Ok(path) = url.to_file_path() {
                return path;
            }
        }
    }
    PathBuf::from(entry)
}

fn font_size_path() -> std::path::PathBuf {
    saved_playlist_path().with_file_name("font_size.txt")
}

fn load_saved_font_size() -> Option<f32> {
    std::fs::read_to_string(font_size_path())
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .map(|v| v.clamp(11.0, 28.0))
}

fn settings_path() -> std::path::PathBuf {
    saved_playlist_path().with_file_name("settings.txt")
}

fn load_seek_settings() -> (i32, i32, i32) {
    if let Ok(content) = std::fs::read_to_string(settings_path()) {
        let nums: Vec<i32> = content
            .split_whitespace()
            .filter_map(|s| s.parse::<i32>().ok())
            .collect();
        if nums.len() >= 3 {
            let l = nums[0].clamp(1, 30);
            //  let r = ((nums[1].clamp(10, 60) + 5) / 10) * 10; // rounds nums[1] to the nearest multiple of 10
            //  let r = ((nums[1].clamp(10, 60) + 2) / 5) * 5; // rounds nums[1] to the nearest multiple of 5
            let r = nums[1].clamp(10, 60); // dont round nums[1]
            let a = nums[2].clamp(5, 60);
            return (l, r, a);
        }
    }
    (5, 30, 10)
}

fn sync_mpv_playlist_in_place(
    desired_paths: Vec<String>,
    entries_to_save: Vec<RawEntry>,
    new_idx: Option<usize>,
    ui_weak: slint::Weak<AppWindow>,
    ignore_lock: Arc<std::sync::Mutex<Option<std::time::Instant>>>,
) {
    *ignore_lock.lock().unwrap() =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));

    std::thread::spawn(move || {
        if let Ok(mut stream) = ipc::connect_mpv() {
            let send_and_wait = |stream: &mut ipc::IpcStream,
                                 reader: &mut BufReader<ipc::IpcStream>,
                                 cmd_json: &str,
                                 req_id: i64|
             -> Option<serde_json::Value> {
                let _ = stream.write_all(cmd_json.as_bytes());
                let _ = stream.write_all(b"\n");
                let _ = stream.flush();
                let mut line = String::new();
                for _ in 0..30 {
                    line.clear();
                    let Some(response) =
                        read_line_with_timeout(reader, Duration::from_millis(500)).ok()?
                    else {
                        break;
                    };
                    line = response;
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
                        if val.get("request_id").and_then(|id| id.as_i64()) == Some(req_id) {
                            return Some(val);
                        }
                    }
                }
                None
            };

            if let Ok(read_stream) = stream.try_clone() {
                if read_stream.set_nonblocking(true).is_err() {
                    return;
                }
                let mut reader = BufReader::new(read_stream);

                if let Some(resp) = send_and_wait(
                    &mut stream,
                    &mut reader,
                    r#"{"command": ["get_property", "playlist"], "request_id": 901}"#,
                    901,
                ) {
                    if let Some(arr) = resp.get("data").and_then(|d| d.as_array()) {
                        let desired_norm: Vec<String> = desired_paths
                            .iter()
                            .map(|p| normalize_mpv_path(p))
                            .collect();

                        let mut mpv_list: Vec<String> = arr
                            .iter()
                            .filter_map(|item| {
                                item.get("filename")
                                    .and_then(|f| f.as_str())
                                    .map(normalize_mpv_path)
                            })
                            .collect();

                        let mut req_id = 902;

                        // 1. Remove any items in mpv no longer in desired_norm (reverse order)
                        for i in (0..mpv_list.len()).rev() {
                            if !desired_norm.contains(&mpv_list[i]) {
                                let cmd = format!(
                                    r#"{{"command": ["playlist-remove", {}], "request_id": {}}}"#,
                                    i, req_id
                                );
                                let _ = send_and_wait(&mut stream, &mut reader, &cmd, req_id);
                                req_id += 1;
                                mpv_list.remove(i);
                            }
                        }

                        // 2. Move remaining items in mpv to match desired_norm 1:1
                        for (target_idx, target_path) in desired_norm.iter().enumerate() {
                            if let Some(cur_idx) = mpv_list
                                .iter()
                                .skip(target_idx)
                                .position(|p| p == target_path)
                                .map(|off| target_idx + off)
                            {
                                if cur_idx != target_idx {
                                    let cmd = format!(
                                        r#"{{"command": ["playlist-move", {}, {}], "request_id": {}}}"#,
                                        cur_idx, target_idx, req_id
                                    );
                                    let _ = send_and_wait(&mut stream, &mut reader, &cmd, req_id);
                                    req_id += 1;
                                    let item = mpv_list.remove(cur_idx);
                                    mpv_list.insert(target_idx, item);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Settle, write final M3U, and lock in the true ▶ highlight index
        std::thread::sleep(std::time::Duration::from_millis(80));
        let _ = write_m3u_to_path(&saved_playlist_path(), &entries_to_save);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_current_index(new_idx.map(|i| i as i32).unwrap_or(-1));
            }
        });
    });
}

fn load_last_dir() -> Option<PathBuf> {
    let path = config_file_path("last_dir")?;
    let saved = fs::read_to_string(path).ok()?;
    let dir = PathBuf::from(saved.trim());
    dir.is_dir().then_some(dir)
}

fn save_last_dir(dir: &Path) {
    if let Some(path) = config_file_path("last_dir") {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, dir.to_string_lossy().as_bytes());
    }
}

fn load_window_state() -> Option<(u32, u32, i32, i32)> {
    let path = config_file_path("window_state")?;
    let content = fs::read_to_string(path).ok()?;
    let parts: Vec<_> = content.trim().split(',').collect();
    if parts.len() == 4 {
        let w = parts[0].parse().ok()?;
        let h = parts[1].parse().ok()?;
        let x = parts[2].parse().ok()?;
        let y = parts[3].parse().ok()?;
        if w >= 200 && h >= 200 {
            return Some((w, h, x, y));
        }
    }
    None
}

fn load_show_tooltips() -> bool {
    config_file_path("tooltips")
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| s.trim() != "0")
        .unwrap_or(true)
}

fn save_show_tooltips(enabled: bool) {
    if let Some(path) = config_file_path("tooltips") {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, if enabled { b"1" } else { b"0" });
    }
}

fn save_window_state(w: u32, h: u32, x: i32, y: i32) {
    if let Some(path) = config_file_path("window_state") {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let data = format!("{},{},{},{}", w, h, x, y);
        let _ = fs::write(path, data.as_bytes());
    }
}

static WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);

fn show_and_focus_window(ui: &AppWindow) {
    let was_hidden = !WINDOW_VISIBLE.swap(true, Ordering::SeqCst);
    if was_hidden {
        if let Some((w, h, x, y)) = load_window_state() {
            ui.window().set_size(slint::PhysicalSize::new(w, h));
            ui.window().set_position(slint::PhysicalPosition::new(x, y));
        }
        let _ = ui.window().show();
    }
    let ui_weak = ui.as_weak();
    let _ = slint::spawn_local(async move {
        if let Some(ui) = ui_weak.upgrade() {
            if let Ok(winit_win) = ui.window().winit_window().await {
                if was_hidden {
                    winit_win.set_visible(true);
                }
                winit_win.focus_window();
            }
        }
    });
}

fn hide_window_cleanly(ui: &AppWindow) {
    WINDOW_VISIBLE.store(false, Ordering::SeqCst);
    let size = ui.window().size();
    let pos = ui.window().position();
    save_window_state(size.width, size.height, pos.x, pos.y);
    let ui_weak = ui.as_weak();
    let _ = slint::spawn_local(async move {
        if let Some(ui) = ui_weak.upgrade() {
            if let Ok(winit_win) = ui.window().winit_window().await {
                winit_win.set_visible(false);
            }
        }
    });
}

fn format_seconds(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "00:00".to_string();
    }
    let total = secs.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

fn is_playlist_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_lowercase().as_str(), "m3u" | "m3u8"))
}

fn read_line_with_timeout<R: BufRead>(
    reader: &mut R,
    timeout: Duration,
) -> std::io::Result<Option<String>> {
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    loop {
        match reader.fill_buf() {
            Ok([]) => {
                if bytes.is_empty() {
                    return Ok(None);
                }
                break;
            }
            Ok(buffer) => {
                let count = buffer
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(buffer.len(), |position| position + 1);
                bytes.extend_from_slice(&buffer[..count]);
                reader.consume(count);
                if bytes.last() == Some(&b'\n') {
                    break;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "IPC response timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn read_clipboard_entries() -> Vec<String> {
    let Ok(clipboard) = ClipboardContext::new() else {
        return Vec::new();
    };

    let mut entries = clipboard.get_files().unwrap_or_default();
    if let Ok(text) = clipboard.get_text() {
        entries.extend(
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned),
        );
    }
    entries
}

fn file_display_title(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    loop {
        match (a_chars.peek(), b_chars.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut a_num = String::new();
                while let Some(&c) = a_chars.peek() {
                    if c.is_ascii_digit() {
                        a_num.push(c);
                        a_chars.next();
                    } else {
                        break;
                    }
                }
                let mut b_num = String::new();
                while let Some(&c) = b_chars.peek() {
                    if c.is_ascii_digit() {
                        b_num.push(c);
                        b_chars.next();
                    } else {
                        break;
                    }
                }
                let a_trimmed = a_num.trim_start_matches('0');
                let b_trimmed = b_num.trim_start_matches('0');
                let ord = a_trimmed
                    .len()
                    .cmp(&b_trimmed.len())
                    .then_with(|| a_trimmed.cmp(b_trimmed))
                    .then_with(|| a_num.len().cmp(&b_num.len()));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(&ac), Some(&bc)) => {
                let al = ac.to_lowercase().to_string();
                let bl = bc.to_lowercase().to_string();
                let ord = al.cmp(&bl);
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                a_chars.next();
                b_chars.next();
            }
        }
    }
}

fn scan_videos_raw(root_dir: &Path) -> Vec<RawEntry> {
    let mut items = Vec::new();
    collect_videos_raw(root_dir, &mut items);
    items.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    items
}

fn collect_videos_raw(current_dir: &Path, items: &mut Vec<RawEntry>) {
    let Ok(entries) = fs::read_dir(current_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }

        if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            collect_videos_raw(&path, items);
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let lower = ext.to_lowercase();
                if VIDEO_EXTENSIONS.contains(&lower.as_str())
                    || AUDIO_EXTENSIONS.contains(&lower.as_str())
                {
                    items.push((
                        file_display_title(&path),
                        path.to_string_lossy().into_owned(),
                    ));
                }
            }
        }
    }
}

fn parse_m3u_raw(m3u_path: &Path) -> Vec<RawEntry> {
    let mut items = Vec::new();
    let Ok(content) = fs::read_to_string(m3u_path) else {
        return items;
    };

    let base_dir = m3u_path.parent().unwrap_or_else(|| Path::new("."));
    let mut pending_title: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }

        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let trailing_title = info
                .rsplit_once(',')
                .map(|(_, t)| t.trim())
                .filter(|t| !t.is_empty());

            if let Some(title) = trailing_title {
                pending_title = Some(title.to_string());
            } else if let Some((_, after_tvg)) = info.split_once("tvg-name=\"") {
                if let Some((tvg_title, _)) = after_tvg.split_once('"') {
                    if !tvg_title.trim().is_empty() {
                        pending_title = Some(tvg_title.trim().to_string());
                    }
                }
            }
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        let resolved_path = if line.contains("://") {
            line.to_string()
        } else {
            let p = Path::new(line);
            if p.is_absolute() {
                p.to_string_lossy().into_owned()
            } else {
                base_dir.join(p).to_string_lossy().into_owned()
            }
        };

        let title = pending_title.take().unwrap_or_else(|| {
            Path::new(&resolved_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| resolved_path.clone())
        });

        items.push((title, resolved_path));
    }

    items
}

fn collect_entries_from_paths(
    paths: &[PathBuf],
    sort_non_playlist: bool,
) -> (Vec<RawEntry>, String, bool) {
    if paths.is_empty() {
        return (Vec::new(), String::new(), false);
    }

    let is_single_dir = paths.len() == 1 && paths[0].is_dir();
    let is_url = paths
        .first()
        .is_some_and(|p| p.to_string_lossy().contains("://"));
    let folder_label = if is_url {
        String::new()
    } else if is_single_dir {
        save_last_dir(&paths[0]);
        paths[0].to_string_lossy().into_owned()
    } else {
        paths[0]
            .parent()
            .map(|p| {
                save_last_dir(p);
                p.to_string_lossy().into_owned()
            })
            .unwrap_or_default()
    };

    let mut raw_items = Vec::new();
    let mut contains_playlist = false;

    for path in paths {
        let path_str = path.to_string_lossy();
        if path_str.starts_with("http://") || path_str.starts_with("https://") {
            raw_items.push((path_str.to_string(), path_str.to_string()));
        } else if path.is_dir() {
            raw_items.extend(scan_videos_raw(path));
        } else if path.is_file() {
            if is_playlist_ext(path) {
                contains_playlist = true;
                raw_items.extend(parse_m3u_raw(path));
            } else {
                raw_items.push((
                    file_display_title(path),
                    path.to_string_lossy().into_owned(),
                ));
            }
        }
    }

    if sort_non_playlist && !contains_playlist && !is_single_dir {
        raw_items.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    }

    (raw_items, folder_label, is_single_dir)
}

fn parse_mpv_playlist_json(line: &str) -> Option<(Vec<RawEntry>, i32)> {
    let val: Value = serde_json::from_str(line).ok()?;
    let arr = val.get("data")?.as_array()?;

    let mut items = Vec::new();
    let mut current_idx: i32 = 0;

    for (idx, entry_val) in arr.iter().enumerate() {
        let entry: MpvPlaylistEntry = serde_json::from_value(entry_val.clone()).ok()?;
        let Some(raw_path) = entry.filename else {
            continue;
        };

        if raw_path == saved_playlist_path() {
            return None;
        }

        if entry.current.unwrap_or(false) {
            current_idx = idx as i32;
        }

        let title = entry
            .title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| {
                Path::new(&raw_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| raw_path.clone())
            });
        items.push((title, raw_path));
    }
    (!items.is_empty()).then_some((items, current_idx))
}

fn parse_mpv_playlist_response(
    line: &str,
    expected_request_id: i64,
) -> Option<(Vec<RawEntry>, i32)> {
    let response: Value = serde_json::from_str(line).ok()?;
    if response.get("request_id").and_then(Value::as_i64) != Some(expected_request_id) {
        return None;
    }
    parse_mpv_playlist_json(line)
}

fn fetch_playlist_from_mpv() -> Option<(Vec<RawEntry>, i32)> {
    let mut stream = ipc::connect_mpv().ok()?;
    writeln!(
        stream,
        r#"{{"command": ["get_property", "playlist"], "request_id": 77}}"#
    )
    .ok()?;
    stream.flush().ok()?;
    stream.set_nonblocking(true).ok()?;
    let mut reader = BufReader::new(stream);
    while let Some(line) = read_line_with_timeout(&mut reader, Duration::from_millis(500))
        .ok()
        .flatten()
    {
        if let Some(parsed) = parse_mpv_playlist_response(&line, 77) {
            return Some(parsed);
        }
    }
    None
}
fn to_media_items(raw: Vec<RawEntry>) -> Vec<MediaItem> {
    raw.into_iter()
        .map(|(title, path)| MediaItem {
            title: SharedString::from(title),
            path: SharedString::from(path),
            selected: false,
        })
        .collect()
}

fn update_max_item_width(ui: &AppWindow, items: &[MediaItem]) {
    let font_px = ui.get_playlist_font_size();
    let max_chars = items
        .iter()
        .map(|it| it.title.chars().count())
        .max()
        .unwrap_or(0) as f32;
    let estimated_px = if max_chars == 0.0 {
        0.0
    } else {
        (max_chars + 3.0) * (font_px * 0.56) + 36.0
    };
    ui.set_max_item_width(estimated_px);
}

fn apply_filter(
    ui: &AppWindow,
    media_model: &SharedMediaModel,
    all_items: &[MediaItem],
    query: &str,
    active_path: Option<&str>,
    scroll_to_active: bool,
) {
    let q = query.trim().to_lowercase();
    let filtered: Vec<MediaItem> = if q.is_empty() {
        all_items.to_vec()
    } else {
        all_items
            .iter()
            .filter(|item| item.title.to_lowercase().contains(&q))
            .cloned()
            .collect()
    };

    let prev_idx = ui.get_current_index();
    let new_idx = active_path
        .and_then(|ap| {
            if prev_idx >= 0
                && filtered
                    .get(prev_idx as usize)
                    .is_some_and(|item| item.path.as_str() == ap)
            {
                Some(prev_idx as usize)
            } else {
                filtered.iter().position(|item| item.path.as_str() == ap)
            }
        })
        .map(|i| i as i32)
        .unwrap_or(-1);

    update_max_item_width(ui, &filtered);

    // Update the persistent VecModel in-place instead of replacing `media_list`
    let old_len = media_model.row_count();
    let new_len = filtered.len();

    if old_len == 0 {
        media_model.set_vec(filtered);
    } else {
        let common = old_len.min(new_len);
        for i in 0..common {
            if media_model.row_data(i).as_ref() != Some(&filtered[i]) {
                media_model.set_row_data(i, filtered[i].clone());
            }
        }
        if new_len > old_len {
            for item in filtered.into_iter().skip(old_len) {
                media_model.push(item);
            }
        } else if old_len > new_len {
            for i in (new_len..old_len).rev() {
                media_model.remove(i);
            }
        }
    }

    ui.set_current_index(new_idx);
    if scroll_to_active && q.is_empty() && new_idx >= 0 {
        ui.invoke_scroll_to_current();
    }
}

/// Syncs only the `selected` flag on existing visible rows without touching list structure.
fn sync_selection_to_model(media_model: &SharedMediaModel, all_items: &[MediaItem], query: &str) {
    let full_indices = visible_to_full_indices(all_items, query);
    for (vis_idx, &full_idx) in full_indices.iter().enumerate() {
        if let Some(mut row) = media_model.row_data(vis_idx) {
            let want_selected = all_items[full_idx].selected;
            if row.selected != want_selected {
                row.selected = want_selected;
                media_model.set_row_data(vis_idx, row);
            }
        }
    }
}

fn visible_to_full_indices(all_items: &[MediaItem], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        (0..all_items.len()).collect()
    } else {
        all_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.title.to_lowercase().contains(&q))
            .map(|(idx, _)| idx)
            .collect()
    }
}

fn send_mpv_command(json_cmd: &str) -> bool {
    if let Ok(mut stream) = ipc::connect_mpv() {
        return writeln!(stream, "{}", json_cmd).is_ok() && stream.flush().is_ok();
    }
    false
}
fn build_m3u_content(entries: &[RawEntry]) -> String {
    let mut content = String::from("#EXTM3U\n");
    for (title, path) in entries {
        let clean_title = title.replace(['\r', '\n'], " ");
        content.push_str(&format!("#EXTINF:-1,{}\n{}\n", clean_title, path));
    }
    content
}
fn write_m3u_to_path(target: &Path, entries: &[RawEntry]) -> std::io::Result<()> {
    fs::write(target, build_m3u_content(entries))
}
fn set_ignore_window(ignore_until: &SharedIgnoreUntil, ms: u64) {
    if let Ok(mut guard) = ignore_until.lock() {
        *guard = Some(Instant::now() + Duration::from_millis(ms));
    }
}

fn spawn_mpv_with_playlist(start_idx: i32) {
    let _ = ipc::remove_mpv_endpoint();
    let mpv_bin = {
        #[cfg(target_os = "macos")]
        {
            ["/opt/homebrew/bin/mpv", "/usr/local/bin/mpv"]
                .into_iter()
                .find(|p| std::path::Path::new(p).is_file())
                .unwrap_or("mpv")
        }
        #[cfg(not(target_os = "macos"))]
        {
            "mpv"
        }
    };
    let mut cmd = Command::new(mpv_bin);
    cmd.arg(format!("--input-ipc-server={}", ipc::mpv_endpoint()))
        .arg("--force-window=yes")
        .arg("--idle=yes")
        .arg(format!("--playlist-start={}", start_idx))
        .arg(saved_playlist_path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let _ = cmd.spawn();
}

fn load_playlist_and_play(
    ui: &AppWindow,
    media_model: &SharedMediaModel,
    start_idx: i32,
    active_path: &SharedActivePath,
    ignore_until: &SharedIgnoreUntil,
    observer_started: &SharedFlag,
    all_items: &SharedItems,
) {
    ui.set_shuffle_enabled(false);
    let visible_list = ui.get_media_list();
    let count = visible_list.row_count() as i32;
    if count == 0 || start_idx < 0 || start_idx >= count {
        return;
    }
    let Some(chosen_item) = visible_list.row_data(start_idx as usize) else {
        return;
    };
    let chosen_path = chosen_item.path.to_string();
    *active_path.borrow_mut() = Some(chosen_path.clone());
    let (entries, full_start_idx) = {
        let q = ui.get_search_query();
        let full_borrow = all_items.borrow();
        let list: Vec<RawEntry> = full_borrow
            .iter()
            .map(|item| (item.title.to_string(), item.path.to_string()))
            .collect();
        let full_indices = visible_to_full_indices(&full_borrow, q.as_str());
        let idx = full_indices.get(start_idx as usize).copied().unwrap_or(0) as i32;
        (list, idx)
    };

    ui.set_current_index(start_idx);
    ui.invoke_scroll_to_current();
    ui.set_is_paused(false);
    ui.set_progress_percent(0.0);
    ui.set_elapsed_time(SharedString::from("00:00"));
    ui.set_total_time(SharedString::from("00:00"));
    ui.set_duration_seconds(0.0);
    set_ignore_window(ignore_until, 2000);
    let need_observer = !observer_started.swap(true, Ordering::SeqCst);
    if need_observer {
        let obs_timer = attach_mpv_observer(
            ui.as_weak(),
            media_model.clone(),
            all_items.clone(),
            active_path.clone(),
            ignore_until.clone(),
        );
        std::mem::forget(obs_timer);
    }
    std::thread::spawn(move || {
        let playlist_file = saved_playlist_path();
        if write_m3u_to_path(&playlist_file, &entries).is_err() {
            return;
        }
        if let Ok(mut stream) = ipc::connect_mpv() {
            let cmd = serde_json::json!({
                "command": ["loadlist", playlist_file.to_string_lossy(), "replace"]
            })
            .to_string();

            if writeln!(stream, "{cmd}").is_ok() && stream.flush().is_ok() {
                std::thread::sleep(Duration::from_millis(30));
                let _ = writeln!(
                    stream,
                    r#"{{"command": ["set_property", "playlist-pos", {}]}}"#,
                    full_start_idx
                );
                let _ = writeln!(stream, r#"{{"command": ["set_property", "pause", false]}}"#);
                let _ = stream.flush();
                return;
            }
        }
        spawn_mpv_with_playlist(full_start_idx);
    });
}

fn append_raw_items(
    ui: &AppWindow,
    media_model: &SharedMediaModel,
    raw_items: Vec<RawEntry>,
    all_items: &SharedItems,
    active_path: &SharedActivePath,
    ignore_until: &SharedIgnoreUntil,
    observer_started: &SharedFlag,
) {
    if raw_items.is_empty() {
        return;
    }
    let new_media = to_media_items(raw_items);
    let was_empty = {
        let mut full = all_items.borrow_mut();
        let empty = full.is_empty();
        full.extend(new_media.iter().cloned());
        empty
    };
    let current_query = ui.get_search_query();
    let current_active = active_path.borrow().clone();
    {
        let full_borrow = all_items.borrow();
        apply_filter(
            ui,
            media_model,
            &full_borrow,
            current_query.as_str(),
            current_active.as_deref(),
            false,
        );
    }
    if was_empty || current_active.is_none() {
        // <-- start playing when nothing is playing
        //if was_empty {    // <-- dont start play when nothing is playing
        load_playlist_and_play(
            ui,
            media_model,
            0,
            active_path,
            ignore_until,
            observer_started,
            all_items,
        );
    } else {
        set_ignore_window(ignore_until, 1500);
        let full_entries: Vec<RawEntry> = all_items
            .borrow()
            .iter()
            .map(|m| (m.title.to_string(), m.path.to_string()))
            .collect();
        let append_entries: Vec<RawEntry> = new_media
            .into_iter()
            .map(|m| (m.title.to_string(), m.path.to_string()))
            .collect();
        std::thread::spawn(move || {
            let _ = write_m3u_to_path(&saved_playlist_path(), &full_entries);
            let append_path = mpv_append_playlist_path();
            if write_m3u_to_path(&append_path, &append_entries).is_ok() {
                let cmd = serde_json::json!({
                    "command": ["loadlist", append_path.to_string_lossy(), "append"]
                })
                .to_string();

                send_mpv_command(&cmd);
            }
        });
    }
}

fn replace_all_items(
    ui: &AppWindow,
    media_model: &SharedMediaModel,
    raw_items: Vec<RawEntry>,
    folder_label: &str,
    all_items: &SharedItems,
    active_path: &SharedActivePath,
    ignore_until: &SharedIgnoreUntil,
    observer_started: &SharedFlag,
    auto_play: bool,
) {
    *all_items.borrow_mut() = to_media_items(raw_items);
    *active_path.borrow_mut() = None;
    ui.set_search_query(SharedString::from(""));
    ui.set_shuffle_enabled(false);
    if !folder_label.is_empty() {
        ui.set_current_folder(SharedString::from(folder_label));
    }
    {
        let full_borrow = all_items.borrow();
        apply_filter(ui, media_model, &full_borrow, "", None, false);
        let full_entries: Vec<RawEntry> = full_borrow
            .iter()
            .map(|m| (m.title.to_string(), m.path.to_string()))
            .collect();
        let _ = write_m3u_to_path(&saved_playlist_path(), &full_entries);
    }
    if auto_play {
        load_playlist_and_play(
            ui,
            media_model,
            0,
            active_path,
            ignore_until,
            observer_started,
            all_items,
        );
    }
}

fn start_control_socket(
    ui_weak: slint::Weak<AppWindow>,
    pending_drop_paths: SharedPaths,
    all_items: SharedItems,
    is_visible: SharedFlag,
    initial_paths: Vec<PathBuf>,
) -> slint::Timer {
    let _ = ipc::remove_control_endpoint();
    let listener = ipc::bind_control_listener();
    let (file_tx, file_rx) = mpsc::channel::<Vec<PathBuf>>();
    let ui_weak_poll = ui_weak.clone();
    let vis_for_open = is_visible.clone();
    let initial_time = (!initial_paths.is_empty()).then(Instant::now);
    let pending_batch: Rc<RefCell<(Vec<PathBuf>, Option<Instant>)>> =
        Rc::new(RefCell::new((initial_paths, initial_time)));
    let batch_for_timer = pending_batch.clone();

    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            while let Ok(new_paths) = file_rx.try_recv() {
                if !new_paths.is_empty() {
                    let mut b = batch_for_timer.borrow_mut();
                    b.0.extend(new_paths);
                    b.1 = Some(Instant::now());
                }
            }

            let ready_paths = {
                let mut b = batch_for_timer.borrow_mut();
                if !b.0.is_empty()
                    && b.1
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(1300))
                {
                    b.1 = None;
                    Some(std::mem::take(&mut b.0))
                } else {
                    None
                }
            };

            if let Some(paths) = ready_paths {
                if let Some(ui) = ui_weak_poll.upgrade() {
                    vis_for_open.store(true, Ordering::SeqCst);
                    show_and_focus_window(&ui);
                    if ui.get_show_drop_prompt() {
                        // Prompt is already visible: merge into the existing batch
                        let mut pending = pending_drop_paths.borrow_mut();
                        pending.extend(paths);
                        ui.set_dropped_count(pending.len() as i32);
                    } else {
                        let count = paths.len() as i32;
                        *pending_drop_paths.borrow_mut() = paths;
                        let is_empty = all_items.borrow().is_empty();
                        if is_empty {
                            ui.invoke_drop_replace();
                        } else {
                            ui.set_dropped_count(count);
                            ui.set_show_drop_prompt(true);
                        }
                    }
                }
            }
        },
    );

    if let Ok(listener) = listener {
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let reader = BufReader::new(stream);
                let mut lines = Vec::new();
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim().to_string();
                    if !trimmed.is_empty() {
                        lines.push(trimmed);
                    }
                }
                if lines.len() == 1 && lines[0] == "toggle" {
                    let ui_clone = ui_weak.clone();
                    let vis_clone = is_visible.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui_clone.upgrade() {
                            if WINDOW_VISIBLE.load(Ordering::SeqCst) {
                                vis_clone.store(false, Ordering::SeqCst);
                                hide_window_cleanly(&ui);
                            } else {
                                vis_clone.store(true, Ordering::SeqCst);
                                show_and_focus_window(&ui);
                            }
                        }
                    });
                } else if lines.len() == 1 && lines[0] == "show" {
                    let ui_clone = ui_weak.clone();
                    let vis_clone = is_visible.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui_clone.upgrade() {
                            vis_clone.store(true, Ordering::SeqCst);
                            show_and_focus_window(&ui);
                        }
                    });
                } else if lines.len() == 1 && lines[0] == "quit" {
                    let _ = slint::invoke_from_event_loop(|| {
                        let _ = slint::quit_event_loop();
                    });
                } else if let Some(val) = lines.iter().find_map(|l| l.strip_prefix("shuffle:")) {
                    let enabled = val.trim() == "1" || val.trim().eq_ignore_ascii_case("true");
                    let ui_clone = ui_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui_clone.upgrade() {
                            ui.set_shuffle_enabled(enabled);
                        }
                    });
                } else {
                    let paths: Vec<PathBuf> = lines
                        .into_iter()
                        .filter_map(|l| l.strip_prefix("open:").map(PathBuf::from))
                        .collect();
                    if !paths.is_empty() {
                        let _ = file_tx.send(paths);
                    }
                }
            }
        });
    }
    timer
}
fn attach_mpv_observer(
    ui_weak: slint::Weak<AppWindow>,
    media_model: SharedMediaModel,
    all_items: SharedItems,
    active_path: SharedActivePath,
    ignore_until: SharedIgnoreUntil,
) -> slint::Timer {
    let (tx, rx) = mpsc::channel::<(Vec<RawEntry>, i32)>();
    let (pos_tx, pos_rx) = mpsc::channel::<i32>();
    let (title_tx, title_rx) = mpsc::channel::<String>();
    let ui_weak_timer = ui_weak.clone();
    let all_for_timer = all_items.clone();
    let model_for_timer = media_model.clone();
    let active_for_timer = active_path.clone();
    let ignore_for_timer = ignore_until.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(50),
        move || {
            while let Ok((raw_items, current_idx)) = rx.try_recv() {
                let should_ignore = ignore_for_timer
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .is_some_and(|until| Instant::now() < until);
                if should_ignore {
                    continue;
                }
                if let Some(ui) = ui_weak_timer.upgrade() {
                    let local_parent = raw_items
                        .iter()
                        .find(|(_, p)| !p.contains("://"))
                        .and_then(|(_, p)| Path::new(p).parent())
                        .map(|p| p.to_string_lossy().into_owned());

                    let entries_to_save = raw_items.clone();
                    std::thread::spawn(move || {
                        let _ = write_m3u_to_path(&saved_playlist_path(), &entries_to_save);
                    });

                    let items = to_media_items(raw_items);
                    let active = items
                        .get(current_idx.max(0) as usize)
                        .map(|m| m.path.to_string());
                    *active_for_timer.borrow_mut() = active.clone();
                    *all_for_timer.borrow_mut() = items;
                    ui.set_search_query(SharedString::from(""));
                    if let Some(folder_label) = local_parent {
                        save_last_dir(Path::new(&folder_label));
                        ui.set_current_folder(SharedString::from(folder_label));
                    }
                    let full_borrow = all_for_timer.borrow();
                    apply_filter(
                        &ui,
                        &model_for_timer,
                        &full_borrow,
                        "",
                        active.as_deref(),
                        false,
                    );
                }
            }
            while let Ok(mpv_pos) = pos_rx.try_recv() {
                let should_ignore = ignore_for_timer
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .is_some_and(|until| Instant::now() < until);
                if should_ignore {
                    continue;
                }
                if let Some(ui) = ui_weak_timer.upgrade() {
                    if mpv_pos < 0 {
                        *active_for_timer.borrow_mut() = None;
                        ui.set_current_index(-1);
                        continue;
                    }
                    let q = ui.get_search_query();
                    let (maybe_path, visible_idx) = {
                        let full_list = all_for_timer.borrow();
                        let path_opt = full_list
                            .get(mpv_pos as usize)
                            .map(|item| item.path.to_string());
                        let vis_opt = visible_to_full_indices(&full_list, q.as_str())
                            .iter()
                            .position(|&full_i| full_i == mpv_pos as usize)
                            .map(|i| i as i32)
                            .unwrap_or(-1);
                        (path_opt, vis_opt)
                    };
                    if let Some(path_str) = maybe_path {
                        *active_for_timer.borrow_mut() = Some(path_str);
                        ui.set_current_index(visible_idx);
                        if visible_idx >= 0 && q.is_empty() {
                            ui.invoke_scroll_to_current();
                        }
                    } else {
                        ui.set_current_index(-1);
                    }
                }
            }
            while let Ok(new_title) = title_rx.try_recv() {
                if let Some(ui) = ui_weak_timer.upgrade() {
                    if let Some(act) = active_for_timer.borrow().as_deref() {
                        let prev_idx = ui.get_current_index();
                        let mut updated = false;
                        {
                            let mut full = all_for_timer.borrow_mut();
                            let target_full_idx =
                                visible_to_full_indices(&full, ui.get_search_query().as_str())
                                    .get(prev_idx.max(0) as usize)
                                    .copied();
                            if let Some(item) = target_full_idx
                                .and_then(|idx| full.get_mut(idx))
                                .filter(|m| m.path.as_str() == act)
                            {
                                if item.path.contains("://") && item.title.as_str() != new_title {
                                    item.title = SharedString::from(&new_title);
                                    updated = true;
                                }
                            }
                        }
                        if updated {
                            let q = ui.get_search_query();
                            let full_borrow = all_for_timer.borrow();
                            apply_filter(
                                &ui,
                                &model_for_timer,
                                &full_borrow,
                                q.as_str(),
                                Some(act),
                                false,
                            );
                            ui.set_current_index(prev_idx);
                            let entries_to_save: Vec<RawEntry> = full_borrow
                                .iter()
                                .map(|m| (m.title.to_string(), m.path.to_string()))
                                .collect();
                            std::thread::spawn(move || {
                                let _ = write_m3u_to_path(&saved_playlist_path(), &entries_to_save);
                            });
                        }
                    }
                }
            }
        },
    );
    std::thread::spawn(move || {
        for _ in 0..40 {
            if let Ok(mut stream) = ipc::connect_mpv() {
                let props = [
                    (1, "playlist-pos"),
                    (2, "pause"),
                    (3, "playlist"),
                    (4, "percent-pos"),
                    (5, "time-pos"),
                    (6, "duration"),
                    (7, "loop-file"),
                    (8, "loop-playlist"),
                    (9, "media-title"),
                ];
                for (id, prop) in props {
                    let _ = writeln!(
                        stream,
                        r#"{{"command": ["observe_property", {}, "{}"]}}"#,
                        id, prop
                    );
                }
                let _ = writeln!(
                    stream,
                    r#"{{"command": ["get_property", "pause"], "request_id": 99}}"#
                );
                let _ = stream.flush();
                let reader = BufReader::new(stream);
                let mut last_secs: u64 = u64::MAX;
                let mut last_pct_at = Instant::now() - Duration::from_secs(1);
                for line in reader.lines().map_while(Result::ok) {
                    let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else {
                        continue;
                    };
                    let name = msg.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let req_id = msg.get("request_id").and_then(|v| v.as_i64());
                    let data = msg.get("data");
                    if name == "playlist-pos" {
                        if let Some(pos) = data.and_then(|v| v.as_i64()) {
                            let _ = pos_tx.send(pos as i32);
                        } else if data.is_some_and(|v| v.is_null()) {
                            let _ = pos_tx.send(-1);
                        }
                    } else if name == "pause" || req_id == Some(99) {
                        if let Some(paused) = data.and_then(|v| v.as_bool()) {
                            let ui_clone = ui_weak.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = ui_clone.upgrade() {
                                    ui.set_is_paused(paused);
                                }
                            });
                        }
                    } else if name == "playlist" {
                        if let Some(parsed) = parse_mpv_playlist_json(&line) {
                            let _ = tx.send(parsed);
                        }
                    } else if name == "percent-pos" {
                        if let Some(pct) = data.and_then(|v| v.as_f64()) {
                            if last_pct_at.elapsed() >= Duration::from_millis(100) {
                                last_pct_at = Instant::now();
                                let ui_clone = ui_weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = ui_clone.upgrade() {
                                        ui.set_progress_percent(pct as f32);
                                    }
                                });
                            }
                        }
                    } else if name == "time-pos" {
                        if let Some(secs) = data.and_then(|v| v.as_f64()) {
                            let whole_secs = if secs.is_finite() && secs >= 0.0 {
                                secs.floor() as u64
                            } else {
                                0
                            };
                            if whole_secs != last_secs {
                                last_secs = whole_secs;
                                let formatted = format_seconds(secs);
                                let ui_clone = ui_weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = ui_clone.upgrade() {
                                        ui.set_elapsed_time(SharedString::from(formatted));
                                    }
                                });
                            }
                        }
                    } else if name == "duration" {
                        if let Some(secs) = data.and_then(|v| v.as_f64()) {
                            let formatted = format_seconds(secs);
                            let ui_clone = ui_weak.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = ui_clone.upgrade() {
                                    ui.set_total_time(SharedString::from(formatted));
                                    ui.set_duration_seconds(secs as f32);
                                }
                            });
                        }
                    } else if name == "loop-file" {
                        if let Some(val) = data {
                            let is_inf = val.as_str() == Some("inf") || val.as_bool() == Some(true);
                            let is_off = val.as_str() == Some("no") || val.as_bool() == Some(false);
                            if is_inf || is_off {
                                let ui_clone = ui_weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = ui_clone.upgrade() {
                                        if is_inf {
                                            ui.set_loop_mode(1);
                                        } else if ui.get_loop_mode() == 1 {
                                            ui.set_loop_mode(0);
                                        }
                                    }
                                });
                            }
                        }
                    } else if name == "loop-playlist" {
                        if let Some(val) = data {
                            let is_inf = val.as_str() == Some("inf") || val.as_bool() == Some(true);
                            let is_off = val.as_str() == Some("no") || val.as_bool() == Some(false);
                            if is_inf || is_off {
                                let ui_clone = ui_weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = ui_clone.upgrade() {
                                        if is_inf {
                                            ui.set_loop_mode(2);
                                        } else if ui.get_loop_mode() == 2 {
                                            ui.set_loop_mode(0);
                                        }
                                    }
                                });
                            }
                        }
                    } else if name == "media-title" {
                        if let Some(title_str) = data
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.trim().is_empty())
                        {
                            let _ = title_tx.send(title_str.to_string());
                        }
                    }
                }
                let _ = ipc::remove_control_endpoint();
                let ui_clone = ui_weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_clone.upgrade() {
                        let size = ui.window().size();
                        let pos = ui.window().position();
                        save_window_state(size.width, size.height, pos.x, pos.y);
                    }
                    let _ = slint::quit_event_loop();
                });
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    timer
}

#[cfg(windows)]
struct StartupLock(PathBuf);

#[cfg(windows)]
impl Drop for StartupLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(windows)]
fn acquire_windows_startup_lock() -> Option<StartupLock> {
    let lock_path = env::temp_dir().join("mpv-playlist-manager-startup.lock");
    for _ in 0..80 {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(_) => {
                // Only check connect_control if an instance was ALREADY running before we took the lock
                if ipc::connect_control_once().is_ok() {
                    let _ = fs::remove_file(&lock_path);
                    return None;
                }
                return Some(StartupLock(lock_path));
            }
            Err(_) => {
                if ipc::connect_control_once().is_ok() {
                    return None; // Primary instance finished booting!
                }
                if let Ok(meta) = fs::metadata(&lock_path) {
                    if let Ok(modified) = meta.modified() {
                        if modified.elapsed().unwrap_or_default() >= Duration::from_secs(5) {
                            let _ = fs::remove_file(&lock_path);
                            continue;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
    None
}

fn main() -> Result<(), slint::PlatformError> {
    let cli_args: Vec<String> = env::args()
        .skip(1)
        .filter(|a| !a.starts_with("-psn_"))
        .collect();

    // Fast-path helper CLI flags used by mpv's Lua script (no GUI initialized)
    if let Some(flag) = cli_args.first().map(String::as_str) {
        match flag {
            "--forward-file" => {
                if cli_args.len() < 2 {
                    std::process::exit(1);
                }
                let valid_files: Vec<PathBuf> = cli_args[1..]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .map(clipboard_entry_to_path)
                    .collect();
                if valid_files.is_empty() {
                    std::process::exit(1);
                }

                // 1. If mpv-playlist-manager is already open (all OSes), route to it for the Open / Append popup
                if let Ok(mut stream) = ipc::connect_control() {
                    for raw_path in &valid_files {
                        let abs = fs::canonicalize(raw_path).unwrap_or_else(|_| raw_path.clone());
                        let abs_str = abs.to_string_lossy();
                        let clean_path = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
                        let _ = writeln!(stream, "open:{}", clean_path);
                    }
                    let _ = stream.flush();
                    std::process::exit(0);
                }

                // 2. On Linux/macOS, if mpv is already active while playlist-manager is closed,
                //    launch playlist-manager synced with mpv and show the Open / Append popup
                #[cfg(not(windows))]
                if ipc::connect_mpv().is_ok() {
                    if let Ok(exe) = env::current_exe() {
                        let mut cmd = Command::new(exe);
                        cmd.arg("--from-mpv");
                        for raw_path in &valid_files {
                            let abs =
                                fs::canonicalize(raw_path).unwrap_or_else(|_| raw_path.clone());
                            let abs_str = abs.to_string_lossy();
                            cmd.arg(abs_str.as_ref());
                        }
                        let _ = cmd.spawn();
                        std::process::exit(0);
                    }
                }

                // 3. On Windows (or fallback), append directly to active mpv without spawning extra processes
                let mut sent_any = false;
                for raw_path in &valid_files {
                    let cmd = serde_json::json!({
                        "command": ["loadfile", raw_path.to_string_lossy(), "append"]
                    })
                    .to_string();
                    if send_mpv_command(&cmd) {
                        sent_any = true;
                    }
                }
                std::process::exit(if sent_any { 0 } else { 1 });
            }

            "--shuffle" => {
                let state = cli_args.get(1).map(String::as_str).unwrap_or("0");
                if let Ok(mut stream) = ipc::connect_control() {
                    let _ = writeln!(stream, "shuffle:{}", state);
                    let _ = stream.flush();
                }
                std::process::exit(0);
            }
            "--toggle" => {
                if let Ok(mut stream) = ipc::connect_control() {
                    let _ = writeln!(stream, "toggle");
                    let _ = stream.flush();
                    std::process::exit(0);
                }
                // Not running yet -> fall through to launch synced with mpv
            }
            _ => {}
        }
    }

    #[cfg(windows)]
    let _startup_lock = acquire_windows_startup_lock();

    #[cfg(target_os = "linux")]
    if std::env::var_os("MPV_PM_WAYLAND").is_none_or(|v| v == "0") {
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::set_var("XDG_SESSION_TYPE", "x11");
    }

    let _ = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .select();

    let ui = AppWindow::new()?;
    let media_model: SharedMediaModel = Rc::new(VecModel::default());
    ui.set_media_list(ModelRc::from(media_model.clone()));
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    if let Some(saved_px) = load_saved_font_size() {
        ui.set_playlist_font_size(saved_px);
    }

    let all_items: SharedItems = Rc::new(RefCell::new(Vec::new()));
    let ui_weak_font = ui.as_weak();
    let all_font = all_items.clone();
    ui.on_font_size_changed(move |px| {
        let path = font_size_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, format!("{:.0}\n", px.clamp(11.0, 28.0)));
        if let Some(ui) = ui_weak_font.upgrade() {
            update_max_item_width(&ui, &all_font.borrow());
        }
    });

    let (left_seek, right_seek, arrow_seek) = load_seek_settings();
    ui.set_left_click_seek(left_seek);
    ui.set_right_click_seek(right_seek);
    ui.set_arrow_seek(arrow_seek);

    ui.on_settings_changed(|l, r, a, _tooltips| {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            path,
            format!(
                "{} {} {}\n",
                l.clamp(1, 30),
                r.clamp(10, 60),
                a.clamp(5, 60)
            ),
        );
    });

    let prefs = ui.global::<UiPrefs>();
    prefs.set_show_tooltips(load_show_tooltips());
    prefs.on_tooltips_toggled(|enabled| {
        save_show_tooltips(enabled);
    });

    if let Some((w, h, x, y)) = load_window_state() {
        ui.window().set_size(slint::PhysicalSize::new(w, h));
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    let is_visible: SharedFlag = Arc::new(AtomicBool::new(true));
    // let vis_close = is_visible.clone();

    let ui_weak_close = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = ui_weak_close.upgrade() {
            let size = ui.window().size();
            let pos = ui.window().position();
            save_window_state(size.width, size.height, pos.x, pos.y);
        }
        let _ = ipc::remove_control_endpoint();
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });

    let launched_from_mpv = cli_args
        .iter()
        .any(|a| a == "--from-mpv" || a == "--toggle");
    if let Ok(mut stream) = ipc::connect_control() {
        if launched_from_mpv {
            return Ok(());
        }
        if cli_args.is_empty() {
            let _ = writeln!(stream, "show");
        } else {
            for arg in &cli_args {
                let raw_path = clipboard_entry_to_path(arg.clone());
                let abs = fs::canonicalize(&raw_path).unwrap_or(raw_path);
                let abs_str = abs.to_string_lossy();
                let clean_path = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
                let _ = writeln!(stream, "open:{}", clean_path);
            }
        }

        let _ = stream.flush();
        return Ok(());
    }

    #[cfg(windows)]
    let initial_batch_paths: Vec<PathBuf> = if _startup_lock.is_some() && !launched_from_mpv {
        cli_args
            .iter()
            .filter(|a| *a != "--from-mpv" && *a != "--toggle")
            .cloned()
            .map(clipboard_entry_to_path)
            .collect()
    } else {
        Vec::new()
    };

    #[cfg(not(windows))]
    let initial_batch_paths: Vec<PathBuf> = Vec::new();
    let active_path: SharedActivePath = Rc::new(RefCell::new(None));
    let ignore_self_loadlist: SharedIgnoreUntil = Arc::new(Mutex::new(None));
    let observer_started: SharedFlag = Arc::new(AtomicBool::new(false));
    let kept_timers: Rc<RefCell<Vec<slint::Timer>>> = Rc::new(RefCell::new(Vec::new()));
    let mut auto_play_first = false;
    let pending_drop_paths: SharedPaths = Rc::new(RefCell::new(Vec::new()));
    if launched_from_mpv {
        let mut synced = None;
        for _ in 0..15 {
            if let Some(res) = fetch_playlist_from_mpv() {
                synced = Some(res);
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if let Some((raw_items, current_idx)) = synced {
            let entries_to_save = raw_items.clone();
            std::thread::spawn(move || {
                let _ = write_m3u_to_path(&saved_playlist_path(), &entries_to_save);
            });

            let folder_label = raw_items
                .first()
                .and_then(|(_, p)| Path::new(p).parent())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Synced from mpv".to_string());
            ui.set_current_folder(SharedString::from(folder_label));

            let items = to_media_items(raw_items);
            if let Some(active) = items.get(current_idx.max(0) as usize) {
                *active_path.borrow_mut() = Some(active.path.to_string());
            }

            *all_items.borrow_mut() = items;
            let current_active = active_path.borrow().clone();
            let full_borrow = all_items.borrow();
            apply_filter(
                &ui,
                &media_model,
                &full_borrow,
                "",
                current_active.as_deref(),
                false,
            );
            drop(full_borrow);
        }
        observer_started.store(true, Ordering::SeqCst);
        kept_timers.borrow_mut().push(attach_mpv_observer(
            ui.as_weak(),
            media_model.clone(),
            all_items.clone(),
            active_path.clone(),
            ignore_self_loadlist.clone(),
        ));

        let extra_paths: Vec<PathBuf> = cli_args
            .iter()
            .filter(|a| *a != "--from-mpv" && *a != "--toggle")
            .cloned()
            .map(clipboard_entry_to_path)
            .collect();
        if !extra_paths.is_empty() {
            let count = extra_paths.len() as i32;
            *pending_drop_paths.borrow_mut() = extra_paths;
            ui.set_dropped_count(count);
            ui.set_show_drop_prompt(true);
        }
    } else if !cli_args.is_empty() && initial_batch_paths.is_empty() {
        let paths: Vec<PathBuf> = cli_args.into_iter().map(clipboard_entry_to_path).collect();

        // Check if an active mpv instance is already running while playlist-manager was closed
        if let Some((raw_items, current_idx)) = fetch_playlist_from_mpv() {
            let folder_label = raw_items
                .first()
                .and_then(|(_, p)| Path::new(p).parent())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Synced from mpv".to_string());
            ui.set_current_folder(SharedString::from(folder_label));

            let items = to_media_items(raw_items);
            if let Some(active) = items.get(current_idx.max(0) as usize) {
                *active_path.borrow_mut() = Some(active.path.to_string());
            }

            *all_items.borrow_mut() = items;
            let current_active = active_path.borrow().clone();
            let full_borrow = all_items.borrow();
            apply_filter(
                &ui,
                &media_model,
                &full_borrow,
                "",
                current_active.as_deref(),
                false,
            );
            drop(full_borrow);

            observer_started.store(true, Ordering::SeqCst);
            kept_timers.borrow_mut().push(attach_mpv_observer(
                ui.as_weak(),
                media_model.clone(),
                all_items.clone(),
                active_path.clone(),
                ignore_self_loadlist.clone(),
            ));

            let count = paths.len() as i32;
            *pending_drop_paths.borrow_mut() = paths;
            ui.set_dropped_count(count);
            ui.set_show_drop_prompt(true);
            auto_play_first = false;
        } else {
            // Cold start (no active mpv): load and play immediately without popup
            let (raw_items, folder_label, _is_single_dir) =
                collect_entries_from_paths(&paths, true);
            replace_all_items(
                &ui,
                &media_model,
                raw_items,
                &folder_label,
                &all_items,
                &active_path,
                &ignore_self_loadlist,
                &observer_started,
                true,
            );
            auto_play_first = false;
        }
    } else {
        let initial_dir = load_last_dir().unwrap_or_else(default_video_dir);
        ui.set_current_folder(SharedString::from(initial_dir.to_string_lossy().as_ref()));
        let saved_m3u = saved_playlist_path();
        let raw_items = if saved_m3u.is_file() {
            parse_m3u_raw(&saved_m3u)
        } else {
            Vec::new()
        };
        *all_items.borrow_mut() = to_media_items(raw_items);
        let full_borrow = all_items.borrow();
        apply_filter(&ui, &media_model, &full_borrow, "", None, false);
    }

    // Search bar filter
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    ui.on_search_changed(move |query| {
        if let Some(ui) = ui_weak.upgrade() {
            let current_active = active_clone.borrow().clone();
            let full_borrow = all_clone.borrow();
            apply_filter(
                &ui,
                &model_clone,
                &full_borrow,
                query.as_str(),
                current_active.as_deref(),
                true,
            );
        }
    });
    // Play clicked row
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let all_clone = all_items.clone();
    ui.on_play_index(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            load_playlist_and_play(
                &ui,
                &model_clone,
                idx,
                &active_clone,
                &ignore_clone,
                &obs_clone,
                &all_clone,
            );
        }
    });
    // Toggle Play / Pause
    ui.on_toggle_play_pause(|| {
        std::thread::spawn(|| {
            send_mpv_command(r#"{"command": ["cycle", "pause"]}"#);
        });
    });
    // Toggle Shuffle On / Off
    let ui_weak = ui.as_weak();
    let ignore_clone = ignore_self_loadlist.clone();
    ui.on_toggle_shuffle(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let next_shuffle = !ui.get_shuffle_enabled();
        ui.set_shuffle_enabled(next_shuffle);
        set_ignore_window(&ignore_clone, 600);
        std::thread::spawn(move || {
            if next_shuffle {
                send_mpv_command(r#"{"command": ["script-message", "set-shuffle", "1"]}"#);
            } else {
                send_mpv_command(r#"{"command": ["script-message", "set-shuffle", "0"]}"#);
            }
        });
    });

    // Cycle Loop Mode: 0 (Off) -> 1 (Loop File) -> 2 (Loop Playlist) -> 0 (Off)
    let ui_weak = ui.as_weak();
    ui.on_cycle_loop(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let next_mode = (ui.get_loop_mode() + 1) % 3;
        ui.set_loop_mode(next_mode);
        std::thread::spawn(move || match next_mode {
            1 => {
                send_mpv_command(r#"{"command": ["set_property", "loop-file", "inf"]}"#);
                send_mpv_command(r#"{"command": ["set_property", "loop-playlist", "no"]}"#);
            }
            2 => {
                send_mpv_command(r#"{"command": ["set_property", "loop-file", "no"]}"#);
                send_mpv_command(r#"{"command": ["set_property", "loop-playlist", "inf"]}"#);
            }
            _ => {
                send_mpv_command(r#"{"command": ["set_property", "loop-file", "no"]}"#);
                send_mpv_command(r#"{"command": ["set_property", "loop-playlist", "no"]}"#);
            }
        });
    });

    // Select single row via keyboard (Up / Down / PageUp / PageDown)
    let ui_weak = ui.as_weak();
    let all_clone = all_items.clone();
    let model_clone = media_model.clone();
    ui.on_select_single(move |visible_idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = ui.get_search_query();
        let mut sel_count = 0i32;
        {
            let mut full = all_clone.borrow_mut();
            let full_indices = visible_to_full_indices(&full, q.as_str());
            let Some(&target_full_idx) = full_indices.get(visible_idx as usize) else {
                return;
            };
            for (i, item) in full.iter_mut().enumerate() {
                item.selected = i == target_full_idx;
                if item.selected {
                    sel_count += 1;
                }
            }
            sync_selection_to_model(&model_clone, &full, q.as_str());
        }
        ui.set_selected_count(sel_count);
        ui.set_last_selected_index(visible_idx);
    });

    // Select single row for context menu
    let ui_weak = ui.as_weak();
    let all_clone = all_items.clone();
    let model_clone = media_model.clone();
    ui.on_select_for_context(move |visible_idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = ui.get_search_query();
        let mut sel_count = 0i32;
        {
            let mut full = all_clone.borrow_mut();
            let full_indices = visible_to_full_indices(&full, q.as_str());
            let Some(&target_full_idx) = full_indices.get(visible_idx as usize) else {
                return;
            };
            for (i, item) in full.iter_mut().enumerate() {
                item.selected = i == target_full_idx;
                if item.selected {
                    sel_count += 1;
                }
            }
            sync_selection_to_model(&model_clone, &full, q.as_str());
        }
        ui.set_selected_count(sel_count);
        ui.set_last_selected_index(visible_idx);
    });

    // Toggle selection on Ctrl+Click or Shift+Click (range select)
    let ui_weak = ui.as_weak();
    let all_clone = all_items.clone();
    let model_clone = media_model.clone();
    ui.on_toggle_select(move |visible_idx, is_shift| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = ui.get_search_query();
        let sel_count = {
            let mut full = all_clone.borrow_mut();
            let full_indices = visible_to_full_indices(&full, q.as_str());
            let count = full_indices.len() as i32;
            if visible_idx < 0 || visible_idx >= count {
                return;
            }
            if is_shift {
                let anchor = ui.get_last_selected_index();
                if anchor < 0 || anchor >= count {
                    ui.set_last_selected_index(visible_idx);
                    if let Some(&target_idx) = full_indices.get(visible_idx as usize) {
                        full[target_idx].selected = true;
                    }
                } else {
                    let (lo, hi) = if anchor <= visible_idx {
                        (anchor as usize, visible_idx as usize)
                    } else {
                        (visible_idx as usize, anchor as usize)
                    };
                    for item in full.iter_mut() {
                        item.selected = false;
                    }
                    for &target_idx in &full_indices[lo..=hi] {
                        full[target_idx].selected = true;
                    }
                }
            } else {
                ui.set_last_selected_index(visible_idx);
                if let Some(&target_idx) = full_indices.get(visible_idx as usize) {
                    full[target_idx].selected = !full[target_idx].selected;
                }
            }
            sync_selection_to_model(&model_clone, &full, q.as_str());
            full.iter().filter(|it| it.selected).count() as i32
        };
        ui.set_selected_count(sel_count);
    });

    // Clear all selected rows
    let ui_weak = ui.as_weak();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let model_clone = media_model.clone();
    ui.on_clear_selection(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = ui.get_search_query();
        {
            let mut full = all_clone.borrow_mut();
            for item in full.iter_mut() {
                item.selected = false;
            }
            sync_selection_to_model(&model_clone, &full, q.as_str());
        }
        ui.set_selected_count(0);
        ui.set_last_selected_index(-1);
        let prev_idx = ui.get_current_index();
        let full_borrow = all_clone.borrow();
        if prev_idx >= 0 && (prev_idx as usize) < full_borrow.len() {
            let p = full_borrow[prev_idx as usize].path.to_string();
            *active_clone.borrow_mut() = Some(p);
        }
    });

    // Remove all selected items from Media Launcher AND mpv's active playlist
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    ui.on_remove_selected(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let active_was_removed = {
            let mut full = all_clone.borrow_mut();
            let mut indices: Vec<usize> = full
                .iter()
                .enumerate()
                .filter(|(_, item)| item.selected)
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                return;
            }
            indices.sort_unstable_by(|a, b| b.cmp(a));
            let current_act = active_clone.borrow().clone();
            let mut removed_active = false;
            for &idx in &indices {
                if let Some(act) = &current_act {
                    if full[idx].path.as_str() == act {
                        removed_active = true;
                    }
                }
                full.remove(idx);
            }
            removed_active
        };
        if active_was_removed {
            *active_clone.borrow_mut() = None;
        }
        ui.set_selected_count(0);
        ui.set_last_selected_index(-1);
        let q = ui.get_search_query();
        let act = active_clone.borrow().clone();
        let full_borrow = all_clone.borrow();
        apply_filter(
            &ui,
            &model_clone,
            &full_borrow,
            q.as_str(),
            act.as_deref(),
            false,
        );

        let entries_to_save: Vec<RawEntry> = full_borrow
            .iter()
            .map(|m| (m.title.to_string(), m.path.to_string()))
            .collect();
        let desired_paths: Vec<String> = full_borrow.iter().map(|m| m.path.to_string()).collect();
        let new_idx = act
            .as_deref()
            .and_then(|p| full_borrow.iter().position(|m| m.path.as_str() == p));
        drop(full_borrow);

        sync_mpv_playlist_in_place(
            desired_paths,
            entries_to_save,
            new_idx,
            ui_weak.clone(),
            ignore_clone.clone(),
        );
    });

    // Reorder mode: -2 = Top, -1 = Up, 1 = Down, 2 = Bottom (supports single & multi-selection)
    let ui_weak_move = ui.as_weak();
    let model_clone = media_model.clone();
    let all_move = all_items.clone();
    let active_move = active_path.clone();
    ui.on_move_selected(move |dir| {
        let Some(ui) = ui_weak_move.upgrade() else {
            return;
        };
        let mut full = all_move.borrow_mut();
        let len = full.len();
        if len < 2 || !full.iter().any(|m| m.selected) {
            return;
        }

        match dir {
            -2 => {
                // Move all selected items to top, preserving relative order
                let (sel, unsel): (Vec<_>, Vec<_>) = full.drain(..).partition(|m| m.selected);
                full.extend(sel);
                full.extend(unsel);
            }
            2 => {
                // Move all selected items to bottom, preserving relative order
                let (sel, unsel): (Vec<_>, Vec<_>) = full.drain(..).partition(|m| m.selected);
                full.extend(unsel);
                full.extend(sel);
            }
            -1 => {
                // Move selected items up 1 step
                for i in 1..len {
                    if full[i].selected && !full[i - 1].selected {
                        full.swap(i, i - 1);
                    }
                }
            }
            1 => {
                // Move selected items down 1 step
                for i in (0..len - 1).rev() {
                    if full[i].selected && !full[i + 1].selected {
                        full.swap(i, i + 1);
                    }
                }
            }
            _ => return,
        }

        // Update last_selected_index to the last selected item's new position
        if let Some(last_idx) = full.iter().rposition(|m| m.selected) {
            ui.set_last_selected_index(last_idx as i32);
        }

        let act = active_move.borrow().clone();
        apply_filter(&ui, &model_clone, &full, "", act.as_deref(), false);
    });

    // Save reordered playlist to disk and sync to running mpv when exiting Reorder Mode
    let all_save_reorder = all_items.clone();
    let active_save_reorder = active_path.clone();
    let ignore_save_reorder = ignore_self_loadlist.clone();
    let ui_weak_save_reorder = ui.as_weak();
    ui.on_save_reordered_playlist(move || {
        let Some(ui) = ui_weak_save_reorder.upgrade() else {
            return;
        };
        let full = all_save_reorder.borrow();
        let entries_to_save: Vec<RawEntry> = full
            .iter()
            .map(|m| (m.title.to_string(), m.path.to_string()))
            .collect();
        let desired_paths: Vec<String> = full.iter().map(|m| m.path.to_string()).collect();
        let act = active_save_reorder.borrow().clone();
        let new_idx = act
            .as_deref()
            .and_then(|p| full.iter().position(|m| m.path.as_str() == p));

        ui.set_current_index(new_idx.map(|i| i as i32).unwrap_or(-1));
        sync_mpv_playlist_in_place(
            desired_paths,
            entries_to_save,
            new_idx,
            ui_weak_save_reorder.clone(),
            ignore_save_reorder.clone(),
        );
    });

    ui.on_seek_percent(|pct| {
        let cmd = serde_json::json!({
            "command": ["seek", pct, "absolute-percent+exact"]
        })
        .to_string();

        std::thread::spawn(move || {
            send_mpv_command(&cmd);
        });
    });
    ui.on_seek_relative(|seconds, exact| {
        let mode = if exact { "relative+exact" } else { "relative" };
        let cmd = serde_json::json!({
            "command": ["seek", seconds, mode]
        })
        .to_string();

        std::thread::spawn(move || {
            send_mpv_command(&cmd);
        });
    });

    // Previous video
    let ui_weak = ui.as_weak();
    let active_clone = active_path.clone();
    ui.on_play_prev(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let shuffled = ui.get_shuffle_enabled();
            let loop_mode = ui.get_loop_mode();
            let curr = ui.get_current_index();
            let count = ui.get_media_list().row_count() as i32;
            if shuffled {
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["script-message", "shuffle-prev"]}"#);
                });
            } else if curr > 0 {
                if let Some(item) = ui.get_media_list().row_data((curr - 1) as usize) {
                    *active_clone.borrow_mut() = Some(item.path.to_string());
                }
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["playlist-prev"]}"#);
                });
            } else if loop_mode == 2 && count > 0 {
                if let Some(item) = ui.get_media_list().row_data((count - 1) as usize) {
                    *active_clone.borrow_mut() = Some(item.path.to_string());
                }
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["playlist-prev"]}"#);
                });
            }
        }
    });

    // Next video
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let all_clone = all_items.clone();
    ui.on_play_next(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let shuffled = ui.get_shuffle_enabled();
            let loop_mode = ui.get_loop_mode();
            let curr = ui.get_current_index();
            let count = ui.get_media_list().row_count() as i32;
            if curr == -1 && count > 0 {
                load_playlist_and_play(
                    &ui,
                    &model_clone,
                    0,
                    &active_clone,
                    &ignore_clone,
                    &obs_clone,
                    &all_clone,
                );
            } else if shuffled && count > 1 {
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["script-message", "shuffle-next"]}"#);
                });
            } else if curr + 1 < count {
                if let Some(item) = ui.get_media_list().row_data((curr + 1) as usize) {
                    *active_clone.borrow_mut() = Some(item.path.to_string());
                }
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["playlist-next"]}"#);
                });
            } else if loop_mode == 2 && count > 0 {
                if let Some(item) = ui.get_media_list().row_data(0) {
                    *active_clone.borrow_mut() = Some(item.path.to_string());
                }
                std::thread::spawn(|| {
                    send_mpv_command(r#"{"command": ["playlist-next"]}"#);
                });
            }
        }
    });

    // Open File(s) or .m3u Playlist picker
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let timers_clone = kept_timers.clone();
    ui.on_pick_file(move || {
        let (tx, rx) = mpsc::channel();
        let ui_weak_poll = ui_weak.clone();
        let all_clone = all_clone.clone();
        let active_clone = active_clone.clone();
        let ignore_clone = ignore_clone.clone();
        let obs_clone = obs_clone.clone();
        std::thread::spawn(move || {
            let mut all_exts = VIDEO_EXTENSIONS.to_vec();
            all_exts.extend_from_slice(AUDIO_EXTENSIONS);
            all_exts.extend_from_slice(&["m3u", "m3u8"]);
            let mut dialog = rfd::FileDialog::new()
                .add_filter("Media & Playlists", &all_exts)
                .add_filter("Video Files", VIDEO_EXTENSIONS)
                .add_filter("Audio Files", AUDIO_EXTENSIONS)
                .add_filter("M3U Playlists", &["m3u", "m3u8"]);
            if let Some(last_dir) = load_last_dir() {
                dialog = dialog.set_directory(last_dir);
            }
            if let Some(files) = dialog.pick_files() {
                let (raw_items, folder_label, _) = collect_entries_from_paths(&files, true);
                if !raw_items.is_empty() {
                    let _ = tx.send((raw_items, folder_label));
                }
            }
        });
        let model_clone = model_clone.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                if let Ok((raw_items, folder_label)) = rx.try_recv() {
                    if let Some(ui) = ui_weak_poll.upgrade() {
                        replace_all_items(
                            &ui,
                            &model_clone,
                            raw_items,
                            &folder_label,
                            &all_clone,
                            &active_clone,
                            &ignore_clone,
                            &obs_clone,
                            true,
                        );
                    }
                }
            },
        );
        timers_clone.borrow_mut().push(timer);
    });
    // Open Folder picker
    let ui_weak = ui.as_weak();
    let model_outer = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let timers_clone = kept_timers.clone();
    ui.on_pick_folder(move || {
        let (tx, rx) = mpsc::channel();
        let ui_weak_poll = ui_weak.clone();
        let all_clone = all_clone.clone();
        let active_clone = active_clone.clone();
        let ignore_clone = ignore_clone.clone();
        let obs_clone = obs_clone.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(last_dir) = load_last_dir() {
                dialog = dialog.set_directory(last_dir);
            }
            if let Some(folder) = dialog.pick_folder() {
                save_last_dir(&folder);
                let raw_items = scan_videos_raw(&folder);
                let folder_str = folder.to_string_lossy().into_owned();
                let _ = tx.send((raw_items, folder_str));
            }
        });
        let model_clone = model_outer.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                if let Ok((raw_items, folder_str)) = rx.try_recv() {
                    if let Some(ui) = ui_weak_poll.upgrade() {
                        replace_all_items(
                            &ui,
                            &model_clone,
                            raw_items,
                            &folder_str,
                            &all_clone,
                            &active_clone,
                            &ignore_clone,
                            &obs_clone,
                            true,
                        );
                    }
                }
            },
        );
        timers_clone.borrow_mut().push(timer);
    });
    // Append File(s) or .m3u Playlist
    let ui_weak = ui.as_weak();
    let model_outer = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let timers_clone = kept_timers.clone();
    ui.on_append_file(move || {
        let (tx, rx) = mpsc::channel::<Vec<RawEntry>>();
        let ui_weak_poll = ui_weak.clone();
        let all_clone = all_clone.clone();
        let active_clone = active_clone.clone();
        let ignore_clone = ignore_clone.clone();
        let obs_clone = obs_clone.clone();
        std::thread::spawn(move || {
            let mut all_exts = VIDEO_EXTENSIONS.to_vec();
            all_exts.extend_from_slice(AUDIO_EXTENSIONS);
            all_exts.extend_from_slice(&["m3u", "m3u8"]);
            let mut dialog = rfd::FileDialog::new()
                .add_filter("Media & Playlists", &all_exts)
                .add_filter("Video Files", VIDEO_EXTENSIONS)
                .add_filter("Audio Files", AUDIO_EXTENSIONS)
                .add_filter("M3U Playlists", &["m3u", "m3u8"]);
            if let Some(last_dir) = load_last_dir() {
                dialog = dialog.set_directory(last_dir);
            }
            if let Some(files) = dialog.pick_files() {
                let (raw_items, _, _) = collect_entries_from_paths(&files, true);
                if !raw_items.is_empty() {
                    let _ = tx.send(raw_items);
                }
            }
        });
        let model_clone = model_outer.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                if let Ok(raw_items) = rx.try_recv() {
                    if let Some(ui) = ui_weak_poll.upgrade() {
                        append_raw_items(
                            &ui,
                            &model_clone,
                            raw_items,
                            &all_clone,
                            &active_clone,
                            &ignore_clone,
                            &obs_clone,
                        );
                    }
                }
            },
        );
        timers_clone.borrow_mut().push(timer);
    });
    // Append Folder
    let ui_weak = ui.as_weak();
    let model_outer = media_model.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    let timers_clone = kept_timers.clone();
    ui.on_append_folder(move || {
        let (tx, rx) = mpsc::channel::<Vec<RawEntry>>();
        let ui_weak_poll = ui_weak.clone();
        let all_clone = all_clone.clone();
        let active_clone = active_clone.clone();
        let ignore_clone = ignore_clone.clone();
        let obs_clone = obs_clone.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(last_dir) = load_last_dir() {
                dialog = dialog.set_directory(last_dir);
            }
            if let Some(folder) = dialog.pick_folder() {
                save_last_dir(&folder);
                let raw_items = scan_videos_raw(&folder);
                if !raw_items.is_empty() {
                    let _ = tx.send(raw_items);
                }
            }
        });
        let model_clone = model_outer.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                if let Ok(raw_items) = rx.try_recv() {
                    if let Some(ui) = ui_weak_poll.upgrade() {
                        append_raw_items(
                            &ui,
                            &model_clone,
                            raw_items,
                            &all_clone,
                            &active_clone,
                            &ignore_clone,
                            &obs_clone,
                        );
                    }
                }
            },
        );
        timers_clone.borrow_mut().push(timer);
    });
    // Save As... (.m3u Playlist Export)
    let all_clone = all_items.clone();
    ui.on_save_playlist(move || {
        let entries: Vec<RawEntry> = all_clone
            .borrow()
            .iter()
            .map(|item| (item.title.to_string(), item.path.to_string()))
            .collect();
        if entries.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("M3U Playlist", &["m3u", "m3u8"])
                .set_file_name("playlist.m3u");
            if let Some(last_dir) = load_last_dir() {
                dialog = dialog.set_directory(last_dir);
            }
            if let Some(mut save_path) = dialog.save_file() {
                if save_path.extension().is_none() {
                    save_path.set_extension("m3u");
                }
                if let Some(p) = save_path.parent() {
                    save_last_dir(p);
                }
                let _ = write_m3u_to_path(&save_path, &entries);
            }
        });
    });
    kept_timers.borrow_mut().push(start_control_socket(
        ui.as_weak(),
        pending_drop_paths.clone(),
        all_items.clone(),
        is_visible.clone(),
        initial_batch_paths,
    ));

    #[cfg(windows)]
    drop(_startup_lock);

    // Drop Prompt Callbacks: "Open" (Replace) vs "Append"
    let pending_clone = pending_drop_paths.clone();
    let all_clone = all_items.clone();
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    ui.on_drop_replace(move || {
        let paths: Vec<_> = pending_clone.borrow_mut().drain(..).collect();
        if paths.is_empty() {
            return;
        }
        let Some(ui) = ui_weak.upgrade() else { return };
        let (raw_items, folder_label, _) = collect_entries_from_paths(&paths, true);
        if raw_items.is_empty() {
            return;
        }
        replace_all_items(
            &ui,
            &model_clone,
            raw_items,
            &folder_label,
            &all_clone,
            &active_clone,
            &ignore_clone,
            &obs_clone,
            true,
        );
    });
    let ui_weak = ui.as_weak();
    let model_clone = media_model.clone();
    let pending_clone = pending_drop_paths.clone();
    let all_clone = all_items.clone();
    let active_clone = active_path.clone();
    let ignore_clone = ignore_self_loadlist.clone();
    let obs_clone = observer_started.clone();
    ui.on_drop_append(move || {
        let paths: Vec<_> = pending_clone.borrow_mut().drain(..).collect();
        if paths.is_empty() {
            return;
        }
        let Some(ui) = ui_weak.upgrade() else { return };
        let (raw_items, folder_label, _) = collect_entries_from_paths(&paths, true);
        if raw_items.is_empty() {
            return;
        }
        if !folder_label.is_empty() {
            ui.set_current_folder(SharedString::from(folder_label));
        }
        append_raw_items(
            &ui,
            &model_clone,
            raw_items,
            &all_clone,
            &active_clone,
            &ignore_clone,
            &obs_clone,
        );
    });
    // External drag-and-drop hook (debounced 80ms after last DroppedFile event)
    let drop_state: Arc<Mutex<(Vec<PathBuf>, Option<Instant>)>> =
        Arc::new(Mutex::new((Vec::new(), None)));
    let geom_state: Arc<Mutex<Option<(u32, u32, i32, i32, Instant)>>> = Arc::new(Mutex::new(None));

    let drop_for_winit = drop_state.clone();
    let geom_for_winit = geom_state.clone();
    ui.window().on_winit_window_event(move |window, event| {
        match event {
            winit::event::WindowEvent::DroppedFile(path) => {
                if let Ok(mut guard) = drop_for_winit.lock() {
                    guard.0.push(path.clone());
                    guard.1 = Some(Instant::now());
                }
            }
            winit::event::WindowEvent::Moved(_) | winit::event::WindowEvent::Resized(_) => {
                if WINDOW_VISIBLE.load(Ordering::SeqCst) {
                    let size = window.size();
                    let pos = window.position();
                    if size.width >= 200 && size.height >= 200 {
                        if let Ok(mut g) = geom_for_winit.lock() {
                            *g = Some((size.width, size.height, pos.x, pos.y, Instant::now()));
                        }
                    }
                }
            }

            _ => {}
        }
        i_slint_backend_winit::EventResult::Propagate
    });
    let ui_weak_drop = ui.as_weak();
    let drop_for_timer = drop_state.clone();
    let pending_for_timer = pending_drop_paths.clone();
    let all_for_timer = all_items.clone();
    let vis_for_drop = is_visible.clone();
    let drop_timer = slint::Timer::default();
    drop_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            let ready_paths = if let Ok(mut guard) = drop_for_timer.lock() {
                if !guard.0.is_empty()
                    && guard
                        .1
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(80))
                {
                    guard.1 = None;
                    Some(std::mem::take(&mut guard.0))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(paths) = ready_paths {
                if let Some(ui) = ui_weak_drop.upgrade() {
                    vis_for_drop.store(true, Ordering::SeqCst);
                    show_and_focus_window(&ui);
                    let count = paths.len() as i32;
                    *pending_for_timer.borrow_mut() = paths;
                    let is_empty = all_for_timer.borrow().is_empty();
                    if is_empty {
                        ui.invoke_drop_replace();
                    } else {
                        ui.set_dropped_count(count);
                        ui.set_show_drop_prompt(true);
                    }
                }
            }
            let ready_geom = if let Ok(mut g) = geom_state.lock() {
                if let Some((w, h, x, y, t)) = *g {
                    if t.elapsed() >= Duration::from_millis(250) {
                        *g = None;
                        Some((w, h, x, y))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((w, h, x, y)) = ready_geom {
                save_window_state(w, h, x, y);
            }
        },
    );

    // Ctrl+V Paste URL or file path(s) from clipboard -> triggers Open / Append prompt
    let ui_weak_paste = ui.as_weak();
    let pending_paste = pending_drop_paths.clone();
    let all_paste = all_items.clone();
    let vis_paste = is_visible.clone();
    ui.on_paste_clipboard(move || {
        let paths: Vec<PathBuf> = read_clipboard_entries()
            .into_iter()
            .map(clipboard_entry_to_path)
            .filter(|p| {
                let s = p.to_string_lossy();
                s.starts_with("http://") || s.starts_with("https://") || p.exists()
            })
            .collect();

        if paths.is_empty() {
            return;
        }
        if let Some(ui) = ui_weak_paste.upgrade() {
            vis_paste.store(true, Ordering::SeqCst);
            let count = paths.len() as i32;
            *pending_paste.borrow_mut() = paths;
            if all_paste.borrow().is_empty() {
                ui.invoke_drop_replace();
            } else {
                ui.set_dropped_count(count);
                ui.set_show_drop_prompt(true);
            }
        }
    });

    let ui_weak_clip_check = ui.as_weak();
    ui.on_check_clipboard_url(move || {
        let Some(ui) = ui_weak_clip_check.upgrade() else {
            return;
        };
        let has_url = read_clipboard_entries()
            .iter()
            .any(|entry| entry.starts_with("http://") || entry.starts_with("https://"));
        ui.set_has_clipboard_url(has_url);
    });

    // Menu -> Open URL... / Append URL...
    let ui_weak_url = ui.as_weak();
    let model_clone = media_model.clone();
    let all_url = all_items.clone();
    let active_url = active_path.clone();
    let ignore_url = ignore_self_loadlist.clone();
    let obs_url = observer_started.clone();
    ui.on_submit_url(move |raw_text, is_append| {
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            return;
        }
        let url = if trimmed.contains("://") {
            trimmed.to_string()
        } else {
            format!("https://{}", trimmed)
        };
        let Some(ui) = ui_weak_url.upgrade() else {
            return;
        };
        let entries = vec![(url.clone(), url)];
        if is_append {
            append_raw_items(
                &ui,
                &model_clone,
                entries,
                &all_url,
                &active_url,
                &ignore_url,
                &obs_url,
            );
        } else {
            replace_all_items(
                &ui,
                &model_clone,
                entries,
                "",
                &all_url,
                &active_url,
                &ignore_url,
                &obs_url,
                true,
            );
        }
    });

    kept_timers.borrow_mut().push(drop_timer);
    if auto_play_first {
        load_playlist_and_play(
            &ui,
            &media_model,
            0,
            &active_path,
            &ignore_self_loadlist,
            &observer_started,
            &all_items,
        );
    }
    let _ = &kept_timers;
    ui.show()?;
    slint::run_event_loop_until_quit()
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    use super::normalize_mpv_path;
    use super::{clipboard_entry_to_path, parse_mpv_playlist_response};
    use std::path::PathBuf;

    #[test]
    #[cfg(not(windows))]
    fn clipboard_file_url_decodes_escaped_path() {
        assert_eq!(
            clipboard_entry_to_path("file:///tmp/Track%20One.mkv".to_owned()),
            PathBuf::from("/tmp/Track One.mkv")
        );
    }

    #[test]
    #[cfg(not(windows))]
    fn mpv_file_url_normalization_decodes_escaped_path() {
        assert_eq!(
            normalize_mpv_path("file:///tmp/Track%20One.mkv"),
            "/tmp/Track One.mkv"
        );
    }

    #[cfg(windows)]
    #[test]
    fn clipboard_file_url_converts_windows_drive_path() {
        assert_eq!(
            clipboard_entry_to_path("file:///C:/Users/Test%20Name/video.mkv".to_owned()),
            PathBuf::from(r"C:\Users\Test Name\video.mkv")
        );
    }

    #[test]
    fn mpv_playlist_response_parses_json_with_whitespace() {
        let response = r#"{
            "data": [
                {
                    "filename": "C:\\Media\\Track One.mkv",
                    "title": "Track One",
                    "current": true
                }
            ],
            "request_id": 77,
            "error": "success"
        }"#;

        assert_eq!(
            parse_mpv_playlist_response(response, 77),
            Some((
                vec![("Track One".to_owned(), r"C:\Media\Track One.mkv".to_owned())],
                0
            ))
        );
        assert_eq!(parse_mpv_playlist_response(response, 78), None);
    }
}
