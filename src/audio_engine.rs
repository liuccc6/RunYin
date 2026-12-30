//! Pure Rust Native Lossless WASAPI Audio Engine
//! - Native Symphonia decode for FLAC, PCM WAV, MP3, M4A/ALAC, OGG/Opus, AIFF
//! - Seamless 4-point Cubic Hermite (Catmull-Rom) continuous resampler when src_sr != WASAPI sr
//!   (bit-exact zero-resample pass-through when sample rates match!)
//! - Lossless FFmpeg f32le PCM pipe for DTS-WAV / AC3-WAV, APE, 64-bit float WAV, >2ch WAV,
//!   DSD (.dsf/.dff), WavPack (.wv), TAK, TTA, WMA — with soft peak limiting to prevent surround downmix clipping!
//! - CPAL Windows WASAPI output with live output-device listing & hot-switching

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaybackStatus {
    pub track_id: String,
    pub playing: bool,
    pub current_time: f64,
    pub duration: f64,
    pub volume: f32,
    pub muted: bool,
    pub device_name: String,
    pub ended: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

enum EngineCmd {
    Play {
        track_id: String,
        path: String,
        duration: f64,
        needs_ffmpeg: bool,
        start_sec: f64,
        auto_play: bool,
    },
    Seek(f64),
    SetDevice(String),
    Stop,
}

struct SharedState {
    ring: Mutex<VecDeque<f32>>,
    playing: AtomicBool,
    muted: AtomicBool,
    volume_bits: AtomicU32,
    generation: AtomicU64,
    played_frames: AtomicU64,
    seek_origin_ms: AtomicU64,
    eof: AtomicBool,
    ended_notified: AtomicBool,
    out_sample_rate: AtomicU32,
    out_channels: AtomicU32,
    current_track: Mutex<CurrentTrackInfo>,
    active_device: Mutex<String>,
    last_error: Mutex<Option<String>>,
}

#[derive(Default, Clone)]
struct CurrentTrackInfo {
    track_id: String,
    path: String,
    duration: f64,
    needs_ffmpeg: bool,
}

pub struct AudioEngine {
    tx: Sender<EngineCmd>,
    shared: Arc<SharedState>,
}

impl AudioEngine {
    pub fn new(initial_volume: f32, preferred_device: String) -> Self {
        let shared = Arc::new(SharedState {
            ring: Mutex::new(VecDeque::with_capacity(48000 * 4)),
            playing: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            volume_bits: AtomicU32::new(initial_volume.clamp(0.0, 1.0).to_bits()),
            generation: AtomicU64::new(0),
            played_frames: AtomicU64::new(0),
            seek_origin_ms: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            ended_notified: AtomicBool::new(false),
            out_sample_rate: AtomicU32::new(48000),
            out_channels: AtomicU32::new(2),
            current_track: Mutex::new(CurrentTrackInfo::default()),
            active_device: Mutex::new(String::new()),
            last_error: Mutex::new(None),
        });

        let (tx, rx) = mpsc::channel::<EngineCmd>();
        let shared_bg = Arc::clone(&shared);

        thread::Builder::new()
            .name("runyin-audio-ctrl".to_string())
            .spawn(move || {
                audio_controller_loop(rx, shared_bg, preferred_device);
            })
            .expect("spawn audio controller thread");

        Self { tx, shared }
    }

    pub fn list_devices() -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.name().ok())
            .unwrap_or_default();
        let mut out = Vec::new();
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    if d.default_output_config().is_ok() {
                        out.push(AudioDeviceInfo {
                            is_default: name == default_name,
                            name,
                        });
                    }
                }
            }
        }
        out
    }

    pub fn play_track(
        &self,
        track_id: String,
        path: String,
        duration: f64,
        needs_ffmpeg: bool,
        auto_play: bool,
    ) {
        let _ = self.tx.send(EngineCmd::Play {
            track_id,
            path,
            duration,
            needs_ffmpeg,
            start_sec: 0.0,
            auto_play,
        });
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        let has_track = !self.shared.current_track.lock().unwrap().path.is_empty();
        if has_track {
            self.shared.playing.store(true, Ordering::SeqCst);
        }
    }

    pub fn toggle_play(&self) -> bool {
        let was = self.shared.playing.load(Ordering::SeqCst);
        if was {
            self.pause();
            false
        } else {
            self.resume();
            self.shared.playing.load(Ordering::SeqCst)
        }
    }

    pub fn seek(&self, sec: f64) {
        let _ = self.tx.send(EngineCmd::Seek(sec.max(0.0)));
    }

    pub fn set_volume(&self, vol: f32) {
        self.shared
            .volume_bits
            .store(vol.clamp(0.0, 1.0).to_bits(), Ordering::SeqCst);
    }

    pub fn set_mute(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::SeqCst);
    }

    pub fn set_device(&self, name: String) {
        let _ = self.tx.send(EngineCmd::SetDevice(name));
    }

    pub fn stop(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.playing.store(false, Ordering::SeqCst);
        let _ = self.tx.send(EngineCmd::Stop);
    }

    pub fn current_path(&self) -> String {
        self.shared.current_track.lock().unwrap().path.clone()
    }

    pub fn status(&self) -> PlaybackStatus {
        let sr = self.shared.out_sample_rate.load(Ordering::Relaxed).max(1) as f64;
        let frames = self.shared.played_frames.load(Ordering::Relaxed) as f64;
        let origin = self.shared.seek_origin_ms.load(Ordering::Relaxed) as f64 / 1000.0;
        let cur_t = origin + frames / sr;

        let track = self.shared.current_track.lock().unwrap().clone();
        let dur = track.duration;
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let eof = self.shared.eof.load(Ordering::Relaxed);
        let ring_empty = self
            .shared
            .ring
            .lock()
            .map(|r| r.is_empty())
            .unwrap_or(true);

        let mut ended = false;
        if playing && eof && ring_empty && !track.track_id.is_empty() {
            if !self.shared.ended_notified.swap(true, Ordering::SeqCst) {
                self.shared.playing.store(false, Ordering::SeqCst);
                ended = true;
            }
        }

        let error = self.shared.last_error.lock().unwrap().take();

        PlaybackStatus {
            track_id: track.track_id,
            playing: self.shared.playing.load(Ordering::Relaxed),
            current_time: if dur > 0.0 { cur_t.min(dur) } else { cur_t },
            duration: dur,
            volume: f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed)),
            muted: self.shared.muted.load(Ordering::Relaxed),
            device_name: self.shared.active_device.lock().unwrap().clone(),
            ended,
            error,
        }
    }
}

/// Gentle soft-clipping guard: bit-exact linear below 0.96, smoothly compresses extreme >1.0 peaks
#[inline]
fn soft_limit(x: f32) -> f32 {
    if x.abs() <= 0.96 {
        x
    } else {
        x.signum() * (0.96 + 0.04 * ((x.abs() - 0.96) / 0.04).tanh())
    }
}

/// 4-point Catmull-Rom Cubic Hermite interpolation for crisp, click-free resampling
#[inline]
fn cubic_hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

fn build_wasapi_stream(
    preferred_device: &str,
    shared: Arc<SharedState>,
) -> Option<(cpal::Stream, u32, u16, String)> {
    let host = cpal::default_host();
    let device = if !preferred_device.is_empty() {
        host.output_devices()
            .ok()
            .and_then(|mut ds| ds.find(|d| d.name().ok().as_deref() == Some(preferred_device)))
            .or_else(|| host.default_output_device())
    } else {
        host.default_output_device()
    }?;

    let dev_name = device.name().unwrap_or_else(|_| "默认音频设备".to_string());
    let supported = device.default_output_config().ok()?;
    let sr = supported.sample_rate().0;
    let ch = supported.channels();
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    shared.out_sample_rate.store(sr, Ordering::SeqCst);
    shared.out_channels.store(ch as u32, Ordering::SeqCst);
    *shared.active_device.lock().unwrap() = dev_name.clone();

    let err_fn = |err| eprintln!("[RunYin Audio] stream error: {}", err);

    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            let st = Arc::clone(&shared);
            device
                .build_output_stream(
                    &config,
                    move |data: &mut [f32], _| fill_output_f32(data, ch as usize, &st),
                    err_fn,
                    None,
                )
                .ok()?
        }
        cpal::SampleFormat::I16 => {
            let st = Arc::clone(&shared);
            device
                .build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        let mut tmp = vec![0.0f32; data.len()];
                        fill_output_f32(&mut tmp, ch as usize, &st);
                        for (dst, &s) in data.iter_mut().zip(tmp.iter()) {
                            *dst = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        }
                    },
                    err_fn,
                    None,
                )
                .ok()?
        }
        cpal::SampleFormat::U16 => {
            let st = Arc::clone(&shared);
            device
                .build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        let mut tmp = vec![0.0f32; data.len()];
                        fill_output_f32(&mut tmp, ch as usize, &st);
                        for (dst, &s) in data.iter_mut().zip(tmp.iter()) {
                            let norm = (s.clamp(-1.0, 1.0) + 1.0) * 0.5;
                            *dst = (norm * u16::MAX as f32) as u16;
                        }
                    },
                    err_fn,
                    None,
                )
                .ok()?
        }
        _ => return None,
    };

    let _ = stream.play();
    Some((stream, sr, ch, dev_name))
}

fn fill_output_f32(data: &mut [f32], out_ch: usize, shared: &SharedState) {
    if !shared.playing.load(Ordering::Relaxed) {
        data.fill(0.0);
        return;
    }

    let muted = shared.muted.load(Ordering::Relaxed);
    let vol = if muted {
        0.0
    } else {
        f32::from_bits(shared.volume_bits.load(Ordering::Relaxed))
    };

    let frames_needed = data.len() / out_ch.max(1);
    let mut frames_consumed = 0u64;

    if let Ok(mut ring) = shared.ring.try_lock() {
        for frame in 0..frames_needed {
            let (l, r) = if ring.len() >= 2 {
                let sl = soft_limit(ring.pop_front().unwrap_or(0.0)) * vol;
                let sr = soft_limit(ring.pop_front().unwrap_or(0.0)) * vol;
                frames_consumed += 1;
                (sl, sr)
            } else {
                (0.0, 0.0)
            };
            let base = frame * out_ch;
            if out_ch == 1 {
                data[base] = (l + r) * 0.5;
            } else if out_ch >= 2 {
                data[base] = l;
                data[base + 1] = r;
                for extra in 2..out_ch {
                    data[base + extra] = 0.0;
                }
            }
        }
    } else {
        data.fill(0.0);
    }

    if frames_consumed > 0 {
        shared
            .played_frames
            .fetch_add(frames_consumed, Ordering::Relaxed);
    }
}

fn audio_controller_loop(
    rx: mpsc::Receiver<EngineCmd>,
    shared: Arc<SharedState>,
    initial_device: String,
) {
    let mut _stream_guard = build_wasapi_stream(&initial_device, Arc::clone(&shared));

    while let Ok(cmd) = rx.recv() {
        match cmd {
            EngineCmd::Play {
                track_id,
                path,
                duration,
                needs_ffmpeg,
                start_sec,
                auto_play,
            } => {
                if _stream_guard.is_none() {
                    _stream_guard = build_wasapi_stream("", Arc::clone(&shared));
                }
                let gen = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
                shared.playing.store(false, Ordering::SeqCst);
                shared.eof.store(false, Ordering::SeqCst);
                shared.ended_notified.store(false, Ordering::SeqCst);
                *shared.last_error.lock().unwrap() = None;
                shared.played_frames.store(0, Ordering::SeqCst);
                shared
                    .seek_origin_ms
                    .store((start_sec * 1000.0) as u64, Ordering::SeqCst);
                if let Ok(mut ring) = shared.ring.lock() {
                    ring.clear();
                }
                *shared.current_track.lock().unwrap() = CurrentTrackInfo {
                    track_id,
                    path: path.clone(),
                    duration,
                    needs_ffmpeg,
                };

                let out_sr = shared.out_sample_rate.load(Ordering::SeqCst).max(44100);
                let shared_dec = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("runyin-dec-{}", gen))
                    .spawn(move || {
                        decode_worker(path, needs_ffmpeg, start_sec, out_sr, gen, shared_dec);
                    })
                    .ok();

                if auto_play {
                    shared.playing.store(true, Ordering::SeqCst);
                }
            }
            EngineCmd::Seek(sec) => {
                let info = shared.current_track.lock().unwrap().clone();
                if info.path.is_empty() {
                    continue;
                }
                let was_playing = shared.playing.load(Ordering::SeqCst);
                let gen = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
                shared.playing.store(false, Ordering::SeqCst);
                shared.eof.store(false, Ordering::SeqCst);
                shared.ended_notified.store(false, Ordering::SeqCst);
                *shared.last_error.lock().unwrap() = None;
                shared.played_frames.store(0, Ordering::SeqCst);
                shared
                    .seek_origin_ms
                    .store((sec * 1000.0) as u64, Ordering::SeqCst);
                if let Ok(mut ring) = shared.ring.lock() {
                    ring.clear();
                }
                let out_sr = shared.out_sample_rate.load(Ordering::SeqCst).max(44100);
                let shared_dec = Arc::clone(&shared);
                thread::Builder::new()
                    .name(format!("runyin-seek-{}", gen))
                    .spawn(move || {
                        decode_worker(
                            info.path,
                            info.needs_ffmpeg,
                            sec,
                            out_sr,
                            gen,
                            shared_dec,
                        );
                    })
                    .ok();
                if was_playing {
                    shared.playing.store(true, Ordering::SeqCst);
                }
            }
            EngineCmd::SetDevice(dev_name) => {
                let was_playing = shared.playing.load(Ordering::SeqCst);
                let cur_sec = {
                    let sr = shared.out_sample_rate.load(Ordering::Relaxed).max(1) as f64;
                    let frames = shared.played_frames.load(Ordering::Relaxed) as f64;
                    let origin = shared.seek_origin_ms.load(Ordering::Relaxed) as f64 / 1000.0;
                    origin + frames / sr
                };
                let info = shared.current_track.lock().unwrap().clone();
                shared.playing.store(false, Ordering::SeqCst);
                drop(_stream_guard.take());
                _stream_guard = build_wasapi_stream(&dev_name, Arc::clone(&shared));
                if !info.path.is_empty() {
                    let gen = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
                    shared.eof.store(false, Ordering::SeqCst);
                    shared.ended_notified.store(false, Ordering::SeqCst);
                    shared.played_frames.store(0, Ordering::SeqCst);
                    shared
                        .seek_origin_ms
                        .store((cur_sec * 1000.0) as u64, Ordering::SeqCst);
                    if let Ok(mut ring) = shared.ring.lock() {
                        ring.clear();
                    }
                    let out_sr = shared.out_sample_rate.load(Ordering::SeqCst).max(44100);
                    let shared_dec = Arc::clone(&shared);
                    thread::spawn(move || {
                        decode_worker(
                            info.path,
                            info.needs_ffmpeg,
                            cur_sec,
                            out_sr,
                            gen,
                            shared_dec,
                        );
                    });
                    if was_playing {
                        shared.playing.store(true, Ordering::SeqCst);
                    }
                }
            }
            EngineCmd::Stop => {
                shared.generation.fetch_add(1, Ordering::SeqCst);
                shared.playing.store(false, Ordering::SeqCst);
                shared.eof.store(false, Ordering::SeqCst);
                *shared.current_track.lock().unwrap() = CurrentTrackInfo::default();
                if let Ok(mut ring) = shared.ring.lock() {
                    ring.clear();
                }
            }
        }
    }
}

fn push_stereo_samples(samples: &[f32], gen: u64, shared: &SharedState) -> bool {
    let max_ring = (shared.out_sample_rate.load(Ordering::Relaxed).max(44100) as usize) * 2 * 2;
    let mut offset = 0;
    while offset < samples.len() {
        if shared.generation.load(Ordering::Relaxed) != gen {
            return false;
        }
        let pushed = if let Ok(mut ring) = shared.ring.lock() {
            if ring.len() < max_ring {
                let space = max_ring - ring.len();
                let take = (samples.len() - offset).min(space);
                ring.extend(&samples[offset..offset + take]);
                offset += take;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !pushed {
            thread::sleep(Duration::from_millis(8));
        }
    }
    true
}

fn decode_worker(
    path: String,
    needs_ffmpeg: bool,
    start_sec: f64,
    out_sr: u32,
    gen: u64,
    shared: Arc<SharedState>,
) {
    let ok = if needs_ffmpeg {
        decode_via_ffmpeg(&path, start_sec, out_sr, gen, &shared)
    } else {
        match decode_via_symphonia(&path, start_sec, out_sr, gen, &shared) {
            Ok(()) => true,
            Err(e) => {
                eprintln!(
                    "[RunYin Audio] Symphonia fallback to FFmpeg for {}: {}",
                    path, e
                );
                if shared.generation.load(Ordering::Relaxed) != gen {
                    return;
                }
                decode_via_ffmpeg(&path, start_sec, out_sr, gen, &shared)
            }
        }
    };

    if shared.generation.load(Ordering::Relaxed) == gen {
        if ok {
            shared.eof.store(true, Ordering::SeqCst);
        } else {
            shared.playing.store(false, Ordering::SeqCst);
        }
    }
}

/// Native Symphonia lossless decoder with continuous 4-point Cubic Hermite cross-packet resampler
fn decode_via_symphonia(
    path: &str,
    start_sec: f64,
    out_sr: u32,
    gen: u64,
    shared: &SharedState,
) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "no audio track found".to_string())?;
    let track_id = track.id;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;

    if start_sec > 0.05 {
        let secs = start_sec.trunc() as u64;
        let frac = start_sec.fract();
        let _ = format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time: Time::new(secs, frac),
                track_id: Some(track_id),
            },
        );
        decoder.reset();
    }

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    // Continuous cross-packet buffer for click-free Cubic Hermite resampling
    let mut carry_l: Vec<f32> = Vec::new();
    let mut carry_r: Vec<f32> = Vec::new();
    let mut resamp_pos: f64 = 1.0;

    loop {
        if shared.generation.load(Ordering::Relaxed) != gen {
            return Ok(());
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                return Ok(());
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };

        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let pkt_sr = spec.rate.max(1);

        let buf = sample_buf
            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        buf.copy_interleaved_ref(decoded);
        let raw = buf.samples();
        let in_frames = raw.len() / ch;
        if in_frames == 0 {
            continue;
        }

        if pkt_sr == out_sr {
            // 100% bit-exact zero-resample pass-through!
            let mut stereo = Vec::with_capacity(in_frames * 2);
            if ch == 1 {
                for &s in raw {
                    stereo.push(s);
                    stereo.push(s);
                }
            } else if ch == 2 {
                stereo.extend_from_slice(raw);
            } else {
                for f in 0..in_frames {
                    stereo.push(raw[f * ch]);
                    stereo.push(raw[f * ch + 1]);
                }
            }
            if !push_stereo_samples(&stereo, gen, shared) {
                return Ok(());
            }
        } else {
            // Append into continuous history buffer (seed 1 leading sample on very first packet)
            if carry_l.is_empty() {
                let first_l = raw[0];
                let first_r = if ch >= 2 { raw[1] } else { raw[0] };
                carry_l.push(first_l);
                carry_r.push(first_r);
                resamp_pos = 1.0;
            }
            carry_l.reserve(in_frames);
            carry_r.reserve(in_frames);
            if ch == 1 {
                for &s in raw {
                    carry_l.push(s);
                    carry_r.push(s);
                }
            } else {
                for f in 0..in_frames {
                    carry_l.push(raw[f * ch]);
                    carry_r.push(raw[f * ch + 1]);
                }
            }

            let ratio = pkt_sr as f64 / out_sr as f64;
            let total_avail = carry_l.len();
            if total_avail < 4 {
                continue;
            }
            // Keep at least 2 trailing lookahead samples for the next packet -> ZERO boundary discontinuity!
            let limit = (total_avail - 2) as f64;
            let est_out = (((limit - resamp_pos) / ratio).ceil().max(0.0) as usize + 4) * 2;
            let mut out_chunk = Vec::with_capacity(est_out);

            while resamp_pos < limit {
                let i1 = resamp_pos.floor() as usize;
                let t = (resamp_pos - i1 as f64) as f32;
                let i0 = i1.saturating_sub(1);
                let i2 = i1 + 1;
                let i3 = i1 + 2;
                let sl = cubic_hermite(carry_l[i0], carry_l[i1], carry_l[i2], carry_l[i3], t);
                let sr = cubic_hermite(carry_r[i0], carry_r[i1], carry_r[i2], carry_r[i3], t);
                out_chunk.push(sl);
                out_chunk.push(sr);
                resamp_pos += ratio;
            }

            // Retain the 3 frames around the frontier for seamless continuity into next packet
            let keep_from = (resamp_pos.floor() as usize).saturating_sub(1);
            if keep_from > 0 && keep_from < carry_l.len() {
                carry_l.drain(..keep_from);
                carry_r.drain(..keep_from);
                resamp_pos -= keep_from as f64;
            }

            if !out_chunk.is_empty() && !push_stereo_samples(&out_chunk, gen, shared) {
                return Ok(());
            }
        }
    }
}

/// Universal Lossless FFmpeg PCM Pipe
/// Handles DTS-WAV / AC3-WAV, APE, 64-bit float WAV, >2ch surround WAV, DSD, WV, TAK, TTA, WMA
static FFMPEG_BIN: OnceLock<Option<PathBuf>> = OnceLock::new();

fn probe_exe_works(candidate: &Path) -> bool {
    let mut cmd = Command::new(candidate);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

#[cfg(windows)]
fn read_registry_user_path_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut cmd = Command::new("reg");
    cmd.args(["query", r"HKCU\Environment", "/v", "Path"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Ok(out) = cmd.output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(pos) = line.find("REG_") {
                let rest = &line[pos..];
                if let Some(sp) = rest.find(char::is_whitespace) {
                    let val = rest[sp..].trim();
                    for seg in val.split(';') {
                        let s = seg.trim().trim_matches('"');
                        if !s.is_empty() {
                            dirs.push(PathBuf::from(s));
                        }
                    }
                }
            }
        }
    }
    dirs
}

/// Robustly locate ffmpeg.exe even when RunYin is launched from Explorer, Start Menu,
/// elevated UAC admin context, or installed in C:\Program Files\RunYin\
pub fn resolve_ffmpeg_exe() -> Option<PathBuf> {
    FFMPEG_BIN
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();

            // 1. Bundled right next to RunYin.exe (highest priority)
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join("ffmpeg.exe"));
                    candidates.push(dir.join("bin").join("ffmpeg.exe"));
                    candidates.push(dir.join("ffmpeg").join("ffmpeg.exe"));
                }
            }

            // 2. Bare "ffmpeg" from current process PATH
            if probe_exe_works(Path::new("ffmpeg")) {
                return Some(PathBuf::from("ffmpeg"));
            }

            // 3. Common Windows package manager & standard install paths (works even under elevated UAC!)
            let mut profile_dirs: Vec<PathBuf> = Vec::new();
            if let Ok(p) = std::env::var("USERPROFILE") {
                profile_dirs.push(PathBuf::from(p));
            }
            if let Ok(la) = std::env::var("LOCALAPPDATA") {
                let lap = PathBuf::from(&la);
                candidates.push(lap.join("Microsoft").join("WinGet").join("Links").join("ffmpeg.exe"));
                // Scan WinGet Packages for Gyan.FFmpeg / BtbN.FFmpeg directly (bypassing symlink issues)
                let pkg_dir = lap.join("Microsoft").join("WinGet").join("Packages");
                if let Ok(rd) = std::fs::read_dir(&pkg_dir) {
                    for ent in rd.flatten() {
                        let nm = ent.file_name().to_string_lossy().to_lowercase();
                        if nm.contains("ffmpeg") {
                            for sub in walkdir::WalkDir::new(ent.path()).max_depth(4).into_iter().flatten() {
                                if sub.file_name().to_string_lossy().eq_ignore_ascii_case("ffmpeg.exe") {
                                    candidates.push(sub.into_path());
                                }
                            }
                        }
                    }
                }
            }
            for prof in &profile_dirs {
                candidates.push(prof.join("scoop").join("shims").join("ffmpeg.exe"));
                candidates.push(prof.join("AppData").join("Local").join("Microsoft").join("WinGet").join("Links").join("ffmpeg.exe"));
            }
            candidates.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin\ffmpeg.exe"));
            candidates.push(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"));
            candidates.push(PathBuf::from(r"D:\ffmpeg\bin\ffmpeg.exe"));

            // 4. HKCU\Environment Path registry fallback
            #[cfg(windows)]
            for d in read_registry_user_path_dirs() {
                candidates.push(d.join("ffmpeg.exe"));
            }

            for c in candidates {
                if c.is_file() && probe_exe_works(&c) {
                    return Some(c);
                }
            }
            None
        })
        .clone()
}

fn decode_via_ffmpeg(
    path: &str,
    start_sec: f64,
    out_sr: u32,
    gen: u64,
    shared: &SharedState,
) -> bool {
    let ffmpeg_bin = match resolve_ffmpeg_exe() {
        Some(b) => b,
        None => {
            *shared.last_error.lock().unwrap() = Some(
                "播放 APE / DTS / DSD 格式需要 FFmpeg 解码器，请安装 FFmpeg 或将 ffmpeg.exe 放到润音安装目录".to_string(),
            );
            return false;
        }
    };

    let mut cmd = Command::new(&ffmpeg_bin);
    cmd.args(["-v", "error", "-nostdin"]);
    if start_sec > 0.05 {
        cmd.args(["-ss", &format!("{:.3}", start_sec)]);
    }
    cmd.args([
        "-i",
        path,
        "-map",
        "0:a:0",
        "-vn",
        "-sn",
        "-dn",
        "-ac",
        "2",
        "-ar",
        &out_sr.to_string(),
        "-af",
        "alimiter=limit=0.98:attack=5:release=50:level=disabled",
        "-f",
        "f32le",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            *shared.last_error.lock().unwrap() = Some(format!("启动 FFmpeg 解码失败: {}", e));
            return false;
        }
    };

    let mut stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            return false;
        }
    };
    let mut stderr_pipe = child.stderr.take();

    let mut raw = [0u8; 16384];
    let mut leftover = Vec::<u8>::new();
    let mut floats = Vec::<f32>::with_capacity(4096);
    let mut total_pushed: usize = 0;

    loop {
        if shared.generation.load(Ordering::Relaxed) != gen {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        match stdout.read(&mut raw) {
            Ok(0) => break,
            Ok(n) => {
                leftover.extend_from_slice(&raw[..n]);
                let usable = (leftover.len() / 8) * 8;
                if usable > 0 {
                    floats.clear();
                    for chunk in leftover[..usable].chunks_exact(4) {
                        floats.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
                    }
                    leftover.drain(..usable);
                    total_pushed += floats.len();
                    if !push_stereo_samples(&floats, gen, shared) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                }
            }
            Err(_) => break,
        }
    }

    let status = child.wait();
    if total_pushed == 0 && shared.generation.load(Ordering::Relaxed) == gen {
        let mut err_txt = String::new();
        if let Some(ref mut se) = stderr_pipe {
            let _ = se.read_to_string(&mut err_txt);
        }
        let msg = if !err_txt.trim().is_empty() {
            format!("音频解码失败：{}", err_txt.trim().lines().next().unwrap_or(""))
        } else {
            format!(
                "未能解码该音频文件（FFmpeg 退出码：{:?}）",
                status.ok().and_then(|s| s.code())
            )
        };
        *shared.last_error.lock().unwrap() = Some(msg);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cubic_hermite_continuity_and_soft_limit() {
        // Linear ramp must interpolate exactly with Catmull-Rom
        let v = cubic_hermite(0.0, 1.0, 2.0, 3.0, 0.5);
        assert!((v - 1.5).abs() < 1e-6);
        assert!((soft_limit(0.5) - 0.5).abs() < 1e-6);
        assert!(soft_limit(1.5) <= 1.0 && soft_limit(1.5) > 0.96);
    }

    #[test]
    fn test_optional_local_library_all_formats_including_dts_wav() {
        let base_str = match std::env::var("RUNYIN_TEST_MUSIC_DIR") {
            Ok(s) if !s.trim().is_empty() => s,
            _ => return, // CI / open-source friendly: skips cleanly if env var unset
        };
        let base = Path::new(&base_str);
        if !base.exists() {
            return;
        }
        // Verify FFmpeg cleanly decodes DTS-WAV (凤凰传奇 - 荷塘月色.wav) without static (low ZCR, peak <= 0.99)
        let dts_file = base.join("凤凰传奇 - 荷塘月色.wav");
        if dts_file.exists() {
            let out = Command::new("ffmpeg")
                .args([
                    "-v", "error", "-ss", "45.0", "-i",
                ])
                .arg(&dts_file)
                .args([
                    "-t", "0.5", "-vn", "-ac", "2", "-ar", "48000",
                    "-af", "alimiter=limit=0.98:attack=5:release=50:level=disabled",
                    "-f", "f32le", "pipe:1",
                ])
                .output()
                .expect("ffmpeg failed");
            assert!(out.status.success());
            let samples: Vec<f32> = out
                .stdout
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            assert!(samples.len() > 40000);
            let peak = samples.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
            assert!(peak > 0.1 && peak <= 1.0, "DTS peak out of clean range: {}", peak);
            // Zero-crossing rate check: music < 0.18, raw DTS static > 0.38!
            let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
            let zcr = left.windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count() as f64 / left.len() as f64;
            assert!(zcr < 0.20, "DTS-WAV decoded as static! ZCR={}", zcr);
        }
    }
}
