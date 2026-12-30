//! Sanitized External Music Site WebView Window + Automatic Download-to-Library Takeover
//! - Saves downloads into user-configurable download_dir (defaults to <music_dir>\我的音乐)
//! - Streams real-time download progress (downloaded MB, total MB via HEAD, %, speed MB/s)
//! - Auto-organizes downloaded tracks (universal filename parser + lofty tag/cover + duration-matched .lrc)

use crate::library;
use crate::lyrics;
use crate::store::{self, DownloadRecord};
use crate::AppState;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

static SITE_WIN_SEQ: AtomicU64 = AtomicU64::new(1);
static DL_SEQ: AtomicU64 = AtomicU64::new(1);

fn base_registrable_domain(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() >= 2 {
        format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]).to_lowercase()
    } else {
        host.to_lowercase()
    }
}

fn looks_like_audio_download(url: &Url, dest: &Path) -> bool {
    if library::is_audio_path(dest) {
        return true;
    }
    let path_low = url.path().to_lowercase();
    for ext in [
        ".flac", ".wav", ".ape", ".mp3", ".m4a", ".ogg", ".opus", ".aac", ".wv", ".dsf", ".dff",
        ".aiff",
    ] {
        if path_low.ends_with(ext) {
            return true;
        }
    }
    false
}

fn target_download_dir(state: &AppState) -> PathBuf {
    let ud = state.user_data.lock().unwrap();
    store::resolve_effective_download_dir(&ud)
}

pub fn close_all_site_windows(app: &AppHandle) {
    for (label, win) in app.webview_windows() {
        if label.starts_with("site-browser-") {
            let _ = win.destroy();
        }
    }
}

fn probe_partial_size(dest: &Path) -> u64 {
    // WebView2/Chromium writes either directly to dest or to `<dest>.crdownload` while streaming
    let cr = PathBuf::from(format!("{}.crdownload", dest.to_string_lossy()));
    if let Ok(m) = fs::metadata(&cr) {
        if m.len() > 0 {
            return m.len();
        }
    }
    if let Ok(m) = fs::metadata(dest) {
        return m.len();
    }
    0
}

pub fn open_sanitized_site_window(
    app: &AppHandle,
    site_name: String,
    raw_url: String,
) -> Result<String, String> {
    let parsed_url = Url::parse(&raw_url).map_err(|e| format!("网址格式无效: {}", e))?;
    let allowed_domain = parsed_url
        .host_str()
        .map(base_registrable_domain)
        .unwrap_or_default();

    close_all_site_windows(app);

    let seq = SITE_WIN_SEQ.fetch_add(1, Ordering::SeqCst);
    let label = format!("site-browser-{}", seq);
    let label_for_popup = label.clone();
    let app_for_popup = app.clone();
    let allowed_for_popup = allowed_domain.clone();
    let app_for_dl = app.clone();

    // Track active download cancellation flags keyed by destination path string
    let active_watchers: Arc<Mutex<HashMap<String, (String, Arc<AtomicBool>)>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let watchers_cb = Arc::clone(&active_watchers);

    let title = format!("润音 · 外站找歌 — {}（已开启广告拦截 & 自动入库）", site_name);

    WebviewWindowBuilder::new(app, &label, WebviewUrl::External(parsed_url))
        .title(&title)
        .inner_size(1180.0, 780.0)
        .center()
        .on_new_window(move |target_url, _features| {
            let host = target_url.host_str().unwrap_or("").to_lowercase();
            let same_domain = !allowed_for_popup.is_empty()
                && (host == allowed_for_popup
                    || host.ends_with(&format!(".{}", allowed_for_popup)));
            let is_direct_audio = {
                let p = target_url.path().to_lowercase();
                [".flac", ".wav", ".ape", ".mp3", ".m4a", ".ogg", ".opus"]
                    .iter()
                    .any(|e| p.ends_with(e))
            };

            if same_domain || is_direct_audio {
                if let Some(win) = app_for_popup.get_webview_window(&label_for_popup) {
                    let _ = win.navigate(target_url);
                }
                NewWindowResponse::Deny
            } else {
                let _ = app_for_popup.emit(
                    "site-popup-blocked",
                    serde_json::json!({ "url": target_url.as_str() }),
                );
                NewWindowResponse::Deny
            }
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url, destination } => {
                let state = app_for_dl.state::<AppState>();
                let dl_dir = target_download_dir(&state);
                let fname = destination
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("downloaded_music.flac")
                    .to_string();

                let is_audio = looks_like_audio_download(&url, destination)
                    || library::is_audio_path(Path::new(&fname));

                if is_audio {
                    let final_dest = library::unique_destination(&dl_dir, &fname);
                    let final_name = final_dest
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&fname)
                        .to_string();
                    *destination = final_dest.clone();

                    let dl_id = format!("dl-{}", DL_SEQ.fetch_add(1, Ordering::SeqCst));
                    let stop_flag = Arc::new(AtomicBool::new(false));
                    watchers_cb.lock().unwrap().insert(
                        final_dest.to_string_lossy().to_lowercase(),
                        (dl_id.clone(), Arc::clone(&stop_flag)),
                    );

                    let _ = app_for_dl.emit(
                        "download-started",
                        serde_json::json!({
                            "id": dl_id,
                            "filename": final_name,
                            "path": final_dest.to_string_lossy()
                        }),
                    );

                    // Spawn 250ms live download progress + Content-Length tracker
                    let app_prog = app_for_dl.clone();
                    let url_str = url.to_string();
                    let dest_watch = final_dest.clone();
                    let fname_watch = final_name.clone();
                    let dl_id_watch = dl_id.clone();

                    tauri::async_runtime::spawn(async move {
                        let total_bytes: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));
                        // Probe Content-Length asynchronously in parallel (non-blocking)
                        let tb_probe = Arc::clone(&total_bytes);
                        let u_probe = url_str.clone();
                        tauri::async_runtime::spawn(async move {
                            let client = lyrics::http_client();
                            if let Ok(resp) = client.head(&u_probe).send().await {
                                if let Some(cl) = resp.content_length() {
                                    tb_probe.store(cl, Ordering::Relaxed);
                                }
                            }
                        });

                        let mut last_bytes = 0u64;
                        let mut last_tick = Instant::now();
                        while !stop_flag.load(Ordering::Relaxed) {
                            let cur = probe_partial_size(&dest_watch);
                            let total = total_bytes.load(Ordering::Relaxed);
                            let dt = last_tick.elapsed().as_secs_f64().max(0.05);
                            let speed = if cur >= last_bytes {
                                ((cur - last_bytes) as f64 / dt) as u64
                            } else {
                                0
                            };
                            last_bytes = cur;
                            last_tick = Instant::now();

                            let pct = if total > 0 {
                                ((cur as f64 / total as f64) * 100.0).min(99.0).round() as u32
                            } else {
                                0
                            };

                            let _ = app_prog.emit(
                                "download-progress",
                                serde_json::json!({
                                    "id": dl_id_watch,
                                    "filename": fname_watch,
                                    "downloaded_bytes": cur,
                                    "total_bytes": total,
                                    "percent": pct,
                                    "speed_bps": speed,
                                    "stage": "downloading"
                                }),
                            );
                            tokio::time::sleep(Duration::from_millis(250)).await;
                        }
                    });
                }
                true
            }
            DownloadEvent::Finished {
                url: _,
                path,
                success,
            } => {
                if let Some(saved_path) = path {
                    let key = saved_path.to_string_lossy().to_lowercase();
                    let watcher_entry = watchers_cb.lock().unwrap().remove(&key);
                    let dl_id = if let Some((id, flag)) = watcher_entry {
                        flag.store(true, Ordering::SeqCst);
                        id
                    } else {
                        format!("dl-{}", DL_SEQ.fetch_add(1, Ordering::SeqCst))
                    };

                    if !success {
                        let _ = app_for_dl.emit(
                            "download-progress",
                            serde_json::json!({
                                "id": dl_id,
                                "filename": saved_path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
                                "downloaded_bytes": 0,
                                "total_bytes": 0,
                                "percent": 0,
                                "speed_bps": 0,
                                "stage": "failed"
                            }),
                        );
                        return true;
                    }

                    if library::is_audio_path(&saved_path) {
                        let app_bg = app_for_dl.clone();
                        tauri::async_runtime::spawn(async move {
                            let sz_bytes = fs::metadata(&saved_path).map(|m| m.len()).unwrap_or(0);
                            let fname_now = saved_path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_string();

                            let _ = app_bg.emit(
                                "download-progress",
                                serde_json::json!({
                                    "id": dl_id,
                                    "filename": fname_now,
                                    "downloaded_bytes": sz_bytes,
                                    "total_bytes": sz_bytes,
                                    "percent": 100,
                                    "speed_bps": 0,
                                    "stage": "organizing"
                                }),
                            );

                            let (auto_org, rename_flag) = {
                                let st = app_bg.state::<AppState>();
                                let ud = st.user_data.lock().unwrap();
                                (
                                    ud.settings.auto_organize_downloads,
                                    ud.settings.rename_on_organize,
                                )
                            };

                            let (final_path, artist, title, status_msg, dur_diff) = if auto_org {
                                let r = lyrics::organize_single_file(&saved_path, rename_flag).await;
                                let fp = PathBuf::from(&r.path);
                                let msg = if r.error.is_none() {
                                    "已自动修标、补封面并配好精准歌词".to_string()
                                } else {
                                    "已入库（整理跳过）".to_string()
                                };
                                (fp, r.artist, r.title, msg, r.dur_diff)
                            } else {
                                let meta = library::read_track_meta(&saved_path, None);
                                (
                                    saved_path.clone(),
                                    meta.as_ref().map(|m| m.artist.clone()).unwrap_or_default(),
                                    meta.as_ref().map(|m| m.title.clone()).unwrap_or_default(),
                                    "已直接保存到下载目录".to_string(),
                                    None,
                                )
                            };

                            let final_size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(sz_bytes);
                            let final_mb = ((final_size as f64 / 1_048_576.0) * 100.0).round() / 100.0;
                            let codec = library::read_track_meta(&final_path, None)
                                .map(|m| m.codec)
                                .unwrap_or_else(|| {
                                    final_path
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .unwrap_or("")
                                        .to_uppercase()
                                });

                            let rec = DownloadRecord {
                                filename: final_path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("")
                                    .to_string(),
                                path: final_path.to_string_lossy().to_string(),
                                artist,
                                title,
                                status: status_msg,
                                size_bytes: final_size,
                                size_mb: final_mb,
                                codec,
                                dur_diff,
                                timestamp: SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0),
                            };

                            {
                                let st = app_bg.state::<AppState>();
                                let mut scan_dirs = st.user_data.lock().unwrap().music_dirs.clone();
                                if let Some(parent) = final_path.parent() {
                                    let p_str = parent.to_string_lossy().to_string();
                                    let covered = scan_dirs.iter().any(|d| {
                                        p_str.to_lowercase().starts_with(&d.to_lowercase())
                                    });
                                    if !covered {
                                        scan_dirs.push(p_str.clone());
                                        let mut ud = st.user_data.lock().unwrap();
                                        ud.music_dirs.push(p_str);
                                        let _ = store::save_user_data(&st.data_dir, &ud);
                                    }
                                }
                                let fresh = library::scan_library(&st.data_dir, &scan_dirs);
                                *st.tracks.lock().unwrap() = fresh;
                                let mut hist = st.downloads.lock().unwrap();
                                hist.insert(0, rec.clone());
                                hist.truncate(80);
                                store::save_download_history(&st.data_dir, &hist);
                            }

                            let _ = app_bg.emit(
                                "download-progress",
                                serde_json::json!({
                                    "id": dl_id,
                                    "filename": rec.filename,
                                    "downloaded_bytes": final_size,
                                    "total_bytes": final_size,
                                    "percent": 100,
                                    "speed_bps": 0,
                                    "stage": "done"
                                }),
                            );
                            let _ = app_bg.emit("download-organized", &rec);
                        });
                    }
                }
                true
            }
            _ => true,
        })
        .build()
        .map_err(|e| format!("打开外站窗口失败: {}", e))?;

    Ok(label)
}
