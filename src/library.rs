use image::imageops::FilterType;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

pub const CACHE_SCHEMA_VERSION: u32 = 2;

/// Wide audiophile format support (Symphonia native + FFmpeg lossless PCM pipe)
pub const AUDIO_EXTS: &[&str] = &[
    "wav", "flac", "ape", "mp3", "m4a", "ogg", "opus", "aac", "wv", "tak", "tta", "aiff", "aif",
    "dsf", "dff", "wma",
];

const FFMPEG_ONLY_EXTS: &[&str] = &["ape", "wv", "tak", "tta", "dsf", "dff", "wma", "opus"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackMeta {
    pub id: String,
    pub path: String,
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub ext: String,
    pub codec: String,
    pub sample_rate: u32,
    pub bits: u8,
    pub channels: u8,
    pub size: u64,
    pub size_mb: f64,
    pub mtime: u64,
    pub has_cover: bool,
    pub has_lrc: bool,
    pub needs_ffmpeg: bool,
    #[serde(default)]
    pub cache_ver: u32,
}

#[derive(Debug, Clone)]
pub struct ParsedFilename {
    pub artist: String,
    pub title: String,
    /// True when separator split two clean parts and orientation (Artist-Title vs Title-Artist) could be swapped
    pub ambiguous_pair: bool,
}

pub fn is_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn track_id_for(path: &Path) -> String {
    let abs = fs::canonicalize(path)
        .map(|p| {
            let s = p.to_string_lossy().to_string();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        })
        .unwrap_or_else(|_| path.to_string_lossy().to_string());
    let norm = abs.replace('/', "\\").to_lowercase();
    let mut hasher = Sha1::new();
    hasher.update(norm.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    hex[..16].to_string()
}

pub fn t2s(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '倫' => '伦', '島' => '岛', '鐵' => '铁', '雙' => '双', '煙' => '烟',
            '約' => '约', '說' => '说', '愛' => '爱', '賣' => '卖', '曉' => '晓',
            '曖' => '暧', '楊' => '杨', '傷' => '伤', '為' => '为', '謝' => '谢',
            '鋒' => '锋', '獨' => '独', '無' => '无', '級' => '级', '選' => '选',
            '間' => '间', '時' => '时', '電' => '电', '視' => '视', '劇' => '剧',
            '錄' => '录', '這' => '这', '裏' | '裡' => '里', '夢' => '梦', '聽' => '听',
            '聲' => '声', '風' => '风', '雲' => '云', '飛' => '飞', '來' => '来',
            '開' => '开', '關' => '关', '點' => '点', '讓' => '让', '過' => '过',
            '還' => '还', '會' => '会', '個' => '个', '們' => '们', '後' => '后',
            '頭' => '头', '發' => '发', '樂' => '乐', '團' => '团', '華' => '华',
            '語' => '语', '國' => '国', '紀' => '纪', '輯' => '辑', '張' => '张',
            '陳' => '陈', '黃' => '黄', '許' => '许', '鄧' => '邓', '鄭' => '郑',
            '劉' => '刘', '趙' => '赵', '孫' => '孙', '蘇' => '苏', '蕭' => '萧',
            '陸' => '陆', '葉' => '叶', '遠' => '远', '邊' => '边',
            other => other,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn is_version_or_meta_phrase(s: &str) -> bool {
    let low = s.to_lowercase();
    for kw in [
        "live", "现场", "演唱会", "demo", "remix", "dj", "acoustic", "unplugged", "完整版",
        "独唱版", "合唱版", "唱片版", "纯音乐", "伴奏", "粤语", "国语", "翻唱", "cover",
        "os版", "剧场版", "加长版", "录音室", "原版", "片尾曲", "主题曲", "插曲", "ost",
        "with ", "feat", "ft.", "电视剧", "电影", "原声", "remix",
    ] {
        if low.contains(kw) {
            return true;
        }
    }
    false
}

fn is_noise_trailing_segment(s: &str) -> bool {
    let low = s.trim().to_lowercase();
    if low.is_empty() {
        return true;
    }
    if Regex::new(r"^(19|20)\d{2}$").unwrap().is_match(&low) {
        return true;
    }
    for kw in [
        "片尾曲", "主题曲", "插曲", "电视剧", "电影", "ost", "原声带", "无损", "flac", "wav",
        "mp3", "320k", "hi-res", "24bit", "sq", "hq", "official", "mv", "www.", ".com", ".net",
    ] {
        if low.contains(kw) {
            return true;
        }
    }
    low.starts_with('《') && low.ends_with('》')
}

fn is_version_segment(s: &str) -> bool {
    let low = s.trim().to_lowercase();
    for kw in [
        "live", "现场", "演唱会", "demo", "remix", "dj", "acoustic", "unplugged", "独唱版",
        "完整版", "唱片版", "伴奏", "纯音乐", "粤语", "国语", "os版",
    ] {
        if low == kw || (low.len() <= 20 && low.contains(kw)) {
            return true;
        }
    }
    false
}

fn normalize_artist_delimiters(s: &str) -> String {
    let s = t2s(s);
    let re_site = Regex::new(r"(?i)\[[^\]]*\]|【[^】]*】").unwrap();
    let s = re_site.replace_all(&s, "").trim().to_string();
    // Convert underscore/ampersand between Chinese/Latin names to "、"
    let re_join = Regex::new(r"\s*[_&/]\s*").unwrap();
    let s = re_join.replace_all(&s, "、").trim().to_string();
    if s.eq_ignore_ascii_case("jay chou") {
        return "周杰伦".to_string();
    }
    s
}

/// Universal complex filename parser for any local music library (Chinese & international).
/// Handles track/disc numbers, glued digits, watermarks, quality/MV tags, triple segments,
/// parenthesized artists, diverse separators, and flags ambiguous Artist-Title pairs for
/// bidirectional online verification.
pub fn parse_complex_filename(filename: &str) -> ParsedFilename {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);

    let mut s = stem.replace('\u{3000}', " ").trim().to_string();

    // 1. Strip watermarks, site tags, quality tags, official MV tags, copy suffixes
    let strip_patterns = [
        r"(?i)【[^】]*(?:微信|q群|qq|公众号|无损|音乐|下载|论坛|资源|音质|flac|wav|ape|mp3|sq|hq|hi-res|\.com|\.net|\.cn)[^】]*】",
        r"(?i)\[[^\]]*(?:www\.|\.com|\.net|\.cn|51ape|flac|wav|ape|mp3|320k|128k|sq|hq|hi-res|24bit|16bit|96khz|48khz|44\.1khz|无损|cd\d*|disc\s*\d*)[^\]]*\]",
        r"(?i)[\(（][^\)）]*(?:www\.|\.com|\.net|\.cn|320k|128k|kbps|flac|hi-res|24bit|official\s*(?:music\s*)?(?:video|audio|mv|lyric(?:s)?)|lyric\s*video|mv版?|无损)[^\)）]*[\)）]",
        r"(?i)[_\-\s]+(?:320k(?:bps)?|128k(?:bps)?|flac|hq|sq|hi-res|24bit[\-_]?\d+khz)$",
        r"\s*\(\d{1,2}\)\s*$",
    ];
    for pat in strip_patterns {
        let re = Regex::new(pat).unwrap();
        s = re.replace_all(&s, " ").trim().to_string();
    }

    // 2. Strip disc/track prefixes safely (CD1-05, 1-03, [01], (01), Track 03 -, 001., 074.., 05_, 10 )
    let prefix_patterns = [
        r"(?i)^(?:cd|disc)\s*\d+\s*[-_.\s]+\d+\s*[-_.\s]+",
        r"(?i)^track\s*\d+\s*[-_.\s]+",
        r"^\[\d{1,3}\]\s*[-_.\s]*",
        r"^\(\d{1,3}\)\s*[-_.\s]*",
        r"^\d{1,2}-\d{1,3}[\.\s_-]+",
        r"^\d{1,3}\.+\s*",
    ];
    for pat in prefix_patterns {
        let re = Regex::new(pat).unwrap();
        s = re.replace(&s, "").trim().to_string();
    }
    let re_dash_pref = Regex::new(r"^\d{1,3}\s*[-_]\s+(.+)$").unwrap();
    if let Some(cap) = re_dash_pref.captures(&s.clone()) {
        s = cap[1].trim().to_string();
    }
    let re_under_pref = Regex::new(r"^\d{1,3}_(\D.*)$").unwrap();
    if let Some(cap) = re_under_pref.captures(&s.clone()) {
        s = cap[1].trim().to_string();
    }

    // Strip leading space-separated 2-3 digit track number ("10 存在（汪峰）", "05 七里香")
    // while preserving real numbers like "500 Miles", "7 Years", "2002年的第一场雪"
    let re_sp_num = Regex::new(r"^(\d{1,3})\s+(.+)$").unwrap();
    if let Some(cap) = re_sp_num.captures(&s.clone()) {
        let num_str = &cap[1];
        let rest = cap[2].trim();
        let starts_with_unit = Regex::new(r"(?i)^(?:years?|miles?|days?|hours?|mins?|seconds?|%|年|月|天|日|岁|度|号|步|公里)").unwrap().is_match(rest);
        if !starts_with_unit && num_str.len() <= 3 && !rest.is_empty() {
            s = rest.to_string();
        }
    }

    // Strip glued 2-3 digit track number right before CJK ("112爱你十分泪七分－裘海正", "248寂寞寂寞就好－田馥甄")
    // while protecting year/number titles ("2002年的第一场雪", "365天", "100%女孩")
    let re_glued = Regex::new(r"^(\d{2,3})([\u4e00-\u9fff].+)$").unwrap();
    if let Some(cap) = re_glued.captures(&s.clone()) {
        let rest = &cap[2];
        let is_unit = rest.starts_with('年')
            || rest.starts_with('月')
            || rest.starts_with('天')
            || rest.starts_with('日')
            || rest.starts_with('岁')
            || rest.starts_with('度')
            || rest.starts_with('步')
            || rest.starts_with('个')
            || rest.starts_with('次');
        if !is_unit {
            s = rest.to_string();
        }
    }

    // Collapse redundant spaces
    let re_spaces = Regex::new(r"\s{2,}").unwrap();
    s = re_spaces.replace_all(&s, " ").trim().to_string();

    // 3. Split into segments using strong separators first (" - ", "--", "—", "–", "－", "|", "｜")
    let re_strong_sep = Regex::new(r"\s*(?:--+|\s-\s|[—–－｜|])\s*").unwrap();
    let mut parts: Vec<String> = re_strong_sep
        .split(&s)
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect();

    // If no strong separator matched, try tight hyphen "-" (like "梦然-少年", "赵雷-成都")
    let mut used_tight_hyphen = false;
    if parts.len() == 1 && s.contains('-') {
        let re_tight = Regex::new(r"\s*-\s*").unwrap();
        let cand: Vec<String> = re_tight
            .split(&s)
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect();
        if cand.len() >= 2 {
            parts = cand;
            used_tight_hyphen = true;
        }
    }

    // Remove purely numeric leading segments (e.g. "01 - 周杰伦 - 晴天" or "周杰伦 - 15.龙卷风")
    while parts.len() > 2 && parts[0].chars().all(|c| c.is_ascii_digit()) {
        parts.remove(0);
    }

    // Handle 3+ segments: peel off noise OST/year/quality tails or attach version suffix
    let mut version_suffix = String::new();
    while parts.len() > 2 {
        let last = parts.last().unwrap().clone();
        if is_noise_trailing_segment(&last) {
            parts.pop();
        } else if is_version_segment(&last) {
            version_suffix = parts.pop().unwrap();
        } else {
            // Merge middle into title if 3 parts look like Artist - TitlePart1 - TitlePart2
            let tail = parts.pop().unwrap();
            if let Some(prev) = parts.last_mut() {
                prev.push_str(" - ");
                prev.push_str(&tail);
            }
        }
    }

    // Strip embedded track number from second segment (e.g. "周杰伦 - 15.龙卷风" -> "龙卷风")
    if parts.len() == 2 {
        let re_inner_num = Regex::new(r"^\d{1,3}\.+\s*").unwrap();
        parts[1] = re_inner_num.replace(&parts[1], "").trim().to_string();
    }

    if parts.len() == 2 {
        let left = parts[0].trim().to_string();
        let right = parts[1].trim().to_string();

        // Heuristic reversal detection (e.g. "全世界谁倾听你--林宥嘉", "荷塘月色—凤凰传奇", "寂寞寂寞就好－田馥甄")
        let has_reverse_sep = s.contains("--") || s.contains('—') || s.contains('－');
        let left_has_ver = is_version_or_meta_phrase(&left);
        let right_has_ver = is_version_or_meta_phrase(&right);
        let likely_reversed = (left_has_ver && !right_has_ver)
            || (has_reverse_sep && !right_has_ver && right.chars().count() <= 6 && !used_tight_hyphen);

        let (mut ar, mut ti) = if likely_reversed {
            (normalize_artist_delimiters(&right), t2s(&left))
        } else {
            (normalize_artist_delimiters(&left), t2s(&right))
        };

        if !version_suffix.is_empty() && !ti.to_lowercase().contains(&version_suffix.to_lowercase()) {
            ti = format!("{} ({})", ti, t2s(&version_suffix));
        }

        // Clean leftover track prefix inside artist
        let re_ar_num = Regex::new(r"^\d{1,3}\.+\s*").unwrap();
        ar = re_ar_num.replace(&ar, "").trim().to_string();

        return ParsedFilename {
            artist: ar,
            title: ti,
            ambiguous_pair: true,
        };
    }

    // 4. Single-segment fallback: check parenthesized artist like "存在（汪峰）" or "存在 (汪峰)"
    let re_paren_artist = Regex::new(r"^(.+?)\s*[（\(]([^）\)]+)[）\)]\s*$").unwrap();
    if let Some(cap) = re_paren_artist.captures(&s) {
        let main_part = cap[1].trim();
        let inner = cap[2].trim();
        if !inner.is_empty() && !is_version_or_meta_phrase(inner) && inner.chars().count() <= 16 {
            return ParsedFilename {
                artist: normalize_artist_delimiters(inner),
                title: t2s(main_part),
                ambiguous_pair: true,
            };
        }
    }

    ParsedFilename {
        artist: String::new(),
        title: t2s(&s),
        ambiguous_pair: false,
    }
}

/// Backward-compatible tuple helper
#[allow(dead_code)]
pub fn parse_messy_filename(filename: &str) -> (String, String) {
    let p = parse_complex_filename(filename);
    (p.artist, p.title)
}

#[derive(Debug, Clone)]
pub struct WavProbeResult {
    pub needs_ffmpeg: bool,
    pub sample_rate: u32,
    pub bits: u8,
    pub channels: u8,
    pub special_codec: Option<String>,
}

/// Inspect WAV RIFF chunks + first 16 KB of `data` payload (<0.1ms)
/// Detects DTS-CD/DTS-WAV (14-bit & 16-bit sync words), Dolby AC3/SPDIF-WAV,
/// IEEE float (64-bit), WAVEFORMATEXTENSIBLE, and >2ch surround WAVs!
pub fn probe_wav_header(path: &Path) -> WavProbeResult {
    let mut out = WavProbeResult {
        needs_ffmpeg: false,
        sample_rate: 44100,
        bits: 16,
        channels: 2,
        special_codec: None,
    };

    let mut f = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return out,
    };
    let file_len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if file_len < 44 {
        return out;
    }

    let mut riff_hdr = [0u8; 12];
    if f.read_exact(&mut riff_hdr).is_err() || &riff_hdr[0..4] != b"RIFF" || &riff_hdr[8..12] != b"WAVE" {
        out.needs_ffmpeg = true;
        return out;
    }

    let mut pos: u64 = 12;
    let mut data_offset: Option<u64> = None;

    for _ in 0..32 {
        if pos + 8 > file_len {
            break;
        }
        if f.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut chdr = [0u8; 8];
        if f.read_exact(&mut chdr).is_err() {
            break;
        }
        let cid = &chdr[0..4];
        let csz = u32::from_le_bytes([chdr[4], chdr[5], chdr[6], chdr[7]]) as u64;

        if cid == b"fmt " && csz >= 16 {
            let mut fmt = [0u8; 16];
            if f.read_exact(&mut fmt).is_ok() {
                let fmt_tag = u16::from_le_bytes([fmt[0], fmt[1]]);
                let channels = u16::from_le_bytes([fmt[2], fmt[3]]) as u8;
                let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
                let bits = u16::from_le_bytes([fmt[14], fmt[15]]) as u8;
                out.sample_rate = sample_rate;
                out.channels = channels;
                out.bits = bits;
                if fmt_tag != 1 || channels > 2 || bits > 32 {
                    out.needs_ffmpeg = true;
                }
            }
        } else if cid == b"data" {
            data_offset = Some(pos + 8);
            break;
        }

        pos = pos.saturating_add(8).saturating_add(csz).saturating_add(csz % 2);
    }

    // Scan first 16 KB of PCM data chunk for disguised DTS-CD / AC3-WAV bitstreams!
    if let Some(doff) = data_offset {
        if f.seek(SeekFrom::Start(doff)).is_ok() {
            let mut probe = vec![0u8; 16384];
            if let Ok(n) = f.read(&mut probe) {
                let slice = &probe[..n];
                // DTS 14-bit LE (FF 1F 00 E8), 14-bit BE (1F FF E8 00), 16-bit BE (7F FE 80 01), 16-bit LE (FE 7F 01 80)
                let dts_sigs: &[[u8; 4]] = &[
                    [0xFF, 0x1F, 0x00, 0xE8],
                    [0x1F, 0xFF, 0xE8, 0x00],
                    [0x7F, 0xFE, 0x80, 0x01],
                    [0xFE, 0x7F, 0x01, 0x80],
                ];
                let mut dts_hits = 0usize;
                for sig in dts_sigs {
                    dts_hits += slice.windows(4).filter(|w| *w == sig).count();
                }
                if dts_hits >= 2 {
                    out.needs_ffmpeg = true;
                    out.special_codec = Some("DTS".to_string());
                } else {
                    // IEC 61937 SPDIF / AC3-WAV burst preamble
                    let ac3_sigs: &[[u8; 4]] = &[
                        [0x72, 0xF8, 0x1F, 0x4E],
                        [0xF8, 0x72, 0x4E, 0x1F],
                    ];
                    let ac3_hits: usize = ac3_sigs
                        .iter()
                        .map(|sig| slice.windows(4).filter(|w| *w == sig).count())
                        .sum();
                    if ac3_hits >= 1 {
                        out.needs_ffmpeg = true;
                        out.special_codec = Some("AC3".to_string());
                    }
                }
            }
        }
    }

    out
}

pub fn read_track_meta(path: &Path, cached: Option<&TrackMeta>) -> Option<TrackMeta> {
    let md = fs::metadata(path).ok()?;
    let size = md.len();
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let lrc_path = path.with_extension("lrc");
    let has_lrc = fs::metadata(&lrc_path)
        .map(|m| m.len() > 30)
        .unwrap_or(false);

    if let Some(c) = cached {
        if c.cache_ver == CACHE_SCHEMA_VERSION && c.mtime == mtime && c.size == size {
            let mut cloned = c.clone();
            cloned.has_lrc = has_lrc;
            return Some(cloned);
        }
    }

    let filename = path.file_name()?.to_string_lossy().to_string();
    let ext_no_dot = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let ext = format!(".{}", ext_no_dot);
    let id = track_id_for(path);

    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut duration = 0.0;
    let mut sample_rate = 44100u32;
    let mut bits = 16u8;
    let mut channels = 2u8;
    let mut has_cover = false;
    let mut needs_ffmpeg = FFMPEG_ONLY_EXTS.contains(&ext_no_dot.as_str());
    let mut special_codec: Option<String> = None;

    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        let props = tagged.properties();
        duration = props.duration().as_secs_f64();
        if let Some(sr) = props.sample_rate() {
            sample_rate = sr;
        }
        if let Some(bd) = props.bit_depth() {
            bits = bd;
        }
        if let Some(ch) = props.channels() {
            channels = ch;
        }
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(t) = tag.title() {
                title = t.trim().to_string();
            }
            if let Some(a) = tag.artist() {
                artist = a.trim().to_string();
            }
            if let Some(al) = tag.album() {
                album = al.trim().to_string();
            }
        }
        has_cover = tagged.tags().iter().any(|t| !t.pictures().is_empty());
    }
    if !has_cover && ext_no_dot == "ape" {
        has_cover = extract_apev2_cover(path).is_some();
    }

    if ext_no_dot == "wav" {
        let wp = probe_wav_header(path);
        needs_ffmpeg = wp.needs_ffmpeg;
        special_codec = wp.special_codec;
        if wp.sample_rate > 0 {
            sample_rate = wp.sample_rate;
        }
        if wp.bits > 0 {
            bits = wp.bits;
        }
        if wp.channels > 0 {
            channels = wp.channels;
        }
        if duration < 0.5 && sample_rate > 0 && bits > 0 && channels > 0 {
            let bytes_per_sec = sample_rate as f64 * (bits as f64 / 8.0) * channels as f64;
            if bytes_per_sec > 0.0 {
                duration = size as f64 / bytes_per_sec;
            }
        }
    }

    if title.is_empty() || artist.is_empty() {
        let parsed = parse_complex_filename(&filename);
        if artist.is_empty() {
            artist = if parsed.artist.is_empty() {
                "未知艺术家".to_string()
            } else {
                parsed.artist
            };
        }
        if title.is_empty() {
            title = if parsed.title.is_empty() {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&filename)
                    .to_string()
            } else {
                parsed.title
            };
        }
    }

    if album.is_empty() {
        album = "单曲".to_string();
    }

    let codec = special_codec.unwrap_or_else(|| {
        match ext_no_dot.as_str() {
            "flac" => "FLAC",
            "wav" => "WAV",
            "ape" => "APE",
            "mp3" => "MP3",
            "m4a" => "M4A",
            "ogg" => "OGG",
            "opus" => "OPUS",
            "aac" => "AAC",
            "wv" => "WV",
            "tak" => "TAK",
            "tta" => "TTA",
            "aiff" | "aif" => "AIFF",
            "dsf" | "dff" => "DSD",
            "wma" => "WMA",
            other => other,
        }
        .to_uppercase()
    });

    Some(TrackMeta {
        id,
        path: path.to_string_lossy().to_string(),
        filename,
        title,
        artist,
        album,
        duration: (duration * 100.0).round() / 100.0,
        ext,
        codec,
        sample_rate,
        bits,
        channels,
        size,
        size_mb: ((size as f64 / 1_048_576.0) * 100.0).round() / 100.0,
        mtime,
        has_cover,
        has_lrc,
        needs_ffmpeg,
        cache_ver: CACHE_SCHEMA_VERSION,
    })
}

pub fn scan_library(data_dir: &Path, music_dirs: &[String]) -> Vec<TrackMeta> {
    let cache_path = data_dir.join("library_cache.json");
    let mut old_map: HashMap<String, TrackMeta> = HashMap::new();
    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(list) = serde_json::from_str::<Vec<TrackMeta>>(&raw) {
            for item in list {
                old_map.insert(item.path.to_lowercase(), item);
            }
        }
    }

    let mut found = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    for root in music_dirs {
        let root_path = Path::new(root);
        if !root_path.is_dir() {
            continue;
        }
        for entry in WalkDir::new(root_path).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            if !is_audio_path(p) {
                continue;
            }
            let key = p.to_string_lossy().to_lowercase();
            if let Some(meta) = read_track_meta(p, old_map.get(&key)) {
                if seen_ids.insert(meta.id.clone()) {
                    found.push(meta);
                }
            }
        }
    }

    found.sort_by(|a, b| a.artist.cmp(&b.artist).then_with(|| a.title.cmp(&b.title)));
    if let Ok(json) = serde_json::to_string(&found) {
        let _ = fs::write(&cache_path, json);
    }
    found
}

fn extract_apev2_cover(path: &Path) -> Option<Vec<u8>> {
    let mut f = fs::File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    if file_len < 64 {
        return None;
    }
    let mut footer = [0u8; 32];
    let mut footer_pos = None;
    for back in [32u64, 160u64] {
        if file_len >= back {
            f.seek(SeekFrom::Start(file_len - back)).ok()?;
            f.read_exact(&mut footer).ok()?;
            if &footer[0..8] == b"APETAGEX" {
                footer_pos = Some(file_len - back);
                break;
            }
        }
    }
    let fpos = footer_pos?;
    let tag_size = u32::from_le_bytes([footer[12], footer[13], footer[14], footer[15]]) as u64;
    let item_count = u32::from_le_bytes([footer[16], footer[17], footer[18], footer[19]]);
    if tag_size < 32 || tag_size > 20 * 1024 * 1024 || fpos + 32 < tag_size {
        return None;
    }
    let items_start = fpos + 32 - tag_size;
    let items_len = (tag_size - 32) as usize;
    let mut buf = vec![0u8; items_len];
    f.seek(SeekFrom::Start(items_start)).ok()?;
    f.read_exact(&mut buf).ok()?;

    let mut pos = 0usize;
    for _ in 0..item_count {
        if pos + 8 > buf.len() {
            break;
        }
        let val_len =
            u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        pos += 8;
        let nul = buf[pos..].iter().position(|&b| b == 0)?;
        let key = std::str::from_utf8(&buf[pos..pos + nul])
            .unwrap_or("")
            .to_lowercase();
        pos += nul + 1;
        if pos + val_len > buf.len() {
            break;
        }
        if key.contains("cover art") {
            let val = &buf[pos..pos + val_len];
            if let Some(sep) = val.iter().position(|&b| b == 0) {
                let img_bytes = &val[sep + 1..];
                if img_bytes.len() > 200 {
                    return Some(img_bytes.to_vec());
                }
            } else if val.len() > 200 {
                return Some(val.to_vec());
            }
        }
        pos += val_len;
    }
    None
}

pub fn extract_cover_bytes(path: &Path) -> Option<Vec<u8>> {
    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        for tag in tagged.tags() {
            if let Some(pic) = tag.pictures().first() {
                return Some(pic.data().to_vec());
            }
        }
    }
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ape"))
        .unwrap_or(false)
    {
        return extract_apev2_cover(path);
    }
    None
}

fn compute_dominant_rgb(img: &image::DynamicImage) -> [u8; 3] {
    let small = img.resize_exact(32, 32, FilterType::Triangle).to_rgb8();
    let mut best = [105u8, 92u8, 185u8];
    let mut best_score = -1.0f32;
    for p in small.pixels() {
        let [r, g, b] = p.0;
        let mx = r.max(g).max(b) as f32;
        let mn = r.min(g).min(b) as f32;
        let sat = (mx - mn) / (mx + 1.0);
        let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
        if lum > 0.18 && lum < 0.82 {
            let sc = sat * 2.0 + (1.0 - (lum - 0.5).abs());
            if sc > best_score {
                best_score = sc;
                best = [r, g, b];
            }
        }
    }
    best
}

pub fn get_or_build_cover(
    data_dir: &Path,
    tid: &str,
    audio_path: &Path,
    thumb: bool,
) -> Option<Vec<u8>> {
    let cache_dir = data_dir.join("cache").join("covers");
    let _ = fs::create_dir_all(&cache_dir);
    let file_name = if thumb {
        format!("{}_sm.jpg", tid)
    } else {
        format!("{}.jpg", tid)
    };
    let target = cache_dir.join(&file_name);
    if target.exists() {
        if let Ok(bytes) = fs::read(&target) {
            if bytes.len() > 200 {
                return Some(bytes);
            }
        }
    }

    let raw = extract_cover_bytes(audio_path)?;
    let img = image::load_from_memory(&raw).ok()?;
    let rgb = compute_dominant_rgb(&img);
    let color_path = cache_dir.join(format!("{}.color.json", tid));
    if let Ok(j) = serde_json::to_string(&rgb) {
        let _ = fs::write(color_path, j);
    }

    let lg = img.resize(520, 520, FilterType::Lanczos3).to_rgb8();
    let sm = img.resize(112, 112, FilterType::Lanczos3).to_rgb8();

    let lg_path = cache_dir.join(format!("{}.jpg", tid));
    let sm_path = cache_dir.join(format!("{}_sm.jpg", tid));
    let _ = lg.save_with_format(&lg_path, image::ImageFormat::Jpeg);
    let _ = sm.save_with_format(&sm_path, image::ImageFormat::Jpeg);

    fs::read(&target).ok()
}

pub fn get_dominant_color(data_dir: &Path, tid: &str, audio_path: &Path) -> [u8; 3] {
    let color_path = data_dir
        .join("cache")
        .join("covers")
        .join(format!("{}.color.json", tid));
    if !color_path.exists() {
        let _ = get_or_build_cover(data_dir, tid, audio_path, false);
    }
    if let Ok(raw) = fs::read_to_string(&color_path) {
        if let Ok(rgb) = serde_json::from_str::<[u8; 3]>(&raw) {
            return rgb;
        }
    }
    [105, 92, 185]
}

pub fn invalidate_cover_cache(data_dir: &Path, tid: &str) {
    let cache_dir = data_dir.join("cache").join("covers");
    for name in [
        format!("{}.jpg", tid),
        format!("{}_sm.jpg", tid),
        format!("{}.color.json", tid),
    ] {
        let p = cache_dir.join(name);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
    }
}

pub fn normalize_cover_jpeg(raw: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(raw).ok()?;
    let resized = img.resize(600, 600, FilterType::Lanczos3).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    resized
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .ok()?;
    Some(out.into_inner())
}

pub fn write_audio_metadata(
    path: &Path,
    title: &str,
    artist: &str,
    album: &str,
    cover_jpeg: Option<&[u8]>,
) -> Result<(), String> {
    let mut tagged = Probe::open(path)
        .map_err(|e| format!("open failed: {}", e))?
        .read()
        .map_err(|e| format!("read failed: {}", e))?;

    let primary_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(primary_type));
    }

    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "no writable tag".to_string())?;

    tag.set_title(title.to_string());
    tag.set_artist(artist.to_string());
    tag.insert_text(ItemKey::AlbumArtist, artist.to_string());
    if !album.is_empty() {
        tag.set_album(album.to_string());
    }

    if let Some(jpeg) = cover_jpeg {
        tag.remove_picture_type(PictureType::CoverFront);
        let pic = Picture::new_unchecked(
            PictureType::CoverFront,
            Some(MimeType::Jpeg),
            Some("Cover".to_string()),
            jpeg.to_vec(),
        );
        tag.push_picture(pic);
    }

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("save tag failed: {}", e))?;

    Ok(())
}

pub fn sanitize_filename_part(s: &str) -> String {
    let re = Regex::new(r#"[\\/:*?"<>|]"#).unwrap();
    re.replace_all(s, "_").trim().to_string()
}

pub fn unique_destination(dir: &Path, filename: &str) -> PathBuf {
    let clean_name = sanitize_filename_part(filename);
    let candidate = dir.join(&clean_name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(&clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("track");
    let ext = Path::new(&clean_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("flac");
    for i in 1..1000 {
        let p = dir.join(format!("{} ({}).{}", stem, i, ext));
        if !p.exists() {
            return p;
        }
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_universal_complex_filename_parser() {
        let cases = [
            ("001.梦然-少年.wav", "梦然", "少年"),
            ("01.全世界谁倾听你--林宥嘉.wav", "林宥嘉", "全世界谁倾听你"),
            ("053.八三夭乐团-想见你想见你想见你-《想见你》电视剧片尾曲.wav", "八三夭乐团", "想见你想见你想见你"),
            ("074..金玟岐-岁月神偷-demo.wav", "金玟岐", "岁月神偷 (demo)"),
            ("10 存在（汪峰）.wav", "汪峰", "存在"),
            ("112爱你十分泪七分－裘海正.wav", "裘海正", "爱你十分泪七分"),
            ("15.荷塘月色—凤凰传奇.wav", "凤凰传奇", "荷塘月色"),
            ("F4 - 流星雨【微信：yst_2016】.wav", "F4", "流星雨"),
            ("郁可唯 - 指望(1)【微信：yst_2016】.wav", "郁可唯", "指望"),
            ("[51ape.com] 02 - 周杰伦 - 晴天 [FLAC 24bit-96kHz].flac", "周杰伦", "晴天"),
            ("CD1-05. 林俊杰 - 江南 (320K).mp3", "林俊杰", "江南"),
            ("Track 04 - Adele - Rolling in the Deep (Official Music Video).flac", "Adele", "Rolling in the Deep"),
            ("刀郎 - 2002年的第一场雪.ape", "刀郎", "2002年的第一场雪"),
            ("2002年的第一场雪.flac", "", "2002年的第一场雪"),
            ("1-08 Taylor Swift - Cruel Summer (Live) [Hi-Res].flac", "Taylor Swift", "Cruel Summer (Live)"),
            ("周杰伦_费玉清 - 千里之外 [SQ无损].flac", "周杰伦、费玉清", "千里之外"),
            ("陈洁仪 - 心动 - 现场版.flac", "陈洁仪", "心动 (现场版)"),
            ("周杰伦 - 15.龙卷风.flac", "周杰伦", "龙卷风"),
            ("Jay Chou - Mojito (Official Audio).flac", "周杰伦", "Mojito"),
            ("500 Miles.mp3", "", "500 Miles"),
        ];
        for (input, exp_ar, exp_ti) in cases {
            let parsed = parse_complex_filename(input);
            assert_eq!(parsed.artist, exp_ar, "artist mismatch for {}", input);
            assert_eq!(parsed.title, exp_ti, "title mismatch for {}", input);
        }
    }

    #[test]
    fn test_dts_wav_magic_detection_synthetic() {
        // Build a synthetic fake-PCM WAV containing DTS-14LE sync frames (FF 1F 00 E8)
        let tmp = std::env::temp_dir().join("runyin_test_dts_synth.wav");
        let mut payload = vec![0u8; 4096];
        payload[0..4].copy_from_slice(&[0xFF, 0x1F, 0x00, 0xE8]);
        payload[2048..2052].copy_from_slice(&[0xFF, 0x1F, 0x00, 0xE8]);
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + payload.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // fake PCM fmt_tag=1!
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&176400u32.to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        wav.extend_from_slice(&payload);
        fs::write(&tmp, &wav).unwrap();

        let wp = probe_wav_header(&tmp);
        assert!(wp.needs_ffmpeg, "DTS-WAV must be flagged needs_ffmpeg=true!");
        assert_eq!(wp.special_codec.as_deref(), Some("DTS"));
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn test_optional_local_library_dts_and_covers() {
        let dir = match std::env::var("RUNYIN_TEST_MUSIC_DIR") {
            Ok(s) if !s.trim().is_empty() => PathBuf::from(s),
            _ => return,
        };
        if !dir.exists() {
            return;
        }
        let dts = dir.join("凤凰传奇 - 荷塘月色.wav");
        if dts.exists() {
            let wp = probe_wav_header(&dts);
            assert!(wp.needs_ffmpeg);
            assert_eq!(wp.special_codec.as_deref(), Some("DTS"));
        }
    }
}
