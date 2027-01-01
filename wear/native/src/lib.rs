//! Native TinyASR engine for Higuaca Wear OS:
//! - Live streaming partial transcripts (`state = "partial"`)
//! - Optional VAD silence auto-stop (`autostop=<ms>`)
//! - Fast zero-dependency filler & repetition cleanup (`clean=1`)
//! - Long-recording safe audio retention cap (for 2nd-pass fallback)

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jint, jstring},
};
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

/// Lead silence for the short-utterance fallback pass.
const LEAD: usize = tinyasr::SAMPLE_RATE as usize / 4;
/// Only keep up to 20s of fallback audio so 30-min watch recordings use minimal RAM.
const MAX_FALLBACK_SAMPLES: usize = tinyasr::SAMPLE_RATE as usize * 20;
const PARTIAL_THROTTLE: Duration = Duration::from_millis(130);
const SPEECH_RMS_THRESHOLD: f32 = 0.015;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchOptions {
    pub lang: String,
    pub clean_fillers: bool,
    pub auto_stop_silence_ms: u32,
}

impl WatchOptions {
    /// Parses `"es"` or `"es|clean=1|autostop=2500"`.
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
        for kv in parts {
            if let Some((k, v)) = kv.split_once('=') {
                match k.trim() {
                    "clean" => clean_fillers = v.trim() != "0" && v.trim() != "false",
                    "autostop" => {
                        if let Ok(ms) = v.trim().parse::<u32>() {
                            auto_stop_silence_ms = ms.min(10_000);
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
    let mut session = tinyasr::Session::new(models, &opts.lang, Default::default())?;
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
            return Ok(None);
        }

        let rms = chunk_rms(&samples);
        apply_events(
            session.push(&samples),
            &mut committed,
            &mut open_text,
            &mut tail_text,
        );

        if fallback_audio.len() < MAX_FALLBACK_SAMPLES {
            let take = (MAX_FALLBACK_SAMPLES - fallback_audio.len()).min(samples.len());
            fallback_audio.extend_from_slice(&samples[..take]);
        }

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
        return Ok(None);
    }

    apply_events(
        session.finish(),
        &mut committed,
        &mut open_text,
        &mut tail_text,
    );
    drop(pcm);

    if committed.is_empty() && fallback_audio.len() > LEAD {
        // Short utterance fallback pass with leading silence.
        let mut again = tinyasr::Transcription::new(models, &opts.lang, tinyasr::DEFAULT_BEAM)?;
        again.push(&fallback_audio);
        again.finish();
        committed = again.flatten().collect();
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

/// On the watch, `mode` is `"<lang>"` or `"<lang>|clean=1|autostop=<ms>"`.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_structured_watch_options() {
        let plain = WatchOptions::parse("en");
        assert_eq!(plain.lang, "en");
        assert!(plain.clean_fillers);
        assert_eq!(plain.auto_stop_silence_ms, 0);

        let full = WatchOptions::parse("es|clean=0|autostop=3500");
        assert_eq!(full.lang, "es");
        assert!(!full.clean_fillers);
        assert_eq!(full.auto_stop_silence_ms, 3500);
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
}
