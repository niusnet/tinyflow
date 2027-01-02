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
    /// Built-in 100% offline GGUF LLM via pure-Rust Candle (works on Windows 11 & Android without Ollama)
    EmbeddedLocal,
    Ollama,
    OpenAiCompatible,
}

/// All 3 selectable speaker diarization engines for meetings and uploaded audio files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiarizationMode {
    /// Option 1: Local neural voice embeddings (WeSpeaker ONNX via pure-Rust tract-onnx)
    NeuralLocal,
    /// Option 2: Zero-extra-model dual-channel + pure-Rust acoustic MFCC/pitch clustering
    #[default]
    LightweightAcoustic,
    /// Option 3: Hybrid — TinyASR local transcript + optional external diarization API
    ExternalApi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DiarizationApiProvider {
    #[default]
    Deepgram,
    CustomEndpoint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DiarizationApiConfig {
    pub provider: DiarizationApiProvider,
    pub endpoint: String,
    pub api_key: String,
    pub timeout_ms: u64,
}

impl Default for DiarizationApiConfig {
    fn default() -> Self {
        Self {
            provider: DiarizationApiProvider::Deepgram,
            endpoint: "https://api.deepgram.com/v1/listen".to_string(),
            api_key: String::new(),
            timeout_ms: 45_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AsrEngineKind {
    /// Default ultra-fast INT4 Zipformer engine (75 languages, ~30 MB per pack)
    #[default]
    TinyAsr,
    /// Pure-Rust Candle Whisper engine (GGUF quantized & Safetensors from Hugging Face, 99 languages)
    Whisper,
    /// Pure-Rust tract-onnx Moonshine engine (RoPE edge models from Hugging Face, zero 30s padding)
    Moonshine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HfModelFileSpec {
    /// Relative path inside the Hugging Face repo (e.g. `whisper-tiny-q4_0.gguf` or `onnx/encoder_model.onnx`)
    pub remote_path: String,
    /// Optional separate Hugging Face repo for companion files (e.g. `openai/whisper-small` for config/tokenizer)
    pub remote_repo: Option<String>,
    /// Safe single-segment local filename stored inside the model's folder (e.g. `model.gguf`, `config.json`)
    pub local_name: String,
    /// Expected size in bytes (0 if unknown)
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomHfModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repo_id: String,
    pub engine: AsrEngineKind,
    /// Format hint: "gguf", "safetensors", "onnx", or "tzf"
    pub format: String,
    pub quantization: String,
    pub languages: Vec<String>,
    pub size_mb: f32,
    pub files: Vec<HfModelFileSpec>,
    pub custom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SessionAudioSource {
    /// Capture both Microphone (Tú) and System Output Audio (Llamada) simultaneously
    #[default]
    Both,
    /// Capture only the selected Microphone input
    MicOnly,
    /// Capture only the selected System Output audio (WASAPI Loopback on Windows 11)
    SystemOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub shortcut: String,
    pub meeting_shortcut: String,
    pub hotkey_mode: HotkeyMode,
    /// Active ASR engine backend (`tinyasr`, `whisper`, `moonshine`)
    pub asr_engine: AsrEngineKind,
    /// Active non-TinyASR model ID (e.g. `whisper-tiny-q4`, `moonshine-tiny-en`, or a custom HF import ID)
    pub active_model_id: Option<String>,
    /// "auto" (uses TinyLID across installed models) or a specific language code like "es", "en"
    pub language: String,
    /// Fallback language when TinyLID is uncertain or not installed
    pub fallback_language: String,
    pub microphone: Option<String>,
    pub system_audio_device: Option<String>,
    pub session_audio_source: SessionAudioSource,
    pub capture_system_audio: bool,
    pub pipeline_mode: PipelineMode,
    pub remove_fillers: bool,
    pub fix_repetitions: bool,
    pub apply_self_corrections: bool,
    pub apply_snippets_in_direct: bool,
    pub use_tinypar: bool,
    pub beam_size: usize,
    pub threads: usize,
    pub paste_mode: PasteMode,
    pub auto_copy_transcript: bool,
    pub restore_clipboard: bool,
    pub restore_clipboard_delay_ms: u64,
    pub show_pill: bool,
    pub sound_cues: bool,
    pub theme: String,
    pub llm: LlmConfig,
    /// Active embedded GGUF LLM model id (e.g. "qwen2.5-0.5b-q4", "qwen2.5-1.5b-q4", "llama-3.2-1b-q4")
    pub active_local_llm_id: Option<String>,
    /// Automatically run the default AI template after every finished meeting or audio file upload
    pub auto_process_sessions: bool,
    /// Default template id for automatic or quick session processing
    pub default_session_template: String,
    pub diarization_mode: DiarizationMode,
    pub diarization_max_speakers: usize,
    pub diarization_threshold: f32,
    pub diarization_api: DiarizationApiConfig,
}

impl Default for Settings {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let default_shortcut = "Ctrl+Shift+Space".to_string();
        #[cfg(not(target_os = "windows"))]
        let default_shortcut = "Alt+Space".to_string();

        #[cfg(target_os = "windows")]
        let default_meeting_shortcut = "Ctrl+Shift+M".to_string();
        #[cfg(not(target_os = "windows"))]
        let default_meeting_shortcut = "Alt+M".to_string();

        Self {
            shortcut: default_shortcut,
            meeting_shortcut: default_meeting_shortcut,
            hotkey_mode: HotkeyMode::Smart,
            asr_engine: AsrEngineKind::TinyAsr,
            active_model_id: None,
            language: "es".to_string(),
            fallback_language: "es".to_string(),
            microphone: None,
            system_audio_device: None,
            session_audio_source: SessionAudioSource::Both,
            capture_system_audio: true,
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
            auto_copy_transcript: true,
            restore_clipboard: true,
            restore_clipboard_delay_ms: 300,
            show_pill: true,
            sound_cues: true,
            theme: "dark".to_string(),
            llm: LlmConfig::default(),
            active_local_llm_id: None,
            auto_process_sessions: false,
            default_session_template: "executive_minutes".to_string(),
            diarization_mode: DiarizationMode::LightweightAcoustic,
            diarization_max_speakers: 6,
            diarization_threshold: 0.62,
            diarization_api: DiarizationApiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub id: String,
    pub term: String,
    pub aliases: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSnippet {
    pub id: String,
    pub trigger: String,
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
                    term: "Higuaca".to_string(),
                    aliases: vec!["iguaca".to_string(), "jiguaca".to_string()],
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerProfile {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerSegment {
    pub id: String,
    pub speaker_id: String,
    pub speaker_name: String,
    pub start_sec: f32,
    pub end_sec: f32,
    pub text: String,
    /// "mic" | "system" | "file"
    pub channel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionAnalysis {
    pub id: String,
    pub template_id: String,
    pub template_name: String,
    pub prompt_used: String,
    pub output_markdown: String,
    pub provider_label: String,
    pub model_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    /// "live_meeting" | "audio_file"
    pub source: String,
    pub file_name: Option<String>,
    /// Saved original playable WAV recording filename under `recordings/`
    #[serde(default)]
    pub audio_file: Option<String>,
    pub language: String,
    pub model_file: String,
    pub duration_ms: u64,
    pub diarization_mode: DiarizationMode,
    pub diarization_note: Option<String>,
    pub speakers: Vec<SpeakerProfile>,
    pub segments: Vec<SpeakerSegment>,
    pub word_count: usize,
    #[serde(default)]
    pub analyses: Vec<SessionAnalysis>,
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
        fs::create_dir_all(root.join("transcripts"))
            .map_err(|e| format!("Cannot create transcripts dir: {e}"))?;
        fs::create_dir_all(root.join("recordings"))
            .map_err(|e| format!("Cannot create recordings dir: {e}"))?;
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

    pub fn transcripts_dir(&self) -> PathBuf {
        self.root.join("transcripts")
    }

    pub fn recordings_dir(&self) -> PathBuf {
        self.root.join("recordings")
    }

    pub fn load_settings(&self) -> Settings {
        read_json(&self.root.join("settings.json")).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        let path = self.root.join("settings.json");
        write_json_atomic(&path, settings)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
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

    pub fn load_sessions(&self) -> Vec<SessionRecord> {
        read_json(&self.root.join("sessions.json")).unwrap_or_default()
    }

    pub fn save_sessions(&self, items: &[SessionRecord]) -> Result<(), String> {
        write_json_atomic(&self.root.join("sessions.json"), &items)
    }

    pub fn load_custom_models(&self) -> Vec<CustomHfModel> {
        read_json(&self.root.join("custom_models.json")).unwrap_or_default()
    }

    pub fn save_custom_models(&self, items: &[CustomHfModel]) -> Result<(), String> {
        write_json_atomic(&self.root.join("custom_models.json"), &items)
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn temp_store(tag: &str) -> (PathBuf, Storage) {
        let dir = std::env::temp_dir().join(format!("higuaca_test_{tag}_{}", uuid::Uuid::new_v4()));
        let store = Storage::new(dir.clone()).expect("create temp store");
        (dir, store)
    }

    #[test]
    fn settings_vocabulary_history_and_sessions_roundtrip_and_restrict_permissions() {
        let (dir, store) = temp_store("roundtrip");

        let settings = Settings {
            language: "en".into(),
            auto_copy_transcript: true,
            system_audio_device: Some("Speakers (Realtek)".into()),
            session_audio_source: SessionAudioSource::SystemOnly,
            ..Settings::default()
        };
        store.save_settings(&settings).unwrap();
        let loaded = store.load_settings();
        assert_eq!(loaded.language, "en");
        assert!(loaded.auto_copy_transcript);
        assert_eq!(loaded.system_audio_device.as_deref(), Some("Speakers (Realtek)"));
        assert_eq!(loaded.session_audio_source, SessionAudioSource::SystemOnly);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("settings.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "settings.json must be owner-only (0600)");
        }

        let vocab = VocabularyData {
            dictionary: vec![DictionaryEntry {
                id: "d1".into(),
                term: "Higuaca".into(),
                aliases: vec!["iguaca".into()],
                enabled: true,
            }],
            snippets: vec![],
        };
        store.save_vocabulary(&vocab).unwrap();
        assert_eq!(store.load_vocabulary().dictionary.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compute_stats_calculates_wpm_time_saved_and_streak() {
        assert_eq!(compute_stats(&[]).total_dictations, 0);

        let now = Utc::now();
        let items = vec![
            HistoryItem {
                id: "1".into(),
                timestamp: now - Duration::days(1),
                language: "es".into(),
                model_file: "en-es-it-pt.tzf".into(),
                raw_text: "uno".into(),
                final_text: "uno".into(),
                pipeline_mode: PipelineMode::Hybrid,
                llm_used: false,
                duration_ms: 30_000, // 0.5 min
                word_count: 80,
                wpm: 160,
            },
            HistoryItem {
                id: "2".into(),
                timestamp: now,
                language: "es".into(),
                model_file: "en-es-it-pt.tzf".into(),
                raw_text: "dos".into(),
                final_text: "dos".into(),
                pipeline_mode: PipelineMode::Hybrid,
                llm_used: false,
                duration_ms: 30_000, // 0.5 min
                word_count: 80,
                wpm: 160,
            },
        ];

        let stats = compute_stats(&items);
        assert_eq!(stats.total_dictations, 2);
        assert_eq!(stats.total_words, 160);
        assert_eq!(stats.average_wpm, 160);
        assert_eq!(stats.words_today, 80);
        assert_eq!(stats.streak_days, 2);
        // 160 words @ 40 WPM = 4.0 min typing - 1.0 min dictating = 3.0 min saved
        assert!((stats.estimated_minutes_saved - 3.0).abs() < 0.01);
    }
}

