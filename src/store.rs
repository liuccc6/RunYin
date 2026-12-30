use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSettings {
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default = "default_play_mode")]
    pub play_mode: String,
    #[serde(default)]
    pub last_track_id: String,
    /// "ask" | "tray" | "exit"
    #[serde(default = "default_close_behavior")]
    pub close_behavior: String,
    /// Empty string = system default WASAPI output device
    #[serde(default)]
    pub output_device: String,
    #[serde(default = "default_true")]
    pub global_shortcuts: bool,
    #[serde(default = "default_true")]
    pub auto_organize_downloads: bool,
    #[serde(default = "default_true")]
    pub rename_on_organize: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_lyrics_theme")]
    pub lyrics_theme: String,
    /// Played / sung karaoke sweep color (hex)
    #[serde(default = "default_lyrics_played_color")]
    pub lyrics_played_color: String,
    /// Unplayed / upcoming karaoke base color (hex)
    #[serde(default = "default_lyrics_unplayed_color")]
    pub lyrics_unplayed_color: String,
    /// true = progressive karaoke sweep, false = classic line highlight
    #[serde(default = "default_true")]
    pub lyrics_karaoke: bool,
    /// User-configurable folder where external site downloads are saved
    #[serde(default)]
    pub download_dir: String,
}

fn default_volume() -> f32 {
    0.85
}
fn default_play_mode() -> String {
    "order".to_string()
}
fn default_close_behavior() -> String {
    "ask".to_string()
}
fn default_true() -> bool {
    true
}
fn default_theme() -> String {
    "dark".to_string()
}
fn default_lyrics_theme() -> String {
    "coral".to_string()
}
fn default_lyrics_played_color() -> String {
    "#ff4d5a".to_string()
}
fn default_lyrics_unplayed_color() -> String {
    "#f1f5f9".to_string()
}

pub fn system_default_music_dir() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("Music");
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
        return p.to_string_lossy().to_string();
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Music").to_string_lossy().to_string();
    }
    ".".to_string()
}

pub fn resolve_effective_download_dir(ud: &UserData) -> PathBuf {
    if !ud.settings.download_dir.trim().is_empty() {
        let p = PathBuf::from(ud.settings.download_dir.trim());
        let _ = fs::create_dir_all(&p);
        return p;
    }
    let root = ud
        .music_dirs
        .first()
        .cloned()
        .unwrap_or_else(system_default_music_dir);
    let root_p = PathBuf::from(&root);
    let sub = root_p.join("我的音乐");
    if sub.is_dir() {
        return sub;
    }
    let _ = fs::create_dir_all(&root_p);
    root_p
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            volume: default_volume(),
            play_mode: default_play_mode(),
            last_track_id: String::new(),
            close_behavior: default_close_behavior(),
            output_device: String::new(),
            global_shortcuts: true,
            auto_organize_downloads: true,
            rename_on_organize: true,
            theme: default_theme(),
            lyrics_theme: default_lyrics_theme(),
            lyrics_played_color: default_lyrics_played_color(),
            lyrics_unplayed_color: default_lyrics_unplayed_color(),
            lyrics_karaoke: true,
            download_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(rename = "trackIds", default)]
    pub track_ids: Vec<String>,
    #[serde(rename = "createdAt", default)]
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserData {
    #[serde(default = "default_music_dirs")]
    pub music_dirs: Vec<String>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub settings: UserSettings,
}

fn default_music_dirs() -> Vec<String> {
    vec![system_default_music_dir()]
}

impl Default for UserData {
    fn default() -> Self {
        Self {
            music_dirs: default_music_dirs(),
            favorites: Vec::new(),
            playlists: Vec::new(),
            recent: Vec::new(),
            settings: UserSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalSite {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub filename: String,
    pub path: String,
    pub artist: String,
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub size_mb: f64,
    #[serde(default)]
    pub codec: String,
    pub dur_diff: Option<f64>,
    pub timestamp: u64,
}

pub fn resolve_data_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    let dir_str = exe_dir.to_string_lossy().to_lowercase();
    let is_dev_build = dir_str.ends_with(r"\target\debug")
        || dir_str.ends_with(r"\target\release")
        || dir_str.contains(r"\target\debug\deps")
        || dir_str.contains(r"\target\release\deps");

    let data_dir = if is_dev_build {
        let base = exe_dir
            .ancestors()
            .find(|a| a.join("Cargo.toml").exists())
            .map(|p| p.to_path_buf())
            .unwrap_or(exe_dir);
        base.join("data")
    } else {
        // Installed mode (Inno Setup creates installed.flag, or installed under Program Files / non-writable dir):
        // Store user data cleanly in %APPDATA%\RunYin so upgrades never wipe settings & UAC never blocks writes.
        let is_installed = exe_dir.join("installed.flag").exists()
            || dir_str.contains(r"\program files");
        let portable_dir = exe_dir.join("data");
        let portable_writable = if is_installed {
            false
        } else {
            fs::create_dir_all(&portable_dir).is_ok()
                && fs::write(portable_dir.join(".write_probe"), b"ok")
                    .map(|_| {
                        let _ = fs::remove_file(portable_dir.join(".write_probe"));
                        true
                    })
                    .unwrap_or(false)
        };

        if portable_writable {
            portable_dir
        } else if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("RunYin")
        } else {
            portable_dir
        }
    };

    let _ = fs::create_dir_all(data_dir.join("cache").join("covers"));
    data_dir
}

pub fn load_user_data(data_dir: &Path) -> UserData {
    let path = data_dir.join("user_data.json");
    if path.exists() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<UserData>(&raw) {
                if parsed.music_dirs.is_empty() {
                    parsed.music_dirs = default_music_dirs();
                }
                if parsed.settings.download_dir.trim().is_empty() {
                    let eff = resolve_effective_download_dir(&parsed);
                    parsed.settings.download_dir = eff.to_string_lossy().to_string();
                }
                return parsed;
            }
        }
    }

    let mut def = UserData::default();
    let eff = resolve_effective_download_dir(&def);
    def.settings.download_dir = eff.to_string_lossy().to_string();
    let _ = save_user_data(data_dir, &def);
    def
}

pub fn save_user_data(data_dir: &Path, data: &UserData) -> Result<(), String> {
    let _ = fs::create_dir_all(data_dir);
    let target = data_dir.join("user_data.json");
    let tmp = data_dir.join("user_data.json.tmp");
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn default_sites() -> Vec<ExternalSite> {
    vec![
        ExternalSite {
            id: "gdstudio".to_string(),
            name: "GD音乐台".to_string(),
            url: "https://music.gdstudio.xyz/".to_string(),
            note: "多源在线试听与无损下载（下载完成后自动入库并匹配精准歌词）".to_string(),
        },
        ExternalSite {
            id: "flacdownloader".to_string(),
            name: "FLAC Downloader".to_string(),
            url: "https://flacdownloader.com/".to_string(),
            note: "无损 FLAC 搜索与下载（内置广告弹窗拦截，下载后自动入库配词）".to_string(),
        },
    ]
}

pub fn load_sites(data_dir: &Path) -> Vec<ExternalSite> {
    let path = data_dir.join("sites.json");
    if path.exists() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(sites) = serde_json::from_str::<Vec<ExternalSite>>(&raw) {
                return sites;
            }
        }
    }
    let def = default_sites();
    let _ = save_sites(data_dir, &def);
    def
}

pub fn save_sites(data_dir: &Path, sites: &[ExternalSite]) -> Result<(), String> {
    let _ = fs::create_dir_all(data_dir);
    let target = data_dir.join("sites.json");
    let tmp = data_dir.join("sites.json.tmp");
    let json = serde_json::to_string_pretty(sites).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load_download_history(data_dir: &Path) -> Vec<DownloadRecord> {
    let path = data_dir.join("downloads.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut list) = serde_json::from_str::<Vec<DownloadRecord>>(&raw) {
            // Backfill size for older records if file still exists
            for rec in &mut list {
                if rec.size_bytes == 0 {
                    if let Ok(md) = fs::metadata(&rec.path) {
                        rec.size_bytes = md.len();
                        rec.size_mb = ((md.len() as f64 / 1_048_576.0) * 100.0).round() / 100.0;
                    }
                }
            }
            return list;
        }
    }
    Vec::new()
}

pub fn save_download_history(data_dir: &Path, history: &[DownloadRecord]) {
    let target = data_dir.join("downloads.json");
    if let Ok(json) = serde_json::to_string_pretty(history) {
        let _ = fs::write(target, json);
    }
}
