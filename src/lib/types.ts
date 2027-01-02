export type HotkeyMode = "smart" | "push_to_talk" | "toggle";
export type PipelineMode = "direct" | "hybrid";
export type PasteMode = "clipboard_paste" | "direct_type" | "clipboard_only";
export type LlmProvider = "none" | "embedded_local" | "ollama" | "open_ai_compatible";
export type DiarizationMode = "neural_local" | "lightweight_acoustic" | "external_api";
export type DiarizationApiProvider = "deepgram" | "custom_endpoint";
export type SessionAudioSource = "both" | "mic_only" | "system_only";
export type AsrEngineKind = "tiny_asr" | "whisper" | "moonshine";
export type LocalLlmArch = "qwen2" | "llama3";

export interface LocalLlmSpec {
  id: string;
  name: string;
  description: string;
  repo_id: string;
  gguf_path: string;
  tokenizer_repo_id: string;
  tokenizer_path: string;
  arch: LocalLlmArch;
  quantization: string;
  size_mb: number;
  recommended_for: string;
}

export interface LocalLlmStatus {
  model: LocalLlmSpec;
  installed: boolean;
  size_on_disk_bytes: number;
  active: boolean;
}

export interface AiTemplateSpec {
  id: string;
  name: string;
  description: string;
  system_prompt: string;
  user_instruction: string;
}

export interface SessionAnalysis {
  id: string;
  template_id: string;
  template_name: string;
  prompt_used: string;
  output_markdown: string;
  provider_label: string;
  model_name: string;
  created_at: string;
}

export interface HfModelFileSpec {
  remote_path: string;
  remote_repo: string | null;
  local_name: string;
  size_bytes: number;
}

export interface CustomHfModel {
  id: string;
  name: string;
  description: string;
  repo_id: string;
  engine: AsrEngineKind;
  format: string;
  quantization: string;
  languages: string[];
  size_mb: number;
  files: HfModelFileSpec[];
  custom: boolean;
}

export interface HfModelStatus {
  model: CustomHfModel;
  installed: boolean;
  size_on_disk_bytes: number;
  active: boolean;
}

export interface HfSearchHit {
  repo_id: string;
  author: string;
  downloads: number;
  likes: number;
  detected_engine: AsrEngineKind | null;
  tags: string[];
}

export interface HfRepoInspection {
  repo_id: string;
  candidates: CustomHfModel[];
  note: string | null;
}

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

export interface DiarizationApiConfig {
  provider: DiarizationApiProvider;
  endpoint: string;
  api_key: string;
  timeout_ms: number;
}

export interface Settings {
  shortcut: string;
  meeting_shortcut: string;
  hotkey_mode: HotkeyMode;
  asr_engine: AsrEngineKind;
  active_model_id: string | null;
  language: string;
  fallback_language: string;
  microphone: string | null;
  system_audio_device: string | null;
  session_audio_source: SessionAudioSource;
  capture_system_audio: boolean;
  pipeline_mode: PipelineMode;
  remove_fillers: boolean;
  fix_repetitions: boolean;
  apply_self_corrections: boolean;
  apply_snippets_in_direct: boolean;
  use_tinypar: boolean;
  beam_size: number;
  threads: number;
  paste_mode: PasteMode;
  auto_copy_transcript: boolean;
  restore_clipboard: boolean;
  restore_clipboard_delay_ms: number;
  show_pill: boolean;
  sound_cues: boolean;
  theme: "dark" | "light";
  llm: LlmConfig;
  active_local_llm_id: string | null;
  auto_process_sessions: boolean;
  default_session_template: string;
  diarization_mode: DiarizationMode;
  diarization_max_speakers: number;
  diarization_threshold: number;
  diarization_api: DiarizationApiConfig;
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

export interface SpeakerProfile {
  id: string;
  name: string;
  color: string;
}

export interface SpeakerSegment {
  id: string;
  speaker_id: string;
  speaker_name: string;
  start_sec: number;
  end_sec: number;
  text: string;
  channel: "mic" | "system" | "file" | string;
}

export interface SessionRecord {
  id: string;
  title: string;
  created_at: string;
  source: "live_meeting" | "audio_file" | string;
  file_name: string | null;
  audio_file?: string | null;
  language: string;
  model_file: string;
  duration_ms: number;
  diarization_mode: DiarizationMode;
  diarization_note: string | null;
  speakers: SpeakerProfile[];
  segments: SpeakerSegment[];
  word_count: number;
  analyses?: SessionAnalysis[];
}

export interface SessionAudioPayload {
  file_name: string;
  mime_type: string;
  base64: string;
}

export interface MeetingStatusEvent {
  state: "idle" | "recording" | "processing" | "done" | "error";
  title: string;
  has_system_audio: boolean;
  elapsed_ms: number;
  message: string | null;
  session_id: string | null;
}

export interface ExportedFileResult {
  path: string;
  format: string;
  content: string;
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
