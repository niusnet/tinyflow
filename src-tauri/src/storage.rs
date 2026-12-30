use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyMode {
    /// Hex-inspired: hold > 320ms = push-to-talk; quick double-tap = lock hands-free
    Smart,
    /// Hold shortcut while speaking, release to paste
    PushToTalk,
    /// Tap to start recording, tap again to finish
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineMode {
    /// Direct TinyASR output (already punctuated & capitalized)
    Direct,
    /// Local fast rule-based cleanup + optional LLM refinement
    Hybrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasteMode {
    /// Copy to clipboard + Cmd/Ctrl+V + optionally restore previous clipboard
    ClipboardPaste,
    /// Type characters directly via OS input simulation
    DirectType,
    /// Copy to clipboard only without simulating paste
    ClipboardOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProvider {
    None,
    Ollama,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub provider: LlmProvider,
    pub endpoint: String,
    pub model: String,
    pub api_key: String,
    pub system_prompt: String,
    pub timeout_ms: u64,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProvider::None,
            endpoint: "http://localhost:11434".to_string(),
            model: "qwen2.5:3b".to_string(),
            api_key: String::new(),
            system_prompt: "Eres un editor de dictado por voz. Limpia muletillas, repeticiones y errores menores de transcripción manteniendo intacto el significado, tono e idioma original del hablante. Devuelve únicamente el texto limpio, sin explicaciones ni comillas.".to_string(),
            timeout_ms: 6000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub shortcut: String,
    pub hotkey_mode: HotkeyMode,
    /// "auto" (uses TinyLID across installed models) or a specific TinyASR language code like "es", "en"
    pub language: String,
    /// Fallback language when TinyLID is uncertain or not installed
    pub fallback_language: String,
    pub microphone: Option<String>,
    pub pipeline_mode: PipelineMode,
    pub remove_fillers: bool,
    pub fix_repetitions: bool,
    pub apply_self_corrections: bool,
    pub apply_snippets_in_direct: bool,
    pub use_tinypar: bool,
    pub beam_size: usize,
    pub threads: usize,
    pub paste_mode: PasteMode,
    pub restore_clipboard: bool,
    pub restore_clipboard_delay_ms: u64,
    pub show_pill: bool,
    pub sound_cues: bool,
    pub theme: String,
    pub llm: LlmConfig,
}

impl Default for Settings {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let default_shortcut = "Ctrl+Shift+Space".to_string();
        #[cfg(not(target_os = "windows"))]
        let default_shortcut = "Alt+Space".to_string();

        Self {
            shortcut: default_shortcut,
            hotkey_mode: HotkeyMode::Smart,
            language: "es".to_string(),
            fallback_language: "es".to_string(),
            microphone: None,
            pipeline_mode: PipelineMode::Hybrid,
            remove_fillers: true,
            fix_repetitions: true,
            apply_self_corrections: true,
            apply_snippets_in_direct: true,
            use_tinypar: true,
            beam_size: 4,
            threads: std::thread::available_parallelism()
                .map(|n| n.get().clamp(1, 4))
                .unwrap_or(2),
            paste_mode: PasteMode::ClipboardPaste,
            restore_clipboard: true,
            restore_clipboard_delay_ms: 300,
            show_pill: true,
            sound_cues: true,
            theme: "dark".to_string(),
            llm: LlmConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub id: String,
    /// Exact term to bias in TinyASR and enforce in output (e.g. "TinyASR", "Wispr Flow", "PostgreSQL")
    pub term: String,
    /// Optional comma-separated spoken forms/misspellings (e.g. "tiny asr, tini asr")
    pub aliases: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSnippet {
    pub id: String,
    /// Trigger phrase spoken by the user (e.g. "mi correo", "mi calendario")
    pub trigger: String,
    /// Expanded replacement text
    pub replacement: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VocabularyData {
    pub dictionary: Vec<DictionaryEntry>,
    pub snippets: Vec<VoiceSnippet>,
}

impl Default for VocabularyData {
    fn default() -> Self {
        Self {
            dictionary: vec![
                DictionaryEntry {
                    id: Uuid::new_v4().to_string(),
                    term: "TinyASR".to_string(),
                    aliases: vec!["tiny asr".to_string(), "tini asr".to_string()],
                    enabled: true,
                },
                DictionaryEntry {
                    id: Uuid::new_v4().to_string(),
                    term: "TinyFlow".to_string(),
                    aliases: vec!["tiny flow".to_string(), "tini flow".to_string()],
                    enabled: true,
                },
                DictionaryEntry {
                    id: Uuid::new_v4().to_string(),
                    term: "Tauri".to_string(),
                    aliases: vec!["tauri".to_string(), "taury".to_string()],
                    enabled: true,
                },
            ],
            snippets: vec![
                VoiceSnippet {
                    id: Uuid::new_v4().to_string(),
                    trigger: "mi correo".to_string(),
                    replacement: "tu@correo.com".to_string(),
                    enabled: true,
                },
                VoiceSnippet {
                    id: Uuid::new_v4().to_string(),
                    trigger: "saludo cordial".to_string(),
                    replacement: "Un saludo cordial,\nGracias por tu tiempo.".to_string(),
                    enabled: true,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub raw_text: String,
    pub final_text: String,
    pub language: String,
    pub model_file: String,
    pub duration_ms: u64,
    pub word_count: usize,
    pub wpm: u32,
    pub pipeline_mode: PipelineMode,
    pub llm_used: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageStats {
    pub total_dictations: usize,
    pub total_words: usize,
    pub total_duration_ms: u64,
    pub average_wpm: u32,
    pub estimated_minutes_saved: f32,
    pub words_today: usize,
    pub streak_days: usize,
}

pub struct Storage {
    root: PathBuf,
}

impl Storage {
    pub fn new(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root).map_err(|e| format!("Cannot create data dir: {e}"))?;
        fs::create_dir_all(root.join("models"))
            .map_err(|e| format!("Cannot create models dir: {e}"))?;
        Ok(Self { root })
    }

    pub fn default_root() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("tinyflow")
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn load_settings(&self) -> Settings {
        read_json(&self.root.join("settings.json")).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        write_json_atomic(&self.root.join("settings.json"), settings)
    }

    pub fn load_vocabulary(&self) -> VocabularyData {
        read_json(&self.root.join("vocabulary.json")).unwrap_or_default()
    }

    pub fn save_vocabulary(&self, vocab: &VocabularyData) -> Result<(), String> {
        write_json_atomic(&self.root.join("vocabulary.json"), vocab)
    }

    pub fn load_history(&self) -> Vec<HistoryItem> {
        read_json(&self.root.join("history.json")).unwrap_or_default()
    }

    pub fn save_history(&self, items: &[HistoryItem]) -> Result<(), String> {
        write_json_atomic(&self.root.join("history.json"), &items)
    }
}

pub fn compute_stats(history: &[HistoryItem]) -> UsageStats {
    if history.is_empty() {
        return UsageStats::default();
    }
    let total_dictations = history.len();
    let total_words: usize = history.iter().map(|h| h.word_count).sum();
    let total_duration_ms: u64 = history.iter().map(|h| h.duration_ms).sum();
    let total_minutes = (total_duration_ms as f64) / 60_000.0;
    let average_wpm = if total_minutes > 0.01 {
        ((total_words as f64) / total_minutes).round() as u32
    } else {
        0
    };
    // Compare dictation time vs average 40 WPM keyboard typing
    let typing_minutes = (total_words as f64) / 40.0;
    let saved = (typing_minutes - total_minutes).max(0.0) as f32;

    let today = Utc::now().date_naive();
    let words_today: usize = history
        .iter()
        .filter(|h| h.timestamp.date_naive() == today)
        .map(|h| h.word_count)
        .sum();

    let mut unique_days: Vec<_> = history
        .iter()
        .map(|h| h.timestamp.date_naive())
        .collect();
    unique_days.sort();
    unique_days.dedup();
    let mut streak_days = 0usize;
    let mut cursor = today;
    for day in unique_days.into_iter().rev() {
        if day == cursor || (streak_days == 0 && day == cursor.pred_opt().unwrap_or(cursor)) {
            streak_days += 1;
            cursor = day.pred_opt().unwrap_or(day);
        } else {
            break;
        }
    }

    UsageStats {
        total_dictations,
        total_words,
        total_duration_ms,
        average_wpm,
        estimated_minutes_saved: (saved * 10.0).round() / 10.0,
        words_today,
        streak_days,
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let data = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize {}: {e}", path.display()))?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Failed to replace {}: {e}", path.display()))?;
    Ok(())
}
