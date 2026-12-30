use crate::catalog::{
    CORE_MODELS, MODEL_PACKS, download_urls_for_file, find_pack_by_id, language_display_name,
};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreModelStatus {
    pub id: String,
    pub file: String,
    pub name: String,
    pub description: String,
    pub size_mb: f32,
    pub required: bool,
    pub installed: bool,
    pub disk_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageEntryDto {
    pub code: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPackStatus {
    pub id: String,
    pub file: String,
    pub name: String,
    pub size_mb: f32,
    pub popular: bool,
    pub langs: Vec<LanguageEntryDto>,
    pub installed: bool,
    pub disk_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalogOverview {
    pub core: Vec<CoreModelStatus>,
    pub packs: Vec<ModelPackStatus>,
    pub total_installed_bytes: u64,
    pub models_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgressEvent {
    pub id: String,
    pub file: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub stage: String, // "downloading" | "extracting" | "done" | "error"
    pub error: Option<String>,
}

pub fn list_catalog(models_dir: &Path) -> ModelCatalogOverview {
    let mut total_installed_bytes = 0u64;

    let core = CORE_MODELS
        .iter()
        .map(|spec| {
            let path = models_dir.join(spec.file);
            let disk_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let installed = disk_bytes > 0;
            total_installed_bytes += disk_bytes;
            CoreModelStatus {
                id: spec.id.to_string(),
                file: spec.file.to_string(),
                name: spec.name.to_string(),
                description: spec.description.to_string(),
                size_mb: spec.size_mb,
                required: spec.required,
                installed,
                disk_bytes,
            }
        })
        .collect();

    let packs = MODEL_PACKS
        .iter()
        .map(|spec| {
            let path = models_dir.join(spec.file);
            let disk_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let installed = disk_bytes > 0;
            total_installed_bytes += disk_bytes;
            ModelPackStatus {
                id: spec.id.to_string(),
                file: spec.file.to_string(),
                name: spec.name.to_string(),
                size_mb: spec.size_mb,
                popular: spec.popular,
                langs: spec
                    .langs
                    .iter()
                    .map(|&code| LanguageEntryDto {
                        code: code.to_string(),
                        label: language_display_name(code).to_string(),
                    })
                    .collect(),
                installed,
                disk_bytes,
            }
        })
        .collect();

    ModelCatalogOverview {
        core,
        packs,
        total_installed_bytes,
        models_dir: models_dir.display().to_string(),
    }
}

pub fn installed_packs(models_dir: &Path) -> Vec<&'static crate::catalog::ModelPackSpec> {
    MODEL_PACKS
        .iter()
        .filter(|spec| models_dir.join(spec.file).is_file())
        .collect()
}

pub fn resolve_model_file_for_id(id: &str) -> Result<String, String> {
    if let Some(core) = CORE_MODELS.iter().find(|c| c.id == id || c.file == id) {
        return Ok(core.file.to_string());
    }
    if let Some(pack) = find_pack_by_id(id) {
        return Ok(pack.file.to_string());
    }
    Err(format!("Modelo desconocido: {id}"))
}

pub async fn download_model(
    app: &AppHandle,
    models_dir: &Path,
    id: &str,
) -> Result<PathBuf, String> {
    let file = resolve_model_file_for_id(id)?;
    let target_path = models_dir.join(&file);
    if target_path.is_file() && fs::metadata(&target_path).map(|m| m.len()).unwrap_or(0) > 0 {
        emit_progress(app, id, &file, 1, Some(1), "done", None);
        return Ok(target_path);
    }

    fs::create_dir_all(models_dir).map_err(|e| format!("Cannot create models directory: {e}"))?;

    // If downloading a language pack, ensure required Silero VAD is present too
    if file.ends_with(".tzf") {
        let vad_path = models_dir.join("silero_vad.onnx");
        if !vad_path.is_file() {
            download_single_file(app, models_dir, "silero_vad", "silero_vad.onnx").await?;
        }
    }

    download_single_file(app, models_dir, id, &file).await
}

async fn download_single_file(
    app: &AppHandle,
    models_dir: &Path,
    id: &str,
    file: &str,
) -> Result<PathBuf, String> {
    use crate::security::{
        MAX_DECOMPRESSED_MODEL_BYTES, MAX_MODEL_DOWNLOAD_BYTES, safe_join_under,
        validate_model_url,
    };

    let target_path = safe_join_under(models_dir, file)?;
    let tmp_path = safe_join_under(models_dir, &format!("{file}.part"))?;

    let client = reqwest::Client::builder()
        .user_agent("TinyFlow/0.2 (TinyASR Desktop)")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let urls = download_urls_for_file(file);
    let mut last_err = String::from("No download URLs available");

    for url in urls {
        if let Err(e) = validate_model_url(&url) {
            last_err = e;
            continue;
        }
        emit_progress(app, id, file, 0, None, "downloading", None);
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let total = resp.content_length();
                if let Some(len) = total
                    && len > MAX_MODEL_DOWNLOAD_BYTES {
                        last_err = format!("Modelo excede límite seguro ({len} bytes)");
                        continue;
                    }
                let mut stream = resp.bytes_stream();
                let mut compressed =
                    Vec::with_capacity(total.unwrap_or(4 * 1024 * 1024).min(64 * 1024 * 1024) as usize);
                let mut downloaded = 0u64;
                let mut last_emit = 0u64;

                let mut stream_err = None;
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(bytes) => {
                            downloaded += bytes.len() as u64;
                            if downloaded > MAX_MODEL_DOWNLOAD_BYTES {
                                stream_err = Some("Descarga abortada: tamaño excede el límite seguro".to_string());
                                break;
                            }
                            compressed.extend_from_slice(&bytes);
                            if downloaded - last_emit >= 131_072 {
                                last_emit = downloaded;
                                emit_progress(app, id, file, downloaded, total, "downloading", None);
                            }
                        }
                        Err(e) => {
                            stream_err = Some(format!("Stream error from {url}: {e}"));
                            break;
                        }
                    }
                }

                if let Some(err) = stream_err {
                    last_err = err;
                    continue;
                }

                emit_progress(app, id, file, downloaded, total, "extracting", None);

                // Decompress gzip safely with bounded read to prevent gzip bombs
                let uncompressed = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
                    if compressed.len() >= 2 && compressed[0] == 0x1f && compressed[1] == 0x8b {
                        let decoder = GzDecoder::new(&compressed[..]);
                        let mut limited = decoder.take(MAX_DECOMPRESSED_MODEL_BYTES + 1);
                        let mut out = Vec::with_capacity(compressed.len().saturating_mul(2));
                        limited
                            .read_to_end(&mut out)
                            .map_err(|e| format!("Failed to gunzip model: {e}"))?;
                        if (out.len() as u64) > MAX_DECOMPRESSED_MODEL_BYTES {
                            return Err("Archivo comprimido excede el límite seguro tras descomprimir".to_string());
                        }
                        Ok(out)
                    } else {
                        Ok(compressed)
                    }
                })
                .await
                .map_err(|e| format!("Decompression task failed: {e}"))??;

                fs::write(&tmp_path, &uncompressed)
                    .map_err(|e| format!("Failed writing {}: {e}", tmp_path.display()))?;
                fs::rename(&tmp_path, &target_path)
                    .map_err(|e| format!("Failed finalizing {}: {e}", target_path.display()))?;

                let final_len = uncompressed.len() as u64;
                emit_progress(app, id, file, final_len, Some(final_len), "done", None);
                return Ok(target_path);
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                last_err = format!("Request failed for {url}: {e}");
            }
        }
    }

    emit_progress(app, id, file, 0, None, "error", Some(last_err.clone()));
    Err(last_err)
}

pub fn delete_model(models_dir: &Path, id: &str) -> Result<(), String> {
    let file = resolve_model_file_for_id(id)?;
    let path = crate::security::safe_join_under(models_dir, &file)?;
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|e| format!("No se pudo eliminar {}: {e}", path.display()))?;
    }
    Ok(())
}

fn emit_progress(
    app: &AppHandle,
    id: &str,
    file: &str,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    stage: &str,
    error: Option<String>,
) {
    let _ = app.emit(
        "model-download-progress",
        DownloadProgressEvent {
            id: id.to_string(),
            file: file.to_string(),
            downloaded_bytes,
            total_bytes,
            stage: stage.to_string(),
            error,
        },
    );
}
