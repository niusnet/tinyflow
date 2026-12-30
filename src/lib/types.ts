export type HotkeyMode = "smart" | "push_to_talk" | "toggle";
export type PipelineMode = "direct" | "hybrid";
export type PasteMode = "clipboard_paste" | "direct_type" | "clipboard_only";
export type LlmProvider = "none" | "ollama" | "open_ai_compatible";

export interface PlatformInfo {
  os: string;
  arch: string;
  is_mobile: boolean;
  tinyasr_version: number;
}

export interface LlmConfig {
  provider: LlmProvider;
  endpoint: string;
  model: string;
  api_key: string;
  system_prompt: string;
  timeout_ms: number;
}

export interface Settings {
  shortcut: string;
  hotkey_mode: HotkeyMode;
  language: string;
  fallback_language: string;
  microphone: string | null;
  pipeline_mode: PipelineMode;
  remove_fillers: boolean;
  fix_repetitions: boolean;
  apply_self_corrections: boolean;
  apply_snippets_in_direct: boolean;
  use_tinypar: boolean;
  beam_size: number;
  threads: number;
  paste_mode: PasteMode;
  restore_clipboard: boolean;
  restore_clipboard_delay_ms: number;
  show_pill: boolean;
  sound_cues: boolean;
  theme: "dark" | "light";
  llm: LlmConfig;
}

export interface DictionaryEntry {
  id: string;
  term: string;
  aliases: string[];
  enabled: boolean;
}

export interface VoiceSnippet {
  id: string;
  trigger: string;
  replacement: string;
  enabled: boolean;
}

export interface VocabularyData {
  dictionary: DictionaryEntry[];
  snippets: VoiceSnippet[];
}

export interface HistoryItem {
  id: string;
  timestamp: string;
  raw_text: string;
  final_text: string;
  language: string;
  model_file: string;
  duration_ms: number;
  word_count: number;
  wpm: number;
  pipeline_mode: PipelineMode;
  llm_used: boolean;
}

export interface UsageStats {
  total_dictations: number;
  total_words: number;
  total_duration_ms: number;
  average_wpm: number;
  estimated_minutes_saved: number;
  words_today: number;
  streak_days: number;
}

export interface CoreModelStatus {
  id: string;
  file: string;
  name: string;
  description: string;
  size_mb: number;
  required: boolean;
  installed: boolean;
  disk_bytes: number;
}

export interface LanguageEntryDto {
  code: string;
  label: string;
}

export interface ModelPackStatus {
  id: string;
  file: string;
  name: string;
  size_mb: number;
  popular: boolean;
  langs: LanguageEntryDto[];
  installed: boolean;
  disk_bytes: number;
}

export interface ModelCatalogOverview {
  core: CoreModelStatus[];
  packs: ModelPackStatus[];
  total_installed_bytes: number;
  models_dir: string;
}

export interface DownloadProgressEvent {
  id: string;
  file: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  stage: "downloading" | "extracting" | "done" | "error";
  error: string | null;
}

export interface AudioDeviceInfo {
  name: string;
  is_default: boolean;
}

export interface AudioLevelEvent {
  rms: number;
  bars: number[];
}

export interface PartialTranscriptEvent {
  committed: string;
  open: string;
  tail: string;
  full_preview: string;
  language: string;
}

export interface DictationStatusEvent {
  state: "idle" | "listening" | "processing" | "done" | "error";
  mode: string;
  language: string;
  message: string | null;
  final_text: string | null;
}

export interface PipelineOutput {
  raw_text: string;
  final_text: string;
  llm_used: boolean;
  applied_steps: string[];
}
