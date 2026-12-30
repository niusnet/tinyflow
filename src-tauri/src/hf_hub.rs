use crate::model_manager::DownloadProgressEvent;
use crate::security;
use crate::storage::{AsrEngineKind, CustomHfModel, HfModelFileSpec};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const HF_API_BASE: &str = "https://huggingface.co/api/models";
const HF_RESOLVE_BASE: &str = "https://huggingface.co";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfModelStatus {
    pub model: CustomHfModel,
    pub installed: bool,
    pub size_on_disk_bytes: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfSearchHit {
    pub repo_id: String,
    pub author: String,
    pub downloads: u64,
    pub likes: u64,
    pub detected_engine: Option<AsrEngineKind>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfRepoInspection {
    pub repo_id: String,
    pub candidates: Vec<CustomHfModel>,
    pub note: Option<String>,
}

/// Curated 1-click multi-engine models hosted on Hugging Face (Whisper GGUF + Moonshine ONNX).
/// All execute in 100% pure Rust (Candle / tract-onnx) across Windows 11, Android ARM64, macOS & Linux.
pub fn curated_hf_models() -> Vec<CustomHfModel> {
    vec![
        // ── Whisper Quantized GGUF (Candle pure-Rust, 99 languages) ──
        CustomHfModel {
            id: "whisper-tiny-q4".to_string(),
            name: "Whisper Tiny (Q4_0 · 99 idiomas)".to_string(),
            description: "Ultraligero y muy rápido incluso en Android y laptops sin GPU. Ideal para dictado multilingüe.".to_string(),
            repo_id: "oxide-lab/whisper-tiny-GGUF".to_string(),
            engine: AsrEngineKind::Whisper,
            format: "gguf".to_string(),
            quantization: "Q4_0".to_string(),
            languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
            size_mb: 23.5,
            files: vec![
                HfModelFileSpec {
                    remote_path: "whisper-tiny-q4_0.gguf".to_string(),
                    remote_repo: None,
                    local_name: "model.gguf".to_string(),
                    size_bytes: 22_087_104,
                },
                HfModelFileSpec {
                    remote_path: "config-tiny.json".to_string(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: 1_983,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer-tiny.json".to_string(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_480_452,
                },
            ],
            custom: false,
        },
        CustomHfModel {
            id: "whisper-base-q4".to_string(),
            name: "Whisper Base (Q4_0 · 99 idiomas)".to_string(),
            description: "Gran equilibrio entre velocidad y precisión en español latino, inglés y mezcla de idiomas.".to_string(),
            repo_id: "oxide-lab/whisper-base-GGUF".to_string(),
            engine: AsrEngineKind::Whisper,
            format: "gguf".to_string(),
            quantization: "Q4_0".to_string(),
            languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
            size_mb: 42.7,
            files: vec![
                HfModelFileSpec {
                    remote_path: "whisper-base-q4_0.gguf".to_string(),
                    remote_repo: None,
                    local_name: "model.gguf".to_string(),
                    size_bytes: 42_225_024,
                },
                HfModelFileSpec {
                    remote_path: "config.json".to_string(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: 1_983,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer.json".to_string(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_480_466,
                },
            ],
            custom: false,
        },
        CustomHfModel {
            id: "whisper-small-q4".to_string(),
            name: "Whisper Small (Q4_0 · Alta precisión)".to_string(),
            description: "Excelente con ruido de fondo, acentos regionales y reuniones técnicas en español e inglés.".to_string(),
            repo_id: "oxide-lab/whisper-small-GGUF".to_string(),
            engine: AsrEngineKind::Whisper,
            format: "gguf".to_string(),
            quantization: "Q4_0".to_string(),
            languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
            size_mb: 135.0,
            files: vec![
                HfModelFileSpec {
                    remote_path: "whisper-small-q4_0.gguf".to_string(),
                    remote_repo: None,
                    local_name: "model.gguf".to_string(),
                    size_bytes: 138_891_040,
                },
                HfModelFileSpec {
                    remote_path: "config.json".to_string(),
                    remote_repo: Some("openai/whisper-small".to_string()),
                    local_name: "config.json".to_string(),
                    size_bytes: 1_967,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer.json".to_string(),
                    remote_repo: Some("openai/whisper-small".to_string()),
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_480_466,
                },
            ],
            custom: false,
        },
        CustomHfModel {
            id: "whisper-large-v3-turbo-q4".to_string(),
            name: "Whisper Large-v3-Turbo (Q4_0 · Estudio)".to_string(),
            description: "Máxima calidad multilingüe de OpenAI en 4-bit cuantizado. Recomendado para PC / Windows 11.".to_string(),
            repo_id: "oxide-lab/whisper-large-v3-turbo-GGUF".to_string(),
            engine: AsrEngineKind::Whisper,
            format: "gguf".to_string(),
            quantization: "Q4_0".to_string(),
            languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
            size_mb: 444.0,
            files: vec![
                HfModelFileSpec {
                    remote_path: "whisper-large-v3-turbo-q4_0.gguf".to_string(),
                    remote_repo: None,
                    local_name: "model.gguf".to_string(),
                    size_bytes: 462_920_256,
                },
                HfModelFileSpec {
                    remote_path: "config.json".to_string(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: 1_256,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer.json".to_string(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_710_337,
                },
            ],
            custom: false,
        },
        // ── Moonshine ONNX (tract-onnx pure-Rust, RoPE variable-length audio) ──
        CustomHfModel {
            id: "moonshine-tiny-en".to_string(),
            name: "Moonshine Tiny (ONNX · Inglés edge)".to_string(),
            description: "Arquitectura RoPE sin relleno de 30s: latencia mínima para frases cortas en inglés.".to_string(),
            repo_id: "onnx-community/moonshine-tiny-ONNX".to_string(),
            engine: AsrEngineKind::Moonshine,
            format: "onnx".to_string(),
            quantization: "FP32".to_string(),
            languages: vec!["en".to_string()],
            size_mb: 104.0,
            files: vec![
                HfModelFileSpec {
                    remote_path: "onnx/encoder_model.onnx".to_string(),
                    remote_repo: None,
                    local_name: "encoder_model.onnx".to_string(),
                    size_bytes: 30_882_331,
                },
                HfModelFileSpec {
                    remote_path: "onnx/decoder_model.onnx".to_string(),
                    remote_repo: None,
                    local_name: "decoder_model.onnx".to_string(),
                    size_bytes: 77_906_761,
                },
                HfModelFileSpec {
                    remote_path: "config.json".to_string(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: 1_200,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer.json".to_string(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_000_000,
                },
            ],
            custom: false,
        },
        CustomHfModel {
            id: "moonshine-base-en".to_string(),
            name: "Moonshine Base (ONNX · Inglés pro)".to_string(),
            description: "61M parámetros con RoPE para mayor precisión en inglés técnico y reuniones.".to_string(),
            repo_id: "onnx-community/moonshine-base-ONNX".to_string(),
            engine: AsrEngineKind::Moonshine,
            format: "onnx".to_string(),
            quantization: "FP32".to_string(),
            languages: vec!["en".to_string()],
            size_mb: 235.0,
            files: vec![
                HfModelFileSpec {
                    remote_path: "onnx/encoder_model.onnx".to_string(),
                    remote_repo: None,
                    local_name: "encoder_model.onnx".to_string(),
                    size_bytes: 80_818_781,
                },
                HfModelFileSpec {
                    remote_path: "onnx/decoder_model.onnx".to_string(),
                    remote_repo: None,
                    local_name: "decoder_model.onnx".to_string(),
                    size_bytes: 165_786_949,
                },
                HfModelFileSpec {
                    remote_path: "config.json".to_string(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: 1_200,
                },
                HfModelFileSpec {
                    remote_path: "tokenizer.json".to_string(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: 2_000_000,
                },
            ],
            custom: false,
        },
        CustomHfModel {
            id: "moonshine-tiny-fr".to_string(),
            name: "Moonshine Tiny FR (ONNX · Francés)".to_string(),
            description: "Modelo ligero Moonshine especializado en francés en formato ONNX.".to_string(),
            repo_id: "onnx-community/moonshine-tiny-fr-ONNX".to_string(),
            engine: AsrEngineKind::Moonshine,
            format: "onnx".to_string(),
            quantization: "FP32".to_string(),
            languages: vec!["fr".to_string()],
            size_mb: 104.0,
            files: moonshine_default_files(),
            custom: false,
        },
        CustomHfModel {
            id: "moonshine-tiny-ja".to_string(),
            name: "Moonshine Tiny JA (ONNX · Japonés)".to_string(),
            description: "Modelo ligero Moonshine especializado en japonés en formato ONNX.".to_string(),
            repo_id: "onnx-community/moonshine-tiny-ja-ONNX".to_string(),
            engine: AsrEngineKind::Moonshine,
            format: "onnx".to_string(),
            quantization: "FP32".to_string(),
            languages: vec!["ja".to_string()],
            size_mb: 104.0,
            files: moonshine_default_files(),
            custom: false,
        },
    ]
}

fn moonshine_default_files() -> Vec<HfModelFileSpec> {
    vec![
        HfModelFileSpec {
            remote_path: "onnx/encoder_model.onnx".to_string(),
            remote_repo: None,
            local_name: "encoder_model.onnx".to_string(),
            size_bytes: 31_000_000,
        },
        HfModelFileSpec {
            remote_path: "onnx/decoder_model.onnx".to_string(),
            remote_repo: None,
            local_name: "decoder_model.onnx".to_string(),
            size_bytes: 78_000_000,
        },
        HfModelFileSpec {
            remote_path: "config.json".to_string(),
            remote_repo: None,
            local_name: "config.json".to_string(),
            size_bytes: 1_200,
        },
        HfModelFileSpec {
            remote_path: "tokenizer.json".to_string(),
            remote_repo: None,
            local_name: "tokenizer.json".to_string(),
            size_bytes: 2_000_000,
        },
    ]
}

pub fn all_hf_models(custom_models: &[CustomHfModel]) -> Vec<CustomHfModel> {
    let mut all = curated_hf_models();
    for c in custom_models {
        if !all.iter().any(|m| m.id == c.id) {
            all.push(c.clone());
        }
    }
    all
}

pub fn find_hf_model(id: &str, custom_models: &[CustomHfModel]) -> Option<CustomHfModel> {
    all_hf_models(custom_models).into_iter().find(|m| m.id == id)
}

/// Directory on disk where an HF model's files are stored.
/// TinyASR `.tzf` models imported from HF live directly under `models_dir` so TinyASR runtime discovers them.
pub fn model_dir_for(models_dir: &Path, model: &CustomHfModel) -> Result<PathBuf, String> {
    if model.engine == AsrEngineKind::TinyAsr {
        Ok(models_dir.to_path_buf())
    } else {
        let safe_id = security::sanitize_filename(&model.id, "hf_model");
        security::safe_join_under(&models_dir.join("hf"), &safe_id)
    }
}

pub fn hf_model_disk_status(models_dir: &Path, model: &CustomHfModel) -> (bool, u64) {
    let Ok(dir) = model_dir_for(models_dir, model) else {
        return (false, 0);
    };
    if model.files.is_empty() {
        return (false, 0);
    }
    let mut total_bytes = 0u64;
    for f in &model.files {
        let Ok(path) = security::safe_join_under(&dir, &f.local_name) else {
            return (false, 0);
        };
        match fs::metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => total_bytes += meta.len(),
            _ => return (false, 0),
        }
    }
    (true, total_bytes)
}

pub fn list_hf_model_statuses(
    models_dir: &Path,
    custom_models: &[CustomHfModel],
    active_engine: AsrEngineKind,
    active_model_id: Option<&str>,
) -> Vec<HfModelStatus> {
    all_hf_models(custom_models)
        .into_iter()
        .map(|model| {
            let (installed, size_on_disk_bytes) = hf_model_disk_status(models_dir, &model);
            let active = active_engine == model.engine
                && active_model_id.is_some_and(|aid| aid == model.id);
            HfModelStatus {
                model,
                installed,
                size_on_disk_bytes,
                active,
            }
        })
        .collect()
}

pub fn delete_hf_model_files(models_dir: &Path, model: &CustomHfModel) -> Result<(), String> {
    let dir = model_dir_for(models_dir, model)?;
    if model.engine == AsrEngineKind::TinyAsr {
        for f in &model.files {
            let p = security::safe_join_under(&dir, &f.local_name)?;
            if p.exists() {
                fs::remove_file(&p).map_err(|e| format!("Error eliminando {}: {e}", f.local_name))?;
            }
        }
    } else if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Error eliminando carpeta del modelo: {e}"))?;
    }
    Ok(())
}

// ─────────────────────── Live Hugging Face Hub Search & Repo Inspector ───────────────────────

#[derive(Deserialize)]
struct HfApiModelItem {
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct HfTreeEntry {
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(rename = "type", default)]
    entry_type: String,
}

fn infer_engine_from_meta(repo_id: &str, tags: &[String]) -> Option<AsrEngineKind> {
    let low = repo_id.to_lowercase();
    if low.contains("tinyasr") {
        return Some(AsrEngineKind::TinyAsr);
    }
    if low.contains("moonshine") || tags.iter().any(|t| t.eq_ignore_ascii_case("moonshine")) {
        return Some(AsrEngineKind::Moonshine);
    }
    if low.contains("whisper") || tags.iter().any(|t| t.eq_ignore_ascii_case("whisper")) {
        return Some(AsrEngineKind::Whisper);
    }
    None
}

pub async fn search_huggingface_models(
    query: &str,
    engine_filter: Option<AsrEngineKind>,
) -> Result<Vec<HfSearchHit>, String> {
    let q = query.trim();
    let effective_query = if q.is_empty() {
        match engine_filter {
            Some(AsrEngineKind::Whisper) => "whisper gguf".to_string(),
            Some(AsrEngineKind::Moonshine) => "moonshine onnx".to_string(),
            Some(AsrEngineKind::TinyAsr) => "tinyasr".to_string(),
            None => "whisper".to_string(),
        }
    } else {
        q.to_string()
    };

    let client = reqwest::Client::builder()
        .user_agent("TinyFlow/0.3 (multi-engine ASR)")
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(HF_API_BASE)
        .query(&[
            ("pipeline_tag", "automatic-speech-recognition"),
            ("search", effective_query.as_str()),
            ("sort", "downloads"),
            ("direction", "-1"),
            ("limit", "20"),
        ])
        .send()
        .await
        .map_err(|e| format!("Error buscando en Hugging Face: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Hugging Face API HTTP {}", resp.status()));
    }

    let items: Vec<HfApiModelItem> = resp
        .json()
        .await
        .map_err(|e| format!("Respuesta inválida de Hugging Face: {e}"))?;

    let mut hits: Vec<HfSearchHit> = items
        .into_iter()
        .map(|it| {
            let detected = infer_engine_from_meta(&it.id, &it.tags);
            let author = it.id.split('/').next().unwrap_or("").to_string();
            let short_tags = it.tags.into_iter().take(6).collect();
            HfSearchHit {
                repo_id: it.id,
                author,
                downloads: it.downloads,
                likes: it.likes,
                detected_engine: detected,
                tags: short_tags,
            }
        })
        .collect();

    if let Some(filter) = engine_filter {
        hits.retain(|h| h.detected_engine == Some(filter));
    }

    Ok(hits)
}

/// Inspects any Hugging Face repository (`owner/repo` or full URL) and discovers compatible
/// Whisper (GGUF / Safetensors), Moonshine (ONNX), or TinyASR (`.tzf`) downloadable variants.
pub async fn inspect_huggingface_repo(repo_input: &str) -> Result<HfRepoInspection, String> {
    let repo_id = security::validate_hf_repo_id(repo_input)?;

    let client = reqwest::Client::builder()
        .user_agent("TinyFlow/0.3 (multi-engine ASR)")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let root_url = format!("{HF_API_BASE}/{repo_id}/tree/main");
    let resp = client
        .get(&root_url)
        .send()
        .await
        .map_err(|e| format!("No se pudo consultar el repositorio {repo_id}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Repositorio '{repo_id}' no encontrado o privado (HTTP {}).",
            resp.status()
        ));
    }
    let mut entries: Vec<HfTreeEntry> = resp
        .json()
        .await
        .map_err(|e| format!("Error leyendo árbol de Hugging Face: {e}"))?;

    // Check `onnx/` or `models/` subfolder if present
    for sub in ["onnx", "models"] {
        if entries
            .iter()
            .any(|e| e.entry_type == "directory" && e.path == sub)
        {
            let sub_url = format!("{HF_API_BASE}/{repo_id}/tree/main/{sub}");
            if let Ok(r) = client.get(&sub_url).send().await
                && r.status().is_success()
                && let Ok(mut sub_entries) = r.json::<Vec<HfTreeEntry>>().await
            {
                entries.append(&mut sub_entries);
            }
        }
    }

    let candidates = build_candidates_from_tree(&repo_id, &entries);
    let note = if candidates.is_empty() {
        Some(
            "No se detectaron archivos compatibles (.gguf de Candle, model.safetensors de Whisper, encoder/decoder .onnx de Moonshine o .tzf de TinyASR)."
                .to_string(),
        )
    } else {
        None
    };

    Ok(HfRepoInspection {
        repo_id,
        candidates,
        note,
    })
}

fn build_candidates_from_tree(repo_id: &str, entries: &[HfTreeEntry]) -> Vec<CustomHfModel> {
    let mut out = Vec::new();
    let repo_low = repo_id.to_lowercase();
    let slug = security::sanitize_filename(&repo_id.replace('/', "_"), "hf_repo");

    let config_entry = entries
        .iter()
        .find(|e| e.path == "config.json" || (e.path.starts_with("config-") && e.path.ends_with(".json")));
    let tokenizer_entry = entries
        .iter()
        .find(|e| e.path == "tokenizer.json" || (e.path.starts_with("tokenizer-") && e.path.ends_with(".json")));

    // 1. TinyASR `.tzf` / `.tzf.gz` files
    for e in entries {
        if e.path.ends_with(".tzf") || e.path.ends_with(".tzf.gz") {
            let file_only = e.path.rsplit('/').next().unwrap_or(&e.path);
            let local_name = file_only.strip_suffix(".gz").unwrap_or(file_only).to_string();
            let id = format!("hf_tzf_{}", security::sanitize_filename(&local_name, "pack"));
            out.push(CustomHfModel {
                id,
                name: format!("TinyASR · {local_name}"),
                description: format!("Pack TinyASR importado de {repo_id}"),
                repo_id: repo_id.to_string(),
                engine: AsrEngineKind::TinyAsr,
                format: "tzf".to_string(),
                quantization: "INT4".to_string(),
                languages: vec!["multi".to_string()],
                size_mb: ((e.size as f64) / (1024.0 * 1024.0)) as f32,
                files: vec![HfModelFileSpec {
                    remote_path: e.path.clone(),
                    remote_repo: None,
                    local_name,
                    size_bytes: e.size,
                }],
                custom: true,
            });
        }
    }

    // 2. Moonshine ONNX (`encoder_model.onnx` + `decoder_model.onnx`)
    if repo_low.contains("moonshine") {
        let enc = entries
            .iter()
            .find(|e| e.path.ends_with("encoder_model.onnx"));
        let dec = entries
            .iter()
            .find(|e| e.path.ends_with("decoder_model.onnx"));
        if let (Some(enc), Some(dec)) = (enc, dec) {
            let mut files = vec![
                HfModelFileSpec {
                    remote_path: enc.path.clone(),
                    remote_repo: None,
                    local_name: "encoder_model.onnx".to_string(),
                    size_bytes: enc.size,
                },
                HfModelFileSpec {
                    remote_path: dec.path.clone(),
                    remote_repo: None,
                    local_name: "decoder_model.onnx".to_string(),
                    size_bytes: dec.size,
                },
            ];
            let mut total = enc.size + dec.size;
            if let Some(cfg) = config_entry {
                total += cfg.size;
                files.push(HfModelFileSpec {
                    remote_path: cfg.path.clone(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: cfg.size,
                });
            }
            if let Some(tok) = tokenizer_entry {
                total += tok.size;
                files.push(HfModelFileSpec {
                    remote_path: tok.path.clone(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: tok.size,
                });
            }
            out.push(CustomHfModel {
                id: format!("hf_moonshine_{slug}"),
                name: format!("Moonshine · {}", repo_id.split('/').nth(1).unwrap_or(repo_id)),
                description: format!("Modelo Moonshine ONNX importado de {repo_id}"),
                repo_id: repo_id.to_string(),
                engine: AsrEngineKind::Moonshine,
                format: "onnx".to_string(),
                quantization: "FP32".to_string(),
                languages: vec!["en".to_string()],
                size_mb: ((total as f64) / (1024.0 * 1024.0)) as f32,
                files,
                custom: true,
            });
        }
    }

    // 3. Whisper Candle GGUF files (root-level `.gguf` files)
    if repo_low.contains("whisper") {
        let fallback_whisper_repo = infer_openai_whisper_companion(repo_id);

        for e in entries {
            if e.path.ends_with(".gguf") && !e.path.starts_with("whisper.cpp/") {
                let quant = infer_quant_label(&e.path);
                let mut files = vec![HfModelFileSpec {
                    remote_path: e.path.clone(),
                    remote_repo: None,
                    local_name: "model.gguf".to_string(),
                    size_bytes: e.size,
                }];
                let mut total = e.size;
                if let Some(cfg) = config_entry {
                    total += cfg.size;
                    files.push(HfModelFileSpec {
                        remote_path: cfg.path.clone(),
                        remote_repo: None,
                        local_name: "config.json".to_string(),
                        size_bytes: cfg.size,
                    });
                } else {
                    files.push(HfModelFileSpec {
                        remote_path: "config.json".to_string(),
                        remote_repo: Some(fallback_whisper_repo.to_string()),
                        local_name: "config.json".to_string(),
                        size_bytes: 2_000,
                    });
                }
                if let Some(tok) = tokenizer_entry {
                    total += tok.size;
                    files.push(HfModelFileSpec {
                        remote_path: tok.path.clone(),
                        remote_repo: None,
                        local_name: "tokenizer.json".to_string(),
                        size_bytes: tok.size,
                    });
                } else {
                    files.push(HfModelFileSpec {
                        remote_path: "tokenizer.json".to_string(),
                        remote_repo: Some(fallback_whisper_repo.to_string()),
                        local_name: "tokenizer.json".to_string(),
                        size_bytes: 2_500_000,
                    });
                }
                let fname_slug = security::sanitize_filename(&e.path, "gguf");
                out.push(CustomHfModel {
                    id: format!("hf_whisper_{fname_slug}"),
                    name: format!(
                        "{} ({quant})",
                        repo_id.split('/').nth(1).unwrap_or(repo_id)
                    ),
                    description: format!("Whisper GGUF ({}) desde {repo_id}", e.path),
                    repo_id: repo_id.to_string(),
                    engine: AsrEngineKind::Whisper,
                    format: "gguf".to_string(),
                    quantization: quant,
                    languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
                    size_mb: ((total as f64) / (1024.0 * 1024.0)) as f32,
                    files,
                    custom: true,
                });
            }
        }

        // 4. Standard Whisper Safetensors (`model.safetensors` + `config.json` + `tokenizer.json`)
        if let Some(st) = entries.iter().find(|e| e.path == "model.safetensors")
            && st.size <= security::MAX_MODEL_DOWNLOAD_BYTES
        {
            let mut files = vec![HfModelFileSpec {
                remote_path: st.path.clone(),
                remote_repo: None,
                local_name: "model.safetensors".to_string(),
                size_bytes: st.size,
            }];
            let mut total = st.size;
            if let Some(cfg) = config_entry {
                total += cfg.size;
                files.push(HfModelFileSpec {
                    remote_path: cfg.path.clone(),
                    remote_repo: None,
                    local_name: "config.json".to_string(),
                    size_bytes: cfg.size,
                });
            }
            if let Some(tok) = tokenizer_entry {
                total += tok.size;
                files.push(HfModelFileSpec {
                    remote_path: tok.path.clone(),
                    remote_repo: None,
                    local_name: "tokenizer.json".to_string(),
                    size_bytes: tok.size,
                });
            }
            if files.len() == 3 {
                out.push(CustomHfModel {
                    id: format!("hf_whisper_st_{slug}"),
                    name: format!(
                        "{} (Safetensors)",
                        repo_id.split('/').nth(1).unwrap_or(repo_id)
                    ),
                    description: format!("Modelo Whisper Safetensors desde {repo_id}"),
                    repo_id: repo_id.to_string(),
                    engine: AsrEngineKind::Whisper,
                    format: "safetensors".to_string(),
                    quantization: "FP16/FP32".to_string(),
                    languages: vec!["multi".to_string(), "es".to_string(), "en".to_string()],
                    size_mb: ((total as f64) / (1024.0 * 1024.0)) as f32,
                    files,
                    custom: true,
                });
            }
        }
    }

    out
}

fn infer_openai_whisper_companion(repo_id: &str) -> &'static str {
    let low = repo_id.to_lowercase();
    if low.contains("large-v3-turbo") || low.contains("turbo") {
        "openai/whisper-large-v3-turbo"
    } else if low.contains("large-v3") {
        "openai/whisper-large-v3"
    } else if low.contains("medium") {
        "openai/whisper-medium"
    } else if low.contains("small") {
        "openai/whisper-small"
    } else if low.contains("base") {
        "openai/whisper-base"
    } else {
        "openai/whisper-tiny"
    }
}

fn infer_quant_label(path: &str) -> String {
    let low = path.to_lowercase();
    for tag in ["q4_0", "q4_1", "q4_k", "q4k", "q5_0", "q5_1", "q5_k", "q6_k", "q8_0", "q80"] {
        if low.contains(tag) {
            return tag.to_uppercase();
        }
    }
    "GGUF".to_string()
}

// ─────────────────────── Multi-File Secure Atomic Downloader ───────────────────────

pub async fn download_hf_model<F>(
    models_dir: &Path,
    model: &CustomHfModel,
    on_progress: F,
) -> Result<(), String>
where
    F: Fn(DownloadProgressEvent) + Send + Sync,
{
    let target_dir = model_dir_for(models_dir, model)?;
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("No se pudo crear carpeta del modelo: {e}"))?;

    let client = reqwest::Client::builder()
        .user_agent("TinyFlow/0.3 (multi-engine ASR)")
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let expected_total: u64 = model.files.iter().map(|f| f.size_bytes).sum();
    let mut cumulative_done = 0u64;

    on_progress(DownloadProgressEvent {
        id: model.id.clone(),
        file: model.name.clone(),
        downloaded_bytes: 0,
        total_bytes: if expected_total > 0 { Some(expected_total) } else { None },
        stage: "downloading".to_string(),
        error: None,
    });

    for file_spec in &model.files {
        let repo = file_spec.remote_repo.as_deref().unwrap_or(&model.repo_id);
        let safe_repo = security::validate_hf_repo_id(repo)?;
        let safe_rel = security::validate_hf_rel_path(&file_spec.remote_path)?;
        let url = format!("{HF_RESOLVE_BASE}/{safe_repo}/resolve/main/{safe_rel}");
        security::validate_model_url(&url)?;

        let final_path = security::safe_join_under(&target_dir, &file_spec.local_name)?;
        let is_gz = safe_rel.ends_with(".gz") && !file_spec.local_name.ends_with(".gz");
        let part_path = target_dir.join(format!("{}.part", file_spec.local_name));

        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Error descargando {}: {e}", file_spec.remote_path))?;

        if !resp.status().is_success() {
            return Err(format!(
                "Error HTTP {} al descargar {safe_repo}/{safe_rel}",
                resp.status()
            ));
        }

        let file_total = resp.content_length().unwrap_or(file_spec.size_bytes);
        if file_total > security::MAX_MODEL_DOWNLOAD_BYTES {
            return Err(format!(
                "El archivo {} supera el límite seguro de {} MB.",
                file_spec.local_name,
                security::MAX_MODEL_DOWNLOAD_BYTES / (1024 * 1024)
            ));
        }

        let mut out_file =
            File::create(&part_path).map_err(|e| format!("Error creando temporal: {e}"))?;
        let mut stream = resp.bytes_stream();
        let mut file_downloaded = 0u64;
        let mut last_emit = Instant::now();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("Error de red: {e}"))?;
            file_downloaded += bytes.len() as u64;
            if file_downloaded > security::MAX_MODEL_DOWNLOAD_BYTES {
                let _ = fs::remove_file(&part_path);
                return Err("Descarga abortada: excede el tamaño máximo permitido.".to_string());
            }
            out_file
                .write_all(&bytes)
                .map_err(|e| format!("Error escribiendo archivo: {e}"))?;

            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let current_total = expected_total.max(cumulative_done + file_total);
                let current_done = cumulative_done + file_downloaded;
                on_progress(DownloadProgressEvent {
                    id: model.id.clone(),
                    file: file_spec.local_name.clone(),
                    downloaded_bytes: current_done,
                    total_bytes: if current_total > 0 { Some(current_total) } else { None },
                    stage: "downloading".to_string(),
                    error: None,
                });
            }
        }
        out_file.flush().map_err(|e| format!("Error flush: {e}"))?;
        drop(out_file);

        if is_gz {
            let gz_file = File::open(&part_path).map_err(|e| format!("Error abriendo .gz: {e}"))?;
            let mut decoder = GzDecoder::new(gz_file).take(security::MAX_DECOMPRESSED_MODEL_BYTES + 1);
            let tmp_plain = target_dir.join(format!("{}.plain", file_spec.local_name));
            let mut plain_out = File::create(&tmp_plain)
                .map_err(|e| format!("Error creando descomprimido: {e}"))?;
            let copied = std::io::copy(&mut decoder, &mut plain_out)
                .map_err(|e| format!("Error descomprimiendo: {e}"))?;
            let _ = fs::remove_file(&part_path);
            if copied > security::MAX_DECOMPRESSED_MODEL_BYTES {
                let _ = fs::remove_file(&tmp_plain);
                return Err("Archivo descomprimido excede el límite seguro.".to_string());
            }
            fs::rename(&tmp_plain, &final_path)
                .map_err(|e| format!("Error guardando {}: {e}", file_spec.local_name))?;
        } else {
            fs::rename(&part_path, &final_path)
                .map_err(|e| format!("Error guardando {}: {e}", file_spec.local_name))?;
        }

        cumulative_done += file_downloaded.max(file_spec.size_bytes);
    }

    on_progress(DownloadProgressEvent {
        id: model.id.clone(),
        file: model.name.clone(),
        downloaded_bytes: cumulative_done,
        total_bytes: Some(cumulative_done),
        stage: "done".to_string(),
        error: None,
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_models_have_unique_ids_and_valid_hf_urls() {
        let models = curated_hf_models();
        let mut ids = std::collections::HashSet::new();
        assert!(models.iter().any(|m| m.engine == AsrEngineKind::Whisper));
        assert!(models.iter().any(|m| m.engine == AsrEngineKind::Moonshine));

        for m in models {
            assert!(ids.insert(m.id.clone()), "Duplicate model id: {}", m.id);
            assert!(security::validate_hf_repo_id(&m.repo_id).is_ok());
            assert!(!m.files.is_empty());
            for f in &m.files {
                let repo = f.remote_repo.as_deref().unwrap_or(&m.repo_id);
                assert!(security::validate_hf_repo_id(repo).is_ok());
                assert!(security::validate_hf_rel_path(&f.remote_path).is_ok());
                let url = format!("{HF_RESOLVE_BASE}/{repo}/resolve/main/{}", f.remote_path);
                assert!(security::validate_model_url(&url).is_ok());
            }
        }
    }

    #[test]
    fn tree_inspector_discovers_whisper_gguf_safetensors_moonshine_and_tinyasr() {
        let whisper_entries = vec![
            HfTreeEntry { path: "whisper-tiny-q4_0.gguf".into(), size: 22_000_000, entry_type: "file".into() },
            HfTreeEntry { path: "whisper.cpp/whisper-tiny-q4_0.gguf".into(), size: 22_000_000, entry_type: "file".into() },
            HfTreeEntry { path: "config.json".into(), size: 1983, entry_type: "file".into() },
            HfTreeEntry { path: "tokenizer.json".into(), size: 2_400_000, entry_type: "file".into() },
        ];
        let w_cands = build_candidates_from_tree("oxide-lab/whisper-tiny-GGUF", &whisper_entries);
        assert_eq!(w_cands.len(), 1);
        assert_eq!(w_cands[0].engine, AsrEngineKind::Whisper);
        assert_eq!(w_cands[0].quantization, "Q4_0");

        let moonshine_entries = vec![
            HfTreeEntry { path: "onnx/encoder_model.onnx".into(), size: 30_000_000, entry_type: "file".into() },
            HfTreeEntry { path: "onnx/decoder_model.onnx".into(), size: 77_000_000, entry_type: "file".into() },
            HfTreeEntry { path: "config.json".into(), size: 1200, entry_type: "file".into() },
            HfTreeEntry { path: "tokenizer.json".into(), size: 2_000_000, entry_type: "file".into() },
        ];
        let m_cands = build_candidates_from_tree("onnx-community/moonshine-tiny-ONNX", &moonshine_entries);
        assert_eq!(m_cands.len(), 1);
        assert_eq!(m_cands[0].engine, AsrEngineKind::Moonshine);
        assert_eq!(m_cands[0].files.len(), 4);

        let tzf_entries = vec![
            HfTreeEntry { path: "models/en-es-it-pt.tzf.gz".into(), size: 32_000_000, entry_type: "file".into() },
        ];
        let t_cands = build_candidates_from_tree("TelegramMessenger/TinyASR", &tzf_entries);
        assert_eq!(t_cands.len(), 1);
        assert_eq!(t_cands[0].engine, AsrEngineKind::TinyAsr);
        assert_eq!(t_cands[0].files[0].local_name, "en-es-it-pt.tzf");
    }
}
