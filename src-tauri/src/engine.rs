use crate::catalog::find_pack_for_language;
use crate::model_manager::installed_packs;
use crate::storage::{Settings, VocabularyData};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartialTranscriptEvent {
    pub committed: String,
    pub open: String,
    pub tail: String,
    pub full_preview: String,
    pub language: String,
}

#[derive(Debug, Clone)]
pub struct TranscriptionResult {
    pub raw_text: String,
    pub language: String,
    pub model_file: String,
    pub duration_ms: u64,
    pub word_count: usize,
}

/// Manages loaded TinyASR models and TinyLID in RAM so repeat dictations start instantaneously.
pub struct TinyAsrRuntime {
    models_dir: PathBuf,
    loaded_asr: HashMap<String, Arc<tinyasr::Models>>,
    loaded_lid: Option<Arc<tinyasr::lid::Model>>,
    threads: usize,
    use_tinypar: bool,
}

impl TinyAsrRuntime {
    pub fn new(models_dir: PathBuf, threads: usize, use_tinypar: bool) -> Self {
        Self {
            models_dir,
            loaded_asr: HashMap::new(),
            loaded_lid: None,
            threads: threads.clamp(1, 8),
            use_tinypar,
        }
    }

    pub fn update_config(&mut self, threads: usize, use_tinypar: bool) {
        let clamped = threads.clamp(1, 8);
        if self.threads != clamped || self.use_tinypar != use_tinypar {
            self.threads = clamped;
            self.use_tinypar = use_tinypar;
            self.loaded_asr.clear();
            self.loaded_lid = None;
        }
    }

    pub fn evict_model(&mut self, file: &str) {
        if file == "tinylid.bin" {
            self.loaded_lid = None;
        } else if file == "tinypar.tpar" || file == "silero_vad.onnx" {
            self.loaded_asr.clear();
            self.loaded_lid = None;
        } else {
            self.loaded_asr.remove(file);
        }
    }

    pub fn load_asr_pack(&mut self, model_file: &str) -> Result<Arc<tinyasr::Models>, String> {
        if let Some(cached) = self.loaded_asr.get(model_file) {
            return Ok(cached.clone());
        }

        let asr_path = self.models_dir.join(model_file);
        let vad_path = self.models_dir.join("silero_vad.onnx");

        if !asr_path.is_file() {
            return Err(format!(
                "El modelo {model_file} no está descargado. Descárgalo en la pestaña Idiomas y Modelos."
            ));
        }
        if !vad_path.is_file() {
            return Err(
                "Falta el modelo base Silero VAD (silero_vad.onnx). Descárgalo en Idiomas y Modelos."
                    .to_string(),
            );
        }

        let mut models = tinyasr::Models::load_file(&asr_path, &vad_path)
            .map_err(|e| format!("Error cargando modelo TinyASR ({model_file}): {e}"))?;

        models.set_threads(self.threads);

        if self.use_tinypar {
            let para_path = self.models_dir.join("tinypar.tpar");
            if para_path.is_file()
                && let Err(e) = models.set_para_file(Some(&para_path)) {
                    log::warn!("TinyPar ignored ({e})");
                }
        }

        let arc = Arc::new(models);
        // Keep up to 3 warm models in RAM (~120 MiB each) for snappy multilingual switching
        if self.loaded_asr.len() >= 3
            && let Some(first_key) = self.loaded_asr.keys().next().cloned() {
                self.loaded_asr.remove(&first_key);
            }
        self.loaded_asr.insert(model_file.to_string(), arc.clone());
        Ok(arc)
    }

    pub fn load_lid(&mut self) -> Result<Option<Arc<tinyasr::lid::Model>>, String> {
        if let Some(cached) = &self.loaded_lid {
            return Ok(Some(cached.clone()));
        }
        let lid_path = self.models_dir.join("tinylid.bin");
        if !lid_path.is_file() {
            return Ok(None);
        }
        let mut lid = tinyasr::lid::Model::from_file(&lid_path)
            .map_err(|e| format!("Error cargando TinyLID: {e}"))?;
        let vad_path = self.models_dir.join("silero_vad.onnx");
        if vad_path.is_file()
            && let Ok(vad_bytes) = std::fs::read(&vad_path) {
                let _ = lid.set_vad(&vad_bytes);
            }
        lid.set_threads(self.threads.min(4));
        let arc = Arc::new(lid);
        self.loaded_lid = Some(arc.clone());
        Ok(Some(arc))
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }
}

/// Runs a complete live streaming TinyASR session until the audio channel closes or is cancelled.
pub fn run_streaming_session(
    runtime: Arc<Mutex<TinyAsrRuntime>>,
    pcm_rx: Receiver<Vec<f32>>,
    settings: Settings,
    vocab: VocabularyData,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    on_partial: impl Fn(PartialTranscriptEvent) + Send + 'static,
) -> Result<TranscriptionResult, String> {
    let started = Instant::now();
    let context_phrases: Vec<String> = vocab
        .dictionary
        .iter()
        .filter(|d| d.enabled && !d.term.trim().is_empty())
        .map(|d| d.term.trim().to_string())
        .collect();

    let is_auto = settings.language.eq_ignore_ascii_case("auto");

    // If auto-detect is requested and TinyLID + multiple models are installed, gather ~1.6s of audio first.
    let (active_lang, model_file, models, buffered_audio) = if is_auto {
        resolve_auto_language(&runtime, &pcm_rx, &settings, &cancelled)?
    } else {
        let pack = find_pack_for_language(&settings.language).ok_or_else(|| {
            format!(
                "Idioma no reconocido en el catálogo de TinyASR: {}",
                settings.language
            )
        })?;
        let models = {
            let mut rt = runtime.lock().map_err(|_| "Runtime lock poisoned")?;
            rt.update_config(settings.threads, settings.use_tinypar);
            rt.load_asr_pack(pack.file)?
        };
        (
            settings.language.clone(),
            pack.file.to_string(),
            models,
            Vec::new(),
        )
    };

    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(TranscriptionResult {
            raw_text: String::new(),
            language: active_lang,
            model_file,
            duration_ms: started.elapsed().as_millis() as u64,
            word_count: 0,
        });
    }

    let options = tinyasr::Options {
        beam: settings.beam_size.clamp(1, 8),
        ..tinyasr::Options::default()
    };

    let mut session = tinyasr::Session::new(&models, &active_lang, options)
        .map_err(|e| format!("No se pudo iniciar sesión TinyASR para '{active_lang}': {e}"))?;

    if !context_phrases.is_empty() {
        let phrase_refs: Vec<&str> = context_phrases.iter().map(|s| s.as_str()).collect();
        session.set_context_phrases(&phrase_refs, tinyasr::DEFAULT_CONTEXT_SCORE);
    }

    let mut committed_words: Vec<tinyasr::Word> = Vec::new();
    let mut chunk_buf: Vec<f32> = buffered_audio;
    // Feed TinyASR in ~320 ms chunks (5120 samples @ 16kHz) for snappy streaming partials
    const STREAM_CHUNK: usize = 5120;

    let mut process_events = |events: Vec<tinyasr::Event>| {
        let mut open_words: Vec<tinyasr::Word> = Vec::new();
        let mut tail_words: Vec<tinyasr::Word> = Vec::new();
        let mut changed = false;

        for ev in events {
            match ev {
                tinyasr::Event::Commit(words) => {
                    committed_words.extend(words);
                    changed = true;
                }
                tinyasr::Event::Replace(words) => {
                    committed_words = words;
                    changed = true;
                }
                tinyasr::Event::Partial { open, tail } => {
                    open_words = open;
                    tail_words = tail;
                    changed = true;
                }
                tinyasr::Event::Eou { .. } => {}
            }
        }

        if changed {
            let committed = format_words(&committed_words);
            let open = format_words(&open_words);
            let tail = format_words(&tail_words);
            let full_preview = join_segments(&[&committed, &open, &tail]);
            on_partial(PartialTranscriptEvent {
                committed,
                open,
                tail,
                full_preview,
                language: active_lang.clone(),
            });
        }
    };

    // Replay any buffered audio collected during TinyLID detection
    if !chunk_buf.is_empty() {
        let drained = std::mem::take(&mut chunk_buf);
        for slice in drained.chunks(STREAM_CHUNK) {
            let events = session.push(slice);
            process_events(events);
        }
    }

    // Main live streaming loop
    loop {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(TranscriptionResult {
                raw_text: String::new(),
                language: active_lang,
                model_file,
                duration_ms: started.elapsed().as_millis() as u64,
                word_count: 0,
            });
        }

        match pcm_rx.recv_timeout(Duration::from_millis(60)) {
            Ok(samples) => {
                chunk_buf.extend_from_slice(&samples);
                while chunk_buf.len() >= STREAM_CHUNK {
                    let block: Vec<f32> = chunk_buf.drain(..STREAM_CHUNK).collect();
                    let events = session.push(&block);
                    process_events(events);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if !chunk_buf.is_empty() {
        let events = session.push(&chunk_buf);
        process_events(events);
    }

    // High-accuracy full-context second-pass finalization (+ TinyPar paragraphs if installed)
    let final_events = session.finish();
    process_events(final_events);

    let raw_text = format_words(&committed_words).trim().to_string();
    let word_count = raw_text.split_whitespace().count();
    let duration_ms = started.elapsed().as_millis() as u64;

    Ok(TranscriptionResult {
        raw_text,
        language: active_lang,
        model_file,
        duration_ms,
        word_count,
    })
}

fn resolve_auto_language(
    runtime: &Arc<Mutex<TinyAsrRuntime>>,
    pcm_rx: &Receiver<Vec<f32>>,
    settings: &Settings,
    cancelled: &Arc<std::sync::atomic::AtomicBool>,
) -> Result<(String, String, Arc<tinyasr::Models>, Vec<f32>), String> {
    let (models_dir, lid_opt) = {
        let mut rt = runtime.lock().map_err(|_| "Runtime lock poisoned")?;
        rt.update_config(settings.threads, settings.use_tinypar);
        let dir = rt.models_dir().to_path_buf();
        let lid = rt.load_lid()?;
        (dir, lid)
    };

    let installed = installed_packs(&models_dir);
    if installed.is_empty() {
        return Err(
            "No tienes ningún modelo de idioma descargado todavía. Ve a Idiomas y Modelos para descargar Español o Inglés."
                .to_string(),
        );
    }

    // Collect candidates across all installed packs
    let candidates: Vec<&str> = installed
        .iter()
        .flat_map(|p| p.langs.iter().copied())
        .collect();

    // If TinyLID isn't installed or only 1 language exists, use fallback/first installed immediately
    let Some(lid) = lid_opt else {
        let lang = pick_fallback_lang(&installed, &settings.fallback_language);
        let pack = find_pack_for_language(&lang).unwrap_or(installed[0]);
        let models = runtime
            .lock()
            .map_err(|_| "Runtime lock poisoned")?
            .load_asr_pack(pack.file)?;
        return Ok((lang, pack.file.to_string(), models, Vec::new()));
    };

    if candidates.len() <= 1 {
        let lang = candidates[0].to_string();
        let models = runtime
            .lock()
            .map_err(|_| "Runtime lock poisoned")?
            .load_asr_pack(installed[0].file)?;
        return Ok((lang, installed[0].file.to_string(), models, Vec::new()));
    }

    // Buffer up to ~1.5s of audio (24,000 samples) or until recording stops, then run TinyLID
    let mut buffer = Vec::with_capacity(24_000);
    while buffer.len() < 24_000 {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        match pcm_rx.recv_timeout(Duration::from_millis(60)) {
            Ok(chunk) => buffer.extend_from_slice(&chunk),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let detected_lang = lid
        .detect(&buffer, &candidates)
        .filter(|(_, prob)| *prob >= 0.40)
        .map(|(lang, _)| lang)
        .unwrap_or_else(|| pick_fallback_lang(&installed, &settings.fallback_language));

    let pack = find_pack_for_language(&detected_lang)
        .filter(|p| models_dir.join(p.file).is_file())
        .unwrap_or(installed[0]);

    let models = runtime
        .lock()
        .map_err(|_| "Runtime lock poisoned")?
        .load_asr_pack(pack.file)?;

    Ok((detected_lang, pack.file.to_string(), models, buffer))
}

fn pick_fallback_lang(
    installed: &[&'static crate::catalog::ModelPackSpec],
    preferred: &str,
) -> String {
    for pack in installed {
        if let Some(found) = pack
            .langs
            .iter()
            .find(|&&l| l.eq_ignore_ascii_case(preferred))
        {
            return (*found).to_string();
        }
    }
    installed
        .first()
        .and_then(|p| p.langs.first())
        .copied()
        .unwrap_or("es")
        .to_string()
}

pub fn format_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for word in words {
        if word.text.is_empty() {
            continue;
        }
        if word.text == "\n" || word.text == "\n\n" {
            out.push_str(&word.text);
            continue;
        }
        let needs_space = !word.join
            && !out.is_empty()
            && !out.ends_with([' ', '\n', '\t']);
        if needs_space {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
    out
}

fn join_segments(parts: &[&str]) -> String {
    let mut out = String::new();
    for part in parts {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tinyasr_words_respecting_join_and_paragraphs() {
        let words = vec![
            tinyasr::Word { text: "Hola,".into(), start: 0.0, end: 0.4, join: false },
            tinyasr::Word { text: "mundo.".into(), start: 0.4, end: 0.8, join: false },
            tinyasr::Word { text: "\n\n".into(), start: 0.8, end: 0.8, join: true },
            tinyasr::Word { text: "Siguiente".into(), start: 1.0, end: 1.5, join: false },
            tinyasr::Word { text: "párrafo.".into(), start: 1.5, end: 2.0, join: false },
        ];
        assert_eq!(format_words(&words), "Hola, mundo.\n\nSiguiente párrafo.");
    }

    #[test]
    fn formats_joined_cjk_words_and_joins_partial_segments() {
        let words = vec![
            tinyasr::Word { text: "你".into(), start: 0.0, end: 0.2, join: false },
            tinyasr::Word { text: "好".into(), start: 0.2, end: 0.4, join: true },
            tinyasr::Word { text: "".into(), start: 0.4, end: 0.4, join: false },
            tinyasr::Word { text: "世界".into(), start: 0.4, end: 0.7, join: true },
        ];
        assert_eq!(format_words(&words), "你好世界");

        assert_eq!(join_segments(&["Hola", " ", "mundo", ""]), "Hola mundo");
        assert_eq!(join_segments(&["Linea 1\n", "Linea 2"]), "Linea 1 Linea 2");
    }

    #[test]
    fn picks_preferred_or_first_installed_fallback_language() {
        let pack = crate::catalog::find_pack_by_id("en-es-it-pt").unwrap();
        assert_eq!(pick_fallback_lang(&[pack], "pt"), "pt");
        assert_eq!(pick_fallback_lang(&[pack], "ja"), "es");
    }
}

