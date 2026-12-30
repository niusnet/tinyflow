use crate::model_manager::DownloadProgressEvent;
use crate::security;
use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::models::{quantized_llama, quantized_qwen2};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const HF_RESOLVE_BASE: &str = "https://huggingface.co";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalLlmArch {
    Qwen2,
    Llama3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalLlmSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repo_id: String,
    pub gguf_path: String,
    pub tokenizer_repo_id: String,
    pub tokenizer_path: String,
    pub arch: LocalLlmArch,
    pub quantization: String,
    pub size_mb: f32,
    pub recommended_for: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalLlmStatus {
    pub model: LocalLlmSpec,
    pub installed: bool,
    pub size_on_disk_bytes: u64,
    pub active: bool,
}

/// Curated 100% public, pure-Rust Candle GGUF LLMs hosted on Hugging Face.
/// Run completely offline on Windows 11, Android ARM64, macOS, and Linux without Ollama.
pub fn curated_local_llms() -> Vec<LocalLlmSpec> {
    vec![
        LocalLlmSpec {
            id: "qwen2.5-0.5b-q4".to_string(),
            name: "Qwen 2.5 · 0.5B Instruct (Q4_K_M)".to_string(),
            description: "Ultra-ligero y rápido para resúmenes cortos y puntos clave. Funciona incluso en teléfonos Android.".to_string(),
            repo_id: "Qwen/Qwen2.5-0.5B-Instruct-GGUF".to_string(),
            gguf_path: "qwen2.5-0.5b-instruct-q4_k_m.gguf".to_string(),
            tokenizer_repo_id: "Qwen/Qwen2.5-0.5B-Instruct".to_string(),
            tokenizer_path: "tokenizer.json".to_string(),
            arch: LocalLlmArch::Qwen2,
            quantization: "Q4_K_M".to_string(),
            size_mb: 475.0,
            recommended_for: "Android y PC rápidos".to_string(),
        },
        LocalLlmSpec {
            id: "llama-3.2-1b-q4".to_string(),
            name: "Llama 3.2 · 1B Instruct (Q4_K_M)".to_string(),
            description: "Redacción fluida en español e inglés para minutas, correos y listas de tareas offline.".to_string(),
            repo_id: "bartowski/Llama-3.2-1B-Instruct-GGUF".to_string(),
            gguf_path: "Llama-3.2-1B-Instruct-Q4_K_M.gguf".to_string(),
            tokenizer_repo_id: "unsloth/Llama-3.2-1B-Instruct".to_string(),
            tokenizer_path: "tokenizer.json".to_string(),
            arch: LocalLlmArch::Llama3,
            quantization: "Q4_K_M".to_string(),
            size_mb: 786.0,
            recommended_for: "Balance PC / Android gama alta".to_string(),
        },
        LocalLlmSpec {
            id: "qwen2.5-1.5b-q4".to_string(),
            name: "Qwen 2.5 · 1.5B Instruct (Q4_K_M)".to_string(),
            description: "Excelente comprensión en español para minutas ejecutivas, tareas por hablante y preguntas Q&A.".to_string(),
            repo_id: "Qwen/Qwen2.5-1.5B-Instruct-GGUF".to_string(),
            gguf_path: "qwen2.5-1.5b-instruct-q4_k_m.gguf".to_string(),
            tokenizer_repo_id: "Qwen/Qwen2.5-1.5B-Instruct".to_string(),
            tokenizer_path: "tokenizer.json".to_string(),
            arch: LocalLlmArch::Qwen2,
            quantization: "Q4_K_M".to_string(),
            size_mb: 1072.0,
            recommended_for: "Recomendado en Windows 11 / PC".to_string(),
        },
    ]
}

pub fn find_local_llm(id: &str) -> Option<LocalLlmSpec> {
    curated_local_llms().into_iter().find(|m| m.id == id)
}

pub fn llm_dir_for(models_dir: &Path, id: &str) -> Result<PathBuf, String> {
    let safe_id = security::sanitize_filename(id, "llm");
    security::safe_join_under(&models_dir.join("llm"), &safe_id)
}

pub fn local_llm_disk_status(models_dir: &Path, id: &str) -> (bool, u64) {
    let Ok(dir) = llm_dir_for(models_dir, id) else {
        return (false, 0);
    };
    let gguf = dir.join("model.gguf");
    let tok = dir.join("tokenizer.json");
    match (fs::metadata(&gguf), fs::metadata(&tok)) {
        (Ok(m1), Ok(m2)) if m1.is_file() && m1.len() > 1024 && m2.is_file() && m2.len() > 100 => {
            (true, m1.len() + m2.len())
        }
        _ => (false, 0),
    }
}

pub fn list_local_llm_statuses(
    models_dir: &Path,
    active_local_llm_id: Option<&str>,
) -> Vec<LocalLlmStatus> {
    curated_local_llms()
        .into_iter()
        .map(|model| {
            let (installed, size_on_disk_bytes) = local_llm_disk_status(models_dir, &model.id);
            let active = active_local_llm_id.is_some_and(|a| a == model.id);
            LocalLlmStatus {
                model,
                installed,
                size_on_disk_bytes,
                active,
            }
        })
        .collect()
}

pub fn delete_local_llm(models_dir: &Path, id: &str) -> Result<(), String> {
    let dir = llm_dir_for(models_dir, id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Error eliminando LLM local: {e}"))?;
    }
    Ok(())
}

pub async fn download_local_llm<F>(
    models_dir: &Path,
    id: &str,
    on_progress: F,
) -> Result<(), String>
where
    F: Fn(DownloadProgressEvent) + Send + Sync,
{
    let spec = find_local_llm(id)
        .ok_or_else(|| format!("Modelo LLM local '{id}' no encontrado en el catálogo."))?;
    let dir = llm_dir_for(models_dir, &spec.id)?;
    fs::create_dir_all(&dir).map_err(|e| format!("Error creando carpeta LLM: {e}"))?;

    let client = reqwest::Client::builder()
        .user_agent("TinyFlow/0.4 (embedded-llm)")
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let files = [
        (
            spec.tokenizer_repo_id.as_str(),
            spec.tokenizer_path.as_str(),
            "tokenizer.json",
        ),
        (spec.repo_id.as_str(), spec.gguf_path.as_str(), "model.gguf"),
    ];

    let estimated_total = (spec.size_mb as u64) * 1024 * 1024;
    let mut done_before = 0u64;

    on_progress(DownloadProgressEvent {
        id: spec.id.clone(),
        file: spec.name.clone(),
        downloaded_bytes: 0,
        total_bytes: Some(estimated_total),
        stage: "downloading".to_string(),
        error: None,
    });

    for (repo, remote_path, local_name) in files {
        let safe_repo = security::validate_hf_repo_id(repo)?;
        let safe_rel = security::validate_hf_rel_path(remote_path)?;
        let url = format!("{HF_RESOLVE_BASE}/{safe_repo}/resolve/main/{safe_rel}");
        security::validate_model_url(&url)?;

        let final_path = security::safe_join_under(&dir, local_name)?;
        let part_path = dir.join(format!("{local_name}.part"));

        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Error descargando {local_name}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} descargando {safe_repo}/{safe_rel}", resp.status()));
        }

        let file_len = resp.content_length().unwrap_or(0);
        if file_len > security::MAX_MODEL_DOWNLOAD_BYTES {
            return Err(format!(
                "El modelo excede el límite seguro de {} MB.",
                security::MAX_MODEL_DOWNLOAD_BYTES / (1024 * 1024)
            ));
        }

        let mut out = File::create(&part_path).map_err(|e| format!("Error creando temporal: {e}"))?;
        let mut stream = resp.bytes_stream();
        let mut file_done = 0u64;
        let mut last_emit = Instant::now();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("Error de red: {e}"))?;
            file_done += bytes.len() as u64;
            if file_done > security::MAX_MODEL_DOWNLOAD_BYTES {
                let _ = fs::remove_file(&part_path);
                return Err("Descarga abortada: excede el límite máximo seguro.".to_string());
            }
            out.write_all(&bytes)
                .map_err(|e| format!("Error escribiendo archivo: {e}"))?;

            if last_emit.elapsed() >= Duration::from_millis(150) {
                last_emit = Instant::now();
                let current_total = estimated_total.max(done_before + file_len);
                on_progress(DownloadProgressEvent {
                    id: spec.id.clone(),
                    file: local_name.to_string(),
                    downloaded_bytes: done_before + file_done,
                    total_bytes: Some(current_total),
                    stage: "downloading".to_string(),
                    error: None,
                });
            }
        }
        out.flush().map_err(|e| format!("Error flush: {e}"))?;
        drop(out);
        fs::rename(&part_path, &final_path)
            .map_err(|e| format!("Error guardando {local_name}: {e}"))?;
        done_before += file_done;
    }

    on_progress(DownloadProgressEvent {
        id: spec.id.clone(),
        file: spec.name.clone(),
        downloaded_bytes: done_before,
        total_bytes: Some(done_before),
        stage: "done".to_string(),
        error: None,
    });

    Ok(())
}

// ─────────────────────── Pure-Rust GPT-2 Byte-Level BPE Tokenizer ───────────────────────

#[derive(Clone)]
pub struct BpeTokenizer {
    token_to_id: HashMap<String, u32>,
    id_to_token: HashMap<u32, String>,
    merges: HashMap<(String, String), usize>,
    special_tokens: Vec<(String, u32)>,
    byte_encoder: [char; 256],
    byte_decoder: HashMap<char, u8>,
}

impl BpeTokenizer {
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("No se pudo leer tokenizer.json del LLM: {e}"))?;
        Self::from_json_str(&raw)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let val: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("tokenizer.json inválido: {e}"))?;

        let mut token_to_id = HashMap::new();
        let mut id_to_token = HashMap::new();
        let mut special_tokens = Vec::new();

        if let Some(vocab) = val["model"]["vocab"].as_object() {
            for (tok, id_v) in vocab {
                if let Some(id) = id_v.as_u64() {
                    let id32 = id as u32;
                    token_to_id.insert(tok.clone(), id32);
                    id_to_token.insert(id32, tok.clone());
                }
            }
        }

        if let Some(added) = val["added_tokens"].as_array() {
            for item in added {
                if let (Some(id), Some(content)) =
                    (item["id"].as_u64(), item["content"].as_str())
                {
                    let id32 = id as u32;
                    token_to_id.insert(content.to_string(), id32);
                    id_to_token.insert(id32, content.to_string());
                    if item["special"].as_bool().unwrap_or(false)
                        || (content.starts_with("<|") && content.ends_with("|>"))
                    {
                        special_tokens.push((content.to_string(), id32));
                    }
                }
            }
        }

        // Longest special tokens matched first
        special_tokens.sort_by_key(|a| std::cmp::Reverse(a.0.len()));

        let mut merges = HashMap::new();
        if let Some(merge_arr) = val["model"]["merges"].as_array() {
            for (rank, m) in merge_arr.iter().enumerate() {
                if let Some(s) = m.as_str() {
                    if let Some((a, b)) = s.split_once(' ') {
                        merges.insert((a.to_string(), b.to_string()), rank);
                    }
                } else if let Some(pair) = m.as_array()
                    && pair.len() == 2
                    && let (Some(a), Some(b)) = (pair[0].as_str(), pair[1].as_str())
                {
                    merges.insert((a.to_string(), b.to_string()), rank);
                }
            }
        }

        if token_to_id.is_empty() {
            return Err("tokenizer.json sin vocabulario BPE.".to_string());
        }

        let (byte_encoder, byte_decoder) = build_byte_tables();
        Ok(Self {
            token_to_id,
            id_to_token,
            merges,
            special_tokens,
            byte_encoder,
            byte_decoder,
        })
    }

    pub fn token_id(&self, tok: &str) -> Option<u32> {
        self.token_to_id.get(tok).copied()
    }

    pub fn encode(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::with_capacity(text.len() / 3 + 8);
        let mut cursor = 0usize;

        while cursor < text.len() {
            // Check if a special token matches at the current offset
            let rest = &text[cursor..];
            if let Some((sp_str, sp_id)) = self
                .special_tokens
                .iter()
                .find(|(s, _)| !s.is_empty() && rest.starts_with(s.as_str()))
            {
                ids.push(*sp_id);
                cursor += sp_str.len();
                continue;
            }

            // Advance until the next special token occurrence
            let next_sp = self
                .special_tokens
                .iter()
                .filter_map(|(s, _)| if s.is_empty() { None } else { rest.find(s.as_str()) })
                .min()
                .unwrap_or(rest.len());
            let segment = &rest[..next_sp];
            self.encode_plain_segment(segment, &mut ids);
            cursor += next_sp;
        }
        ids
    }

    fn encode_plain_segment(&self, segment: &str, out: &mut Vec<u32>) {
        // Lightweight pre-tokenization: split into whitespace+word chunks so BPE matches GPT-2/Qwen/Llama boundaries
        let mut chunk = String::new();
        let mut prev_ws = false;
        for ch in segment.chars() {
            let is_ws = ch == ' ' || ch == '\t';
            let is_nl = ch == '\n' || ch == '\r';
            if is_nl {
                if !chunk.is_empty() {
                    self.bpe_chunk_to_ids(&chunk, out);
                    chunk.clear();
                }
                let mut nl_buf = [0u8; 4];
                self.bpe_chunk_to_ids(ch.encode_utf8(&mut nl_buf), out);
                prev_ws = false;
                continue;
            }
            if is_ws && !prev_ws && !chunk.is_empty() {
                self.bpe_chunk_to_ids(&chunk, out);
                chunk.clear();
            }
            chunk.push(ch);
            prev_ws = is_ws;
        }
        if !chunk.is_empty() {
            self.bpe_chunk_to_ids(&chunk, out);
        }
    }

    fn bpe_chunk_to_ids(&self, chunk: &str, out: &mut Vec<u32>) {
        let mut word: Vec<String> = chunk
            .as_bytes()
            .iter()
            .map(|&b| self.byte_encoder[b as usize].to_string())
            .collect();

        if word.is_empty() {
            return;
        }

        while word.len() >= 2 {
            let mut best_rank = usize::MAX;
            let mut best_idx = None;
            for i in 0..(word.len() - 1) {
                if let Some(&rank) = self.merges.get(&(word[i].clone(), word[i + 1].clone()))
                    && rank < best_rank
                {
                    best_rank = rank;
                    best_idx = Some(i);
                }
            }
            let Some(idx) = best_idx else {
                break;
            };
            let merged = format!("{}{}", word[idx], word[idx + 1]);
            word[idx] = merged;
            word.remove(idx + 1);
        }

        for piece in word {
            if let Some(&id) = self.token_to_id.get(&piece) {
                out.push(id);
            } else {
                // Fallback byte-by-byte
                for ch in piece.chars() {
                    if let Some(&id) = self.token_to_id.get(&ch.to_string()) {
                        out.push(id);
                    }
                }
            }
        }
    }

    pub fn decode(&self, ids: &[u32]) -> String {
        let mut bytes = Vec::with_capacity(ids.len() * 4);
        for &id in ids {
            if let Some(tok) = self.id_to_token.get(&id) {
                if tok.starts_with("<|") && tok.ends_with("|>") {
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
    }
}

fn build_byte_tables() -> ([char; 256], HashMap<char, u8>) {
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

    let mut enc = ['\0'; 256];
    let mut dec = HashMap::with_capacity(256);
    for (b, c) in bs.into_iter().zip(cs) {
        if let Some(ch) = char::from_u32(c) {
            enc[b as usize] = ch;
            dec.insert(ch, b);
        }
    }
    (enc, dec)
}

// ─────────────────────── Pure-Rust Embedded GGUF Inference Engine ───────────────────────

enum LoadedGgufWeights {
    Qwen2(quantized_qwen2::ModelWeights),
    Llama(quantized_llama::ModelWeights),
}

impl LoadedGgufWeights {
    fn forward(&mut self, input: &Tensor, index_pos: usize) -> candle_core::Result<Tensor> {
        match self {
            Self::Qwen2(m) => m.forward(input, index_pos),
            Self::Llama(m) => m.forward(input, index_pos),
        }
    }
}

/// Runs a complete single-turn instruction locally on CPU using pure-Rust Candle GGUF weights.
/// Loads weights fresh per session analysis so KV cache starts clean and RAM is freed right after!
pub fn generate_with_embedded_llm(
    models_dir: &Path,
    model_id: &str,
    system_prompt: &str,
    user_prompt: &str,
    max_new_tokens: usize,
) -> Result<(String, String), String> {
    let spec = find_local_llm(model_id)
        .ok_or_else(|| format!("Modelo LLM local '{model_id}' no encontrado."))?;
    let dir = llm_dir_for(models_dir, &spec.id)?;
    let gguf_path = dir.join("model.gguf");
    let tok_path = dir.join("tokenizer.json");

    if !gguf_path.is_file() || !tok_path.is_file() {
        return Err(format!(
            "El modelo '{}' no está descargado todavía. Ve a Idiomas y Modelos → IA Local (GGUF) para descargarlo.",
            spec.name
        ));
    }

    let tokenizer = BpeTokenizer::from_file(&tok_path)?;
    let device = Device::Cpu;
    let mut file = File::open(&gguf_path).map_err(|e| format!("Error abriendo model.gguf: {e}"))?;
    let content =
        gguf_file::Content::read(&mut file).map_err(|e| format!("Archivo GGUF inválido: {e}"))?;

    let arch_str = content
        .metadata
        .get("general.architecture")
        .and_then(|v| v.to_string().ok())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| match spec.arch {
            LocalLlmArch::Qwen2 => "qwen2".to_string(),
            LocalLlmArch::Llama3 => "llama".to_string(),
        });

    let mut weights = if arch_str.contains("qwen") {
        let m = quantized_qwen2::ModelWeights::from_gguf(content, &mut file, &device)
            .map_err(|e| format!("Error cargando pesos Qwen2 GGUF: {e}"))?;
        LoadedGgufWeights::Qwen2(m)
    } else {
        let m = quantized_llama::ModelWeights::from_gguf(content, &mut file, &device)
            .map_err(|e| format!("Error cargando pesos Llama GGUF: {e}"))?;
        LoadedGgufWeights::Llama(m)
    };

    let formatted_prompt = match spec.arch {
        LocalLlmArch::Qwen2 => format!(
            "<|im_start|>system\n{system_prompt}<|im_end|>\n<|im_start|>user\n{user_prompt}<|im_end|>\n<|im_start|>assistant\n"
        ),
        LocalLlmArch::Llama3 => format!(
            "<|begin_of_text|><|start_header_id|>system<|end_header_id|>\n\n{system_prompt}<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n{user_prompt}<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n"
        ),
    };

    let mut prompt_tokens = tokenizer.encode(&formatted_prompt);
    if prompt_tokens.is_empty() {
        return Err("No se pudieron codificar tokens para el LLM local.".to_string());
    }
    // Keep prompt safely bounded within context budget
    let max_prompt_tokens = 2048usize;
    if prompt_tokens.len() > max_prompt_tokens {
        prompt_tokens.truncate(max_prompt_tokens);
    }

    let eos_tokens: Vec<u32> = ["<|im_end|>", "<|eot_id|>", "<|endoftext|>", "</s>"]
        .iter()
        .filter_map(|s| tokenizer.token_id(s))
        .collect();

    // Prefill pass
    let prompt_len = prompt_tokens.len();
    let input = Tensor::new(prompt_tokens.as_slice(), &device)
        .and_then(|t| t.unsqueeze(0))
        .map_err(|e| format!("Error tensor prompt LLM: {e}"))?;
    let logits = weights
        .forward(&input, 0)
        .map_err(|e| format!("Error en prefill del LLM local: {e}"))?;

    let mut generated: Vec<u32> = Vec::with_capacity(max_new_tokens.min(512));
    let mut next_token = sample_next_token(&logits, &generated, 1.12)?;

    let limit = max_new_tokens.clamp(32, 768);
    for step in 0..limit {
        if eos_tokens.contains(&next_token) {
            break;
        }
        generated.push(next_token);

        let step_input = Tensor::new(&[next_token], &device)
            .and_then(|t| t.unsqueeze(0))
            .map_err(|e| format!("Error tensor paso LLM: {e}"))?;
        let step_logits = weights
            .forward(&step_input, prompt_len + step)
            .map_err(|e| format!("Error generando token {step}: {e}"))?;
        next_token = sample_next_token(&step_logits, &generated, 1.12)?;
    }

    let text = tokenizer.decode(&generated).trim().to_string();
    Ok((text, spec.name))
}

fn sample_next_token(logits: &Tensor, recent: &[u32], repeat_penalty: f32) -> Result<u32, String> {
    let squeezed = logits
        .squeeze(0)
        .map_err(|e| format!("Error squeeze logits LLM: {e}"))?;
    let last = if squeezed.dims().len() == 2 {
        let rows = squeezed.dims()[0];
        squeezed
            .get(rows - 1)
            .map_err(|e| format!("Error obteniendo último logit: {e}"))?
    } else {
        squeezed
    };
    let mut vals: Vec<f32> = last
        .to_vec1()
        .map_err(|e| format!("Error leyendo logits LLM: {e}"))?;

    // Apply mild repetition penalty over the last 64 generated tokens
    let start = recent.len().saturating_sub(64);
    for &tok in &recent[start..] {
        if let Some(v) = vals.get_mut(tok as usize) {
            if *v > 0.0 {
                *v /= repeat_penalty;
            } else {
                *v *= repeat_penalty;
            }
        }
    }

    let mut best_id = 0u32;
    let mut best_val = f32::NEG_INFINITY;
    for (i, &v) in vals.iter().enumerate() {
        if v.is_finite() && v > best_val {
            best_val = v;
            best_id = i as u32;
        }
    }
    Ok(best_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_local_llms_have_valid_https_urls_and_unique_ids() {
        let models = curated_local_llms();
        assert!(models.len() >= 3);
        let mut ids = std::collections::HashSet::new();
        for m in models {
            assert!(ids.insert(m.id.clone()));
            assert!(security::validate_hf_repo_id(&m.repo_id).is_ok());
            assert!(security::validate_hf_rel_path(&m.gguf_path).is_ok());
            assert!(security::validate_hf_repo_id(&m.tokenizer_repo_id).is_ok());
            assert!(security::validate_hf_rel_path(&m.tokenizer_path).is_ok());
        }
    }

    #[test]
    fn bpe_tokenizer_encodes_and_decodes_roundtrip_with_special_tokens() {
        let json = r#"{
            "model": {
                "type": "BPE",
                "vocab": {
                    "H": 1, "o": 2, "l": 3, "a": 4, "Ho": 5, "la": 6, "Hola": 7,
                    "Ġ": 8, "m": 9, "u": 10, "n": 11, "d": 12, "Ġm": 13, "un": 14, "do": 15, "Ġmundo": 16
                },
                "merges": [
                    "H o",
                    "l a",
                    "Ho la",
                    "Ġ m",
                    "u n",
                    "d o",
                    "Ġm un",
                    "Ġmun do"
                ]
            },
            "added_tokens": [
                { "id": 100, "content": "<|im_start|>", "special": true },
                { "id": 101, "content": "<|im_end|>", "special": true }
            ]
        }"#;
        let tok = BpeTokenizer::from_json_str(json).unwrap();
        let ids = tok.encode("<|im_start|>Hola mundo<|im_end|>");
        assert_eq!(ids.first(), Some(&100));
        assert_eq!(ids.last(), Some(&101));
        assert_eq!(tok.decode(&ids), "Hola mundo");
    }
}
