use crate::local_llm;
use crate::security;
use crate::sessions::format_timestamp_hms;
use crate::storage::{LlmProvider, SessionAnalysis, SessionRecord, Settings};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTemplateSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub user_instruction: String,
}

pub fn list_ai_templates() -> Vec<AiTemplateSpec> {
    vec![
        AiTemplateSpec {
            id: "executive_minutes".to_string(),
            name: "Minuta ejecutiva".to_string(),
            description: "Resumen claro, temas tratados, decisiones y aportes por hablante.".to_string(),
            system_prompt: "Eres un asistente ejecutivo experto en redactar minutas precisas en el mismo idioma de la transcripción. Usa Markdown limpio, sé fiel a lo dicho y no inventes datos.".to_string(),
            user_instruction: "Genera una minuta ejecutiva estructurada con:\n1. **Resumen general** (3–4 líneas)\n2. **Temas clave tratados** (viñetas)\n3. **Decisiones y acuerdos**\n4. **Aportes principales por hablante**".to_string(),
        },
        AiTemplateSpec {
            id: "action_items".to_string(),
            name: "Tareas y acuerdos".to_string(),
            description: "Lista de pendientes con responsable y plazo detectados en la conversación.".to_string(),
            system_prompt: "Eres un gestor de proyectos experto en extraer compromisos concretos y accionables de transcripciones con múltiples hablantes. Responde en el idioma original en Markdown.".to_string(),
            user_instruction: "Extrae todas las tareas, compromisos y próximos pasos usando el formato checklist:\n- [ ] **Responsable**: descripción clara de la tarea (plazo o contexto si se mencionó)\n\nAl final añade una breve sección de **Bloqueos o dudas pendientes** si existen.".to_string(),
        },
        AiTemplateSpec {
            id: "key_bullets".to_string(),
            name: "Puntos clave (compartir)".to_string(),
            description: "Resumen compacto de 5–8 viñetas listo para WhatsApp, Slack o correo.".to_string(),
            system_prompt: "Eres un comunicador sintético y directo. Responde en el idioma de la transcripción con máxima claridad y sin relleno.".to_string(),
            user_instruction: "Resume esta transcripción en **5 a 8 puntos clave** cortos y directos listos para compartir por chat o correo electrónico.".to_string(),
        },
        AiTemplateSpec {
            id: "clean_article".to_string(),
            name: "Redacción limpia".to_string(),
            description: "Transforma el audio hablado en texto redactado fluido y profesional.".to_string(),
            system_prompt: "Eres un editor profesional. Reescribe el contenido hablado en prosa clara, bien puntuada y estructurada en párrafos sin cambiar las ideas originales.".to_string(),
            user_instruction: "Convierte esta transcripción en un texto limpio, fluido y listo para publicar o enviar por correo, eliminando repeticiones y muletillas pero conservando toda la información relevante.".to_string(),
        },
        AiTemplateSpec {
            id: "study_notes".to_string(),
            name: "Notas de estudio".to_string(),
            description: "Conceptos clave, explicaciones, citas relevantes y preguntas de repaso.".to_string(),
            system_prompt: "Eres un tutor académico experto en estructurar clases, charlas y entrevistas en apuntes claros en Markdown.".to_string(),
            user_instruction: "Organiza esta transcripción en notas de estudio con:\n- **Conceptos y definiciones clave**\n- **Ideas principales desarrolladas**\n- **Citas o datos importantes**\n- **Preguntas abiertas / puntos a repasar**".to_string(),
        },
        AiTemplateSpec {
            id: "custom".to_string(),
            name: "Pregunta libre / Prompt".to_string(),
            description: "Haz cualquier pregunta o da una instrucción personalizada sobre la transcripción.".to_string(),
            system_prompt: "Eres un asistente preciso que analiza transcripciones de audio y reuniones. Responde únicamente basándote en el contenido de la transcripción y en el idioma del usuario.".to_string(),
            user_instruction: "Responde la siguiente instrucción o pregunta basándote en la transcripción:".to_string(),
        },
    ]
}

pub fn find_template(template_id: &str) -> AiTemplateSpec {
    list_ai_templates()
        .into_iter()
        .find(|t| t.id == template_id)
        .unwrap_or_else(|| list_ai_templates().remove(0))
}

/// Formats a session's speaker-attributed segments as compact plain text for LLM context.
pub fn format_transcript_for_ai(session: &SessionRecord) -> String {
    let mut out = String::new();
    for seg in &session.segments {
        out.push_str(&format!(
            "[{}] {}: {}\n",
            format_timestamp_hms(seg.start_sec),
            seg.speaker_name,
            seg.text
        ));
    }
    out.trim().to_string()
}

/// Builds a copy-ready prompt wrapping the transcript (for "Copiar con prompt listo" -> Gemini/ChatGPT/Claude).
pub fn build_ready_prompt(
    session: &SessionRecord,
    template_id: &str,
    custom_prompt: Option<&str>,
) -> String {
    let tpl = find_template(template_id);
    let instruction = custom_prompt
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tpl.user_instruction);

    let speakers_str = session
        .speakers
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let transcript = format_transcript_for_ai(session);
    format!(
        "{instruction}\n\n---\nTítulo: {}\nIdioma: {}\nHablantes: {}\n\nTranscripción:\n{}\n---",
        session.title,
        session.language.to_uppercase(),
        if speakers_str.is_empty() {
            "N/A"
        } else {
            &speakers_str
        },
        transcript
    )
}

/// Splits long transcripts cleanly along line boundaries for map-reduce summarization.
pub fn split_transcript_chunks(transcript: &str, max_chars: usize) -> Vec<String> {
    if transcript.len() <= max_chars || max_chars == 0 {
        return vec![transcript.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    for line in transcript.lines() {
        if !current.is_empty() && current.len() + line.len() + 1 > max_chars {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Processes a `SessionRecord` transcript with the selected AI backend:
/// - `EmbeddedLocal` (100% offline pure-Rust Candle GGUF)
/// - `Ollama` (local Ollama / LM Studio server)
/// - `OpenAiCompatible` (OpenAI, Gemini OpenAI-compat, Groq, DeepSeek, OpenRouter)
pub async fn process_session_with_ai(
    models_dir: &Path,
    session: &SessionRecord,
    settings: &Settings,
    template_id: &str,
    custom_prompt: Option<String>,
    provider_override: Option<LlmProvider>,
) -> Result<SessionAnalysis, String> {
    let transcript = format_transcript_for_ai(session);
    if transcript.is_empty() {
        return Err("Esta sesión no contiene texto transcrito para procesar.".to_string());
    }

    let provider = provider_override.unwrap_or(settings.llm.provider);
    if provider == LlmProvider::None {
        return Err(
            "Activa un motor de IA primero: descarga un LLM Local (GGUF) en Modelos o configura Ollama / API en Limpieza."
                .to_string(),
        );
    }

    let tpl = find_template(template_id);
    let effective_instruction = custom_prompt
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| tpl.user_instruction.clone());

    let max_chunk_chars = match provider {
        LlmProvider::EmbeddedLocal => 3_600,
        LlmProvider::Ollama | LlmProvider::OpenAiCompatible => 12_000,
        LlmProvider::None => 3_600,
    };

    let chunks = split_transcript_chunks(&transcript, max_chunk_chars);
    let (output_markdown, provider_label, model_name) = if chunks.len() == 1 {
        let user_msg = format!(
            "{effective_instruction}\n\nSesión: {}\nTranscripción:\n{}",
            session.title, chunks[0]
        );
        run_llm_completion(models_dir, settings, provider, &tpl.system_prompt, &user_msg).await?
    } else {
        // Map-Reduce for long multi-hour recordings
        let mut partial_notes = Vec::with_capacity(chunks.len());
        let mut last_provider = String::new();
        let mut last_model = String::new();
        for (idx, chunk) in chunks.iter().enumerate() {
            let map_prompt = format!(
                "Parte {} de {} de la sesión '{}'. Extrae fielmente los hechos, decisiones, tareas y quién dijo qué en este bloque:\n\n{}",
                idx + 1,
                chunks.len(),
                session.title,
                chunk
            );
            let (part_out, pl, mn) =
                run_llm_completion(models_dir, settings, provider, &tpl.system_prompt, &map_prompt)
                    .await?;
            partial_notes.push(format!("### Bloque {}\n{}", idx + 1, part_out));
            last_provider = pl;
            last_model = mn;
        }
        let reduce_prompt = format!(
            "{effective_instruction}\n\nCombina sin repetir los siguientes extractos cronológicos de la sesión '{}':\n\n{}",
            session.title,
            partial_notes.join("\n\n")
        );
        let (final_out, pl, mn) =
            run_llm_completion(models_dir, settings, provider, &tpl.system_prompt, &reduce_prompt)
                .await?;
        let final_pl = if pl.is_empty() { last_provider } else { pl };
        let final_mn = if mn.is_empty() { last_model } else { mn };
        (final_out, final_pl, final_mn)
    };

    Ok(SessionAnalysis {
        id: Uuid::new_v4().to_string(),
        template_id: tpl.id,
        template_name: tpl.name,
        prompt_used: effective_instruction,
        output_markdown,
        provider_label,
        model_name,
        created_at: Utc::now(),
    })
}

async fn run_llm_completion(
    models_dir: &Path,
    settings: &Settings,
    provider: LlmProvider,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<(String, String, String), String> {
    match provider {
        LlmProvider::None => Err("Proveedor de IA desactivado.".to_string()),
        LlmProvider::EmbeddedLocal => {
            let model_id = settings
                .active_local_llm_id
                .clone()
                .or_else(|| {
                    local_llm::curated_local_llms()
                        .into_iter()
                        .find(|m| local_llm::local_llm_disk_status(models_dir, &m.id).0)
                        .map(|m| m.id)
                })
                .ok_or_else(|| {
                    "No hay ningún LLM Local (GGUF) descargado. Ve a Idiomas y Modelos → IA Local (GGUF) para bajar Qwen 2.5 o Llama 3.2."
                        .to_string()
                })?;

            let dir_owned = models_dir.to_path_buf();
            let sys_owned = system_prompt.to_string();
            let usr_owned = user_prompt.to_string();
            let (text, display_name) = tokio::task::spawn_blocking(move || {
                local_llm::generate_with_embedded_llm(&dir_owned, &model_id, &sys_owned, &usr_owned, 512)
            })
            .await
            .map_err(|e| format!("Error en hilo del LLM local: {e}"))??;

            if text.is_empty() {
                return Err("El LLM local devolvió una respuesta vacía.".to_string());
            }
            Ok((text, "IA Local (Offline)".to_string(), display_name))
        }
        LlmProvider::Ollama => {
            let safe_endpoint = security::validate_external_endpoint(&settings.llm.endpoint, false)?;
            let url = format!("{}/api/chat", safe_endpoint.trim_end_matches('/'));
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(120))
                .build()
                .map_err(|e| format!("HTTP client error: {e}"))?;
            let body = serde_json::json!({
                "model": settings.llm.model,
                "stream": false,
                "options": { "temperature": 0.2 },
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ]
            });
            let resp = client
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Error conectando con Ollama: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Ollama HTTP {}", resp.status()));
            }
            let val: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("Respuesta inválida de Ollama: {e}"))?;
            let text = val["message"]["content"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Ollama devolvió una respuesta vacía.".to_string())?;
            Ok((text, "Ollama (Local)".to_string(), settings.llm.model.clone()))
        }
        LlmProvider::OpenAiCompatible => {
            let safe_endpoint = security::validate_external_endpoint(
                &settings.llm.endpoint,
                !settings.llm.api_key.trim().is_empty(),
            )?;
            let base = safe_endpoint.trim_end_matches('/');
            let url = if base.ends_with("/chat/completions") {
                base.to_string()
            } else {
                format!("{base}/chat/completions")
            };
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(120))
                .build()
                .map_err(|e| format!("HTTP client error: {e}"))?;
            let body = serde_json::json!({
                "model": settings.llm.model,
                "temperature": 0.2,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ]
            });
            let mut req = client.post(&url).json(&body);
            if !settings.llm.api_key.trim().is_empty() {
                req = req.bearer_auth(settings.llm.api_key.trim());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("Error conectando con API LLM: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("API LLM HTTP {}", resp.status()));
            }
            let val: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("Respuesta JSON inválida del LLM: {e}"))?;
            let text = val["choices"][0]["message"]["content"]
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "La API LLM devolvió una respuesta vacía.".to_string())?;
            Ok((text, "API Externa".to_string(), settings.llm.model.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{DiarizationMode, SpeakerProfile, SpeakerSegment};

    fn sample_session() -> SessionRecord {
        SessionRecord {
            id: "s-ai".into(),
            title: "Planificación Q1".into(),
            created_at: Utc::now(),
            source: "live_meeting".into(),
            file_name: None,
            audio_file: None,
            language: "es".into(),
            model_file: "en-es-it-pt.tzf".into(),
            duration_ms: 60_000,
            diarization_mode: DiarizationMode::LightweightAcoustic,
            diarization_note: None,
            speakers: vec![
                SpeakerProfile { id: "you".into(), name: "Tú".into(), color: "#E85D3F".into() },
                SpeakerProfile { id: "spk_1".into(), name: "Ana".into(), color: "#2EA06C".into() },
            ],
            segments: vec![
                SpeakerSegment {
                    id: "1".into(),
                    speaker_id: "you".into(),
                    speaker_name: "Tú".into(),
                    start_sec: 0.0,
                    end_sec: 5.0,
                    text: "Ana, prepara el informe para el viernes.".into(),
                    channel: "mic".into(),
                },
                SpeakerSegment {
                    id: "2".into(),
                    speaker_id: "spk_1".into(),
                    speaker_name: "Ana".into(),
                    start_sec: 6.0,
                    end_sec: 10.0,
                    text: "Perfecto, lo envío el jueves por la tarde.".into(),
                    channel: "system".into(),
                },
            ],
            word_count: 14,
            analyses: vec![],
        }
    }

    #[test]
    fn builds_copy_ready_prompts_and_splits_long_transcripts_cleanly() {
        let s = sample_session();
        let prompt = build_ready_prompt(&s, "action_items", None);
        assert!(prompt.contains("Planificación Q1"));
        assert!(prompt.contains("Ana, prepara el informe"));
        assert!(prompt.contains("Responsable"));

        let custom = build_ready_prompt(&s, "custom", Some("¿Cuándo entrega Ana?"));
        assert!(custom.contains("¿Cuándo entrega Ana?"));

        let big = (0..100).map(|i| format!("[00:00:{i:02}] Tú: Línea de texto número {i}.")).collect::<Vec<_>>().join("\n");
        let chunks = split_transcript_chunks(&big, 500);
        assert!(chunks.len() > 4);
        assert!(chunks.iter().all(|c| c.len() <= 550));
    }

    #[tokio::test]
    async fn process_session_blocks_ssrf_and_requires_active_provider() {
        let s = sample_session();
        let none_cfg = Settings::default();
        assert!(process_session_with_ai(Path::new("/tmp"), &s, &none_cfg, "executive_minutes", None, None).await.is_err());

        let mut ssrf_cfg = Settings::default();
        ssrf_cfg.llm.provider = LlmProvider::OpenAiCompatible;
        ssrf_cfg.llm.endpoint = "http://169.254.169.254/latest/meta-data".into();
        ssrf_cfg.llm.api_key = "sk-test".into();
        assert!(process_session_with_ai(Path::new("/tmp"), &s, &ssrf_cfg, "executive_minutes", None, None).await.is_err());
    }
}
