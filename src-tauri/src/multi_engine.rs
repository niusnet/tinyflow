use crate::hf_hub::model_dir_for;
use crate::storage::{AsrEngineKind, CustomHfModel};
use candle_core::{Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::whisper::{self as m_whisper, Config as WhisperConfig};
use candle_transformers::quantized_var_builder::VarBuilder as QuantizedVarBuilder;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tract_onnx::prelude::*;

type OnnxPlan = SimplePlan<
    InferenceFact,
    Box<dyn tract_onnx::tract_hir::infer::InferenceOp>,
    Graph<InferenceFact, Box<dyn tract_onnx::tract_hir::infer::InferenceOp>>,
>;

// ─────────────────────── Pure-Rust Hugging Face tokenizer.json Decoder ───────────────────────

#[derive(Debug, Clone)]
pub struct HfTokenizer {
    id_to_token: HashMap<u32, String>,
    token_to_id: HashMap<String, u32>,
    byte_decoder: HashMap<char, u8>,
    is_byte_level: bool,
}

impl HfTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("No se pudo leer tokenizer.json ({}): {e}", path.display()))?;
        Self::from_json_str(&raw)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let val: serde_json::Value = serde_json::from_str(raw)
            .map_err(|e| format!("tokenizer.json inválido: {e}"))?;

        let mut id_to_token = HashMap::new();
        let mut token_to_id = HashMap::new();

        if let Some(vocab_obj) = val["model"]["vocab"].as_object() {
            for (tok, id_val) in vocab_obj {
                if let Some(id) = id_val.as_u64() {
                    let id32 = id as u32;
                    id_to_token.insert(id32, tok.clone());
                    token_to_id.insert(tok.clone(), id32);
                }
            }
        } else if let Some(vocab_arr) = val["model"]["vocab"].as_array() {
            // Unigram / SentencePiece tokenizer.json format: [["token", score], ...]
            for (idx, item) in vocab_arr.iter().enumerate() {
                if let Some(tok) = item.get(0).and_then(|v| v.as_str()) {
                    let id32 = idx as u32;
                    id_to_token.insert(id32, tok.to_string());
                    token_to_id.insert(tok.to_string(), id32);
                }
            }
        }

        if let Some(added) = val["added_tokens"].as_array() {
            for item in added {
                if let (Some(id), Some(content)) = (
                    item["id"].as_u64(),
                    item["content"].as_str(),
                ) {
                    let id32 = id as u32;
                    id_to_token.insert(id32, content.to_string());
                    token_to_id.insert(content.to_string(), id32);
                }
            }
        }

        if id_to_token.is_empty() {
            return Err("tokenizer.json no contiene vocabulario reconocible.".to_string());
        }

        // Detect GPT-2 ByteLevel decoder (used by Whisper) vs SentencePiece/Metaspace (used by Moonshine)
        let decoder_type = val["decoder"]["type"].as_str().unwrap_or("");
        let pre_tok_type = val["pre_tokenizer"]["type"].as_str().unwrap_or("");
        let is_byte_level = decoder_type.eq_ignore_ascii_case("ByteLevel")
            || pre_tok_type.eq_ignore_ascii_case("ByteLevel")
            || token_to_id.contains_key("<|startoftranscript|>");

        Ok(Self {
            id_to_token,
            token_to_id,
            byte_decoder: build_gpt2_byte_decoder(),
            is_byte_level,
        })
    }

    pub fn token_id(&self, token: &str) -> Option<u32> {
        self.token_to_id.get(token).copied()
    }

    /// Decodes a sequence of token IDs into UTF-8 text, skipping special tokens (`<|...|>` / `<s>` / `</s>`).
    pub fn decode(&self, ids: &[u32]) -> String {
        if self.is_byte_level {
            let mut bytes = Vec::with_capacity(ids.len() * 4);
            for &id in ids {
                if let Some(tok) = self.id_to_token.get(&id) {
                    if is_special_token(tok) {
                        continue;
                    }
                    for ch in tok.chars() {
                        if let Some(&b) = self.byte_decoder.get(&ch) {
                            bytes.push(b);
                        } else {
                            let mut buf = [0u8; 4];
                            bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                    }
                }
            }
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            // SentencePiece / Llama BPE (Moonshine)
            let mut out = String::new();
            for &id in ids {
                if let Some(tok) = self.id_to_token.get(&id) {
                    if is_special_token(tok) {
                        continue;
                    }
                    if tok.starts_with("<0x") && tok.ends_with('>') && tok.len() == 6 {
                        if let Ok(byte) = u8::from_str_radix(&tok[3..5], 16)
                            && byte.is_ascii()
                        {
                            out.push(byte as char);
                        }
                        continue;
                    }
                    out.push_str(&tok.replace('▁', " "));
                }
            }
            out.trim().to_string()
        }
    }
}

fn is_special_token(tok: &str) -> bool {
    (tok.starts_with("<|") && tok.ends_with("|>"))
        || matches!(tok, "<s>" | "</s>" | "<pad>" | "<unk>" | "<bos>" | "<eos>")
}

/// Standard OpenAI GPT-2 / Whisper byte-to-unicode inverse table.
fn build_gpt2_byte_decoder() -> HashMap<char, u8> {
    let mut bs: Vec<u8> = Vec::new();
    bs.extend(b'!'..=b'~');
    bs.extend(0xA1u8..=0xACu8);
    bs.extend(0xAEu8..=0xFFu8);

    let mut cs: Vec<u32> = bs.iter().map(|&b| b as u32).collect();
    let mut n = 0u32;
    for b in 0u16..=255u16 {
        let byte = b as u8;
        if !bs.contains(&byte) {
            bs.push(byte);
            cs.push(256 + n);
            n += 1;
        }
    }

    let mut map = HashMap::with_capacity(256);
    for (b, c) in bs.into_iter().zip(cs) {
        if let Some(ch) = char::from_u32(c) {
            map.insert(ch, b);
        }
    }
    map
}

// ─────────────────────── Exact Slaney Mel Filterbank for Whisper ───────────────────────

/// Computes Whisper-compatible Slaney-normalized Mel filterbank (`n_mels x (N_FFT/2 + 1)`),
/// cached via `OnceLock` for both 80-mel (tiny/base/small/medium) and 128-mel (large-v3 / turbo).
pub fn whisper_mel_filters(n_mels: usize) -> Vec<f32> {
    static MEL_80: OnceLock<Vec<f32>> = OnceLock::new();
    static MEL_128: OnceLock<Vec<f32>> = OnceLock::new();

    match n_mels {
        80 => MEL_80.get_or_init(|| compute_slaney_mel_filters(80)).clone(),
        128 => MEL_128.get_or_init(|| compute_slaney_mel_filters(128)).clone(),
        other => compute_slaney_mel_filters(other),
    }
}

fn compute_slaney_mel_filters(n_mels: usize) -> Vec<f32> {
    let n_fft = m_whisper::N_FFT; // 400
    let sr = m_whisper::SAMPLE_RATE as f64; // 16000.0
    let n_freqs = n_fft / 2 + 1; // 201

    // Slaney mel scale (matches librosa / OpenAI whisper mel_filters.npz)
    let hz_to_mel = |f: f64| -> f64 {
        let f_sp = 200.0 / 3.0;
        let min_log_hz = 1000.0;
        let min_log_mel = min_log_hz / f_sp;
        let logstep = (6.4f64).ln() / 27.0;
        if f >= min_log_hz {
            min_log_mel + (f / min_log_hz).ln() / logstep
        } else {
            f / f_sp
        }
    };
    let mel_to_hz = |m: f64| -> f64 {
        let f_sp = 200.0 / 3.0;
        let min_log_hz = 1000.0;
        let min_log_mel = min_log_hz / f_sp;
        let logstep = (6.4f64).ln() / 27.0;
        if m >= min_log_mel {
            min_log_hz * (logstep * (m - min_log_mel)).exp()
        } else {
            f_sp * m
        }
    };

    let min_mel = hz_to_mel(0.0);
    let max_mel = hz_to_mel(sr / 2.0);
    let mel_pts: Vec<f64> = (0..=(n_mels + 1))
        .map(|i| mel_to_hz(min_mel + (max_mel - min_mel) * (i as f64) / ((n_mels + 1) as f64)))
        .collect();

    let fft_freqs: Vec<f64> = (0..n_freqs)
        .map(|k| (k as f64) * (sr / 2.0) / ((n_freqs - 1) as f64))
        .collect();

    let mut weights = vec![0.0f32; n_mels * n_freqs];
    for m in 0..n_mels {
        let f_left = mel_pts[m];
        let f_center = mel_pts[m + 1];
        let f_right = mel_pts[m + 2];
        let enorm = 2.0 / (f_right - f_left).max(1e-9);
        for (k, &f) in fft_freqs.iter().enumerate() {
            let lower = (f - f_left) / (f_center - f_left).max(1e-9);
            let upper = (f_right - f) / (f_right - f_center).max(1e-9);
            let w = lower.min(upper).max(0.0) * enorm;
            weights[m * n_freqs + k] = w as f32;
        }
    }
    weights
}

// ─────────────────────── Whisper & Moonshine Cached Runtimes ───────────────────────

enum LoadedWhisperModel {
    Normal(m_whisper::model::Whisper),
    Quantized(m_whisper::quantized_model::Whisper),
}

impl LoadedWhisperModel {
    fn reset_kv_cache(&mut self) {
        match self {
            Self::Normal(m) => m.reset_kv_cache(),
            Self::Quantized(m) => m.reset_kv_cache(),
        }
    }

    fn encoder_forward(&mut self, x: &Tensor, flush: bool) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(m) => m.encoder.forward(x, flush),
            Self::Quantized(m) => m.encoder.forward(x, flush),
        }
    }

    fn decoder_forward(
        &mut self,
        x: &Tensor,
        xa: &Tensor,
        flush: bool,
    ) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(m) => m.decoder.forward(x, xa, flush),
            Self::Quantized(m) => m.decoder.forward(x, xa, flush),
        }
    }

    fn final_linear(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        match self {
            Self::Normal(m) => m.decoder.final_linear(x),
            Self::Quantized(m) => m.decoder.final_linear(x),
        }
    }
}

struct CachedWhisper {
    model_id: String,
    model_dir: PathBuf,
    config: WhisperConfig,
    tokenizer: HfTokenizer,
    model: LoadedWhisperModel,
}

struct CachedMoonshine {
    model_id: String,
    model_dir: PathBuf,
    encoder: Arc<OnnxPlan>,
    decoder: Arc<OnnxPlan>,
    tokenizer: HfTokenizer,
    bos_token_id: i64,
    eos_token_id: u32,
}

#[derive(Default)]
pub struct MultiEngineRuntime {
    whisper: Option<CachedWhisper>,
    moonshine: Option<CachedMoonshine>,
}

pub struct MultiEngineOutput {
    pub raw_text: String,
    pub words: Vec<tinyasr::Word>,
    pub language: String,
    pub model_label: String,
}

impl MultiEngineRuntime {
    pub fn clear_cache(&mut self) {
        self.whisper = None;
        self.moonshine = None;
    }

    pub fn transcribe(
        &mut self,
        models_dir: &Path,
        model: &CustomHfModel,
        pcm_16k: &[f32],
        language_hint: &str,
    ) -> Result<MultiEngineOutput, String> {
        if pcm_16k.is_empty() {
            return Ok(MultiEngineOutput {
                raw_text: String::new(),
                words: Vec::new(),
                language: language_hint.to_string(),
                model_label: model.id.clone(),
            });
        }

        match model.engine {
            AsrEngineKind::Whisper => self.transcribe_whisper(models_dir, model, pcm_16k, language_hint),
            AsrEngineKind::Moonshine => self.transcribe_moonshine(models_dir, model, pcm_16k, language_hint),
            AsrEngineKind::TinyAsr => {
                Err("Los modelos TinyASR se ejecutan mediante el motor nativo TinyASR.".to_string())
            }
        }
    }

    fn ensure_whisper_loaded(
        &mut self,
        models_dir: &Path,
        spec: &CustomHfModel,
    ) -> Result<&mut CachedWhisper, String> {
        let dir = model_dir_for(models_dir, spec)?;
        let already = self
            .whisper
            .as_ref()
            .is_some_and(|w| w.model_id == spec.id && w.model_dir == dir);
        if already {
            return Ok(self.whisper.as_mut().expect("checked"));
        }

        let cfg_path = dir.join("config.json");
        let tok_path = dir.join("tokenizer.json");
        let cfg_raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("Falta config.json de Whisper ({}): {e}", spec.name))?;
        let config: WhisperConfig = serde_json::from_str(&cfg_raw)
            .map_err(|e| format!("config.json de Whisper inválido: {e}"))?;
        let tokenizer = HfTokenizer::from_file(&tok_path)?;

        let device = Device::Cpu;
        let gguf_path = dir.join("model.gguf");
        let st_path = dir.join("model.safetensors");

        let model = if gguf_path.is_file() {
            let vb = QuantizedVarBuilder::from_gguf(&gguf_path, &device)
                .map_err(|e| format!("Error abriendo GGUF de Whisper: {e}"))?;
            let w = m_whisper::quantized_model::Whisper::load(&vb, config.clone())
                .map_err(|e| format!("Error cargando modelo Whisper GGUF: {e}"))?;
            LoadedWhisperModel::Quantized(w)
        } else if st_path.is_file() {
            // SAFETY: memmap2 read-only mapping of our locally downloaded safetensors weights file
            let vb = unsafe {
                VarBuilder::from_mmaped_safetensors(&[&st_path], m_whisper::DTYPE, &device)
                    .map_err(|e| format!("Error abriendo model.safetensors: {e}"))?
            };
            let w = m_whisper::model::Whisper::load(&vb, config.clone())
                .map_err(|e| format!("Error cargando Whisper Safetensors: {e}"))?;
            LoadedWhisperModel::Normal(w)
        } else {
            return Err(format!(
                "El modelo '{}' no está descargado todavía. Descárgalo en Idiomas y Modelos.",
                spec.name
            ));
        };

        // Drop Moonshine cache when switching to Whisper to keep RAM low
        self.moonshine = None;
        self.whisper = Some(CachedWhisper {
            model_id: spec.id.clone(),
            model_dir: dir,
            config,
            tokenizer,
            model,
        });
        Ok(self.whisper.as_mut().expect("just inserted"))
    }

    fn transcribe_whisper(
        &mut self,
        models_dir: &Path,
        spec: &CustomHfModel,
        pcm_16k: &[f32],
        language_hint: &str,
    ) -> Result<MultiEngineOutput, String> {
        let cached = self.ensure_whisper_loaded(models_dir, spec)?;
        let device = Device::Cpu;
        let mel_filters = whisper_mel_filters(cached.config.num_mel_bins);

        let sot_token = cached
            .tokenizer
            .token_id(m_whisper::SOT_TOKEN)
            .ok_or("Tokenizer Whisper sin <|startoftranscript|>")?;
        let transcribe_token = cached
            .tokenizer
            .token_id(m_whisper::TRANSCRIBE_TOKEN)
            .ok_or("Tokenizer Whisper sin <|transcribe|>")?;
        let no_timestamps_token = cached
            .tokenizer
            .token_id(m_whisper::NO_TIMESTAMPS_TOKEN)
            .ok_or("Tokenizer Whisper sin <|notimestamps|>")?;
        let eot_token = cached
            .tokenizer
            .token_id(m_whisper::EOT_TOKEN)
            .ok_or("Tokenizer Whisper sin <|endoftext|>")?;

        let base_lang = language_hint
            .split(['-', '_'])
            .next()
            .unwrap_or("es")
            .to_lowercase();
        let lang_token = if base_lang == "auto" {
            None
        } else {
            cached.tokenizer.token_id(&format!("<|{base_lang}|>"))
        };

        let chunk_samples = m_whisper::N_SAMPLES; // 30 seconds (480,000 samples)
        let mut all_words = Vec::new();
        let mut chunk_texts = Vec::new();
        let sample_limit = (cached.config.max_target_positions / 2).min(224);

        for (chunk_idx, chunk) in pcm_16k.chunks(chunk_samples).enumerate() {
            let chunk_start_sec = (chunk_idx * m_whisper::CHUNK_LENGTH) as f32;
            let chunk_dur_sec = chunk.len() as f32 / m_whisper::SAMPLE_RATE as f32;
            if chunk_dur_sec < 0.08 {
                continue;
            }

            // Skip pure silence chunks fast
            let energy: f32 = chunk.iter().map(|&x| x * x).sum::<f32>() / chunk.len() as f32;
            if energy.sqrt() < 0.0012 {
                continue;
            }

            // Pad chunk to 30s for Whisper's fixed 3000-frame encoder
            let mut padded = vec![0.0f32; chunk_samples];
            padded[..chunk.len()].copy_from_slice(chunk);

            let mel = m_whisper::audio::pcm_to_mel(&cached.config, &padded, &mel_filters);
            let mel_len = mel.len();
            let n_frames = mel_len / cached.config.num_mel_bins;
            let mel_tensor = Tensor::from_vec(
                mel,
                (1, cached.config.num_mel_bins, n_frames),
                &device,
            )
            .map_err(|e| format!("Error creando tensor Mel: {e}"))?;

            // Keep exactly N_FRAMES (3000) expected by Whisper positional embedding
            let mel_input = if n_frames >= m_whisper::N_FRAMES {
                mel_tensor
                    .narrow(2, 0, m_whisper::N_FRAMES)
                    .map_err(|e| format!("Error recortando Mel: {e}"))?
            } else {
                mel_tensor
            };

            cached.model.reset_kv_cache();
            let audio_features = cached
                .model
                .encoder_forward(&mel_input, true)
                .map_err(|e| format!("Error en encoder Whisper: {e}"))?;

            let mut tokens = vec![sot_token];
            if let Some(lt) = lang_token {
                tokens.push(lt);
            }
            tokens.push(transcribe_token);
            tokens.push(no_timestamps_token);

            let prompt_len = tokens.len();
            let mut repeat_run = 0usize;

            for step in 0..sample_limit {
                let input_slice = if step == 0 {
                    tokens.as_slice()
                } else {
                    &tokens[tokens.len() - 1..]
                };
                let tok_tensor = Tensor::new(input_slice, &device)
                    .and_then(|t| t.unsqueeze(0))
                    .map_err(|e| format!("Error tensor tokens Whisper: {e}"))?;

                let ys = cached
                    .model
                    .decoder_forward(&tok_tensor, &audio_features, step == 0)
                    .map_err(|e| format!("Error en decoder Whisper: {e}"))?;

                let (_, seq_len, _) = ys.dims3().map_err(|e| format!("Dims error: {e}"))?;
                let last_hidden = ys
                    .i((..1, seq_len - 1..seq_len))
                    .map_err(|e| format!("Slice error: {e}"))?;
                let logits = cached
                    .model
                    .final_linear(&last_hidden)
                    .and_then(|l| l.i((0, 0)))
                    .map_err(|e| format!("Linear error: {e}"))?;

                let logits_vec: Vec<f32> = logits
                    .to_vec1()
                    .map_err(|e| format!("Logits to_vec error: {e}"))?;

                let next_token = argmax_with_suppress(&logits_vec, &cached.config.suppress_tokens);
                if next_token == eot_token {
                    break;
                }

                // Guard against degenerate repetition loops on noisy silence
                if tokens.last() == Some(&next_token) {
                    repeat_run += 1;
                    if repeat_run >= 6 {
                        break;
                    }
                } else {
                    repeat_run = 0;
                }

                tokens.push(next_token);
            }

            let decoded = cached.tokenizer.decode(&tokens[prompt_len..]).trim().to_string();
            if !decoded.is_empty() {
                all_words.extend(synthesize_word_timestamps(
                    &decoded,
                    chunk_start_sec,
                    chunk_start_sec + chunk_dur_sec,
                ));
                chunk_texts.push(decoded);
            }
        }

        let raw_text = chunk_texts.join(" ").trim().to_string();
        let resolved_lang = if base_lang == "auto" {
            "es".to_string()
        } else {
            base_lang
        };

        Ok(MultiEngineOutput {
            raw_text,
            words: all_words,
            language: resolved_lang,
            model_label: spec.id.clone(),
        })
    }

    fn ensure_moonshine_loaded(
        &mut self,
        models_dir: &Path,
        spec: &CustomHfModel,
    ) -> Result<&mut CachedMoonshine, String> {
        let dir = model_dir_for(models_dir, spec)?;
        let already = self
            .moonshine
            .as_ref()
            .is_some_and(|m| m.model_id == spec.id && m.model_dir == dir);
        if already {
            return Ok(self.moonshine.as_mut().expect("checked"));
        }

        let enc_path = dir.join("encoder_model.onnx");
        let dec_path = dir.join("decoder_model.onnx");
        let tok_path = dir.join("tokenizer.json");
        if !enc_path.is_file() || !dec_path.is_file() {
            return Err(format!(
                "El modelo Moonshine '{}' no está descargado todavía. Descárgalo en Idiomas y Modelos.",
                spec.name
            ));
        }

        let (bos_token_id, eos_token_id) = fs::read_to_string(dir.join("config.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .map(|v| {
                let bos = v["decoder_start_token_id"]
                    .as_i64()
                    .or_else(|| v["bos_token_id"].as_i64())
                    .unwrap_or(1);
                let eos = v["eos_token_id"].as_u64().unwrap_or(2) as u32;
                (bos, eos)
            })
            .unwrap_or((1, 2));

        let tokenizer = HfTokenizer::from_file(&tok_path)?;
        let encoder = tract_onnx::onnx()
            .model_for_path(&enc_path)
            .map_err(|e| format!("Error abriendo encoder Moonshine ONNX: {e}"))?
            .into_runnable()
            .map_err(|e| format!("Error compilando encoder Moonshine en tract: {e}"))?;
        let decoder = tract_onnx::onnx()
            .model_for_path(&dec_path)
            .map_err(|e| format!("Error abriendo decoder Moonshine ONNX: {e}"))?
            .into_runnable()
            .map_err(|e| format!("Error compilando decoder Moonshine en tract: {e}"))?;

        self.whisper = None;
        self.moonshine = Some(CachedMoonshine {
            model_id: spec.id.clone(),
            model_dir: dir,
            encoder: Arc::new(encoder),
            decoder: Arc::new(decoder),
            tokenizer,
            bos_token_id,
            eos_token_id,
        });
        Ok(self.moonshine.as_mut().expect("just inserted"))
    }

    fn transcribe_moonshine(
        &mut self,
        models_dir: &Path,
        spec: &CustomHfModel,
        pcm_16k: &[f32],
        language_hint: &str,
    ) -> Result<MultiEngineOutput, String> {
        let cached = self.ensure_moonshine_loaded(models_dir, spec)?;

        // Moonshine uses RoPE (no fixed 30s padding!); split long recordings into ~20s windows
        let chunk_samples = 16_000 * 20;
        let mut all_words = Vec::new();
        let mut chunk_texts = Vec::new();

        for (chunk_idx, chunk) in pcm_16k.chunks(chunk_samples).enumerate() {
            let chunk_start_sec = (chunk_idx * 20) as f32;
            let chunk_dur_sec = chunk.len() as f32 / 16_000.0;
            if chunk_dur_sec < 0.1 {
                continue;
            }
            let energy: f32 = chunk.iter().map(|&x| x * x).sum::<f32>() / chunk.len() as f32;
            if energy.sqrt() < 0.0012 {
                continue;
            }

            let audio_tensor = tract_ndarray::Array2::from_shape_vec(
                (1, chunk.len()),
                chunk.to_vec(),
            )
            .map_err(|e| format!("Error preparando tensor Moonshine: {e}"))?
            .into_tensor();

            let enc_out = cached
                .encoder
                .run(tvec!(audio_tensor.into()))
                .map_err(|e| format!("Error ejecutando encoder Moonshine: {e}"))?;
            let enc_hidden = enc_out[0].clone();

            let max_tokens = ((chunk_dur_sec * 6.0).ceil() as usize).clamp(16, 160);
            let mut token_ids: Vec<i64> = vec![cached.bos_token_id];
            let mut repeat_run = 0usize;

            for _ in 0..max_tokens {
                let ids_tensor = tract_ndarray::Array2::from_shape_vec(
                    (1, token_ids.len()),
                    token_ids.clone(),
                )
                .map_err(|e| format!("Error tensor input_ids Moonshine: {e}"))?
                .into_tensor();

                let dec_out = cached
                    .decoder
                    .run(tvec!(ids_tensor.into(), enc_hidden.clone()))
                    .map_err(|e| format!("Error ejecutando decoder Moonshine: {e}"))?;

                let logits = dec_out[0]
                    .to_array_view::<f32>()
                    .map_err(|e| format!("Error leyendo logits Moonshine: {e}"))?;
                let shape = logits.shape();
                if shape.len() != 3 {
                    return Err("Forma de logits Moonshine inesperada.".to_string());
                }
                let seq_last = shape[1] - 1;
                let vocab = shape[2];

                let mut best_id = 0u32;
                let mut best_val = f32::NEG_INFINITY;
                for v in 0..vocab {
                    let val = logits[[0, seq_last, v]];
                    if val > best_val {
                        best_val = val;
                        best_id = v as u32;
                    }
                }

                if best_id == cached.eos_token_id {
                    break;
                }
                if token_ids.last() == Some(&(best_id as i64)) {
                    repeat_run += 1;
                    if repeat_run >= 5 {
                        break;
                    }
                } else {
                    repeat_run = 0;
                }
                token_ids.push(best_id as i64);
            }

            let generated: Vec<u32> = token_ids[1..].iter().map(|&id| id as u32).collect();
            let decoded = cached.tokenizer.decode(&generated).trim().to_string();
            if !decoded.is_empty() {
                all_words.extend(synthesize_word_timestamps(
                    &decoded,
                    chunk_start_sec,
                    chunk_start_sec + chunk_dur_sec,
                ));
                chunk_texts.push(decoded);
            }
        }

        let raw_text = chunk_texts.join(" ").trim().to_string();
        let lang = spec
            .languages
            .first()
            .cloned()
            .unwrap_or_else(|| language_hint.to_string());

        Ok(MultiEngineOutput {
            raw_text,
            words: all_words,
            language: lang,
            model_label: spec.id.clone(),
        })
    }
}

fn argmax_with_suppress(logits: &[f32], suppress: &[u32]) -> u32 {
    let mut best_idx = 0u32;
    let mut best_val = f32::NEG_INFINITY;
    for (i, &val) in logits.iter().enumerate() {
        let id = i as u32;
        if suppress.contains(&id) {
            continue;
        }
        if val > best_val {
            best_val = val;
            best_idx = id;
        }
    }
    best_idx
}

/// Distributes word-level timestamps proportionally across a chunk window so Whisper & Moonshine
/// plug seamlessly into TinyFlow's speaker diarization & SRT/Markdown exporters.
pub fn synthesize_word_timestamps(text: &str, start_sec: f32, end_sec: f32) -> Vec<tinyasr::Word> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let dur = (end_sec - start_sec).max(0.2);
    let total_chars: usize = tokens.iter().map(|w| w.chars().count().max(1)).sum();
    let mut cursor = start_sec;
    let mut out = Vec::with_capacity(tokens.len());

    for tok in tokens {
        let frac = tok.chars().count().max(1) as f32 / total_chars.max(1) as f32;
        let w_dur = (dur * frac).max(0.04);
        let w_end = (cursor + w_dur).min(end_sec);
        out.push(tinyasr::Word {
            text: tok.to_string(),
            start: cursor,
            end: w_end.max(cursor + 0.02),
            join: false,
        });
        cursor = w_end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpt2_byte_level_tokenizer_decodes_utf8_and_skips_whisper_specials() {
        // In GPT-2 byte-level BPE, space (0x20) is 'Ġ' (U+0120) and 'ó' (0xC3 0xB3) is 'Ã³'
        let json = r#"{
            "decoder": { "type": "ByteLevel" },
            "model": {
                "vocab": {
                    "Hola": 10,
                    "Ġmundo": 11,
                    "ĠrÃ¡pido": 12
                }
            },
            "added_tokens": [
                { "id": 50258, "content": "<|startoftranscript|>" },
                { "id": 50262, "content": "<|es|>" },
                { "id": 50257, "content": "<|endoftext|>" }
            ]
        }"#;
        let tok = HfTokenizer::from_json_str(json).unwrap();
        assert_eq!(tok.token_id("<|es|>"), Some(50262));
        assert_eq!(tok.decode(&[50258, 50262, 10, 11, 12, 50257]), "Hola mundo rápido");
    }

    #[test]
    fn sentencepiece_tokenizer_decodes_moonshine_tokens() {
        let json = r#"{
            "model": {
                "vocab": {
                    "<s>": 1,
                    "</s>": 2,
                    "▁Hello": 10,
                    "▁TinyFlow": 11,
                    "!": 12
                }
            }
        }"#;
        let tok = HfTokenizer::from_json_str(json).unwrap();
        assert_eq!(tok.decode(&[1, 10, 11, 12, 2]), "Hello TinyFlow!");
    }

    #[test]
    fn slaney_mel_filters_have_valid_dimensions_and_non_negative_weights() {
        let f80 = whisper_mel_filters(80);
        assert_eq!(f80.len(), 80 * 201);
        assert!(f80.iter().all(|&v| v.is_finite() && v >= 0.0));
        assert!(f80.iter().any(|&v| v > 0.0));

        let f128 = whisper_mel_filters(128);
        assert_eq!(f128.len(), 128 * 201);
    }

    #[test]
    fn synthesizes_monotonic_word_timestamps() {
        let words = synthesize_word_timestamps("Hola mundo desde Whisper.", 10.0, 14.0);
        assert_eq!(words.len(), 4);
        assert!(words[0].start >= 10.0);
        assert!(words.last().unwrap().end <= 14.05);
        for pair in words.windows(2) {
            assert!(pair[0].end <= pair[1].start + 0.05);
        }
    }
}
