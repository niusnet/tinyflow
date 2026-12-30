use crate::audio_file::encode_wav_16k_mono;
use crate::engine::format_words;
use crate::storage::{DiarizationApiConfig, DiarizationApiProvider, DiarizationMode};
use serde::Deserialize;
use std::f32::consts::PI;
use std::path::Path;
use std::time::Duration;
use tract_onnx::prelude::*;

#[derive(Debug, Clone)]
pub struct TurnCandidate {
    pub start_sec: f32,
    pub end_sec: f32,
    pub text: String,
    pub speaker_index: usize,
}

#[derive(Debug, Clone)]
pub struct DiarizationResult {
    pub turns: Vec<TurnCandidate>,
    pub used_mode: DiarizationMode,
    pub note: Option<String>,
}

/// Groups TinyASR word-level timestamps into natural speech turns separated by pauses or sentence boundaries.
pub fn group_words_into_turns(words: &[tinyasr::Word]) -> Vec<TurnCandidate> {
    if words.is_empty() {
        return Vec::new();
    }

    let mut turns = Vec::new();
    let mut bucket: Vec<tinyasr::Word> = Vec::new();

    for word in words {
        if word.text == "\n" || word.text == "\n\n" {
            if !bucket.is_empty() {
                turns.push(flush_bucket(&bucket));
                bucket.clear();
            }
            continue;
        }

        if let Some(prev) = bucket.last() {
            let gap = (word.start - prev.end).max(0.0);
            let bucket_dur = (prev.end - bucket[0].start).max(0.0);
            let prev_ended_sentence = prev.text.ends_with(['.', '?', '!', '。', '？', '！']);

            let should_split = gap >= 0.70
                || (prev_ended_sentence && gap >= 0.32)
                || (prev_ended_sentence && bucket_dur >= 9.0)
                || bucket_dur >= 18.0;

            if should_split {
                turns.push(flush_bucket(&bucket));
                bucket.clear();
            }
        }
        bucket.push(word.clone());
    }

    if !bucket.is_empty() {
        turns.push(flush_bucket(&bucket));
    }
    turns
}

fn flush_bucket(words: &[tinyasr::Word]) -> TurnCandidate {
    let start_sec = words.first().map(|w| w.start).unwrap_or(0.0);
    let end_sec = words.last().map(|w| w.end).unwrap_or(start_sec);
    TurnCandidate {
        start_sec,
        end_sec,
        text: format_words(words).trim().to_string(),
        speaker_index: 0,
    }
}

/// Runs the user's selected diarization engine across all 3 supported options:
/// - Option 1 (`NeuralLocal`): WeSpeaker ResNet34-LM ONNX embeddings via pure-Rust `tract-onnx`
/// - Option 2 (`LightweightAcoustic`): Zero-extra-model pure-Rust acoustic MFCC/log-Mel/F0 clustering
/// - Option 3 (`ExternalApi`): Deepgram or custom Pyannote-compatible HTTP endpoint + automatic local fallback
#[allow(clippy::too_many_arguments)]
pub async fn diarize_turns(
    pcm_16k: &[f32],
    mut turns: Vec<TurnCandidate>,
    language: &str,
    mode: DiarizationMode,
    max_speakers: usize,
    similarity_threshold: f32,
    models_dir: &Path,
    api_config: &DiarizationApiConfig,
) -> DiarizationResult {
    if turns.len() <= 1 {
        return DiarizationResult {
            turns,
            used_mode: mode,
            note: None,
        };
    }

    let max_k = if max_speakers == 0 { 8 } else { max_speakers.clamp(1, 12) };
    let threshold = similarity_threshold.clamp(0.35, 0.90);

    match mode {
        DiarizationMode::NeuralLocal => {
            let onnx_path = models_dir.join("speaker_embed.onnx");
            if onnx_path.is_file() {
                let pcm_owned = pcm_16k.to_vec();
                let turns_clone = turns.clone();
                let path_owned = onnx_path.clone();

                let neural_res = tokio::task::spawn_blocking(move || {
                    run_neural_wespeaker_diarization(
                        &pcm_owned,
                        turns_clone,
                        &path_owned,
                        max_k,
                        threshold,
                    )
                })
                .await
                .unwrap_or_else(|e| Err(format!("Task join error: {e}")));

                match neural_res {
                    Ok(labeled) => {
                        DiarizationResult {
                            turns: labeled,
                            used_mode: DiarizationMode::NeuralLocal,
                            note: Some("Diarización neural local (WeSpeaker ResNet34 ONNX)".to_string()),
                        }
                    }
                    Err(err) => {
                        log::warn!("Neural diarization fallback to acoustic: {err}");
                        assign_acoustic_speakers(pcm_16k, &mut turns, max_k, threshold);
                        DiarizationResult {
                            turns,
                            used_mode: DiarizationMode::LightweightAcoustic,
                            note: Some(format!(
                                "Respaldo a diarización acústica ligera ({err})"
                            )),
                        }
                    }
                }
            } else {
                assign_acoustic_speakers(pcm_16k, &mut turns, max_k, threshold);
                DiarizationResult {
                    turns,
                    used_mode: DiarizationMode::LightweightAcoustic,
                    note: Some(
                        "Modelo WeSpeaker ONNX aún no descargado; se usó diarización acústica local. Descárgalo en Idiomas y Modelos para máxima precisión."
                            .to_string(),
                    ),
                }
            }
        }
        DiarizationMode::LightweightAcoustic => {
            assign_acoustic_speakers(pcm_16k, &mut turns, max_k, threshold);
            DiarizationResult {
                turns,
                used_mode: DiarizationMode::LightweightAcoustic,
                note: Some("Diarización acústica local ligera (0 MB extra, 100% offline)".to_string()),
            }
        }
        DiarizationMode::ExternalApi => {
            match run_external_api_diarization(pcm_16k, &mut turns, language, api_config).await {
                Ok(label) => DiarizationResult {
                    turns,
                    used_mode: DiarizationMode::ExternalApi,
                    note: Some(label),
                },
                Err(err) => {
                    log::warn!("External diarization API fallback to local acoustic: {err}");
                    assign_acoustic_speakers(pcm_16k, &mut turns, max_k, threshold);
                    DiarizationResult {
                        turns,
                        used_mode: DiarizationMode::LightweightAcoustic,
                        note: Some(format!(
                            "API externa no disponible ({err}); se aplicó respaldo local offline."
                        )),
                    }
                }
            }
        }
    }
}

// ───────────────────── Option 1: Pure-Rust tract-onnx WeSpeaker Neural Embeddings ─────────────────────

type WeSpeakerPlan = SimplePlan<
    InferenceFact,
    Box<dyn tract_onnx::tract_hir::infer::InferenceOp>,
    Graph<InferenceFact, Box<dyn tract_onnx::tract_hir::infer::InferenceOp>>,
>;

type WeSpeakerCacheEntry = (std::path::PathBuf, std::sync::Arc<WeSpeakerPlan>);

fn get_cached_wespeaker(onnx_path: &Path) -> Result<std::sync::Arc<WeSpeakerPlan>, String> {
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<Option<WeSpeakerCacheEntry>>> = OnceLock::new();

    let lock = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().map_err(|_| "ONNX cache lock error")?;
    if let Some((cached_path, plan)) = guard.as_ref()
        && cached_path == onnx_path
    {
        return Ok(plan.clone());
    }

    let model = tract_onnx::onnx()
        .model_for_path(onnx_path)
        .map_err(|e| format!("Error abriendo modelo ONNX: {e}"))?
        .into_runnable()
        .map_err(|e| format!("Error compilando grafo ONNX en tract: {e}"))?;

    let arc = Arc::new(model);
    *guard = Some((onnx_path.to_path_buf(), arc.clone()));
    Ok(arc)
}

fn run_neural_wespeaker_diarization(
    pcm_16k: &[f32],
    mut turns: Vec<TurnCandidate>,
    onnx_path: &Path,
    max_speakers: usize,
    threshold: f32,
) -> Result<Vec<TurnCandidate>, String> {
    let model = get_cached_wespeaker(onnx_path)?;

    let mut embeddings: Vec<Option<Vec<f32>>> = Vec::with_capacity(turns.len());
    for turn in &turns {
        let slice = slice_audio_for_turn(pcm_16k, turn.start_sec, turn.end_sec);
        if slice.len() < 4800 {
            // Too short (< 0.3s) for reliable neural voiceprint; inherit nearest turn later
            embeddings.push(None);
            continue;
        }
        let (frames, feats) = extract_log_mel_80(slice, true);
        if frames < 15 {
            embeddings.push(None);
            continue;
        }
        let tensor = tract_ndarray::Array3::from_shape_vec((1, frames, 80), feats)
            .map_err(|e| format!("Tensor shape error: {e}"))?
            .into_tensor();

        let outputs = model
            .run(tvec!(tensor.into()))
            .map_err(|e| format!("Error ejecutando WeSpeaker ONNX: {e}"))?;

        let view = outputs[0]
            .to_array_view::<f32>()
            .map_err(|e| format!("Salida ONNX inesperada: {e}"))?;
        let mut vec: Vec<f32> = view.iter().copied().collect();
        l2_normalize(&mut vec);
        embeddings.push(Some(vec));
    }

    let labels = cluster_embeddings(&embeddings, max_speakers, threshold);
    for (turn, spk) in turns.iter_mut().zip(labels) {
        turn.speaker_index = spk;
    }
    Ok(turns)
}

// ───────────────────── Option 2: Zero-Dependency Acoustic MFCC + Pitch Voiceprints ─────────────────────

fn assign_acoustic_speakers(
    pcm_16k: &[f32],
    turns: &mut [TurnCandidate],
    max_speakers: usize,
    threshold: f32,
) {
    let mut embeddings: Vec<Option<Vec<f32>>> = Vec::with_capacity(turns.len());
    for turn in turns.iter() {
        let slice = slice_audio_for_turn(pcm_16k, turn.start_sec, turn.end_sec);
        if slice.len() < 3200 {
            embeddings.push(None);
        } else {
            embeddings.push(Some(extract_acoustic_voiceprint(slice)));
        }
    }

    // Acoustic features have slightly higher cosine baseline than deep embeddings
    let acoustic_threshold = (threshold + 0.16).clamp(0.72, 0.94);
    let labels = cluster_embeddings(&embeddings, max_speakers, acoustic_threshold);
    for (turn, spk) in turns.iter_mut().zip(labels) {
        turn.speaker_index = spk;
    }
}

/// Computes a compact 24-dim speaker acoustic signature in pure Rust:
/// 16 log-Mel spectral band means + 4 spectral tilt/bandwidth stats + F0 pitch + ZCR.
fn extract_acoustic_voiceprint(samples: &[f32]) -> Vec<f32> {
    let (frames, mel80) = extract_log_mel_80(samples, false);
    if frames == 0 {
        return vec![0.0; 24];
    }

    // Pool 80 Mel bins into 16 perceptual bands (mean + std across frames)
    let mut band_mean = [0.0f32; 16];
    for f in 0..frames {
        let row = &mel80[f * 80..(f + 1) * 80];
        for b in 0..16 {
            let avg: f32 = row[b * 5..(b + 1) * 5].iter().sum::<f32>() / 5.0;
            band_mean[b] += avg;
        }
    }
    for v in &mut band_mean {
        *v /= frames as f32;
    }

    // Spectral centroid & tilt across bands
    let mut num = 0.0f32;
    let mut den = 1e-6f32;
    for (i, &m) in band_mean.iter().enumerate() {
        let w = (m + 10.0).max(0.01);
        num += i as f32 * w;
        den += w;
    }
    let centroid = (num / den) / 16.0;
    let low_energy: f32 = band_mean[0..5].iter().sum::<f32>() / 5.0;
    let mid_energy: f32 = band_mean[5..11].iter().sum::<f32>() / 6.0;
    let high_energy: f32 = band_mean[11..16].iter().sum::<f32>() / 5.0;
    let tilt = (low_energy - high_energy) * 0.25;

    // Fundamental pitch F0 via normalized autocorrelation (75 Hz - 360 Hz)
    let f0_norm = estimate_pitch_norm(samples);

    // Zero-crossing rate
    let zcr = samples
        .windows(2)
        .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
        .count() as f32
        / samples.len().max(1) as f32;

    // Formant-like brightness ratio
    let brightness = (mid_energy - low_energy) * 0.25;

    let mut feat = Vec::with_capacity(24);
    // Cepstral mean-subtracted spectral envelope
    let global_mean: f32 = band_mean.iter().sum::<f32>() / 16.0;
    for m in band_mean {
        feat.push(m - global_mean);
    }
    // Weight pitch and spectral shape strongly for male/female & voice timbre separation
    feat.push(f0_norm * 3.2);
    feat.push(f0_norm * f0_norm * 2.0);
    feat.push(centroid * 2.2);
    feat.push(tilt * 1.8);
    feat.push(brightness * 1.5);
    feat.push(zcr * 4.0);
    feat.push(low_energy * 0.15);
    feat.push(high_energy * 0.15);

    l2_normalize(&mut feat);
    feat
}

fn estimate_pitch_norm(samples: &[f32]) -> f32 {
    // Analyze up to 1.0s centered in the turn for stable voiced pitch
    let max_len = 16_000.min(samples.len());
    let start = (samples.len() - max_len) / 2;
    let win = &samples[start..start + max_len];

    // 16 kHz: 360 Hz -> lag 44, 75 Hz -> lag 213
    let min_lag = 44usize;
    let max_lag = 213usize;
    if win.len() <= max_lag + 320 {
        return 0.5;
    }

    let step = 4;
    let mut best_lag = 110usize;
    let mut best_corr = -1.0f32;

    let seg_len = (win.len() - max_lag).min(4000);
    for lag in (min_lag..=max_lag).step_by(2) {
        let mut dot = 0.0f32;
        let mut e1 = 1e-7f32;
        let mut e2 = 1e-7f32;
        let mut i = 0;
        while i < seg_len {
            let a = win[i];
            let b = win[i + lag];
            dot += a * b;
            e1 += a * a;
            e2 += b * b;
            i += step;
        }
        let corr = dot / (e1 * e2).sqrt();
        if corr > best_corr {
            best_corr = corr;
            best_lag = lag;
        }
    }

    let f0 = 16_000.0 / best_lag as f32;
    ((f0 - 75.0) / (360.0 - 75.0)).clamp(0.0, 1.0)
}

// ───────────────────── Option 3: External Diarization API (Deepgram / Custom) ─────────────────────

#[derive(Debug, Deserialize)]
struct CustomDiarizationSegment {
    speaker: String,
    start: f32,
    end: f32,
}

async fn run_external_api_diarization(
    pcm_16k: &[f32],
    turns: &mut [TurnCandidate],
    language: &str,
    config: &DiarizationApiConfig,
) -> Result<String, String> {
    let safe_endpoint = crate::security::validate_external_endpoint(
        &config.endpoint,
        !config.api_key.trim().is_empty(),
    )?;

    let wav_bytes = encode_wav_16k_mono(pcm_16k);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(config.timeout_ms.clamp(5_000, 180_000)))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let ext_segments: Vec<(usize, f32, f32)> = match config.provider {
        DiarizationApiProvider::Deepgram => {
            if config.api_key.trim().is_empty() {
                return Err("Falta la API key de Deepgram".to_string());
            }
            let base = safe_endpoint.trim_end_matches('/');
            let lang_code = language.split(['-', '_']).next().unwrap_or("es");
            let url = format!(
                "{base}?model=nova-2&diarize=true&utterances=true&language={lang_code}"
            );
            let resp = client
                .post(&url)
                .header("Authorization", format!("Token {}", config.api_key.trim()))
                .header("Content-Type", "audio/wav")
                .body(wav_bytes)
                .send()
                .await
                .map_err(|e| format!("Error conectando con Deepgram: {e}"))?;

            if !resp.status().is_success() {
                return Err(format!("Deepgram HTTP {}", resp.status()));
            }
            let json: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("Respuesta JSON inválida de Deepgram: {e}"))?;

            let mut segs = Vec::new();
            if let Some(utts) = json["results"]["utterances"].as_array() {
                for u in utts {
                    let spk = u["speaker"].as_u64().unwrap_or(0) as usize;
                    let start = u["start"].as_f64().unwrap_or(0.0) as f32;
                    let end = u["end"].as_f64().unwrap_or(start as f64) as f32;
                    segs.push((spk, start, end));
                }
            }
            if segs.is_empty() {
                return Err("Deepgram no devolvió segmentos de hablantes".to_string());
            }
            segs
        }
        DiarizationApiProvider::CustomEndpoint => {
            let mut req = client
                .post(&safe_endpoint)
                .header("Content-Type", "audio/wav")
                .body(wav_bytes);
            if !config.api_key.trim().is_empty() {
                req = req.bearer_auth(config.api_key.trim());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("Error conectando con API personalizada: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("API personalizada HTTP {}", resp.status()));
            }
            let parsed: Vec<CustomDiarizationSegment> = resp
                .json()
                .await
                .map_err(|e| format!("JSON esperado [{{speaker,start,end}}]: {e}"))?;

            let mut map = std::collections::HashMap::<String, usize>::new();
            let mut segs = Vec::new();
            for s in parsed {
                let next_id = map.len();
                let id = *map.entry(s.speaker).or_insert(next_id);
                segs.push((id, s.start, s.end));
            }
            segs
        }
    };

    // Align external speaker intervals with TinyASR turns by maximum temporal overlap
    for turn in turns.iter_mut() {
        let mut best_spk = 0usize;
        let mut best_overlap = 0.0f32;
        for &(spk, s0, s1) in &ext_segments {
            let ov = (turn.end_sec.min(s1) - turn.start_sec.max(s0)).max(0.0);
            if ov > best_overlap {
                best_overlap = ov;
                best_spk = spk;
            }
        }
        turn.speaker_index = best_spk;
    }

    Ok(match config.provider {
        DiarizationApiProvider::Deepgram => "Diarización híbrida (TinyASR local + Deepgram API)".to_string(),
        DiarizationApiProvider::CustomEndpoint => "Diarización híbrida (TinyASR local + API externa)".to_string(),
    })
}

// ───────────────────── Shared DSP (80-bin Log-Mel) & Agglomerative Clustering ─────────────────────

fn slice_audio_for_turn(pcm_16k: &[f32], start_sec: f32, end_sec: f32) -> &[f32] {
    let s = ((start_sec * 16_000.0).floor() as usize).min(pcm_16k.len());
    let e = ((end_sec * 16_000.0).ceil() as usize).clamp(s, pcm_16k.len());
    // Cap per-turn embedding extraction window to 8 seconds for fast mobile/CPU execution
    let capped_e = e.min(s + 16_000 * 8);
    &pcm_16k[s..capped_e]
}

/// Computes 80-bin log-Mel filterbank (16 kHz, 25 ms frame, 10 ms hop, CMVN normalized)
/// compatible with WeSpeaker ResNet34-LM and acoustic profiling.
fn extract_log_mel_80(samples: &[f32], apply_cmvn: bool) -> (usize, Vec<f32>) {
    const N_FFT: usize = 512;
    const WIN_LEN: usize = 400; // 25ms @ 16kHz
    const HOP_LEN: usize = 160; // 10ms @ 16kHz
    const N_MELS: usize = 80;
    const HALF: usize = N_FFT / 2 + 1;

    if samples.len() < WIN_LEN {
        return (0, Vec::new());
    }

    use std::sync::OnceLock;
    static FILTERS: OnceLock<Vec<Vec<(usize, f32)>>> = OnceLock::new();
    static WINDOW: OnceLock<Vec<f32>> = OnceLock::new();

    let num_frames = (samples.len() - WIN_LEN) / HOP_LEN + 1;
    let filters = FILTERS.get_or_init(|| build_mel_filterbank(16_000.0, N_FFT, N_MELS, 20.0, 7600.0));
    let window = WINDOW.get_or_init(|| {
        (0..WIN_LEN)
            .map(|n| 0.54 - 0.46 * (2.0 * PI * n as f32 / (WIN_LEN - 1) as f32).cos())
            .collect()
    });

    let mut out = vec![0.0f32; num_frames * N_MELS];
    let mut re = [0.0f32; N_FFT];
    let mut im = [0.0f32; N_FFT];
    let mut power = [0.0f32; HALF];

    for f in 0..num_frames {
        let base = f * HOP_LEN;
        re.fill(0.0);
        im.fill(0.0);
        // Pre-emphasis (0.97) + windowing
        re[0] = samples[base] * window[0];
        for i in 1..WIN_LEN {
            re[i] = (samples[base + i] - 0.97 * samples[base + i - 1]) * window[i];
        }

        fft_radix2(&mut re, &mut im);
        for k in 0..HALF {
            power[k] = re[k] * re[k] + im[k] * im[k];
        }

        let row = &mut out[f * N_MELS..(f + 1) * N_MELS];
        for (m, bins) in filters.iter().enumerate() {
            let mut energy = 1e-10f32;
            for &(k, w) in bins {
                energy += power[k] * w;
            }
            row[m] = energy.ln();
        }
    }

    if apply_cmvn {
        for m in 0..N_MELS {
            let mut mean = 0.0f32;
            for f in 0..num_frames {
                mean += out[f * N_MELS + m];
            }
            mean /= num_frames as f32;
            for f in 0..num_frames {
                out[f * N_MELS + m] -= mean;
            }
        }
    }

    (num_frames, out)
}

fn build_mel_filterbank(
    sr: f32,
    n_fft: usize,
    n_mels: usize,
    fmin: f32,
    fmax: f32,
) -> Vec<Vec<(usize, f32)>> {
    let hz_to_mel = |hz: f32| 2595.0 * (1.0 + hz / 700.0).log10();
    let mel_to_hz = |mel: f32| 700.0 * (10.0f32.powf(mel / 2595.0) - 1.0);

    let m_min = hz_to_mel(fmin);
    let m_max = hz_to_mel(fmax);
    let pts: Vec<f32> = (0..=n_mels + 1)
        .map(|i| {
            let mel = m_min + (m_max - m_min) * (i as f32) / (n_mels + 1) as f32;
            mel_to_hz(mel) * (n_fft as f32) / sr
        })
        .collect();

    let half = n_fft / 2 + 1;
    let mut bank = Vec::with_capacity(n_mels);
    for m in 0..n_mels {
        let left = pts[m];
        let center = pts[m + 1];
        let right = pts[m + 2];
        let mut weights = Vec::new();
        for k in 0..half {
            let kf = k as f32;
            if kf >= left && kf <= center && center > left {
                weights.push((k, (kf - left) / (center - left)));
            } else if kf > center && kf <= right && right > center {
                weights.push((k, (right - kf) / (right - center)));
            }
        }
        bank.push(weights);
    }
    bank
}

fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut i = 0;
        while i < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..len / 2 {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + len / 2] * w_re - im[i + k + len / 2] * w_im;
                let v_im = re[i + k + len / 2] * w_im + im[i + k + len / 2] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + len / 2] = u_re - v_re;
                im[i + k + len / 2] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|&x| x * x).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

fn cosine_sim(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Online centroid-based + agglomerative cosine clustering returning sequential 0-based speaker IDs.
fn cluster_embeddings(
    embeddings: &[Option<Vec<f32>>],
    max_speakers: usize,
    threshold: f32,
) -> Vec<usize> {
    let mut centroids: Vec<Vec<f32>> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    let mut labels = vec![0usize; embeddings.len()];

    for (idx, emb_opt) in embeddings.iter().enumerate() {
        let Some(emb) = emb_opt else {
            // Very short utterance inherits previous speaker
            labels[idx] = if idx > 0 { labels[idx - 1] } else { 0 };
            continue;
        };

        if centroids.is_empty() {
            centroids.push(emb.clone());
            counts.push(1);
            labels[idx] = 0;
            continue;
        }

        let mut best_c = 0usize;
        let mut best_sim = -2.0f32;
        for (c_idx, c) in centroids.iter().enumerate() {
            let sim = cosine_sim(emb, c);
            if sim > best_sim {
                best_sim = sim;
                best_c = c_idx;
            }
        }

        if best_sim >= threshold || centroids.len() >= max_speakers {
            // Update running centroid
            let count = counts[best_c] as f32;
            let c = &mut centroids[best_c];
            for (cv, &ev) in c.iter_mut().zip(emb.iter()) {
                *cv = (*cv * count + ev) / (count + 1.0);
            }
            l2_normalize(c);
            counts[best_c] += 1;
            labels[idx] = best_c;
        } else {
            let new_id = centroids.len();
            centroids.push(emb.clone());
            counts.push(1);
            labels[idx] = new_id;
        }
    }

    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_words_on_pauses_and_separates_two_distinct_voices_acoustically() {
        let sr = 16_000;
        let mut pcm = Vec::with_capacity(sr * 6);
        // Speaker A (low pitch 120 Hz + harmonics, 0..2s)
        for i in 0..(sr * 2) {
            let t = i as f32 / sr as f32;
            pcm.push(0.4 * (2.0 * PI * 120.0 * t).sin() + 0.2 * (2.0 * PI * 240.0 * t).sin());
        }
        // Pause (2..3s)
        pcm.extend(std::iter::repeat_n(0.0, sr));
        // Speaker B (higher pitch 280 Hz + brighter harmonics, 3..5s)
        for i in 0..(sr * 2) {
            let t = i as f32 / sr as f32;
            pcm.push(
                0.35 * (2.0 * PI * 280.0 * t).sin()
                    + 0.3 * (2.0 * PI * 840.0 * t).sin()
                    + 0.2 * (2.0 * PI * 1680.0 * t).sin(),
            );
        }

        let words = vec![
            tinyasr::Word { text: "Hola".into(), start: 0.1, end: 0.6, join: false },
            tinyasr::Word { text: "uno.".into(), start: 0.7, end: 1.8, join: false },
            tinyasr::Word { text: "Hola".into(), start: 3.1, end: 3.7, join: false },
            tinyasr::Word { text: "dos.".into(), start: 3.8, end: 4.9, join: false },
        ];

        let mut turns = group_words_into_turns(&words);
        assert_eq!(turns.len(), 2);
        assign_acoustic_speakers(&pcm, &mut turns, 4, 0.65);
        assert_ne!(turns[0].speaker_index, turns[1].speaker_index);
    }

    #[test]
    fn clustering_respects_max_speakers_and_short_turn_inheritance() {
        let embeddings = vec![
            Some(vec![1.0, 0.0, 0.0]),
            None, // short filler inherits speaker 0
            Some(vec![0.0, 1.0, 0.0]),
            Some(vec![0.0, 0.0, 1.0]), // exceeds max_speakers=2, must map to 0 or 1
        ];
        let labels = cluster_embeddings(&embeddings, 2, 0.8);
        assert_eq!(labels[0], 0);
        assert_eq!(labels[1], 0);
        assert_eq!(labels[2], 1);
        assert!(labels[3] < 2);
    }

    #[test]
    fn group_words_splits_very_long_monologue_turns() {
        let mut words = Vec::new();
        for i in 0..40 {
            let start = i as f32 * 1.0;
            words.push(tinyasr::Word {
                text: format!("w{i}"),
                start,
                end: start + 0.8,
                join: false,
            });
        }
        let turns = group_words_into_turns(&words);
        assert!(turns.len() >= 2, "40s speech should split into >=2 turns");
    }

    #[tokio::test]
    async fn external_api_diarization_rejects_ssrf_and_falls_back_cleanly() {
        let sr = 16_000;
        let pcm = vec![0.1f32; sr * 4];
        let turns = vec![
            TurnCandidate {
                start_sec: 0.0,
                end_sec: 1.5,
                text: "Primera intervención.".into(),
                speaker_index: 0,
            },
            TurnCandidate {
                start_sec: 2.0,
                end_sec: 3.5,
                text: "Segunda intervención.".into(),
                speaker_index: 0,
            },
        ];
        let api_cfg = DiarizationApiConfig {
            provider: DiarizationApiProvider::CustomEndpoint,
            endpoint: "http://169.254.169.254/latest/meta-data".into(),
            api_key: "secret".into(),
            timeout_ms: 5_000,
        };
        let res = diarize_turns(
            &pcm,
            turns,
            "es",
            DiarizationMode::ExternalApi,
            4,
            0.65,
            Path::new("/nonexistent"),
            &api_cfg,
        )
        .await;
        assert_eq!(res.turns.len(), 2);
        assert_eq!(res.used_mode, DiarizationMode::LightweightAcoustic);
        assert!(res.note.unwrap_or_default().contains("respaldo local offline"));
    }
}

