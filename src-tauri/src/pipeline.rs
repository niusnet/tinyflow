use crate::storage::{LlmConfig, LlmProvider, PipelineMode, Settings, VocabularyData};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineOutput {
    pub raw_text: String,
    pub final_text: String,
    pub llm_used: bool,
    pub applied_steps: Vec<String>,
}

/// Runs the Hex/Wispr-inspired output pipeline on TinyASR's raw transcript.
pub async fn process_transcript(
    raw_text: &str,
    language: &str,
    settings: &Settings,
    vocab: &VocabularyData,
) -> PipelineOutput {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return PipelineOutput {
            raw_text: String::new(),
            final_text: String::new(),
            llm_used: false,
            applied_steps: vec![],
        };
    }

    let mut text = trimmed.to_string();
    let mut applied_steps = Vec::new();

    match settings.pipeline_mode {
        PipelineMode::Direct => {
            if settings.apply_snippets_in_direct {
                let (next, changed) = apply_dictionary_replacements(&text, vocab);
                if changed {
                    text = next;
                    applied_steps.push("dictionary".to_string());
                }
                let (next, changed) = apply_snippets(&text, vocab);
                if changed {
                    text = next;
                    applied_steps.push("snippets".to_string());
                }
            }
            PipelineOutput {
                raw_text: trimmed.to_string(),
                final_text: text,
                llm_used: false,
                applied_steps,
            }
        }
        PipelineMode::Hybrid => {
            // 1. Personal Dictionary alias & casing normalization (before snippets so emails/URLs stay intact)
            let (next, changed) = apply_dictionary_replacements(&text, vocab);
            if changed {
                text = next;
                applied_steps.push("dictionary".to_string());
            }

            // 2. Voice Snippets
            let (next, changed) = apply_snippets(&text, vocab);
            if changed {
                text = next;
                applied_steps.push("snippets".to_string());
            }

            // 3. Fast local rule-based cleanup (100% offline, <1ms)
            if settings.remove_fillers {
                let next = remove_filler_words(&text, language);
                if next != text {
                    text = next;
                    applied_steps.push("fillers".to_string());
                }
            }

            if settings.apply_self_corrections {
                let next = apply_self_corrections(&text);
                if next != text {
                    text = next;
                    applied_steps.push("self_corrections".to_string());
                }
            }

            if settings.fix_repetitions {
                let next = collapse_immediate_repetitions(&text);
                if next != text {
                    text = next;
                    applied_steps.push("repetitions".to_string());
                }
            }

            text = normalize_spacing_and_casing(&text);

            // 4. Optional LLM refinement (Ollama local or OpenAI-compatible API)
            let mut llm_used = false;
            if settings.llm.provider != LlmProvider::None && !text.is_empty() {
                match refine_with_llm(&text, language, &settings.llm).await {
                    Ok(refined) if !refined.trim().is_empty() => {
                        text = refined.trim().to_string();
                        llm_used = true;
                        applied_steps.push("llm".to_string());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        log::warn!("LLM cleanup skipped (fallback to local rules): {err}");
                    }
                }
            }

            PipelineOutput {
                raw_text: trimmed.to_string(),
                final_text: text,
                llm_used,
                applied_steps,
            }
        }
    }
}

pub fn apply_snippets(text: &str, vocab: &VocabularyData) -> (String, bool) {
    let mut out = text.to_string();
    let mut changed = false;
    for snippet in vocab.snippets.iter().filter(|s| s.enabled && !s.trigger.trim().is_empty()) {
        let pattern = format!(r"(?i)\b{}\b", regex::escape(snippet.trigger.trim()));
        if let Ok(re) = RegexBuilder::new(&pattern).unicode(true).build() {
            let replaced = re.replace_all(&out, snippet.replacement.as_str()).into_owned();
            if replaced != out {
                out = replaced;
                changed = true;
            }
        }
    }
    (out, changed)
}

pub fn apply_dictionary_replacements(text: &str, vocab: &VocabularyData) -> (String, bool) {
    let mut out = text.to_string();
    let mut changed = false;
    for entry in vocab.dictionary.iter().filter(|d| d.enabled && !d.term.trim().is_empty()) {
        let canonical = entry.term.trim();
        let mut variants: Vec<&str> = entry
            .aliases
            .iter()
            .map(|a| a.trim())
            .filter(|a| !a.is_empty())
            .collect();
        variants.push(canonical);

        for variant in variants {
            let pattern = format!(r"(?i)\b{}\b", regex::escape(variant));
            if let Ok(re) = RegexBuilder::new(&pattern).unicode(true).build() {
                let replaced = re.replace_all(&out, canonical).into_owned();
                if replaced != out {
                    out = replaced;
                    changed = true;
                }
            }
        }
    }
    (out, changed)
}

fn compile_regexes(pats: &[&str]) -> Vec<Regex> {
    pats.iter().filter_map(|p| Regex::new(p).ok()).collect()
}

fn filler_regexes(base: &str) -> &'static [Regex] {
    use std::sync::OnceLock;
    static ES: OnceLock<Vec<Regex>> = OnceLock::new();
    static EN: OnceLock<Vec<Regex>> = OnceLock::new();
    static FR: OnceLock<Vec<Regex>> = OnceLock::new();
    static DE: OnceLock<Vec<Regex>> = OnceLock::new();
    static PT: OnceLock<Vec<Regex>> = OnceLock::new();
    static OTHER: OnceLock<Vec<Regex>> = OnceLock::new();

    match base {
        "es" => ES.get_or_init(|| {
            compile_regexes(&[
                r"(?i)(^|[\s,;¿¡])(?:eh+|em+|emm+|este\.\.\.|mmm+|amm+|uh+|um+)([,.\s;!?]|$)",
                r"(?i)(^|,\s*)(?:o sea|pues nada|bueno,?\s+eh),?(\s+|$)",
            ])
        }),
        "en" => EN.get_or_init(|| {
            compile_regexes(&[
                r"(?i)(^|[\s,;])(?:um+|uh+|uhm+|er+|erm+|hmm+)([,.\s;!?]|$)",
                r"(?i)(^|,\s*)(?:you know|i mean),?(\s+|$)",
            ])
        }),
        "fr" => FR.get_or_init(|| compile_regexes(&[r"(?i)(^|[\s,;])(?:euh+|hum+|ben)([,.\s;!?]|$)"])),
        "de" => DE.get_or_init(|| compile_regexes(&[r"(?i)(^|[\s,;])(?:äh+|ähm+|hm+)([,.\s;!?]|$)"])),
        "pt" => PT.get_or_init(|| compile_regexes(&[r"(?i)(^|[\s,;])(?:éh+|hm+|tipo assim)([,.\s;!?]|$)"])),
        _ => OTHER.get_or_init(|| compile_regexes(&[r"(?i)(^|[\s,;])(?:um+|uh+|eh+|em+|hmm+)([,.\s;!?]|$)"])),
    }
}

pub fn remove_filler_words(text: &str, language: &str) -> String {
    let base = language
        .split(['-', '_'])
        .next()
        .unwrap_or("es")
        .to_lowercase();

    let mut out = text.to_string();
    for re in filler_regexes(&base) {
        out = re
            .replace_all(&out, |caps: &regex::Captures| {
                let lead = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let trail = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if lead.starts_with(',') && !trail.is_empty() {
                    ", ".to_string()
                } else if trail.starts_with(['.', '!', '?']) {
                    trail.to_string()
                } else if !lead.is_empty() && !trail.is_empty() {
                    " ".to_string()
                } else {
                    String::new()
                }
            })
            .into_owned();
    }
    out
}

/// Handles short spoken self-corrections like:
/// "Nos vemos el martes, perdón, el jueves." -> "Nos vemos el jueves."
/// "Envíaselo a Juan, perdón, Sofía." -> "Envíaselo a Sofía."
/// "Send it to John, wait no, Sarah." -> "Send it to Sarah."
pub fn apply_self_corrections(text: &str) -> String {
    use std::sync::OnceLock;
    static MARKER_RE: OnceLock<Regex> = OnceLock::new();
    let marker_re = MARKER_RE.get_or_init(|| {
        Regex::new(
            r"(?i)[,;—–-]?\s+(?:perdón|digo|mejor dicho|no espera|wait no|scratch that|i mean|sorry no)[,;—–-]?\s+",
        )
        .expect("valid static self-correction regex")
    });

    let mut current = text.to_string();
    for _ in 0..5 {
        let Some(m) = marker_re.find(&current) else {
            break;
        };
        let before = current[..m.start()].trim_end();
        let after = current[m.end()..].trim_start();
        if before.is_empty() || after.is_empty() {
            current = format!("{before} {after}").trim().to_string();
            continue;
        }

        let before_words: Vec<&str> = before.split_whitespace().collect();
        let first_after = after
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();

        let search_start = before_words.len().saturating_sub(4);
        let cut_idx = before_words[search_start..]
            .iter()
            .rposition(|w| {
                !first_after.is_empty()
                    && w.trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                        == first_after
            })
            .map(|rel| search_start + rel)
            .unwrap_or_else(|| before_words.len().saturating_sub(1));

        let kept = before_words[..cut_idx].join(" ");
        current = if kept.is_empty() {
            after.to_string()
        } else {
            format!("{kept} {after}")
        };
    }
    current
}

/// Collapses immediate duplicated words: "el el sistema" -> "el sistema".
pub fn collapse_immediate_repetitions(text: &str) -> String {
    let mut result: Vec<String> = Vec::new();
    let mut prev_norm: Option<String> = None;

    for token in text.split_whitespace() {
        let norm: String = token
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        if !norm.is_empty() && prev_norm.as_deref() == Some(norm.as_str()) {
            // Keep punctuation if the second occurrence carried trailing punctuation
            if let Some(last) = result.last_mut()
                && let Some(punct) = token.chars().last().filter(|c| matches!(c, '.' | ',' | '?' | '!' | ';' | ':'))
                    && !last.ends_with(punct) {
                        last.push(punct);
                    }
            continue;
        }
        prev_norm = if norm.is_empty() { None } else { Some(norm) };
        result.push(token.to_string());
    }
    result.join(" ")
}

pub fn normalize_spacing_and_casing(text: &str) -> String {
    let mut paragraphs = Vec::new();
    for raw_para in text.split("\n\n") {
        let mut lines = Vec::new();
        for raw_line in raw_para.lines() {
            let mut s = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
            // Fix stray spaces before punctuation
            for (bad, good) in [
                (" ,", ","),
                (" .", "."),
                (" ?", "?"),
                (" !", "!"),
                (" ;", ";"),
                (" :", ":"),
                ("¿ ", "¿"),
                ("¡ ", "¡"),
                (",,", ","),
                (",.", "."),
            ] {
                while s.contains(bad) {
                    s = s.replace(bad, good);
                }
            }
            // Strip stray leading commas/semicolons
            s = s.trim_start_matches([',', ';', ' ']).to_string();
            // Capitalize first alphabetic character of line
            s = capitalize_first(&s);
            if !s.is_empty() {
                lines.push(s);
            }
        }
        if !lines.is_empty() {
            paragraphs.push(lines.join("\n"));
        }
    }
    paragraphs.join("\n\n")
}

fn capitalize_first(s: &str) -> String {
    let chars = s.chars();
    let mut out = String::with_capacity(s.len());
    let mut done = false;
    for c in chars {
        if !done && c.is_alphabetic() {
            for up in c.to_uppercase() {
                out.push(up);
            }
            done = true;
        } else {
            out.push(c);
        }
    }
    out
}

pub async fn refine_with_llm(
    text: &str,
    language: &str,
    config: &LlmConfig,
) -> Result<String, String> {
    if matches!(config.provider, LlmProvider::None | LlmProvider::EmbeddedLocal) {
        return Ok(text.to_string());
    }

    let safe_endpoint = crate::security::validate_external_endpoint(
        &config.endpoint,
        !config.api_key.trim().is_empty(),
    )?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(config.timeout_ms.clamp(1500, 30_000)))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let user_msg = format!(
        "Idioma del dictado: {language}\nTexto dictado:\n{text}"
    );

    match config.provider {
        LlmProvider::None | LlmProvider::EmbeddedLocal => Ok(text.to_string()),
        LlmProvider::Ollama => {
            let url = format!("{}/api/chat", safe_endpoint.trim_end_matches('/'));
            let body = serde_json::json!({
                "model": config.model,
                "stream": false,
                "options": { "temperature": 0.1 },
                "messages": [
                    { "role": "system", "content": config.system_prompt },
                    { "role": "user", "content": user_msg }
                ]
            });
            let resp = client
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Ollama request failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("Ollama HTTP {}", resp.status()));
            }
            let val: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("Invalid Ollama response: {e}"))?;
            val["message"]["content"]
                .as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty Ollama message content".to_string())
        }
        LlmProvider::OpenAiCompatible => {
            let base = safe_endpoint.trim_end_matches('/');
            let url = if base.ends_with("/chat/completions") {
                base.to_string()
            } else {
                format!("{base}/chat/completions")
            };
            let body = serde_json::json!({
                "model": config.model,
                "temperature": 0.1,
                "messages": [
                    { "role": "system", "content": config.system_prompt },
                    { "role": "user", "content": user_msg }
                ]
            });
            let mut req = client.post(&url).json(&body);
            if !config.api_key.trim().is_empty() {
                req = req.bearer_auth(config.api_key.trim());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("LLM API request failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("LLM API HTTP {}", resp.status()));
            }
            let val: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("Invalid LLM response: {e}"))?;
            val["choices"][0]["message"]["content"]
                .as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| "Empty LLM response".to_string())
        }
    }
}

pub async fn test_llm_connection(config: &LlmConfig) -> Result<String, String> {
    if config.provider == LlmProvider::None {
        return Err("Selecciona Ollama o API compatible con OpenAI primero.".to_string());
    }
    let refined = refine_with_llm("eh hola prueba de conexión", "es", config).await?;
    Ok(refined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{DictionaryEntry, VoiceSnippet};

    #[tokio::test]
    async fn hybrid_pipeline_cleans_spanish_fillers_repetitions_and_snippets() {
        let settings = Settings {
            pipeline_mode: PipelineMode::Hybrid,
            ..Settings::default()
        };
        let vocab = VocabularyData {
            dictionary: vec![DictionaryEntry {
                id: "1".into(),
                term: "TinyASR".into(),
                aliases: vec!["tiny asr".into()],
                enabled: true,
            }],
            snippets: vec![VoiceSnippet {
                id: "1".into(),
                trigger: "mi correo".into(),
                replacement: "hola@tinyflow.app".into(),
                enabled: true,
            }],
        };

        let out = process_transcript(
            "eh hola hola, escribe a mi correo usando tiny asr",
            "es",
            &settings,
            &vocab,
        )
        .await;

        assert_eq!(out.final_text, "Hola, escribe a hola@tinyflow.app usando TinyASR");
        assert!(!out.llm_used);
    }

    #[tokio::test]
    async fn direct_mode_preserves_tinyasr_text_when_snippets_disabled() {
        let settings = Settings {
            pipeline_mode: PipelineMode::Direct,
            apply_snippets_in_direct: false,
            ..Settings::default()
        };

        let out = process_transcript("Eh, hola mundo.", "es", &settings, &VocabularyData::default()).await;
        assert_eq!(out.final_text, "Eh, hola mundo.");
    }

    #[test]
    fn self_correction_replaces_preceding_phrase() {
        let cleaned = normalize_spacing_and_casing(&apply_self_corrections(
            "Nos vemos el martes, perdón, el jueves.",
        ));
        assert_eq!(cleaned, "Nos vemos el jueves.");
    }

    #[test]
    fn removes_fillers_across_multiple_languages_and_keeps_punctuation() {
        let en = normalize_spacing_and_casing(&collapse_immediate_repetitions(&remove_filler_words(
            "um hello hello, you know, we shipped it.",
            "en",
        )));
        assert_eq!(en, "Hello, we shipped it.");

        let fr = normalize_spacing_and_casing(&remove_filler_words(
            "euh bonjour ben voilà",
            "fr",
        ));
        assert_eq!(fr, "Bonjour voilà");
    }

    #[test]
    fn normalizes_multiline_spacing_without_losing_paragraphs() {
        let out = normalize_spacing_and_casing("  hola   mundo . \n\n  segunda   linea ! ");
        assert_eq!(out, "Hola mundo.\n\nSegunda linea!");
    }

    #[tokio::test]
    async fn llm_refiner_blocks_ssrf_and_plaintext_remote_api_keys() {
        let ssrf_cfg = crate::storage::LlmConfig {
            provider: LlmProvider::OpenAiCompatible,
            endpoint: "http://169.254.169.254/latest/meta-data".into(),
            model: "gpt-4o-mini".into(),
            api_key: "sk-test".into(),
            ..Default::default()
        };
        assert!(refine_with_llm("hola", "es", &ssrf_cfg).await.is_err());

        let http_remote_cfg = crate::storage::LlmConfig {
            provider: LlmProvider::OpenAiCompatible,
            endpoint: "http://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
            api_key: "sk-secret".into(),
            ..Default::default()
        };
        assert!(refine_with_llm("hola", "es", &http_remote_cfg).await.is_err());
    }
}

