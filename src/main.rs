#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_engine;
mod library;
mod lyrics;
mod sites;
mod store;

use audio_engine::{AudioDeviceInfo, AudioEngine, PlaybackStatus};
use library::TrackMeta;
use lyrics::{LyricCandidate, OrganizeSummary, ParsedLyrics};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{DownloadRecord, ExternalSite, Playlist, UserData, UserSettings};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub struct AppState {
    pub data_dir: PathBuf,
    pub tracks: Mutex<Vec<TrackMeta>>,
    pub user_data: Mutex<UserData>,
    pub sites: Mutex<Vec<ExternalSite>>,
    pub downloads: Mutex<Vec<DownloadRecord>>,
    pub audio: Arc<AudioEngine>,
    pub desktop_lyrics_locked: Mutex<bool>,
    pub desktop_lyrics_payload: Mutex<DesktopLyricPayload>,
    pub organizing: Mutex<bool>,
}

fn default_true_payload() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DesktopLyricPayload {
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub current_line: String,
    pub next_line: String,
    pub locked: bool,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub played_color: String,
    #[serde(default)]
    pub unplayed_color: String,
    #[serde(default = "default_true_payload")]
    pub karaoke: bool,
    #[serde(default)]
    pub line_start: f64,
    #[serde(default)]
    pub line_end: f64,
    #[serde(default)]
    pub current_time: f64,
}

#[derive(Debug, Serialize)]
struct LibraryPayload {
    tracks: Vec<TrackMeta>,
    user_data: UserData,
    sites: Vec<ExternalSite>,
    downloads: Vec<DownloadRecord>,
    devices: Vec<AudioDeviceInfo>,
    active_device: String,
}

#[tauri::command]
fn get_library(rescan: Option<bool>, state: State<'_, AppState>) -> LibraryPayload {
    if rescan.unwrap_or(false) {
        let dirs = state.user_data.lock().unwrap().music_dirs.clone();
        let fresh = library::scan_library(&state.data_dir, &dirs);
        *state.tracks.lock().unwrap() = fresh;
    }
    let tracks = state.tracks.lock().unwrap().clone();
    let user_data = state.user_data.lock().unwrap().clone();
    let sites = state.sites.lock().unwrap().clone();
    let downloads = state.downloads.lock().unwrap().clone();
    let devices = AudioEngine::list_devices();
    let active_device = state.audio.status().device_name;
    LibraryPayload {
        tracks,
        user_data,
        sites,
        downloads,
        devices,
        active_device,
    }
}

#[tauri::command]
fn get_dominant_color(id: String, state: State<'_, AppState>) -> [u8; 3] {
    let path = {
        let tracks = state.tracks.lock().unwrap();
        tracks.iter().find(|t| t.id == id).map(|t| t.path.clone())
    };
    match path {
        Some(p) => library::get_dominant_color(&state.data_dir, &id, Path::new(&p)),
        None => [105, 92, 185],
    }
}

#[tauri::command]
fn audio_play_track(
    id: String,
    auto_play: Option<bool>,
    state: State<'_, AppState>,
) -> Result<PlaybackStatus, String> {
    let track = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| "歌曲不存在".to_string())?
    };

    let play_now = auto_play.unwrap_or(true);
    state.audio.play_track(
        track.id.clone(),
        track.path.clone(),
        track.duration,
        track.needs_ffmpeg,
        play_now,
    );

    if play_now {
        let mut ud = state.user_data.lock().unwrap();
        ud.recent.retain(|x| x != &track.id);
        ud.recent.insert(0, track.id.clone());
        ud.recent.truncate(80);
        ud.settings.last_track_id = track.id;
        let _ = store::save_user_data(&state.data_dir, &ud);
    }

    Ok(state.audio.status())
}

#[tauri::command]
fn audio_toggle_play(state: State<'_, AppState>) -> bool {
    state.audio.toggle_play()
}

#[tauri::command]
fn audio_pause(state: State<'_, AppState>) {
    state.audio.pause();
}

#[tauri::command]
fn audio_resume(state: State<'_, AppState>) {
    state.audio.resume();
}

#[tauri::command]
fn audio_seek(seconds: f64, state: State<'_, AppState>) {
    state.audio.seek(seconds);
}

#[tauri::command]
fn audio_set_volume(volume: f32, persist: Option<bool>, state: State<'_, AppState>) {
    state.audio.set_volume(volume);
    if persist.unwrap_or(false) {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings.volume = volume.clamp(0.0, 1.0);
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
}

#[tauri::command]
fn audio_set_mute(muted: bool, state: State<'_, AppState>) {
    state.audio.set_mute(muted);
}

#[tauri::command]
fn audio_list_devices() -> Vec<AudioDeviceInfo> {
    AudioEngine::list_devices()
}

#[tauri::command]
fn audio_set_device(device_name: String, state: State<'_, AppState>) -> String {
    state.audio.set_device(device_name.clone());
    let mut ud = state.user_data.lock().unwrap();
    ud.settings.output_device = device_name.clone();
    let _ = store::save_user_data(&state.data_dir, &ud);
    device_name
}

#[tauri::command]
fn get_lyrics(id: String, state: State<'_, AppState>) -> ParsedLyrics {
    let path = {
        let tracks = state.tracks.lock().unwrap();
        tracks.iter().find(|t| t.id == id).map(|t| t.path.clone())
    };
    match path {
        Some(p) => lyrics::parse_lrc_file(&Path::new(&p).with_extension("lrc")),
        None => ParsedLyrics {
            exists: false,
            offset_ms: 0,
            lines: Vec::new(),
            raw: String::new(),
        },
    }
}

#[tauri::command]
fn set_lyrics_offset(id: String, offset_ms: i64, state: State<'_, AppState>) -> Result<i64, String> {
    let path = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.path.clone())
            .ok_or_else(|| "歌曲不存在".to_string())?
    };
    lyrics::update_lrc_offset(&Path::new(&path).with_extension("lrc"), offset_ms)?;
    Ok(offset_ms)
}

#[tauri::command]
async fn search_lyrics_online(
    id: String,
    artist: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<Vec<LyricCandidate>, String> {
    let dur = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.duration)
            .unwrap_or(0.0)
    };
    Ok(lyrics::search_all_candidates(&artist, &title, dur).await)
}

#[tauri::command]
async fn preview_lyric_candidate(candidate: LyricCandidate) -> String {
    lyrics::fetch_lrc_for_candidate(&candidate).await
}

#[tauri::command]
async fn apply_lyric_candidate(
    id: String,
    candidate: LyricCandidate,
    state: State<'_, AppState>,
) -> Result<ParsedLyrics, String> {
    let track = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| "歌曲不存在".to_string())?
    };
    let raw = lyrics::fetch_lrc_for_candidate(&candidate).await;
    if raw.trim().is_empty() || !raw.contains('[') {
        return Err("该候选源没有返回有效的时间轴歌词".to_string());
    }
    let clean = lyrics::clean_lrc_text(&raw, &track.title, &track.artist, &track.album);
    let lrc_path = Path::new(&track.path).with_extension("lrc");
    std::fs::write(&lrc_path, clean).map_err(|e| e.to_string())?;
    {
        let mut tracks = state.tracks.lock().unwrap();
        if let Some(t) = tracks.iter_mut().find(|x| x.id == id) {
            t.has_lrc = true;
        }
    }
    Ok(lyrics::parse_lrc_file(&lrc_path))
}

#[tauri::command]
fn toggle_favorite(id: String, state: State<'_, AppState>) -> serde_json::Value {
    let mut ud = state.user_data.lock().unwrap();
    let is_fav = if let Some(pos) = ud.favorites.iter().position(|x| x == &id) {
        ud.favorites.remove(pos);
        false
    } else {
        ud.favorites.insert(0, id);
        true
    };
    let _ = store::save_user_data(&state.data_dir, &ud);
    serde_json::json!({ "is_favorite": is_fav, "favorites": ud.favorites })
}

#[derive(Debug, Deserialize)]
struct PlaylistCmd {
    action: String,
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "trackId")]
    track_id: Option<String>,
    #[serde(rename = "trackIds")]
    track_ids: Option<Vec<String>>,
}

#[tauri::command]
fn manage_playlists(cmd: PlaylistCmd, state: State<'_, AppState>) -> Vec<Playlist> {
    let mut ud = state.user_data.lock().unwrap();
    match cmd.action.as_str() {
        "create" => {
            let name = cmd
                .name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "新建歌单".to_string());
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            ud.playlists.push(Playlist {
                id: uuid::Uuid::new_v4().simple().to_string()[..10].to_string(),
                name,
                track_ids: cmd.track_ids.unwrap_or_default(),
                created_at: now,
            });
        }
        "rename" => {
            if let (Some(pid), Some(new_name)) = (cmd.id, cmd.name) {
                if let Some(pl) = ud.playlists.iter_mut().find(|p| p.id == pid) {
                    if !new_name.trim().is_empty() {
                        pl.name = new_name.trim().to_string();
                    }
                }
            }
        }
        "delete" => {
            if let Some(pid) = cmd.id {
                ud.playlists.retain(|p| p.id != pid);
            }
        }
        "add_track" => {
            if let (Some(pid), Some(tid)) = (cmd.id, cmd.track_id) {
                if let Some(pl) = ud.playlists.iter_mut().find(|p| p.id == pid) {
                    if !pl.track_ids.contains(&tid) {
                        pl.track_ids.push(tid);
                    }
                }
            }
        }
        "remove_track" => {
            if let (Some(pid), Some(tid)) = (cmd.id, cmd.track_id) {
                if let Some(pl) = ud.playlists.iter_mut().find(|p| p.id == pid) {
                    pl.track_ids.retain(|x| x != &tid);
                }
            }
        }
        _ => {}
    }
    let _ = store::save_user_data(&state.data_dir, &ud);
    ud.playlists.clone()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    settings: UserSettings,
    state: State<'_, AppState>,
) -> UserSettings {
    let gs_changed = {
        let ud = state.user_data.lock().unwrap();
        ud.settings.global_shortcuts != settings.global_shortcuts
    };
    {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings = settings.clone();
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    if gs_changed {
        sync_global_shortcuts(&app, settings.global_shortcuts);
    }
    settings
}

#[tauri::command]
fn update_music_dirs(dirs: Vec<String>, state: State<'_, AppState>) -> Vec<String> {
    let clean: Vec<String> = dirs
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let final_dirs = if clean.is_empty() {
        vec![store::system_default_music_dir()]
    } else {
        clean
    };
    {
        let mut ud = state.user_data.lock().unwrap();
        ud.music_dirs = final_dirs.clone();
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    let fresh = library::scan_library(&state.data_dir, &final_dirs);
    *state.tracks.lock().unwrap() = fresh;
    final_dirs
}

#[tauri::command]
fn set_download_dir(dir: String, state: State<'_, AppState>) -> Result<String, String> {
    let trimmed = dir.trim().to_string();
    if trimmed.is_empty() {
        return Err("下载目录不能为空".to_string());
    }
    let p = PathBuf::from(&trimmed);
    std::fs::create_dir_all(&p).map_err(|e| format!("无法创建目录: {}", e))?;
    {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings.download_dir = trimmed.clone();
        // Ensure download_dir is visible in library scan if not already a subfolder of music_dirs
        let covered = ud
            .music_dirs
            .iter()
            .any(|d| trimmed.to_lowercase().starts_with(&d.to_lowercase()));
        if !covered {
            ud.music_dirs.push(trimmed.clone());
        }
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    let dirs = state.user_data.lock().unwrap().music_dirs.clone();
    let fresh = library::scan_library(&state.data_dir, &dirs);
    *state.tracks.lock().unwrap() = fresh;
    Ok(trimmed)
}

#[tauri::command]
fn open_folder_in_explorer(dir: String) -> Result<(), String> {
    let p = PathBuf::from(dir.trim());
    let _ = std::fs::create_dir_all(&p);
    Command::new("explorer")
        .arg(&p)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn pick_folder(initial_dir: Option<String>) -> Option<String> {
    // Native Windows FolderBrowserDialog via hidden PowerShell STA thread
    let init = initial_dir.unwrap_or_default().replace('\'', "''");
    tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = '选择文件夹'; \
             $d.ShowNewFolderButton = $true; \
             if ('{init}' -and (Test-Path -LiteralPath '{init}')) {{ $d.SelectedPath = '{init}' }}; \
             if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Write-Output $d.SelectedPath }}"
        );
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-STA", "-Command", &ps]);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let out = cmd.output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    })
    .await
    .ok()
    .flatten()
}

#[derive(Debug, Deserialize)]
struct EditTrackReq {
    id: String,
    title: String,
    artist: String,
    album: String,
    rename_file: bool,
    cover_base64: Option<String>,
}

#[tauri::command]
async fn edit_track_metadata(
    req: EditTrackReq,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let track = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == req.id)
            .cloned()
            .ok_or_else(|| "找不到该歌曲".to_string())?
    };

    let new_title = req.title.trim().to_string();
    let new_artist = req.artist.trim().to_string();
    let new_album = req.album.trim().to_string();
    if new_title.is_empty() {
        return Err("歌名不能为空".to_string());
    }

    let old_path = PathBuf::from(&track.path);
    let old_low = track.path.to_lowercase();
    let cur_status = state.audio.status();
    let is_active = state.audio.current_path().to_lowercase() == old_low;
    let was_playing = is_active && cur_status.playing;
    let resume_pos = cur_status.current_time;

    if is_active {
        state.audio.stop();
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    let cov_jpeg = if let Some(b64_raw) = req.cover_base64.as_deref() {
        let pure = b64_raw.split(',').last().unwrap_or(b64_raw).trim();
        if !pure.is_empty() {
            use base64::Engine;
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(pure)
                .map_err(|e| format!("封面图片解码失败: {}", e))?;
            Some(
                library::normalize_cover_jpeg(&decoded)
                    .ok_or_else(|| "无法解析所选图片格式（支持 JPG/PNG/WebP）".to_string())?,
            )
        } else {
            None
        }
    } else {
        None
    };

    library::write_audio_metadata(
        &old_path,
        &new_title,
        &new_artist,
        &new_album,
        cov_jpeg.as_deref(),
    )
    .map_err(|e| format!("写入音频标签失败: {}", e))?;

    let mut final_path = old_path.clone();
    let mut renamed = false;
    if req.rename_file {
        let safe_ti = library::sanitize_filename_part(&new_title);
        let safe_ar = library::sanitize_filename_part(&new_artist);
        let new_name = if !safe_ar.is_empty() && safe_ar != "未知艺术家" {
            format!("{} - {}{}", safe_ar, safe_ti, track.ext)
        } else {
            format!("{}{}", safe_ti, track.ext)
        };
        if let Some(parent) = old_path.parent() {
            let target = parent.join(&new_name);
            if target.to_string_lossy().to_lowercase() != old_low {
                if target.exists() {
                    return Err(format!("目标文件名已存在：{}", new_name));
                }
                let old_lrc = old_path.with_extension("lrc");
                std::fs::rename(&old_path, &target)
                    .map_err(|e| format!("重命名音频文件失败: {}", e))?;
                if old_lrc.exists() {
                    let new_lrc = target.with_extension("lrc");
                    if !new_lrc.exists() {
                        let _ = std::fs::rename(old_lrc, new_lrc);
                    }
                }
                final_path = target;
                renamed = true;
            }
        }
    }

    let old_tid = track.id.clone();
    let new_tid = library::track_id_for(&final_path);
    if cov_jpeg.is_some() || renamed {
        library::invalidate_cover_cache(&state.data_dir, &old_tid);
        library::invalidate_cover_cache(&state.data_dir, &new_tid);
    }

    if new_tid != old_tid {
        let mut ud = state.user_data.lock().unwrap();
        for x in &mut ud.favorites {
            if *x == old_tid {
                *x = new_tid.clone();
            }
        }
        for x in &mut ud.recent {
            if *x == old_tid {
                *x = new_tid.clone();
            }
        }
        for pl in &mut ud.playlists {
            for x in &mut pl.track_ids {
                if *x == old_tid {
                    *x = new_tid.clone();
                }
            }
        }
        if ud.settings.last_track_id == old_tid {
            ud.settings.last_track_id = new_tid.clone();
        }
        let _ = store::save_user_data(&state.data_dir, &ud);
    }

    {
        let mut hist = state.downloads.lock().unwrap();
        let mut changed = false;
        for d in hist.iter_mut() {
            if d.path.to_lowercase() == old_low {
                d.path = final_path.to_string_lossy().to_string();
                d.filename = final_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&d.filename)
                    .to_string();
                d.title = new_title.clone();
                d.artist = new_artist.clone();
                changed = true;
            }
        }
        if changed {
            store::save_download_history(&state.data_dir, &hist);
        }
    }

    let dirs = state.user_data.lock().unwrap().music_dirs.clone();
    let fresh = library::scan_library(&state.data_dir, &dirs);
    let updated = fresh
        .iter()
        .find(|t| t.id == new_tid)
        .cloned()
        .or_else(|| library::read_track_meta(&final_path, None));
    *state.tracks.lock().unwrap() = fresh;

    if is_active {
        if let Some(ref tr) = updated {
            state.audio.play_track(
                tr.id.clone(),
                tr.path.clone(),
                tr.duration,
                tr.needs_ffmpeg,
                was_playing,
            );
            if resume_pos > 0.5 {
                state.audio.seek(resume_pos);
            }
        }
    }

    Ok(serde_json::json!({
        "ok": true,
        "old_id": old_tid,
        "new_id": new_tid,
        "renamed": renamed,
        "cover_updated": cov_jpeg.is_some(),
        "track": updated
    }))
}

#[tauri::command]
async fn delete_local_track(
    path: String,
    delete_file: bool,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let target = PathBuf::from(&path);
    let target_low = path.to_lowercase();

    // If this track is currently playing, stop engine first to release Windows file handle!
    if state.audio.current_path().to_lowercase() == target_low {
        state.audio.stop();
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    let mut freed_bytes = 0u64;
    if delete_file {
        if target.exists() {
            freed_bytes = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
            std::fs::remove_file(&target).map_err(|e| format!("删除音频文件失败: {}", e))?;
        }
        let lrc = target.with_extension("lrc");
        if lrc.exists() {
            let _ = std::fs::remove_file(&lrc);
        }
    }

    let tid = library::track_id_for(&target);
    {
        let mut hist = state.downloads.lock().unwrap();
        hist.retain(|d| d.path.to_lowercase() != target_low);
        store::save_download_history(&state.data_dir, &hist);
    }
    if delete_file {
        {
            let mut ud = state.user_data.lock().unwrap();
            ud.favorites.retain(|x| x != &tid);
            ud.recent.retain(|x| x != &tid);
            for pl in &mut ud.playlists {
                pl.track_ids.retain(|x| x != &tid);
            }
            let _ = store::save_user_data(&state.data_dir, &ud);
        }
        let dirs = state.user_data.lock().unwrap().music_dirs.clone();
        let fresh = library::scan_library(&state.data_dir, &dirs);
        *state.tracks.lock().unwrap() = fresh;
    }

    Ok(serde_json::json!({
        "ok": true,
        "deleted_id": tid,
        "freed_mb": ((freed_bytes as f64 / 1_048_576.0) * 100.0).round() / 100.0,
        "downloads": state.downloads.lock().unwrap().clone()
    }))
}

#[tauri::command]
fn manage_sites(
    action: String,
    site: Option<ExternalSite>,
    id: Option<String>,
    state: State<'_, AppState>,
) -> Vec<ExternalSite> {
    let mut list = state.sites.lock().unwrap();
    match action.as_str() {
        "add" => {
            if let Some(mut s) = site {
                if s.id.trim().is_empty() {
                    s.id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
                }
                if !s.url.starts_with("http://") && !s.url.starts_with("https://") {
                    s.url = format!("https://{}", s.url);
                }
                list.push(s);
            }
        }
        "update" => {
            if let Some(s) = site {
                if let Some(item) = list.iter_mut().find(|x| x.id == s.id) {
                    *item = s;
                }
            }
        }
        "delete" => {
            if let Some(sid) = id {
                list.retain(|x| x.id != sid);
            }
        }
        "reset" => {
            *list = store::default_sites();
        }
        _ => {}
    }
    let _ = store::save_sites(&state.data_dir, &list);
    list.clone()
}

#[tauri::command]
async fn open_site_window(app: AppHandle, name: String, url: String) -> Result<String, String> {
    // MUST be async fn on Windows Tauri v2 so WebviewWindowBuilder::build() never deadlocks UI thread!
    sites::open_sanitized_site_window(&app, name, url)
}

#[tauri::command]
fn open_in_system_browser(url: String) -> Result<(), String> {
    Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn reveal_in_explorer(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let path = {
        let tracks = state.tracks.lock().unwrap();
        tracks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.path.clone())
            .ok_or_else(|| "文件不存在".to_string())?
    };
    Command::new("explorer")
        .args(["/select,", &path])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn organize_library_now(
    app: AppHandle,
    rename_files: bool,
    state: State<'_, AppState>,
) -> Result<OrganizeSummary, String> {
    {
        let mut busy = state.organizing.lock().unwrap();
        if *busy {
            return Err("正在整理曲库中，请稍候".to_string());
        }
        *busy = true;
    }

    let dirs = state.user_data.lock().unwrap().music_dirs.clone();
    let tracks = library::scan_library(&state.data_dir, &dirs);
    let todo: Vec<TrackMeta> = tracks
        .into_iter()
        .filter(|t| lyrics::needs_organize(t, rename_files))
        .collect();

    let total = todo.len();
    let mut fixed = 0usize;
    let mut failed = 0usize;
    let mut details = Vec::new();

    for (idx, tr) in todo.iter().enumerate() {
        let _ = app.emit(
            "organize-progress",
            serde_json::json!({ "done": idx, "total": total, "current": tr.filename }),
        );
        let res = lyrics::organize_single_file(Path::new(&tr.path), rename_files).await;
        if res.error.is_none() {
            fixed += 1;
        } else {
            failed += 1;
        }
        details.push(res);
    }

    let fresh = library::scan_library(&state.data_dir, &dirs);
    *state.tracks.lock().unwrap() = fresh;
    *state.organizing.lock().unwrap() = false;

    let _ = app.emit(
        "organize-progress",
        serde_json::json!({ "done": total, "total": total, "current": "完成" }),
    );

    Ok(OrganizeSummary {
        scanned_todo: total,
        fixed,
        failed,
        details,
    })
}

#[tauri::command]
fn confirm_close_action(
    app: AppHandle,
    action: String,
    remember: bool,
    state: State<'_, AppState>,
) {
    if remember && (action == "tray" || action == "exit") {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings.close_behavior = action.clone();
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    if action == "tray" {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
    } else if action == "exit" {
        state.audio.stop();
        if let Some(w) = app.get_webview_window("desktop-lyrics") {
            let _ = w.destroy();
        }
        sites::close_all_site_windows(&app);
        app.exit(0);
    }
}

#[tauri::command]
async fn toggle_desktop_lyrics(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    // MUST be async fn on Windows Tauri v2 so WebviewWindowBuilder::build() never deadlocks UI thread!
    if let Some(win) = app.get_webview_window("desktop-lyrics") {
        let _ = win.destroy();
        *state.desktop_lyrics_locked.lock().unwrap() = false;
        let _ = app.emit(
            "desktop-lyrics-status",
            serde_json::json!({ "open": false, "locked": false }),
        );
        return Ok(false);
    }

    let win = WebviewWindowBuilder::new(
        &app,
        "desktop-lyrics",
        WebviewUrl::App("desktop-lyrics.html".into()),
    )
    .title("润音 · 桌面歌词")
    .inner_size(860.0, 140.0)
    .decorations(false)
    .transparent(true)
    .background_color(tauri::window::Color(0, 0, 0, 0))
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(true)
    .shadow(false)
    .build()
    .map_err(|e| e.to_string())?;

    if let Ok(Some(mon)) = win.primary_monitor() {
        let sz = mon.size();
        let scale = mon.scale_factor();
        let sw = sz.width as f64 / scale;
        let sh = sz.height as f64 / scale;
        let x = ((sw - 860.0) / 2.0).max(0.0);
        let y = (sh - 196.0).max(0.0);
        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
    }

    let _ = app.emit(
        "desktop-lyrics-status",
        serde_json::json!({ "open": true, "locked": false }),
    );
    Ok(true)
}

#[tauri::command]
async fn set_desktop_lyrics_locked(
    app: AppHandle,
    locked: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    *state.desktop_lyrics_locked.lock().unwrap() = locked;
    if let Some(win) = app.get_webview_window("desktop-lyrics") {
        win.set_ignore_cursor_events(locked)
            .map_err(|e| e.to_string())?;
    }
    let _ = app.emit(
        "desktop-lyrics-status",
        serde_json::json!({ "open": app.get_webview_window("desktop-lyrics").is_some(), "locked": locked }),
    );
    Ok(locked)
}

#[tauri::command]
fn push_desktop_lyrics(
    app: AppHandle,
    mut payload: DesktopLyricPayload,
    state: State<'_, AppState>,
) {
    payload.locked = *state.desktop_lyrics_locked.lock().unwrap();
    {
        let ud = state.user_data.lock().unwrap();
        if payload.theme.is_empty() {
            payload.theme = ud.settings.lyrics_theme.clone();
        }
        if payload.played_color.is_empty() {
            payload.played_color = ud.settings.lyrics_played_color.clone();
        }
        if payload.unplayed_color.is_empty() {
            payload.unplayed_color = ud.settings.lyrics_unplayed_color.clone();
        }
    }
    *state.desktop_lyrics_payload.lock().unwrap() = payload.clone();
    if let Some(win) = app.get_webview_window("desktop-lyrics") {
        let _ = win.emit("desktop-lyrics-update", &payload);
    }
}

#[tauri::command]
fn set_lyrics_theme(app: AppHandle, theme: String, state: State<'_, AppState>) -> String {
    let (played, unplayed) = match theme.as_str() {
        "sky" => ("#38bdf8", "#e2e8f0"),
        "emerald" => ("#10b981", "#e6f4ee"),
        "gold" => ("#fbbf24", "#f5ecd7"),
        "sakura" => ("#f472b6", "#fff1f2"),
        "cyber" => ("#c084fc", "#a5f3fc"),
        _ => ("#ff4d5a", "#f1f5f9"),
    };
    {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings.lyrics_theme = theme.clone();
        ud.settings.lyrics_played_color = played.to_string();
        ud.settings.lyrics_unplayed_color = unplayed.to_string();
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    let payload = {
        let mut p = state.desktop_lyrics_payload.lock().unwrap();
        p.theme = theme.clone();
        p.played_color = played.to_string();
        p.unplayed_color = unplayed.to_string();
        p.clone()
    };
    if let Some(win) = app.get_webview_window("desktop-lyrics") {
        let _ = win.emit("desktop-lyrics-update", &payload);
    }
    let _ = app.emit(
        "lyrics-style-changed",
        serde_json::json!({
            "theme": theme,
            "played_color": played,
            "unplayed_color": unplayed,
        }),
    );
    theme
}

#[tauri::command]
fn set_lyrics_style(
    app: AppHandle,
    theme: String,
    played_color: String,
    unplayed_color: String,
    karaoke: bool,
    state: State<'_, AppState>,
) -> serde_json::Value {
    {
        let mut ud = state.user_data.lock().unwrap();
        ud.settings.lyrics_theme = theme.clone();
        ud.settings.lyrics_played_color = played_color.clone();
        ud.settings.lyrics_unplayed_color = unplayed_color.clone();
        ud.settings.lyrics_karaoke = karaoke;
        let _ = store::save_user_data(&state.data_dir, &ud);
    }
    let payload = {
        let mut p = state.desktop_lyrics_payload.lock().unwrap();
        p.theme = theme.clone();
        p.played_color = played_color.clone();
        p.unplayed_color = unplayed_color.clone();
        p.karaoke = karaoke;
        p.clone()
    };
    if let Some(win) = app.get_webview_window("desktop-lyrics") {
        let _ = win.emit("desktop-lyrics-update", &payload);
    }
    let res = serde_json::json!({
        "theme": theme,
        "played_color": played_color,
        "unplayed_color": unplayed_color,
        "karaoke": karaoke
    });
    let _ = app.emit("lyrics-style-changed", &res);
    res
}

#[tauri::command]
fn window_minimize(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.minimize();
    }
}

#[tauri::command]
fn window_toggle_maximize(app: AppHandle) -> bool {
    if let Some(w) = app.get_webview_window("main") {
        let is_max = w.is_maximized().unwrap_or(false);
        if is_max {
            let _ = w.unmaximize();
            return false;
        } else {
            let _ = w.maximize();
            return true;
        }
    }
    false
}

#[tauri::command]
fn window_close_request(app: AppHandle, state: State<'_, AppState>) {
    let behavior = state.user_data.lock().unwrap().settings.close_behavior.clone();
    match behavior.as_str() {
        "tray" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        "exit" => {
            state.audio.stop();
            if let Some(w) = app.get_webview_window("desktop-lyrics") {
                let _ = w.destroy();
            }
            sites::close_all_site_windows(&app);
            app.exit(0);
        }
        _ => {
            let _ = app.emit("app-close-requested", ());
        }
    }
}

#[tauri::command]
fn get_desktop_lyrics_state(state: State<'_, AppState>) -> DesktopLyricPayload {
    state.desktop_lyrics_payload.lock().unwrap().clone()
}

#[tauri::command]
fn remote_control(app: AppHandle, cmd: String) {
    let _ = app.emit("remote-control", serde_json::json!({ "cmd": cmd }));
}

fn sync_global_shortcuts(app: &AppHandle, enable: bool) {
    let _ = app.global_shortcut().unregister_all();
    if !enable {
        return;
    }
    let shortcuts = [
        ("MediaPlayPause", "toggle"),
        ("MediaTrackNext", "next"),
        ("MediaTrackPrevious", "prev"),
        ("Ctrl+Alt+Space", "toggle"),
        ("Ctrl+Alt+Left", "prev"),
        ("Ctrl+Alt+Right", "next"),
        ("Ctrl+Alt+L", "desktop_lyrics"),
    ];
    for (sc, action) in shortcuts {
        let act = action.to_string();
        let _ = app.global_shortcut().on_shortcut(sc, move |handle, _s, ev| {
            if ev.state == ShortcutState::Pressed {
                let _ = handle.emit("remote-control", serde_json::json!({ "cmd": act }));
            }
        });
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn setup_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let i_show = MenuItem::with_id(app, "show", "显示润音主窗口", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let i_play = MenuItem::with_id(app, "play_pause", "播放 / 暂停", true, None::<&str>)?;
    let i_prev = MenuItem::with_id(app, "prev", "上一首", true, None::<&str>)?;
    let i_next = MenuItem::with_id(app, "next", "下一首", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let i_lrc = MenuItem::with_id(app, "desktop_lyrics", "显示 / 隐藏桌面歌词", true, None::<&str>)?;
    let i_unlock = MenuItem::with_id(app, "unlock_lyrics", "解锁桌面歌词（允许拖动）", true, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let i_quit = MenuItem::with_id(app, "quit", "彻底退出润音", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &i_show, &sep1, &i_play, &i_prev, &i_next, &sep2, &i_lrc, &i_unlock, &sep3, &i_quit,
        ],
    )?;

    let icon_bytes = include_bytes!("../icons/icon.png");
    let icon = tauri::image::Image::from_bytes(icon_bytes)?;

    TrayIconBuilder::with_id("runyin-tray")
        .icon(icon)
        .tooltip("润音 · RunYin 无损音乐")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "play_pause" => {
                let _ = app.emit("remote-control", serde_json::json!({ "cmd": "toggle" }));
            }
            "prev" => {
                let _ = app.emit("remote-control", serde_json::json!({ "cmd": "prev" }));
            }
            "next" => {
                let _ = app.emit("remote-control", serde_json::json!({ "cmd": "next" }));
            }
            "desktop_lyrics" => {
                let _ = app.emit("remote-control", serde_json::json!({ "cmd": "desktop_lyrics" }));
            }
            "unlock_lyrics" => {
                let st = app.state::<AppState>();
                *st.desktop_lyrics_locked.lock().unwrap() = false;
                if let Some(w) = app.get_webview_window("desktop-lyrics") {
                    let _ = w.set_ignore_cursor_events(false);
                }
                let _ = app.emit(
                    "desktop-lyrics-status",
                    serde_json::json!({ "open": app.get_webview_window("desktop-lyrics").is_some(), "locked": false }),
                );
            }
            "quit" => {
                let st = app.state::<AppState>();
                st.audio.stop();
                if let Some(w) = app.get_webview_window("desktop-lyrics") {
                    let _ = w.destroy();
                }
                sites::close_all_site_windows(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

fn main() {
    let data_dir = store::resolve_data_dir();
    let user_data = store::load_user_data(&data_dir);
    let sites_list = store::load_sites(&data_dir);
    let downloads = store::load_download_history(&data_dir);
    let tracks = library::scan_library(&data_dir, &user_data.music_dirs);

    let audio = Arc::new(AudioEngine::new(
        user_data.settings.volume,
        user_data.settings.output_device.clone(),
    ));
    let initial_gs = user_data.settings.global_shortcuts;

    let app_state = AppState {
        data_dir,
        tracks: Mutex::new(tracks),
        user_data: Mutex::new(user_data),
        sites: Mutex::new(sites_list),
        downloads: Mutex::new(downloads),
        audio: Arc::clone(&audio),
        desktop_lyrics_locked: Mutex::new(false),
        desktop_lyrics_payload: Mutex::new(DesktopLyricPayload::default()),
        organizing: Mutex::new(false),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(app_state)
        .register_uri_scheme_protocol("cover", |ctx, req| {
            let app = ctx.app_handle();
            let raw_path = req.uri().path().trim_start_matches('/');
            let (tid, thumb) = if let Some(stripped) = raw_path.strip_suffix("_sm") {
                (stripped, true)
            } else {
                (raw_path, false)
            };
            let st = app.state::<AppState>();
            let audio_path = {
                let tracks = st.tracks.lock().unwrap();
                tracks.iter().find(|t| t.id == tid).map(|t| t.path.clone())
            };
            if let Some(ap) = audio_path {
                if let Some(bytes) =
                    library::get_or_build_cover(&st.data_dir, tid, Path::new(&ap), thumb)
                {
                    return tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", "image/jpeg")
                        .header("Cache-Control", "public, max-age=86400")
                        .body(bytes)
                        .unwrap();
                }
            }
            tauri::http::Response::builder()
                .status(404)
                .body(Vec::new())
                .unwrap()
        })
        .setup(move |app| {
            setup_tray(app.handle())?;
            sync_global_shortcuts(app.handle(), initial_gs);

            // Spawn 100ms playback tick broadcaster
            let handle = app.handle().clone();
            let audio_tick = Arc::clone(&audio);
            std::thread::Builder::new()
                .name("runyin-tick".to_string())
                .spawn(move || loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let st = audio_tick.status();
                    let _ = handle.emit("playback-tick", &st);
                    if st.ended {
                        let _ = handle.emit("track-ended", &st.track_id);
                    }
                })
                .ok();

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let app = window.app_handle();
                    let behavior = {
                        let st = app.state::<AppState>();
                        let b = st.user_data.lock().unwrap().settings.close_behavior.clone();
                        b
                    };
                    match behavior.as_str() {
                        "tray" => {
                            let _ = window.hide();
                        }
                        "exit" => {
                            let st = app.state::<AppState>();
                            st.audio.stop();
                            if let Some(w) = app.get_webview_window("desktop-lyrics") {
                                let _ = w.destroy();
                            }
                            sites::close_all_site_windows(app);
                            app.exit(0);
                        }
                        _ => {
                            let _ = window.emit("app-close-requested", ());
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_library,
            get_dominant_color,
            audio_play_track,
            audio_toggle_play,
            audio_pause,
            audio_resume,
            audio_seek,
            audio_set_volume,
            audio_set_mute,
            audio_list_devices,
            audio_set_device,
            get_lyrics,
            set_lyrics_offset,
            search_lyrics_online,
            preview_lyric_candidate,
            apply_lyric_candidate,
            toggle_favorite,
            manage_playlists,
            update_settings,
            update_music_dirs,
            set_download_dir,
            open_folder_in_explorer,
            pick_folder,
            edit_track_metadata,
            delete_local_track,
            manage_sites,
            open_site_window,
            open_in_system_browser,
            reveal_in_explorer,
            organize_library_now,
            confirm_close_action,
            toggle_desktop_lyrics,
            set_desktop_lyrics_locked,
            push_desktop_lyrics,
            set_lyrics_theme,
            set_lyrics_style,
            window_minimize,
            window_toggle_maximize,
            window_close_request,
            get_desktop_lyrics_state,
            remote_control,
        ])
        .run(tauri::generate_context!())
        .expect("error while running RunYin");
}
