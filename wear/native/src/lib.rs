//! Native TinyASR engine for Higuaca Wear OS:
//! - Streams raw 16 kHz mono PCM16 straight to an independent `.wav` file on disk (`wav=<path>`)
//! - Low-CPU live streaming partial preview (`low_cpu = true`, `beam = 1`) with live gain boost
//! - Full-file DC-blocked + RMS-normalized `tinyasr::Transcription` pass on finish (fixes quiet
//!   wrist recordings and long 3–30 min sessions)
//! - On-demand `WatchTranscribe.transcribeWav` JNI helper to re-transcribe saved `.wav` notes
//! - Optional VAD silence auto-stop (`autostop=<ms>`) and filler cleanup (`clean=1`)

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jint, jstring},
};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct Capture {
    pcm: Sender<Vec<f32>>,
    cancelled: Arc<AtomicBool>,
}

static MODELS: OnceLock<tinyasr::Models> = OnceLock::new();
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
// Stays set after the microphone stops, until the result is delivered.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Lead silence for the short-utterance fallback pass (when no WAV file is configured).
const LEAD: usize = tinyasr::SAMPLE_RATE as usize / 4;
/// Only keep up to 20s of in-memory fallback audio when not streaming to a WAV file.
const MAX_FALLBACK_SAMPLES: usize = tinyasr::SAMPLE_RATE as usize * 20;
const PARTIAL_THROTTLE: Duration = Duration::from_millis(160);
const SPEECH_RMS_THRESHOLD: f32 = 0.012;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchOptions {
    pub lang: String,
    pub clean_fillers: bool,
    pub auto_stop_silence_ms: u32,
    pub wav_path: Option<PathBuf>,
}

impl WatchOptions {
    /// Parses `"es"` or `"es|clean=1|autostop=2500|wav=/data/.../rec.wav"`.
    pub fn parse(raw: &str) -> Self {
        let mut parts = raw.split('|');
        let lang = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("es")
            .to_string();
        let mut clean_fillers = true;
        let mut auto_stop_silence_ms = 0u32;
        let mut wav_path: Option<PathBuf> = None;
        for kv in parts {
            if let Some((k, v)) = kv.split_once('=') {
                match k.trim() {
                    "clean" => clean_fillers = v.trim() != "0" && v.trim() != "false",
                    "autostop" => {
                        if let Ok(ms) = v.trim().parse::<u32>() {
                            auto_stop_silence_ms = ms.min(10_000);
                        }
                    }
                    "wav" => {
                        let p = v.trim();
                        if !p.is_empty() {
                            wav_path = Some(PathBuf::from(p));
                        }
                    }
                    _ => {}
                }
            }
        }
        Self {
            lang,
            clean_fillers,
            auto_stop_silence_ms,
            wav_path,
        }
    }
}

fn models(dir: &Path) -> Result<&'static tinyasr::Models, String> {
    if let Some(models) = MODELS.get() {
        return Ok(models);
    }
    let mut models =
        tinyasr::Models::load_file(dir.join("en-es-it-pt.tzf"), dir.join("silero_vad.onnx"))
            .map_err(|e| format!("No se pudo cargar el modelo: {e}"))?;
    models.set_threads(std::thread::available_parallelism().map_or(2, |n| n.get().min(4)));
    Ok(MODELS.get_or_init(|| models))
}

fn chunk_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

/// Removes MEMS microphone DC bias and applies smooth 0.5 s windowed RMS auto-gain
/// so quiet wrist-distance recordings reach Silero VAD and TinyASR's optimal range.
pub fn normalize_speech_pcm(pcm: &[f32]) -> Vec<f32> {
    if pcm.is_empty() {
        return Vec::new();
    }

    // 1. One-pole DC-blocking high-pass filter (~13 Hz @ 16 kHz)
    let mut hp = Vec::with_capacity(pcm.len());
    let mut prev_x = 0.0f32;
    let mut prev_y = 0.0f32;
    for &x in pcm {
        let clean_x = if x.is_finite() { x } else { 0.0 };
        let y = clean_x - prev_x + 0.995 * prev_y;
        prev_x = clean_x;
        prev_y = y;
        hp.push(y);
    }

    // 2. Smooth windowed RMS AGC (0.5 s windows @ 16 kHz)
    const WIN: usize = 8_000;
    const TARGET_RMS: f32 = 0.12;
    const NOISE_FLOOR: f32 = 0.0025;
    const MAX_GAIN: f32 = 10.0;

    let mut out = Vec::with_capacity(hp.len());
    let mut smooth_gain = 1.0f32;

    for chunk in hp.chunks(WIN) {
        let rms = chunk_rms(chunk);
        let desired_gain = if rms > NOISE_FLOOR {
            (TARGET_RMS / rms).clamp(0.5, MAX_GAIN)
        } else {
            1.0
        };
        let alpha = if desired_gain < smooth_gain { 0.65 } else { 0.35 };
        smooth_gain += alpha * (desired_gain - smooth_gain);

        for &s in chunk {
            let scaled = s * smooth_gain;
            let limited = if scaled.abs() > 0.90 {
                scaled.signum() * (0.90 + 0.08 * ((scaled.abs() - 0.90) / 0.5).tanh())
            } else {
                scaled
            };
            out.push(limited.clamp(-0.98, 0.98));
        }
    }

    out
}

/// Zero-dependency streaming 16 kHz mono PCM16 WAV writer.
struct WavFileWriter {
    writer: BufWriter<File>,
    data_bytes: u64,
}

impl WavFileWriter {
    fn create(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear carpeta WAV: {e}"))?;
        }
        let file = File::create(path).map_err(|e| format!("No se pudo crear WAV: {e}"))?;
        let mut writer = BufWriter::with_capacity(16_384, file);
        let header = build_wav_header(0);
        writer
            .write_all(&header)
            .map_err(|e| format!("Error escribiendo cabecera WAV: {e}"))?;
        Ok(Self {
            writer,
            data_bytes: 0,
        })
    }

    fn write_f32(&mut self, samples: &[f32]) -> Result<(), String> {
        let mut buf = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            buf.extend_from_slice(&v.to_le_bytes());
        }
        self.writer
            .write_all(&buf)
            .map_err(|e| format!("Error escribiendo WAV: {e}"))?;
        self.data_bytes = self.data_bytes.saturating_add(buf.len() as u64);
        Ok(())
    }

    fn finish(mut self) -> Result<u64, String> {
        self.writer
            .flush()
            .map_err(|e| format!("Error guardando WAV: {e}"))?;
        let mut file = self
            .writer
            .into_inner()
            .map_err(|e| format!("Error cerrando WAV: {e}"))?;
        let data_u32 = self.data_bytes.min(u32::MAX as u64 - 36) as u32;
        let riff_u32 = 36u32.saturating_add(data_u32);
        file.seek(SeekFrom::Start(4))
            .map_err(|e| format!("Error seek WAV: {e}"))?;
        file.write_all(&riff_u32.to_le_bytes())
            .map_err(|e| format!("Error cabecera WAV: {e}"))?;
        file.seek(SeekFrom::Start(40))
            .map_err(|e| format!("Error seek WAV data: {e}"))?;
        file.write_all(&data_u32.to_le_bytes())
            .map_err(|e| format!("Error tamaño WAV: {e}"))?;
        let _ = file.sync_data();
        Ok(self.data_bytes)
    }
}

fn build_wav_header(data_bytes: u32) -> [u8; 44] {
    let sample_rate: u32 = tinyasr::SAMPLE_RATE;
    let byte_rate: u32 = sample_rate * 2;
    let riff_size: u32 = 36u32.saturating_add(data_bytes);
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&riff_size.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // Mono
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes()); // BlockAlign
    h[34..36].copy_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

/// Reads a 16-bit mono PCM WAV file into `Vec<f32>` in `[-1.0, 1.0]`.
pub fn read_wav_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let mut file = File::open(path).map_err(|e| format!("No se pudo abrir WAV: {e}"))?;
    let mut raw = Vec::new();
    file.read_to_end(&mut raw)
        .map_err(|e| format!("No se pudo leer WAV: {e}"))?;
    if raw.len() < 44 || &raw[0..4] != b"RIFF" || &raw[8..12] != b"WAVE" {
        return Err("Archivo WAV inválido".to_string());
    }
    // Locate the "data" chunk cleanly
    let mut pos = 12usize;
    let mut data_slice: Option<&[u8]> = None;
    while pos + 8 <= raw.len() {
        let id = &raw[pos..pos + 4];
        let size = u32::from_le_bytes([raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]]) as usize;
        pos += 8;
        if id == b"data" {
            let end = (pos.saturating_add(size)).min(raw.len());
            data_slice = Some(&raw[pos..end]);
            break;
        }
        pos = pos.saturating_add(size).saturating_add(size & 1);
    }
    let bytes = data_slice.unwrap_or(&raw[44..]);
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &pair in bytes.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes(pair);
        out.push(sample as f32 / 32768.0);
    }
    Ok(out)
}

/// Full-context normalized file transcription using TinyASR's memory-bounded `Transcription` API.
fn transcribe_pcm_full_file(
    models: &tinyasr::Models,
    pcm: &[f32],
    opts: &WatchOptions,
) -> Result<String, String> {
    if pcm.len() < 1_600 {
        return Ok(String::new());
    }
    let normalized = normalize_speech_pcm(pcm);
    let mut tx = tinyasr::Transcription::new(models, &opts.lang, tinyasr::DEFAULT_BEAM)?;
    let mut all_words: Vec<tinyasr::Word> = Vec::new();
    for chunk in normalized.chunks(16_000) {
        tx.push(chunk);
        for piece in tx.by_ref() {
            all_words.extend(piece);
        }
    }
    tx.finish();
    for piece in tx {
        all_words.extend(piece);
    }
    let raw = join(&all_words);
    Ok(if opts.clean_fillers {
        clean_dictation_text(&raw, &opts.lang)
    } else {
        raw
    })
}

/// Transcribes until the sender closes or silence auto-stop triggers. Returns `None` when cancelled.
pub fn transcribe<F>(
    dir: &Path,
    opts: &WatchOptions,
    pcm: Receiver<Vec<f32>>,
    cancelled: &AtomicBool,
    mut on_partial: F,
) -> Result<Option<String>, String>
where
    F: FnMut(&str),
{
    let models = models(dir)?;
    let session_opts = tinyasr::Options {
        low_cpu: true,
        beam: 1,
        ..Default::default()
    };
    let mut session = tinyasr::Session::new(models, &opts.lang, session_opts)?;
    let mut wav_writer = match opts.wav_path.as_deref() {
        Some(path) => WavFileWriter::create(path).ok(),
        None => None,
    };

    let mut fallback_audio = vec![0.0; LEAD];
    let mut committed: Vec<tinyasr::Word> = Vec::new();
    let mut open_text = String::new();
    let mut tail_text = String::new();
    let mut last_preview = String::new();
    let mut last_emit = Instant::now() - PARTIAL_THROTTLE;

    let mut speech_seen = false;
    let mut silent_samples: usize = 0;
    let stop_after_samples = if opts.auto_stop_silence_ms > 0 {
        (tinyasr::SAMPLE_RATE as u64 * opts.auto_stop_silence_ms as u64 / 1000) as usize
    } else {
        usize::MAX
    };

    let apply_events = |events: Vec<tinyasr::Event>,
                        committed: &mut Vec<tinyasr::Word>,
                        open_text: &mut String,
                        tail_text: &mut String| {
        for event in events {
            match event {
                tinyasr::Event::Commit(new) => {
                    committed.extend(new);
                    open_text.clear();
                }
                tinyasr::Event::Replace(all) => {
                    *committed = all;
                    open_text.clear();
                    tail_text.clear();
                }
                tinyasr::Event::Partial { open, tail } => {
                    *open_text = join(&open);
                    *tail_text = join(&tail);
                }
                tinyasr::Event::Eou { .. } => {}
            }
        }
    };

    let mut auto_stopped = false;
    while let Ok(samples) = pcm.recv() {
        if cancelled.load(Ordering::Relaxed) {
            drop(wav_writer);
            if let Some(path) = opts.wav_path.as_deref() {
                let _ = fs::remove_file(path);
            }
            return Ok(None);
        }

        // Persist raw PCM straight to disk first so the original audio is never lost.
        if let Some(writer) = wav_writer.as_mut() {
            let _ = writer.write_f32(&samples);
        } else if fallback_audio.len() < MAX_FALLBACK_SAMPLES {
            let take = (MAX_FALLBACK_SAMPLES - fallback_audio.len()).min(samples.len());
            fallback_audio.extend_from_slice(&samples[..take]);
        }

        // Gentle live gain boost for wrist-distance preview without clipping
        let boosted: Vec<f32> = samples
            .iter()
            .map(|&s| (s * 2.5).clamp(-0.98, 0.98))
            .collect();

        let rms = chunk_rms(&boosted);
        apply_events(
            session.push(&boosted),
            &mut committed,
            &mut open_text,
            &mut tail_text,
        );

        let has_words = !committed.is_empty() || !open_text.is_empty() || !tail_text.is_empty();
        if rms >= SPEECH_RMS_THRESHOLD {
            speech_seen = true;
            silent_samples = 0;
        } else if speech_seen && has_words {
            silent_samples = silent_samples.saturating_add(samples.len());
        }

        if last_emit.elapsed() >= PARTIAL_THROTTLE {
            let preview = build_preview(&committed, &open_text, &tail_text);
            if !preview.is_empty() && preview != last_preview {
                last_preview = preview.clone();
                last_emit = Instant::now();
                on_partial(&preview);
            }
        }

        if speech_seen && has_words && silent_samples >= stop_after_samples {
            auto_stopped = true;
            break;
        }
    }

    if !auto_stopped && cancelled.load(Ordering::Relaxed) {
        drop(wav_writer);
        if let Some(path) = opts.wav_path.as_deref() {
            let _ = fs::remove_file(path);
        }
        return Ok(None);
    }

    let wav_bytes_written = match wav_writer {
        Some(w) => w.finish().unwrap_or(0),
        None => 0,
    };

    apply_events(
        session.finish(),
        &mut committed,
        &mut open_text,
        &mut tail_text,
    );
    drop(pcm);

    // If an independent WAV file was recorded, run full-context normalized `tinyasr::Transcription`
    // over the complete file so quiet/long multi-minute watch recordings never miss words.
    if let Some(wav_path) = opts.wav_path.as_deref()
        && wav_bytes_written >= 3_200
        && let Ok(full_pcm) = read_wav_16k_mono(wav_path)
        && let Ok(full_text) = transcribe_pcm_full_file(models, &full_pcm, opts)
        && !full_text.is_empty()
    {
        return Ok(Some(full_text));
    }

    if committed.is_empty() && fallback_audio.len() > LEAD {
        let full_text = transcribe_pcm_full_file(models, &fallback_audio, opts)?;
        return Ok(Some(full_text));
    }

    let raw = join(&committed);
    let final_text = if opts.clean_fillers {
        clean_dictation_text(&raw, &opts.lang)
    } else {
        raw
    };
    Ok(Some(final_text))
}

fn build_preview(committed: &[tinyasr::Word], open: &str, tail: &str) -> String {
    let mut parts = Vec::with_capacity(3);
    let c = join(committed);
    if !c.is_empty() {
        parts.push(c);
    }
    if !open.trim().is_empty() {
        parts.push(open.trim().to_string());
    }
    if !tail.trim().is_empty() {
        parts.push(tail.trim().to_string());
    }
    parts.join(" ")
}

fn join(words: &[tinyasr::Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !word.join && !text.is_empty() && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text.trim().to_string()
}

fn is_single_filler(core_lower: &str, lang: &str) -> bool {
    let common = matches!(
        core_lower,
        "eh" | "ehh" | "ehhh" | "em" | "emm" | "emmm" | "mmm" | "mmmm" | "um" | "umm" | "uh" | "uhh"
    );
    if common {
        return true;
    }
    match lang {
        "es" => matches!(core_lower, "este" | "estee" | "eeh"),
        "pt" => matches!(core_lower, "tipo" | "hã" | "hum"),
        "it" => matches!(core_lower, "cioè" | "allora" | "ehm"),
        _ => false,
    }
}

fn strip_edge_punct(token: &str) -> (&str, &str, &str) {
    let mut start = 0;
    let mut end = token.len();
    for (idx, ch) in token.char_indices() {
        if ch.is_alphanumeric() {
            start = idx;
            break;
        }
        start = idx + ch.len_utf8();
    }
    for (idx, ch) in token.char_indices().rev() {
        if ch.is_alphanumeric() {
            end = idx + ch.len_utf8();
            break;
        }
        end = idx;
    }
    if start >= end {
        ("", token, "")
    } else {
        (&token[..start], &token[start..end], &token[end..])
    }
}

/// Fast, allocation-light filler & repetition cleanup tailored for on-watch voice notes.
pub fn clean_dictation_text(input: &str, lang: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let raw_tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut kept: Vec<String> = Vec::with_capacity(raw_tokens.len());
    let mut prev_core_lower = String::new();
    let mut i = 0;

    while i < raw_tokens.len() {
        let tok = raw_tokens[i];
        let (lead, core, trail) = strip_edge_punct(tok);
        let core_lower = core.to_lowercase();

        // Two-word Spanish filler: "o sea," / "o sea"
        if lang == "es" && core_lower == "o" && i + 1 < raw_tokens.len() {
            let (_, next_core, next_trail) = strip_edge_punct(raw_tokens[i + 1]);
            if next_core.eq_ignore_ascii_case("sea") && (next_trail.contains(',') || i == 0) {
                i += 2;
                continue;
            }
        }

        // Single-word spoken filler (keep trailing sentence punctuation if attached)
        if !core_lower.is_empty() && is_single_filler(&core_lower, lang) && lead.is_empty() {
            if !trail.is_empty() && trail != "," && let Some(last) = kept.last_mut() {
                last.push_str(trail);
            }
            i += 1;
            continue;
        }

        // Collapse immediate stutter repetitions ("el el archivo" -> "el archivo")
        if !core_lower.is_empty() && core_lower == prev_core_lower && lead.is_empty() {
            if !trail.is_empty() && let Some(last) = kept.last_mut() && !last.ends_with(trail) {
                last.push_str(trail);
            }
            i += 1;
            continue;
        }

        if !core_lower.is_empty() {
            prev_core_lower = core_lower;
        }
        kept.push(tok.to_string());
        i += 1;
    }

    let mut out = kept.join(" ");
    // Fix stray spaces before punctuation & leading stray commas
    for punct in [",", ".", ";", ":", "!", "?"] {
        let spaced = format!(" {punct}");
        while out.contains(&spaced) {
            out = out.replace(&spaced, punct);
        }
    }
    let out = out.trim_start_matches([',', ' ']).trim();
    capitalize_first(out)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    out.push_str(chars.as_str());
    out
}

fn deliver(vm: &JavaVM, target: &GlobalRef, state: &str, text: &str) {
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let sent = (|| -> jni::errors::Result<()> {
        let state = env.new_string(state)?;
        let text = env.new_string(text)?;
        env.call_method(
            target,
            "onDictation",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&state), JValue::Object(&text)],
        )?;
        Ok(())
    })();
    if sent.is_err() {
        let _ = env.exception_clear();
    }
}

/// On the watch, `mode` is `"<lang>"` or `"<lang>|clean=1|autostop=<ms>|wav=<abs_path>"`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_begin(
    mut env: JNIEnv,
    this: JObject,
    mode: JString,
    data_dir: JString,
) -> jstring {
    let start = || -> Result<(), String> {
        let mode_str: String = env.get_string(&mode).map_err(|e| e.to_string())?.into();
        let data_dir: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let opts = WatchOptions::parse(&mode_str);
        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let target = env.new_global_ref(this).map_err(|e| e.to_string())?;
        if BUSY.swap(true, Ordering::AcqRel) {
            return Err("Espera al dictado anterior".into());
        }
        let (pcm, receiver) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        *CAPTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Capture {
            pcm,
            cancelled: cancelled.clone(),
        });
        std::thread::spawn(move || {
            let dir = PathBuf::from(data_dir).join("files/models");
            let vm_ref = &vm;
            let target_ref = &target;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                transcribe(&dir, &opts, receiver, &cancelled, |partial| {
                    deliver(vm_ref, target_ref, "partial", partial);
                })
            }))
            .unwrap_or_else(|_| Err("Falló la transcripción".into()));
            CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).take();
            BUSY.store(false, Ordering::Release);
            match result {
                Ok(Some(text)) if text.is_empty() => {
                    deliver(&vm, &target, "idle", "No se detectó voz")
                }
                Ok(Some(text)) => deliver(&vm, &target, "done", &text),
                Ok(None) => deliver(&vm, &target, "idle", "Cancelado"),
                Err(e) => deliver(&vm, &target, "error", &e),
            }
        });
        Ok(())
    };
    match start() {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env
            .new_string(e)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut()),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_push(
    env: JNIEnv,
    _: JObject,
    samples: JShortArray,
    count: jint,
) -> jboolean {
    if !(1..=4096).contains(&count) {
        return 0;
    }
    let mut buffer = [0i16; 4096];
    let pcm = &mut buffer[..count as usize];
    if env.get_short_array_region(&samples, 0, pcm).is_err() {
        return 0;
    }
    let capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    capture.as_ref().is_some_and(|c| {
        c.pcm
            .send(pcm.iter().map(|&v| v as f32 / 32768.0).collect())
            .is_ok()
    }) as jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_finish(
    _: JNIEnv,
    _: JObject,
    cancel: jboolean,
) {
    // Dropping the sender ends the transcription.
    if let Some(capture) = CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        capture.cancelled.store(cancel != 0, Ordering::Relaxed);
    }
}

/// Re-transcribes a saved `.wav` note on the watch using full-context normalized TinyASR.
/// Returns the transcript string, or `"ERR:<reason>"` if an error occurred.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_WatchTranscribe_transcribeWav(
    mut env: JNIEnv,
    _: JObject,
    data_dir: JString,
    wav_path: JString,
    mode: JString,
) -> jstring {
    let mut run = || -> Result<String, String> {
        let data_dir: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let wav_path: String = env.get_string(&wav_path).map_err(|e| e.to_string())?.into();
        let mode_str: String = env.get_string(&mode).map_err(|e| e.to_string())?.into();
        let opts = WatchOptions::parse(&mode_str);
        let dir = PathBuf::from(data_dir).join("files/models");
        let models = models(&dir)?;
        let pcm = read_wav_16k_mono(Path::new(&wav_path))?;
        transcribe_pcm_full_file(models, &pcm, &opts)
    };
    let output = match run() {
        Ok(text) => text,
        Err(e) => format!("ERR:{e}"),
    };
    env.new_string(output)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_structured_watch_options() {
        let plain = WatchOptions::parse("en");
        assert_eq!(plain.lang, "en");
        assert!(plain.clean_fillers);
        assert_eq!(plain.auto_stop_silence_ms, 0);
        assert!(plain.wav_path.is_none());

        let full = WatchOptions::parse("es|clean=0|autostop=3500|wav=/tmp/test.wav");
        assert_eq!(full.lang, "es");
        assert!(!full.clean_fillers);
        assert_eq!(full.auto_stop_silence_ms, 3500);
        assert_eq!(full.wav_path, Some(PathBuf::from("/tmp/test.wav")));
    }

    #[test]
    fn cleans_fillers_stutters_and_punctuation_spacing() {
        assert_eq!(
            clean_dictation_text("eh hola hola, o sea, nos vemos el el viernes .", "es"),
            "Hola, nos vemos el viernes."
        );
        assert_eq!(
            clean_dictation_text("um the the report is ready!", "en"),
            "The report is ready!"
        );
        assert_eq!(clean_dictation_text("eh, emm", "es"), "");
    }

    #[test]
    fn normalizes_quiet_watch_audio_and_roundtrips_wav() {
        let sr = 16_000;
        let quiet: Vec<f32> = (0..sr)
            .map(|i| 0.12 + (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr as f32).sin() * 0.025)
            .collect();
        let norm = normalize_speech_pcm(&quiet);
        let rms = chunk_rms(&norm[sr / 2..]);
        assert!(rms > 0.06, "Expected quiet watch audio boosted, got rms={rms}");
        assert!(norm.iter().all(|&s| s.abs() <= 0.98));

        let path = std::env::temp_dir().join("higuaca_wear_test.wav");
        let mut writer = WavFileWriter::create(&path).unwrap();
        writer.write_f32(&norm).unwrap();
        let bytes = writer.finish().unwrap();
        assert_eq!(bytes, (sr * 2) as u64);

        let read_back = read_wav_16k_mono(&path).unwrap();
        assert_eq!(read_back.len(), sr);
        let _ = fs::remove_file(&path);
    }
}
