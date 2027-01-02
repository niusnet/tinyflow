use crate::catalog::find_pack_for_language;
use crate::diarizer::{TurnCandidate, diarize_turns, group_words_into_turns};
use crate::engine::TinyAsrRuntime;
use crate::hf_hub;
use crate::model_manager::installed_packs;
use crate::multi_engine::MultiEngineRuntime;
use crate::pipeline;
use crate::storage::{
    AsrEngineKind, CustomHfModel, DiarizationMode, SessionRecord, Settings, SpeakerProfile,
    SpeakerSegment, VocabularyData,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const SPEAKER_COLORS: &[&str] = &[
    "#E85D3F", // Coral
    "#2EA06C", // Emerald
    "#3B82F6", // Cobalt
    "#D98A2B", // Amber
    "#14B8A6", // Teal
    "#EC4899", // Rose
    "#84CC16", // Lime
    "#F97316", // Orange
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedFileResult {
    pub path: String,
    pub format: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct RawTrackTranscription {
    pub words: Vec<tinyasr::Word>,
    pub language: String,
    pub model_file: String,
}

/// Transcribes a complete 16 kHz mono PCM buffer using TinyASR's memory-bounded `Transcription` file mode
/// (constant ~2-3 MiB RAM even for multi-hour recordings) with word-level timestamps.
pub fn transcribe_pcm_with_tinyasr(
    runtime: &Arc<Mutex<TinyAsrRuntime>>,
    pcm_16k: &[f32],
    settings: &Settings,
    vocab: &VocabularyData,
    language_override: Option<&str>,
) -> Result<RawTrackTranscription, String> {
    if pcm_16k.len() < 1600 {
        return Ok(RawTrackTranscription {
            words: Vec::new(),
            language: language_override
                .unwrap_or(&settings.language)
                .to_string(),
            model_file: String::new(),
        });
    }

    let normalized = crate::audio_file::normalize_speech_pcm(pcm_16k);
    let requested_lang = language_override
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&settings.language);

    let (active_lang, model_file, models) =
        resolve_models_for_pcm(runtime, &normalized, requested_lang, settings)?;

    let mut tx = tinyasr::Transcription::new(&models, &active_lang, settings.beam_size.clamp(1, 8))
        .map_err(|e| format!("Error iniciando TinyASR Transcription ({active_lang}): {e}"))?;

    let context_phrases: Vec<String> = vocab
        .dictionary
        .iter()
        .filter(|d| d.enabled && !d.term.trim().is_empty())
        .map(|d| d.term.trim().to_string())
        .collect();
    if !context_phrases.is_empty() {
        let refs: Vec<&str> = context_phrases.iter().map(|s| s.as_str()).collect();
        tx.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
    }

    // Feed in 1-second chunks so TinyASR drains sliding window cleanly
    let mut all_words = Vec::new();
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

    Ok(RawTrackTranscription {
        words: all_words,
        language: active_lang,
        model_file,
    })
}

fn resolve_models_for_pcm(
    runtime: &Arc<Mutex<TinyAsrRuntime>>,
    pcm_16k: &[f32],
    requested_lang: &str,
    settings: &Settings,
) -> Result<(String, String, Arc<tinyasr::Models>), String> {
    let mut rt = runtime.lock().map_err(|_| "Runtime lock poisoned")?;
    rt.update_config(settings.threads, settings.use_tinypar);
    let models_dir = rt.models_dir().to_path_buf();

    if requested_lang.eq_ignore_ascii_case("auto") {
        let installed = installed_packs(&models_dir);
        if installed.is_empty() {
            return Err(
                "No tienes ningún modelo de idioma descargado. Ve a 'Idiomas' y descarga al menos uno."
                    .to_string(),
            );
        }
        let candidates: Vec<&str> = installed
            .iter()
            .flat_map(|p| p.langs.iter().copied())
            .collect();

        let detected = if let Ok(Some(lid)) = rt.load_lid() {
            let sample_len = pcm_16k.len().min(16_000 * 30);
            lid.detect(&pcm_16k[..sample_len], &candidates)
                .filter(|(_, p)| *p >= 0.35)
                .map(|(l, _)| l)
        } else {
            None
        };

        let chosen_lang = detected.unwrap_or_else(|| {
            for pack in &installed {
                if let Some(&l) = pack
                    .langs
                    .iter()
                    .find(|&&l| l.eq_ignore_ascii_case(&settings.fallback_language))
                {
                    return l.to_string();
                }
            }
            installed[0].langs[0].to_string()
        });

        let pack = find_pack_for_language(&chosen_lang)
            .filter(|p| models_dir.join(p.file).is_file())
            .unwrap_or(installed[0]);
        let models = rt.load_asr_pack(pack.file)?;
        Ok((chosen_lang, pack.file.to_string(), models))
    } else {
        let pack = find_pack_for_language(requested_lang)
            .ok_or_else(|| format!("Idioma no encontrado en TinyASR: {requested_lang}"))?;
        let models = rt.load_asr_pack(pack.file)?;
        Ok((requested_lang.to_string(), pack.file.to_string(), models))
    }
}

#[allow(clippy::too_many_arguments)]
fn transcribe_pcm_with_active_engine(
    runtime: &Arc<Mutex<TinyAsrRuntime>>,
    multi_runtime: &Arc<Mutex<MultiEngineRuntime>>,
    models_dir: &Path,
    custom_models: &[CustomHfModel],
    pcm_16k: &[f32],
    settings: &Settings,
    vocab: &VocabularyData,
    language_override: Option<&str>,
) -> Result<RawTrackTranscription, String> {
    if settings.asr_engine != AsrEngineKind::TinyAsr
        && let Some(model_id) = settings.active_model_id.as_deref()
        && let Some(model) = hf_hub::find_hf_model(model_id, custom_models)
        && model.engine == settings.asr_engine
    {
        let normalized = crate::audio_file::normalize_speech_pcm(pcm_16k);
        let lang_hint = language_override
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&settings.language);
        let mut guard = multi_runtime
            .lock()
            .map_err(|_| "Multi-engine runtime lock poisoned".to_string())?;
        let out = guard.transcribe(models_dir, &model, &normalized, lang_hint)?;
        return Ok(RawTrackTranscription {
            words: out.words,
            language: out.language,
            model_file: out.model_label,
        });
    }

    transcribe_pcm_with_tinyasr(runtime, pcm_16k, settings, vocab, language_override)
}

/// Persists the raw recorded/uploaded audio as a standalone 16 kHz mono WAV file under `recordings_dir`
/// so the user can always play back, download, or re-transcribe the original source audio.
pub fn save_session_audio_wav(
    recordings_dir: &Path,
    session_id: &str,
    mic_pcm: &[f32],
    system_pcm: Option<&[f32]>,
) -> Option<String> {
    let mono = match system_pcm {
        Some(sys) if !sys.is_empty() && !mic_pcm.is_empty() => {
            crate::audio_file::mix_tracks_to_mono(mic_pcm, sys)
        }
        Some(sys) if !sys.is_empty() => sys.to_vec(),
        _ => mic_pcm.to_vec(),
    };
    if mono.is_empty() {
        return None;
    }
    if fs::create_dir_all(recordings_dir).is_err() {
        return None;
    }
    let file_name = format!("{}.wav", crate::security::sanitize_filename(session_id, "session"));
    let path = crate::security::safe_join_under(recordings_dir, &file_name).ok()?;
    let wav_bytes = crate::audio_file::encode_wav_16k_mono(&mono);
    fs::write(&path, wav_bytes).ok()?;
    Some(file_name)
}

/// Builds a complete speaker-attributed `SessionRecord` from either:
/// - a single uploaded audio file (`mic_pcm` = file audio, `system_pcm` = None)
/// - a live meeting with optional dual-channel loopback (`mic_pcm` = You, `system_pcm` = Call audio)
#[allow(clippy::too_many_arguments)]
pub async fn build_session_record(
    runtime: Arc<Mutex<TinyAsrRuntime>>,
    multi_runtime: Arc<Mutex<MultiEngineRuntime>>,
    models_dir: &Path,
    recordings_dir: &Path,
    custom_models: Vec<CustomHfModel>,
    title: String,
    source: &str,
    file_name: Option<String>,
    existing_audio_file: Option<String>,
    mic_pcm: Vec<f32>,
    system_pcm: Option<Vec<f32>>,
    settings: Settings,
    vocab: VocabularyData,
    diarization_override: Option<DiarizationMode>,
    language_override: Option<String>,
) -> Result<SessionRecord, String> {
    let session_id = Uuid::new_v4().to_string();
    let mode = diarization_override.unwrap_or(settings.diarization_mode);
    let has_system = system_pcm
        .as_ref()
        .is_some_and(|s| s.len() >= 4800 && has_signal(s));

    // Persist the original audio to disk BEFORE transcribing so a recording is never lost.
    let audio_file = match existing_audio_file {
        Some(existing) if !existing.trim().is_empty() => Some(existing),
        _ => save_session_audio_wav(recordings_dir, &session_id, &mic_pcm, system_pcm.as_deref()),
    };

    let duration_samples = mic_pcm
        .len()
        .max(system_pcm.as_ref().map(|s| s.len()).unwrap_or(0));
    let duration_ms = ((duration_samples as f64 / tinyasr::SAMPLE_RATE as f64) * 1000.0).round() as u64;

    let mut segments: Vec<SpeakerSegment> = Vec::new();
    let mut speaker_map: HashMap<String, SpeakerProfile> = HashMap::new();
    let mut primary_lang = language_override
        .clone()
        .unwrap_or_else(|| settings.language.clone());
    let mut primary_model = String::new();
    let mut notes: Vec<String> = Vec::new();

    if has_system {
        // Dual-track meeting (e.g. Windows 11 WASAPI Loopback + Microphone):
        // Track A = "Tú" (100% channel-separated), Track B = Remote call participants (diarized!)
        let sys_audio = system_pcm.unwrap_or_default();

        if has_signal(&mic_pcm) {
            let rt_mic = runtime.clone();
            let mrt_mic = multi_runtime.clone();
            let mdir_mic = models_dir.to_path_buf();
            let cm_mic = custom_models.clone();
            let s_mic = settings.clone();
            let v_mic = vocab.clone();
            let l_ov = language_override.clone();
            let mic_copy = mic_pcm.clone();
            let mic_res = tokio::task::spawn_blocking(move || {
                transcribe_pcm_with_active_engine(
                    &rt_mic,
                    &mrt_mic,
                    &mdir_mic,
                    &cm_mic,
                    &mic_copy,
                    &s_mic,
                    &v_mic,
                    l_ov.as_deref(),
                )
            })
            .await
            .map_err(|e| format!("Mic transcription task failed: {e}"))??;

            if !mic_res.language.is_empty() {
                primary_lang = mic_res.language.clone();
                primary_model = mic_res.model_file.clone();
            }
            let turns = group_words_into_turns(&mic_res.words);
            ensure_speaker(&mut speaker_map, "you", "Tú");
            for t in turns {
                let cleaned = clean_turn_text(&t.text, &primary_lang, &settings, &vocab).await;
                if cleaned.is_empty() {
                    continue;
                }
                segments.push(SpeakerSegment {
                    id: Uuid::new_v4().to_string(),
                    speaker_id: "you".to_string(),
                    speaker_name: "Tú".to_string(),
                    start_sec: t.start_sec,
                    end_sec: t.end_sec,
                    text: cleaned,
                    channel: "mic".to_string(),
                });
            }
        }

        let rt_sys = runtime.clone();
        let mrt_sys = multi_runtime.clone();
        let mdir_sys = models_dir.to_path_buf();
        let cm_sys = custom_models.clone();
        let s_sys = settings.clone();
        let v_sys = vocab.clone();
        let l_ov = language_override.clone();
        let sys_copy = sys_audio.clone();
        let sys_res = tokio::task::spawn_blocking(move || {
            transcribe_pcm_with_active_engine(
                &rt_sys,
                &mrt_sys,
                &mdir_sys,
                &cm_sys,
                &sys_copy,
                &s_sys,
                &v_sys,
                l_ov.as_deref(),
            )
        })
        .await
        .map_err(|e| format!("System audio transcription task failed: {e}"))??;

        if primary_model.is_empty() && !sys_res.model_file.is_empty() {
            primary_lang = sys_res.language.clone();
            primary_model = sys_res.model_file.clone();
        }

        let sys_turns = group_words_into_turns(&sys_res.words);
        let diarized = diarize_turns(
            &sys_audio,
            sys_turns,
            &primary_lang,
            mode,
            settings.diarization_max_speakers,
            settings.diarization_threshold,
            models_dir,
            &settings.diarization_api,
        )
        .await;

        notes.push("Doble pista activa: Micrófono (Tú) + Audio del sistema (Llamada)".to_string());
        if let Some(n) = diarized.note {
            notes.push(n);
        }

        append_diarized_turns(
            &mut segments,
            &mut speaker_map,
            diarized.turns,
            "system",
            &primary_lang,
            &settings,
            &vocab,
        )
        .await;
    } else {
        // Single-track mode (uploaded audio file, Android mic recording, or desktop mic-only session)
        let rt_f = runtime.clone();
        let mrt_f = multi_runtime.clone();
        let mdir_f = models_dir.to_path_buf();
        let cm_f = custom_models.clone();
        let s_f = settings.clone();
        let v_f = vocab.clone();
        let l_ov = language_override.clone();
        let pcm_copy = mic_pcm.clone();
        let tx_res = tokio::task::spawn_blocking(move || {
            transcribe_pcm_with_active_engine(
                &rt_f,
                &mrt_f,
                &mdir_f,
                &cm_f,
                &pcm_copy,
                &s_f,
                &v_f,
                l_ov.as_deref(),
            )
        })
        .await
        .map_err(|e| format!("Transcription task failed: {e}"))??;

        primary_lang = tx_res.language;
        primary_model = tx_res.model_file;

        let turns = group_words_into_turns(&tx_res.words);
        let diarized = diarize_turns(
            &mic_pcm,
            turns,
            &primary_lang,
            mode,
            settings.diarization_max_speakers,
            settings.diarization_threshold,
            models_dir,
            &settings.diarization_api,
        )
        .await;

        if let Some(n) = diarized.note {
            notes.push(n);
        }

        let chan = if source == "audio_file" { "file" } else { "mic" };
        append_diarized_turns(
            &mut segments,
            &mut speaker_map,
            diarized.turns,
            chan,
            &primary_lang,
            &settings,
            &vocab,
        )
        .await;
    }

    // Sort chronologically across channels & merge adjacent turns from the same speaker if < 1.2s apart
    segments.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    let merged = merge_adjacent_same_speaker(segments);

    let mut speakers: Vec<SpeakerProfile> = speaker_map.into_values().collect();
    speakers.sort_by(|a, b| {
        if a.id == "you" {
            std::cmp::Ordering::Less
        } else if b.id == "you" {
            std::cmp::Ordering::Greater
        } else {
            a.id.cmp(&b.id)
        }
    });

    let word_count: usize = merged
        .iter()
        .map(|s| s.text.split_whitespace().count())
        .sum();

    Ok(SessionRecord {
        id: session_id,
        title,
        created_at: Utc::now(),
        source: source.to_string(),
        file_name,
        audio_file,
        language: primary_lang,
        model_file: primary_model,
        duration_ms,
        diarization_mode: mode,
        diarization_note: if notes.is_empty() {
            None
        } else {
            Some(notes.join(" · "))
        },
        speakers,
        segments: merged,
        word_count,
        analyses: Vec::new(),
    })
}

async fn append_diarized_turns(
    segments: &mut Vec<SpeakerSegment>,
    speaker_map: &mut HashMap<String, SpeakerProfile>,
    turns: Vec<TurnCandidate>,
    channel: &str,
    language: &str,
    settings: &Settings,
    vocab: &VocabularyData,
) {
    for turn in turns {
        let cleaned = clean_turn_text(&turn.text, language, settings, vocab).await;
        if cleaned.is_empty() {
            continue;
        }
        let spk_id = format!("spk_{}", turn.speaker_index + 1);
        let spk_name = format!("Hablante {}", turn.speaker_index + 1);
        ensure_speaker(speaker_map, &spk_id, &spk_name);

        segments.push(SpeakerSegment {
            id: Uuid::new_v4().to_string(),
            speaker_id: spk_id,
            speaker_name: spk_name,
            start_sec: turn.start_sec,
            end_sec: turn.end_sec,
            text: cleaned,
            channel: channel.to_string(),
        });
    }
}

async fn clean_turn_text(
    raw: &str,
    language: &str,
    settings: &Settings,
    vocab: &VocabularyData,
) -> String {
    // Keep session cleanup fast & deterministic (avoid per-turn LLM calls; LLM summary comes later)
    let mut local_settings = settings.clone();
    local_settings.llm.provider = crate::storage::LlmProvider::None;
    pipeline::process_transcript(raw, language, &local_settings, vocab)
        .await
        .final_text
}

fn ensure_speaker(map: &mut HashMap<String, SpeakerProfile>, id: &str, name: &str) {
    if !map.contains_key(id) {
        let idx = map.len() % SPEAKER_COLORS.len();
        map.insert(
            id.to_string(),
            SpeakerProfile {
                id: id.to_string(),
                name: name.to_string(),
                color: SPEAKER_COLORS[idx].to_string(),
            },
        );
    }
}

fn merge_adjacent_same_speaker(segments: Vec<SpeakerSegment>) -> Vec<SpeakerSegment> {
    let mut out: Vec<SpeakerSegment> = Vec::new();
    for seg in segments {
        if let Some(last) = out.last_mut() {
            let gap = (seg.start_sec - last.end_sec).max(0.0);
            if last.speaker_id == seg.speaker_id && gap <= 1.2 && last.text.len() < 420 {
                last.end_sec = last.end_sec.max(seg.end_sec);
                last.text.push(' ');
                last.text.push_str(&seg.text);
                continue;
            }
        }
        out.push(seg);
    }
    out
}

fn has_signal(pcm: &[f32]) -> bool {
    if pcm.is_empty() {
        return false;
    }
    let rms = (pcm.iter().map(|&x| x * x).sum::<f32>() / pcm.len() as f32).sqrt();
    rms > 0.0015
}

// ─────────────────────────────── Transcript Exporters ───────────────────────────────

pub fn format_timestamp_hms(sec: f32) -> String {
    let total = sec.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn format_srt_time(sec: f32) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let h = total_ms / 3_600_000;
    let m = (total_ms % 3_600_000) / 60_000;
    let s = (total_ms % 60_000) / 1000;
    let ms = total_ms % 1000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

pub fn format_session_markdown(session: &SessionRecord) -> String {
    let speakers_list: Vec<&str> = session.speakers.iter().map(|s| s.name.as_str()).collect();
    let duration_str = format_timestamp_hms(session.duration_ms as f32 / 1000.0);
    let safe_yaml_title = session.title.replace('"', "'");

    let mut out = String::new();
    // Obsidian / Notion friendly YAML frontmatter
    out.push_str("---\n");
    out.push_str(&format!("title: \"{safe_yaml_title}\"\n"));
    out.push_str(&format!("date: {}\n", session.created_at.format("%Y-%m-%d %H:%M UTC")));
    out.push_str(&format!("language: {}\n", session.language));
    out.push_str(&format!("duration: \"{duration_str}\"\n"));
    out.push_str(&format!("words: {}\n", session.word_count));
    out.push_str(&format!("source: {}\n", session.source));
    if !speakers_list.is_empty() {
        out.push_str("speakers:\n");
        for sp in &speakers_list {
            out.push_str(&format!("  - \"{}\"\n", sp.replace('"', "'")));
        }
    }
    out.push_str("---\n\n");

    out.push_str(&format!("# {}\n\n", session.title));
    out.push_str(&format!(
        "- **Fecha:** {}\n- **Idioma:** {}\n- **Duración:** {}\n- **Palabras:** {}\n- **Hablantes:** {}\n",
        session.created_at.format("%Y-%m-%d %H:%M UTC"),
        session.language.to_uppercase(),
        duration_str,
        session.word_count,
        speakers_list.join(", ")
    ));
    if let Some(note) = &session.diarization_note {
        out.push_str(&format!("- **Diarización:** {note}\n"));
    }

    if !session.analyses.is_empty() {
        out.push_str("\n---\n\n## Análisis con IA\n\n");
        for analysis in &session.analyses {
            out.push_str(&format!(
                "### {} ({} · {})\n\n{}\n\n",
                analysis.template_name,
                analysis.provider_label,
                analysis.model_name,
                analysis.output_markdown.trim()
            ));
        }
    }

    out.push_str("\n---\n\n## Transcripción completa\n\n");

    for seg in &session.segments {
        out.push_str(&format!(
            "[{}] **{}:** {}\n\n",
            format_timestamp_hms(seg.start_sec),
            seg.speaker_name,
            seg.text
        ));
    }
    out
}

pub fn format_session_txt(session: &SessionRecord) -> String {
    let mut out = format!("{}\n\n", session.title);
    for seg in &session.segments {
        out.push_str(&format!(
            "[{}] {}: {}\n",
            format_timestamp_hms(seg.start_sec),
            seg.speaker_name,
            seg.text
        ));
    }
    out
}

pub fn format_session_srt(session: &SessionRecord) -> String {
    let mut out = String::new();
    for (idx, seg) in session.segments.iter().enumerate() {
        let end = seg.end_sec.max(seg.start_sec + 0.5);
        out.push_str(&format!(
            "{}\n{} --> {}\n{}: {}\n\n",
            idx + 1,
            format_srt_time(seg.start_sec),
            format_srt_time(end),
            seg.speaker_name,
            seg.text
        ));
    }
    out
}

pub fn export_session_to_disk(
    transcripts_dir: &Path,
    session: &SessionRecord,
    format: &str,
) -> Result<ExportedFileResult, String> {
    fs::create_dir_all(transcripts_dir)
        .map_err(|e| format!("No se pudo crear carpeta de transcripciones: {e}"))?;

    let (ext, content) = match format.to_lowercase().as_str() {
        "txt" => ("txt", format_session_txt(session)),
        "srt" => ("srt", format_session_srt(session)),
        "json" => (
            "json",
            serde_json::to_string_pretty(session)
                .map_err(|e| format!("Error serializando JSON: {e}"))?,
        ),
        _ => ("md", format_session_markdown(session)),
    };

    let safe_title = crate::security::sanitize_filename(&session.title, "sesion");
    let stamp = session.created_at.format("%Y%m%d_%H%M%S");
    let filename = format!("{safe_title}_{stamp}.{ext}");
    let full_path = crate::security::safe_join_under(transcripts_dir, &filename)?;

    fs::write(&full_path, &content)
        .map_err(|e| format!("Error guardando archivo {}: {e}", full_path.display()))?;

    Ok(ExportedFileResult {
        path: full_path.display().to_string(),
        format: ext.to_string(),
        content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_markdown_and_srt_with_speaker_labels() {
        let session = SessionRecord {
            id: "s1".into(),
            title: "Reunión Producto".into(),
            created_at: Utc::now(),
            source: "live_meeting".into(),
            file_name: None,
            audio_file: None,
            language: "es".into(),
            model_file: "en-es-it-pt.tzf".into(),
            duration_ms: 15_000,
            diarization_mode: DiarizationMode::LightweightAcoustic,
            diarization_note: None,
            speakers: vec![
                SpeakerProfile { id: "you".into(), name: "Tú".into(), color: "#E85D3F".into() },
                SpeakerProfile { id: "spk_1".into(), name: "Carlos".into(), color: "#2EA06C".into() },
            ],
            segments: vec![
                SpeakerSegment {
                    id: "1".into(),
                    speaker_id: "you".into(),
                    speaker_name: "Tú".into(),
                    start_sec: 1.0,
                    end_sec: 4.5,
                    text: "Revisemos la nueva versión.".into(),
                    channel: "mic".into(),
                },
                SpeakerSegment {
                    id: "2".into(),
                    speaker_id: "spk_1".into(),
                    speaker_name: "Carlos".into(),
                    start_sec: 5.2,
                    end_sec: 9.0,
                    text: "Quedó lista para Windows 11 y Android.".into(),
                    channel: "system".into(),
                },
            ],
            word_count: 11,
            analyses: vec![],
        };

        let md = format_session_markdown(&session);
        assert!(md.contains("title: \"Reunión Producto\""));
        assert!(md.contains("[00:00:01] **Tú:** Revisemos la nueva versión."));
        assert!(md.contains("[00:00:05] **Carlos:** Quedó lista para Windows 11 y Android."));

        let srt = format_session_srt(&session);
        assert!(srt.contains("00:00:01,000 --> 00:00:04,500"));
        assert!(srt.contains("Carlos: Quedó lista para Windows 11 y Android."));

        let txt = format_session_txt(&session);
        assert!(txt.contains("[00:00:01] Tú: Revisemos la nueva versión."));
    }

    #[test]
    fn export_to_disk_sanitizes_reserved_and_traversal_titles() {
        let dir = std::env::temp_dir().join(format!("higuaca_exp_{}", Uuid::new_v4()));
        let session = SessionRecord {
            id: "s2".into(),
            title: "../CON".into(),
            created_at: Utc::now(),
            source: "audio_file".into(),
            file_name: Some("call.mp3".into()),
            audio_file: None,
            language: "es".into(),
            model_file: "en-es-it-pt.tzf".into(),
            duration_ms: 5_000,
            diarization_mode: DiarizationMode::NeuralLocal,
            diarization_note: None,
            speakers: vec![],
            segments: vec![],
            word_count: 0,
            analyses: vec![],
        };

        let exported = export_session_to_disk(&dir, &session, "json").unwrap();
        let exported_path = std::path::PathBuf::from(&exported.path);
        assert!(exported_path.starts_with(&dir));
        assert!(exported_path.is_file());
        assert_eq!(exported.format, "json");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merges_adjacent_segments_from_same_speaker_and_detects_signal() {
        assert!(!has_signal(&[]));
        assert!(!has_signal(&[0.0; 160]));
        assert!(has_signal(&[0.2; 160]));

        let segs = vec![
            SpeakerSegment {
                id: "1".into(),
                speaker_id: "you".into(),
                speaker_name: "Tú".into(),
                start_sec: 0.0,
                end_sec: 1.0,
                text: "Hola.".into(),
                channel: "mic".into(),
            },
            SpeakerSegment {
                id: "2".into(),
                speaker_id: "you".into(),
                speaker_name: "Tú".into(),
                start_sec: 1.5,
                end_sec: 2.5,
                text: "¿Todo bien?".into(),
                channel: "mic".into(),
            },
            SpeakerSegment {
                id: "3".into(),
                speaker_id: "spk_1".into(),
                speaker_name: "Hablante 1".into(),
                start_sec: 2.8,
                end_sec: 3.5,
                text: "Sí, genial.".into(),
                channel: "system".into(),
            },
        ];
        let merged = merge_adjacent_same_speaker(segs);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].text, "Hola. ¿Todo bien?");
        assert_eq!(merged[0].end_sec, 2.5);
    }
}

