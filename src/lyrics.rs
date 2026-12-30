use crate::library::{self, t2s, TrackMeta};
use base64::Engine;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedLyrics {
    pub exists: bool,
    pub offset_ms: i64,
    pub lines: Vec<LyricLine>,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricCandidate {
    pub source: String,
    pub id: String,
    #[serde(default)]
    pub accesskey: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub cover_url: String,
    pub score: f64,
    pub dur_diff: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeItemResult {
    pub orig: String,
    pub final_name: String,
    pub path: String,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub dur_diff: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeSummary {
    pub scanned_todo: usize,
    pub fixed: usize,
    pub failed: usize,
    pub details: Vec<OrganizeItemResult>,
}

pub fn http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36")
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub fn decode_html(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

pub fn strip_parens(s: &str) -> String {
    let re = Regex::new(r"\s*[\(（][^\)）]*[\)）]\s*").unwrap();
    re.replace_all(s, " ").trim().to_string()
}

pub fn norm_str(s: &str) -> String {
    let s = t2s(s).to_lowercase();
    let re1 = Regex::new(r"\(.*?\)|（.*?）|\[.*?\]|《.*?》").unwrap();
    let s = re1.replace_all(&s, "");
    s.chars()
        .filter(|c| c.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(c))
        .collect()
}

pub fn parse_lrc_file(lrc_path: &Path) -> ParsedLyrics {
    if !lrc_path.exists() {
        return ParsedLyrics {
            exists: false,
            offset_ms: 0,
            lines: Vec::new(),
            raw: String::new(),
        };
    }
    let raw_bytes = match fs::read(lrc_path) {
        Ok(b) => b,
        Err(_) => {
            return ParsedLyrics {
                exists: false,
                offset_ms: 0,
                lines: Vec::new(),
                raw: String::new(),
            };
        }
    };
    let raw = String::from_utf8_lossy(&raw_bytes)
        .trim_start_matches('\u{feff}')
        .to_string();

    let re_off = Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\s*\]").unwrap();
    let offset_ms = re_off
        .captures(&raw)
        .and_then(|c| c[1].parse::<i64>().ok())
        .unwrap_or(0);

    let re_tag = Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap();
    let re_word = Regex::new(r"<\d{1,3}:\d{2}(?:[.:]\d{1,3})?>").unwrap();

    let mut lines = Vec::new();
    for row in raw.lines() {
        let trimmed = row.trim();
        if trimmed.is_empty() {
            continue;
        }
        let matches: Vec<_> = re_tag.captures_iter(trimmed).collect();
        if matches.is_empty() {
            continue;
        }
        let text_raw = re_tag.replace_all(trimmed, "");
        let clean = re_word.replace_all(&text_raw, "").trim().to_string();
        if clean.is_empty() {
            continue;
        }
        for cap in matches {
            let mm: f64 = cap[1].parse().unwrap_or(0.0);
            let ss: f64 = cap[2].parse().unwrap_or(0.0);
            let frac: f64 = cap
                .get(3)
                .map(|m| {
                    let s = m.as_str();
                    let padded = format!("{:0<3}", s);
                    padded[..3].parse::<f64>().unwrap_or(0.0) / 1000.0
                })
                .unwrap_or(0.0);
            let t = ((mm * 60.0 + ss + frac) * 1000.0).round() / 1000.0;
            lines.push(LyricLine {
                time: t,
                text: clean.clone(),
            });
        }
    }
    lines.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));

    ParsedLyrics {
        exists: true,
        offset_ms,
        lines,
        raw,
    }
}

pub fn update_lrc_offset(lrc_path: &Path, new_offset_ms: i64) -> Result<(), String> {
    if !lrc_path.exists() {
        return Err("未找到本地歌词文件".to_string());
    }
    let raw = fs::read_to_string(lrc_path).map_err(|e| e.to_string())?;
    let re_off = Regex::new(r"(?i)\[offset:\s*[+-]?\d+\s*\]").unwrap();
    let updated = if re_off.is_match(&raw) {
        re_off
            .replace(&raw, format!("[offset:{}]", new_offset_ms))
            .to_string()
    } else {
        format!("[offset:{}]\n{}", new_offset_ms, raw)
    };
    fs::write(lrc_path, updated).map_err(|e| e.to_string())
}

pub fn clean_lrc_text(raw: &str, title: &str, artist: &str, album: &str) -> String {
    let text = decode_html(raw.trim_start_matches('\u{feff}'))
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let re_junk =
        Regex::new(r"(?i)^\[(id|hash|sign|qq|total|manualoffset|kana|language|ch|by):").unwrap();
    let re_ti = Regex::new(r"(?i)^\[ti:").unwrap();
    let re_ar = Regex::new(r"(?i)^\[ar:").unwrap();
    let re_al = Regex::new(r"(?i)^\[al:").unwrap();

    let mut out = Vec::new();
    let (mut has_ti, mut has_ar, mut has_al) = (false, false, false);
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || re_junk.is_match(l) {
            continue;
        }
        if l.starts_with('{') && l.contains("\"t\":") {
            continue;
        }
        if re_ti.is_match(l) {
            out.push(if !title.is_empty() {
                format!("[ti:{}]", title)
            } else {
                l.to_string()
            });
            has_ti = true;
            continue;
        }
        if re_ar.is_match(l) {
            out.push(if !artist.is_empty() {
                format!("[ar:{}]", artist)
            } else {
                l.to_string()
            });
            has_ar = true;
            continue;
        }
        if re_al.is_match(l) {
            out.push(if !album.is_empty() {
                format!("[al:{}]", album)
            } else {
                l.to_string()
            });
            has_al = true;
            continue;
        }
        out.push(l.to_string());
    }

    let mut header = Vec::new();
    if !has_ti && !title.is_empty() {
        header.push(format!("[ti:{}]", title));
    }
    if !has_ar && !artist.is_empty() {
        header.push(format!("[ar:{}]", artist));
    }
    if !has_al && !album.is_empty() {
        header.push(format!("[al:{}]", album));
    }
    header.extend(out);
    format!("{}\n", header.join("\n"))
}

pub fn validate_lrc(raw: &str, target_dur: f64) -> bool {
    let re_tag = Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap();
    let mut times = Vec::new();
    let mut line_cnt = 0usize;
    for row in raw.lines() {
        let caps: Vec<_> = re_tag.captures_iter(row).collect();
        let content = re_tag.replace_all(row, "").trim().to_string();
        if !caps.is_empty() && !content.is_empty() {
            line_cnt += 1;
            for c in caps {
                let mm: f64 = c[1].parse().unwrap_or(0.0);
                let ss: f64 = c[2].parse().unwrap_or(0.0);
                times.push(mm * 60.0 + ss);
            }
        }
    }
    if line_cnt < 3 || times.is_empty() {
        return false;
    }
    let max_t = times.into_iter().fold(0.0f64, f64::max);
    if target_dur > 60.0 && (max_t > target_dur + 20.0 || max_t < target_dur * 0.25) {
        return false;
    }
    true
}

pub fn score_candidate(
    cand: &LyricCandidate,
    seed_artist: &str,
    seed_title: &str,
    target_dur: f64,
) -> f64 {
    let s_ti = norm_str(seed_title);
    let c_ti = norm_str(&cand.title);
    let mut score = 0.0;

    if c_ti == s_ti && !s_ti.is_empty() {
        score += 50.0;
    } else if !s_ti.is_empty() && (c_ti.contains(&s_ti) || s_ti.contains(&c_ti)) {
        score += 30.0;
    } else {
        return -999.0;
    }

    let re_ar_split = Regex::new(r"[、/&,，\s]+").unwrap();
    let s_ars: Vec<String> = re_ar_split
        .split(seed_artist)
        .map(norm_str)
        .filter(|x| !x.is_empty())
        .collect();
    let c_ars: Vec<String> = re_ar_split
        .split(&cand.artist)
        .map(norm_str)
        .filter(|x| !x.is_empty())
        .collect();

    if !s_ars.is_empty() {
        let hit = s_ars
            .iter()
            .any(|sa| c_ars.iter().any(|ca| ca.contains(sa) || sa.contains(ca)));
        score += if hit { 40.0 } else { -35.0 };
    }

    let low_c = cand.title.to_lowercase();
    let low_s = seed_title.to_lowercase();
    for bad in [
        "dj",
        "remix",
        "伴奏",
        "铃声",
        "片段",
        "翻唱",
        "cover",
        "纯音乐",
        "3d环绕",
    ] {
        if low_c.contains(bad) && !low_s.contains(bad) {
            score -= 60.0;
        }
    }

    let want_live = low_s.contains("live") || low_s.contains("现场") || low_s.contains("演唱会");
    let is_live = low_c.contains("live") || low_c.contains("现场") || low_c.contains("演唱会");
    if want_live && is_live {
        score += 20.0;
    } else if !want_live && is_live {
        score -= 22.0;
    }

    if cand.duration > 0.0 && target_dur > 0.0 {
        let diff = (cand.duration - target_dur).abs();
        if diff <= 1.2 {
            score += 70.0;
        } else if diff <= 2.5 {
            score += 55.0;
        } else if diff <= 5.0 {
            score += 35.0;
        } else if diff <= 10.0 {
            score += 10.0;
        } else if diff <= 25.0 {
            score -= 20.0;
        } else {
            score -= 50.0;
        }
    }

    score
}

async fn search_kugou(client: &Client, artist: &str, title: &str, target_dur: f64) -> Vec<LyricCandidate> {
    let base = strip_parens(title);
    let q_title = if base.is_empty() { title } else { &base };
    let ar_main = artist.split(&['、', '/', '&', ',', '，'][..]).next().unwrap_or("").trim();
    let kw = if ar_main.is_empty() {
        q_title.to_string()
    } else {
        format!("{}-{}", ar_main, q_title)
    };
    let dur_param = if target_dur > 0.0 {
        format!("&duration={}", (target_dur * 1000.0).round() as u64)
    } else {
        String::new()
    };
    let url = format!(
        "http://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={}{}&hash=",
        urlencoding::encode(&kw),
        dur_param
    );
    let mut out = Vec::new();
    if let Ok(resp) = client.get(&url).send().await {
        if let Ok(val) = resp.json::<serde_json::Value>().await {
            if let Some(arr) = val.get("candidates").and_then(|v| v.as_array()) {
                for c in arr {
                    if c.get("language").and_then(|v| v.as_str()) == Some("伴奏") {
                        continue;
                    }
                    let id = c.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let key = c.get("accesskey").and_then(|v| v.as_str()).unwrap_or("");
                    if id.is_empty() || key.is_empty() {
                        continue;
                    }
                    out.push(LyricCandidate {
                        source: "kugou".to_string(),
                        id: id.to_string(),
                        accesskey: key.to_string(),
                        title: t2s(c.get("song").and_then(|v| v.as_str()).unwrap_or("")),
                        artist: t2s(c.get("singer").and_then(|v| v.as_str()).unwrap_or("")),
                        album: String::new(),
                        duration: c.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
                        cover_url: String::new(),
                        score: 0.0,
                        dur_diff: None,
                    });
                }
            }
        }
    }
    out
}

async fn search_qq(client: &Client, artist: &str, title: &str) -> Vec<LyricCandidate> {
    let base = strip_parens(title);
    let q_title = if base.is_empty() { title } else { &base };
    let ar_main = artist.split(&['、', '/', '&', ',', '，'][..]).next().unwrap_or("").trim();
    let kw = format!("{} {}", ar_main, q_title).trim().to_string();
    let url = format!(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?p=1&n=12&w={}&format=json",
        urlencoding::encode(&kw)
    );
    let mut out = Vec::new();
    if let Ok(resp) = client
        .get(&url)
        .header("Referer", "https://y.qq.com")
        .send()
        .await
    {
        if let Ok(val) = resp.json::<serde_json::Value>().await {
            if let Some(arr) = val
                .pointer("/data/song/list")
                .and_then(|v| v.as_array())
            {
                for s in arr {
                    let mid = s.get("songmid").and_then(|v| v.as_str()).unwrap_or("");
                    if mid.is_empty() {
                        continue;
                    }
                    let singers = s
                        .get("singer")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                                .map(t2s)
                                .collect::<Vec<_>>()
                                .join("、")
                        })
                        .unwrap_or_default();
                    let albummid = s.get("albummid").and_then(|v| v.as_str()).unwrap_or("");
                    let cover_url = if !albummid.is_empty() {
                        format!(
                            "https://y.gtimg.cn/music/photo_new/T002R800x800M000{}.jpg",
                            albummid
                        )
                    } else {
                        String::new()
                    };
                    out.push(LyricCandidate {
                        source: "qq".to_string(),
                        id: mid.to_string(),
                        accesskey: String::new(),
                        title: t2s(s.get("songname").and_then(|v| v.as_str()).unwrap_or("")),
                        artist: singers,
                        album: t2s(s.get("albumname").and_then(|v| v.as_str()).unwrap_or("")),
                        duration: s.get("interval").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        cover_url,
                        score: 0.0,
                        dur_diff: None,
                    });
                }
            }
        }
    }
    out
}

async fn search_netease(client: &Client, artist: &str, title: &str) -> Vec<LyricCandidate> {
    let base = strip_parens(title);
    let q_title = if base.is_empty() { title } else { &base };
    let ar_main = artist.split(&['、', '/', '&', ',', '，'][..]).next().unwrap_or("").trim();
    let kw = format!("{} {}", ar_main, q_title).trim().to_string();
    let url = format!(
        "https://music.163.com/api/cloudsearch/pc?s={}&type=1&limit=10",
        urlencoding::encode(&kw)
    );
    let mut out = Vec::new();
    if let Ok(resp) = client
        .get(&url)
        .header("Referer", "https://music.163.com")
        .send()
        .await
    {
        if let Ok(val) = resp.json::<serde_json::Value>().await {
            if let Some(arr) = val.pointer("/result/songs").and_then(|v| v.as_array()) {
                for s in arr {
                    let id = s.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                    if id == 0 {
                        continue;
                    }
                    let singers = s
                        .get("ar")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                                .map(t2s)
                                .collect::<Vec<_>>()
                                .join("、")
                        })
                        .unwrap_or_default();
                    let pic = s
                        .pointer("/al/picUrl")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let cover_url = if !pic.is_empty() {
                        format!("{}?param=600y600", pic)
                    } else {
                        String::new()
                    };
                    out.push(LyricCandidate {
                        source: "netease".to_string(),
                        id: id.to_string(),
                        accesskey: String::new(),
                        title: t2s(s.get("name").and_then(|v| v.as_str()).unwrap_or("")),
                        artist: singers,
                        album: t2s(
                            s.pointer("/al/name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(""),
                        ),
                        duration: s.get("dt").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
                        cover_url,
                        score: 0.0,
                        dur_diff: None,
                    });
                }
            }
        }
    }
    out
}

pub async fn search_all_candidates(
    artist: &str,
    title: &str,
    target_dur: f64,
) -> Vec<LyricCandidate> {
    let client = http_client();
    let (kg, qq, ne) = tokio::join!(
        search_kugou(&client, artist, title, target_dur),
        search_qq(&client, artist, title),
        search_netease(&client, artist, title),
    );
    let mut all = Vec::new();
    all.extend(kg);
    all.extend(qq);
    all.extend(ne);

    for c in &mut all {
        c.score = (score_candidate(c, artist, title, target_dur) * 10.0).round() / 10.0;
        if target_dur > 0.0 && c.duration > 0.0 {
            c.dur_diff = Some(((c.duration - target_dur).abs() * 100.0).round() / 100.0);
        }
    }
    all.retain(|c| c.score > -100.0);
    all.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    all.truncate(15);
    all
}

pub async fn fetch_lrc_for_candidate(cand: &LyricCandidate) -> String {
    let client = http_client();
    match cand.source.as_str() {
        "kugou" => {
            let url = format!(
                "http://lyrics.kugou.com/download?ver=1&client=pc&id={}&accesskey={}&fmt=lrc&charset=utf8",
                cand.id, cand.accesskey
            );
            if let Ok(resp) = client.get(&url).send().await {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(b64) = val.get("content").and_then(|v| v.as_str()) {
                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                            return String::from_utf8_lossy(&bytes).to_string();
                        }
                    }
                }
            }
        }
        "qq" => {
            let url = format!(
                "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=1&g_tk=5381",
                cand.id
            );
            if let Ok(resp) = client
                .get(&url)
                .header("Referer", "https://y.qq.com")
                .send()
                .await
            {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if val.get("code").and_then(|v| v.as_i64()) == Some(0) {
                        if let Some(lrc) = val.get("lyric").and_then(|v| v.as_str()) {
                            return decode_html(lrc);
                        }
                    }
                }
            }
        }
        "netease" => {
            let url = format!(
                "https://music.163.com/api/song/lyric?os=pc&id={}&lv=-1&tv=-1",
                cand.id
            );
            if let Ok(resp) = client
                .get(&url)
                .header("Referer", "https://music.163.com")
                .send()
                .await
            {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(lrc) = val.pointer("/lrc/lyric").and_then(|v| v.as_str()) {
                        return lrc.to_string();
                    }
                }
            }
        }
        _ => {}
    }
    String::new()
}

async fn download_cover(client: &Client, url: &str) -> Option<Vec<u8>> {
    if url.is_empty() {
        return None;
    }
    let mut req = client.get(url);
    if url.contains("gtimg.cn") {
        req = req.header("Referer", "https://y.qq.com");
    } else if url.contains("126.net") {
        req = req.header("Referer", "https://music.163.com");
    }
    let bytes = req.send().await.ok()?.bytes().await.ok()?;
    library::normalize_cover_jpeg(&bytes)
}

/// Automatically clean tags, embed cover, optionally rename, and save duration-matched .lrc for one file
pub async fn organize_single_file(path: &Path, rename_file: bool) -> OrganizeItemResult {
    let orig_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    let meta = match library::read_track_meta(path, None) {
        Some(m) => m,
        None => {
            return OrganizeItemResult {
                orig: orig_name,
                final_name: String::new(),
                path: path.to_string_lossy().to_string(),
                artist: String::new(),
                title: String::new(),
                album: String::new(),
                dur_diff: None,
                error: Some("无法读取音频文件信息".to_string()),
            };
        }
    };

    let parsed_fn = library::parse_complex_filename(&orig_name);
    let mut artist = if meta.artist == "未知艺术家" {
        String::new()
    } else {
        meta.artist.clone()
    };
    let mut title = meta.title.clone();
    let mut album = if meta.album == "单曲" {
        String::new()
    } else {
        meta.album.clone()
    };

    let mut used_filename_parse = false;
    if artist.is_empty() || title.is_empty() {
        used_filename_parse = true;
        if artist.is_empty() {
            artist = parsed_fn.artist.clone();
        }
        if title.is_empty() {
            title = parsed_fn.title.clone();
        }
    }

    // Bidirectional smart disambiguation: when filename is an untagged "A - B" pair,
    // test BOTH (artist=A, title=B) and (artist=B, title=A) concurrently against duration-scored APIs!
    let mut cands = search_all_candidates(&artist, &title, meta.duration).await;
    let best_fwd = cands.first().map(|c| c.score).unwrap_or(-999.0);
    if used_filename_parse && parsed_fn.ambiguous_pair && !artist.is_empty() && !title.is_empty() && best_fwd < 95.0 {
        let rev_cands = search_all_candidates(&title, &artist, meta.duration).await;
        let best_rev = rev_cands.first().map(|c| c.score).unwrap_or(-999.0);
        if best_rev > best_fwd + 15.0 {
            std::mem::swap(&mut artist, &mut title);
            cands = rev_cands;
        }
    }

    let mut cover_url = String::new();
    for c in cands.iter().take(6) {
        if c.score >= 25.0 {
            if artist.is_empty() && !c.artist.is_empty() {
                artist = c.artist.clone();
            }
            if title.is_empty() && !c.title.is_empty() {
                title = c.title.clone();
            }
            if album.is_empty() && !c.album.is_empty() {
                album = c.album.clone();
            }
            if cover_url.is_empty() && !c.cover_url.is_empty() {
                cover_url = c.cover_url.clone();
            }
        }
    }

    if artist.is_empty() {
        artist = "未知艺术家".to_string();
    }
    if title.is_empty() {
        title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&orig_name)
            .to_string();
    }

    let client = http_client();
    let cov_bytes = if !meta.has_cover && !cover_url.is_empty() {
        download_cover(&client, &cover_url).await
    } else {
        None
    };

    let _ = library::write_audio_metadata(path, &title, &artist, &album, cov_bytes.as_deref());

    let mut final_path: PathBuf = path.to_path_buf();
    if rename_file && artist != "未知艺术家" {
        let safe_ar = library::sanitize_filename_part(&artist);
        let safe_ti = library::sanitize_filename_part(&title);
        let new_name = format!("{} - {}{}", safe_ar, safe_ti, meta.ext);
        if let Some(parent) = path.parent() {
            let target = parent.join(&new_name);
            if target.to_string_lossy().to_lowercase() != path.to_string_lossy().to_lowercase()
                && !target.exists()
            {
                let old_lrc = path.with_extension("lrc");
                if fs::rename(path, &target).is_ok() {
                    if old_lrc.exists() {
                        let new_lrc = target.with_extension("lrc");
                        if !new_lrc.exists() {
                            let _ = fs::rename(old_lrc, new_lrc);
                        }
                    }
                    final_path = target;
                }
            }
        }
    }

    let lrc_path = final_path.with_extension("lrc");
    let mut dur_diff = None;
    let has_good_lrc = fs::metadata(&lrc_path).map(|m| m.len() > 40).unwrap_or(false);
    if !has_good_lrc {
        for c in cands.iter().take(8) {
            if c.score < 20.0 {
                break;
            }
            let raw = fetch_lrc_for_candidate(c).await;
            if validate_lrc(&raw, meta.duration) {
                let clean = clean_lrc_text(&raw, &title, &artist, &album);
                let _ = fs::write(&lrc_path, clean);
                dur_diff = c.dur_diff;
                break;
            }
        }
    }

    OrganizeItemResult {
        orig: orig_name,
        final_name: final_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string(),
        path: final_path.to_string_lossy().to_string(),
        artist,
        title,
        album,
        dur_diff,
        error: None,
    }
}

pub fn needs_organize(track: &TrackMeta, rename_files: bool) -> bool {
    let re_num = Regex::new(r"^\d+[\.\s]").unwrap();
    let messy = re_num.is_match(&track.filename)
        || track.filename.contains("微信")
        || track.filename.contains("Q群");
    track.artist == "未知艺术家"
        || track.album == "单曲"
        || !track.has_cover
        || !track.has_lrc
        || (rename_files && messy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lrc_parse_and_duration_scoring() {
        let sample = "[ti:测试]\n[offset:500]\n[00:12.50]第一句歌词\n[00:18.25]第二句歌词\n[00:25.00]第三句歌词\n";
        let tmp = std::env::temp_dir().join("runyin_test_lrc.lrc");
        fs::write(&tmp, sample).unwrap();
        let parsed = parse_lrc_file(&tmp);
        assert!(parsed.exists);
        assert_eq!(parsed.offset_ms, 500);
        assert_eq!(parsed.lines.len(), 3);
        assert!((parsed.lines[0].time - 12.5).abs() < 0.01);

        update_lrc_offset(&tmp, -300).unwrap();
        let parsed2 = parse_lrc_file(&tmp);
        assert_eq!(parsed2.offset_ms, -300);
        let _ = fs::remove_file(&tmp);

        let exact = LyricCandidate {
            source: "kugou".into(), id: "1".into(), accesskey: "".into(),
            title: "稻香".into(), artist: "周杰伦".into(), album: "魔杰座".into(),
            duration: 223.5, cover_url: "".into(), score: 0.0, dur_diff: None,
        };
        let wrong_live = LyricCandidate {
            source: "qq".into(), id: "2".into(), accesskey: "".into(),
            title: "稻香 (Live)".into(), artist: "周杰伦".into(), album: "".into(),
            duration: 167.0, cover_url: "".into(), score: 0.0, dur_diff: None,
        };
        assert!(score_candidate(&exact, "周杰伦", "稻香", 223.45) > score_candidate(&wrong_live, "周杰伦", "稻香", 223.45) + 100.0);
    }
}
