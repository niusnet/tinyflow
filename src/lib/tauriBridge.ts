import type {
  AiTemplateSpec,
  AsrEngineKind,
  AudioDeviceInfo,
  AudioLevelEvent,
  CustomHfModel,
  DiarizationMode,
  DictationStatusEvent,
  DownloadProgressEvent,
  ExportedFileResult,
  HfModelStatus,
  HfRepoInspection,
  HfSearchHit,
  HistoryItem,
  LlmConfig,
  LlmProvider,
  LocalLlmStatus,
  MeetingStatusEvent,
  ModelCatalogOverview,
  PartialTranscriptEvent,
  PipelineOutput,
  PlatformInfo,
  SessionAudioPayload,
  SessionRecord,
  Settings,
  UsageStats,
  VocabularyData,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);

type ListenerFn<T> = (payload: T) => void;
const mockListeners = new Map<string, Set<ListenerFn<unknown>>>();

function emitMock<T>(event: string, payload: T) {
  const set = mockListeners.get(event);
  if (!set) return;
  for (const fn of set) fn(payload);
}

// ────────────────────────── Browser Preview Fallback State ──────────────────────────
let mockSettings: Settings = {
  shortcut: "Ctrl+Shift+Space",
  meeting_shortcut: "Ctrl+Shift+M",
  hotkey_mode: "smart",
  asr_engine: "tiny_asr",
  active_model_id: null,
  language: "es",
  fallback_language: "es",
  microphone: null,
  system_audio_device: null,
  session_audio_source: "both",
  capture_system_audio: true,
  pipeline_mode: "hybrid",
  remove_fillers: true,
  fix_repetitions: true,
  apply_self_corrections: true,
  apply_snippets_in_direct: true,
  use_tinypar: true,
  beam_size: 4,
  threads: 4,
  paste_mode: "clipboard_paste",
  auto_copy_transcript: true,
  restore_clipboard: true,
  restore_clipboard_delay_ms: 300,
  show_pill: true,
  sound_cues: true,
  theme: "dark",
  llm: {
    provider: "none",
    endpoint: "http://localhost:11434",
    model: "qwen2.5:3b",
    api_key: "",
    system_prompt:
      "Eres un editor de dictado por voz. Limpia muletillas, repeticiones y errores menores manteniendo intacto el significado y el idioma original.",
    timeout_ms: 6000,
  },
  active_local_llm_id: null,
  auto_process_sessions: false,
  default_session_template: "executive_minutes",
  diarization_mode: "lightweight_acoustic",
  diarization_max_speakers: 6,
  diarization_threshold: 0.62,
  diarization_api: {
    provider: "deepgram",
    endpoint: "https://api.deepgram.com/v1/listen",
    api_key: "",
    timeout_ms: 45000,
  },
};

let mockVocab: VocabularyData = {
  dictionary: [
    { id: "d1", term: "TinyASR", aliases: ["tiny asr", "tini asr"], enabled: true },
    { id: "d2", term: "Higuaca", aliases: ["iguaca", "jiguaca"], enabled: true },
    { id: "d3", term: "Tauri", aliases: ["tauri", "taury"], enabled: true },
  ],
  snippets: [
    { id: "s1", trigger: "mi correo", replacement: "hola@example.com", enabled: true },
    {
      id: "s2",
      trigger: "saludo cordial",
      replacement: "Un saludo cordial,\nQuedo atento a tus comentarios.",
      enabled: true,
    },
  ],
};

let mockHistory: HistoryItem[] = [
  {
    id: "h1",
    timestamp: new Date(Date.now() - 1000 * 60 * 14).toISOString(),
    raw_text: "eh hola equipo, hoy lanzamos la primera versión de iguaca usando tiny asr local.",
    final_text: "Hola equipo, hoy lanzamos la primera versión de Higuaca usando TinyASR local.",
    language: "es",
    model_file: "en-es-it-pt.tzf",
    duration_ms: 5200,
    word_count: 13,
    wpm: 150,
    pipeline_mode: "hybrid",
    llm_used: false,
  },
  {
    id: "h2",
    timestamp: new Date(Date.now() - 1000 * 60 * 75).toISOString(),
    raw_text: "Please review the pull request before Friday and send notes to mi correo.",
    final_text: "Please review the pull request before Friday and send notes to hola@example.com.",
    language: "en",
    model_file: "en-ru-uk.tzf",
    duration_ms: 4800,
    word_count: 13,
    wpm: 162,
    pipeline_mode: "hybrid",
    llm_used: false,
  },
];

let mockSessions: SessionRecord[] = [
  {
    id: "sess-1",
    title: "Revisión de lanzamiento Higuaca",
    created_at: new Date(Date.now() - 1000 * 60 * 42).toISOString(),
    source: "live_meeting",
    file_name: null,
    language: "es",
    model_file: "en-es-it-pt.tzf",
    duration_ms: 84000,
    diarization_mode: "lightweight_acoustic",
    diarization_note:
      "Doble pista activa: Micrófono (Tú) + Audio del sistema (Llamada) · Diarización acústica local ligera",
    speakers: [
      { id: "you", name: "Tú", color: "#E85D3F" },
      { id: "spk_1", name: "Hablante 1", color: "#2EA06C" },
      { id: "spk_2", name: "Hablante 2", color: "#3B82F6" },
    ],
    segments: [
      {
        id: "seg-1",
        speaker_id: "you",
        speaker_name: "Tú",
        start_sec: 3,
        end_sec: 12,
        text: "Revisemos cómo quedó el instalador de Windows 11 y la exportación de transcripciones con hablantes.",
        channel: "mic",
      },
      {
        id: "seg-2",
        speaker_id: "spk_1",
        speaker_name: "Hablante 1",
        start_sec: 14,
        end_sec: 27,
        text: "Ya quedó listo el .exe en GitHub Releases y ahora también detecta los speakers tanto en llamadas como en archivos MP3 y WAV.",
        channel: "system",
      },
      {
        id: "seg-3",
        speaker_id: "spk_2",
        speaker_name: "Hablante 2",
        start_sec: 29,
        end_sec: 41,
        text: "Buenísimo, así podemos exportar el archivo Markdown y pasárselo luego a nuestra IA para generar la minuta.",
        channel: "system",
      },
    ],
    word_count: 55,
  },
];

let mockInstalled = new Set(["silero_vad", "tinylid", "tinypar", "en-es-it-pt", "en-ru-uk"]);

function buildMockCatalog(): ModelCatalogOverview {
  const core = [
    {
      id: "silero_vad",
      file: "silero_vad.onnx",
      name: "Silero VAD",
      description: "Detección de actividad vocal integrada para cortes precisos y bajo consumo",
      size_mb: 1.8,
      required: true,
    },
    {
      id: "tinylid",
      file: "tinylid.bin",
      name: "TinyLID (78 idiomas)",
      description: "Detección automática del idioma hablado antes de transcribir",
      size_mb: 4.1,
      required: false,
    },
    {
      id: "tinypar",
      file: "tinypar.tpar",
      name: "TinyPar (Párrafos)",
      description: "División automática en párrafos y saltos de línea para dictados largos",
      size_mb: 0.7,
      required: false,
    },
    {
      id: "speaker_embed",
      file: "speaker_embed.onnx",
      name: "WeSpeaker ResNet34 (Hablantes)",
      description:
        "Modelo neural local de embeddings de voz para separar múltiples hablantes en reuniones y audios",
      size_mb: 25.3,
      required: false,
    },
  ].map((c) => ({
    ...c,
    installed: mockInstalled.has(c.id),
    disk_bytes: mockInstalled.has(c.id) ? Math.round(c.size_mb * 1024 * 1024) : 0,
  }));

  const rawPacks = [
    {
      id: "en-es-it-pt",
      file: "en-es-it-pt.tzf",
      name: "Español, Italiano, Portugués",
      size_mb: 32.2,
      popular: true,
      langs: [
        { code: "es", label: "Español" },
        { code: "it", label: "Italiano" },
        { code: "pt", label: "Português" },
      ],
    },
    {
      id: "en-ru-uk",
      file: "en-ru-uk.tzf",
      name: "Inglés, Ruso, Ucraniano",
      size_mb: 33.4,
      popular: true,
      langs: [
        { code: "en", label: "English" },
        { code: "ru", label: "Русский" },
        { code: "uk", label: "Українська" },
      ],
    },
    {
      id: "fr-de",
      file: "fr-de.tzf",
      name: "Francés, Alemán",
      size_mb: 32.3,
      popular: true,
      langs: [
        { code: "fr", label: "Français" },
        { code: "de", label: "Deutsch" },
      ],
    },
    {
      id: "zh",
      file: "zh.tzf",
      name: "Chino (Simplificado y Tradicional)",
      size_mb: 37.2,
      popular: true,
      langs: [
        { code: "zh-Hans", label: "中文 (简体)" },
        { code: "zh-Hant", label: "中文 (繁體)" },
      ],
    },
  ];

  const packs = rawPacks.map((p) => ({
    ...p,
    installed: mockInstalled.has(p.id),
    disk_bytes: mockInstalled.has(p.id) ? Math.round(p.size_mb * 1024 * 1024) : 0,
  }));

  const total_installed_bytes =
    core.reduce((s, c) => s + c.disk_bytes, 0) + packs.reduce((s, p) => s + p.disk_bytes, 0);

  return { core, packs, total_installed_bytes, models_dir: "~/.local/share/higuaca/models" };
}

function localPreviewCleanup(text: string): PipelineOutput {
  let out = text.trim();
  const steps: string[] = [];
  if (mockSettings.pipeline_mode === "hybrid" || mockSettings.apply_snippets_in_direct) {
    for (const d of mockVocab.dictionary) {
      if (!d.enabled || !d.term.trim()) continue;
      for (const alias of [...d.aliases, d.term]) {
        if (!alias.trim()) continue;
        const re = new RegExp(`\\b${alias.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "gi");
        const next = out.replace(re, d.term);
        if (next !== out) {
          out = next;
          steps.push("dictionary");
        }
      }
    }
    for (const s of mockVocab.snippets) {
      if (!s.enabled || !s.trigger.trim()) continue;
      const re = new RegExp(`\\b${s.trigger.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "gi");
      const next = out.replace(re, s.replacement);
      if (next !== out) {
        out = next;
        steps.push("snippets");
      }
    }
  }
  if (mockSettings.pipeline_mode === "hybrid") {
    if (mockSettings.remove_fillers) {
      const next = out.replace(/\b(eh+|em+|emm+|um+|uh+|mmm+)\b[,\s]*/gi, "");
      if (next !== out) {
        out = next;
        steps.push("fillers");
      }
    }
    if (mockSettings.fix_repetitions) {
      const next = out.replace(/\b(\p{L}+)\s+\1\b/giu, "$1");
      if (next !== out) {
        out = next;
        steps.push("repetitions");
      }
    }
    out = out.replace(/\s+/g, " ").replace(/\s+([,.;!?])/g, "$1").trim();
    if (out.length > 0) out = out[0].toUpperCase() + out.slice(1);
  }
  return { raw_text: text, final_text: out, llm_used: false, applied_steps: [...new Set(steps)] };
}

function formatMockSession(s: SessionRecord, format: string): string {
  const hms = (sec: number) => {
    const t = Math.max(0, Math.floor(sec));
    const h = String(Math.floor(t / 3600)).padStart(2, "0");
    const m = String(Math.floor((t % 3600) / 60)).padStart(2, "0");
    const ss = String(t % 60).padStart(2, "0");
    return `${h}:${m}:${ss}`;
  };
  if (format === "json") return JSON.stringify(s, null, 2);
  if (format === "txt") {
    return `${s.title}\n\n` + s.segments.map((x) => `[${hms(x.start_sec)}] ${x.speaker_name}: ${x.text}`).join("\n");
  }
  if (format === "srt") {
    return s.segments
      .map((x, i) => `${i + 1}\n${hms(x.start_sec)},000 --> ${hms(x.end_sec)},000\n${x.speaker_name}: ${x.text}\n`)
      .join("\n");
  }
  return (
    `# ${s.title}\n\n` +
    s.segments.map((x) => `[${hms(x.start_sec)}] **${x.speaker_name}:** ${x.text}`).join("\n\n")
  );
}

let mockWaveTimer: number | null = null;
let mockMeetingTimer: number | null = null;

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function listenEvent<T>(
  event: string,
  handler: ListenerFn<T>
): Promise<() => void> {
  if (isTauriRuntime()) {
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<T>(event, (ev) => handler(ev.payload));
    return unlisten;
  }
  if (!mockListeners.has(event)) mockListeners.set(event, new Set());
  const set = mockListeners.get(event)!;
  set.add(handler as ListenerFn<unknown>);
  return () => {
    set.delete(handler as ListenerFn<unknown>);
  };
}

export type GlobalPillState = "overlay" | "microphone" | "off" | "starting" | "on";
export type VoiceKeyboardState = "disabled" | "microphone" | "ready";

export const api = {
  globalPill: (action: "status" | "enable" | "disable") =>
    tauriInvoke<GlobalPillState>("global_pill", { action }),
  voiceKeyboard: (action: "status" | "open") =>
    tauriInvoke<VoiceKeyboardState>("voice_keyboard", { action }),
  async getPlatformInfo(): Promise<PlatformInfo> {
    if (isTauriRuntime()) return tauriInvoke("get_platform_info");
    return { os: "web-preview", arch: "wasm", is_mobile: window.innerWidth < 768, tinyasr_version: 10 };
  },
  async getSettings(): Promise<Settings> {
    if (isTauriRuntime()) return tauriInvoke("get_settings");
    return structuredClone(mockSettings);
  },
  async saveSettings(settings: Settings): Promise<Settings> {
    if (isTauriRuntime()) return tauriInvoke("save_settings", { settings });
    mockSettings = structuredClone(settings);
    emitMock("settings-updated", mockSettings);
    return mockSettings;
  },
  async getVocabulary(): Promise<VocabularyData> {
    if (isTauriRuntime()) return tauriInvoke("get_vocabulary");
    return structuredClone(mockVocab);
  },
  async saveVocabulary(vocabulary: VocabularyData): Promise<VocabularyData> {
    if (isTauriRuntime()) return tauriInvoke("save_vocabulary", { vocabulary });
    mockVocab = structuredClone(vocabulary);
    return mockVocab;
  },
  async getHistory(): Promise<HistoryItem[]> {
    if (isTauriRuntime()) return tauriInvoke("get_history");
    return [...mockHistory];
  },
  async deleteHistoryItem(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("delete_history_item", { id });
    mockHistory = mockHistory.filter((h) => h.id !== id);
  },
  async clearHistory(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("clear_history");
    mockHistory = [];
  },
  async getStats(): Promise<UsageStats> {
    if (isTauriRuntime()) return tauriInvoke("get_stats");
    const total_words = mockHistory.reduce((s, h) => s + h.word_count, 0);
    const total_duration_ms = mockHistory.reduce((s, h) => s + h.duration_ms, 0);
    const mins = total_duration_ms / 60000;
    return {
      total_dictations: mockHistory.length,
      total_words,
      total_duration_ms,
      average_wpm: mins > 0 ? Math.round(total_words / mins) : 152,
      estimated_minutes_saved: Number(Math.max(0, total_words / 40 - mins).toFixed(1)),
      words_today: total_words,
      streak_days: mockHistory.length > 0 ? 1 : 0,
    };
  },
  async listModels(): Promise<ModelCatalogOverview> {
    if (isTauriRuntime()) return tauriInvoke("list_models");
    return buildMockCatalog();
  },
  async downloadModel(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("download_model", { id });
    let pct = 0;
    await new Promise<void>((resolve) => {
      const iv = window.setInterval(() => {
        pct += 25;
        emitMock<DownloadProgressEvent>("model-download-progress", {
          id,
          file: `${id}.onnx`,
          downloaded_bytes: pct * 250_000,
          total_bytes: 25_000_000,
          stage: pct >= 100 ? "done" : pct >= 75 ? "extracting" : "downloading",
          error: null,
        });
        if (pct >= 100) {
          window.clearInterval(iv);
          mockInstalled.add(id);
          resolve();
        }
      }, 220);
    });
  },
  async deleteModel(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("delete_model", { id });
    mockInstalled.delete(id);
  },
  async listHfModels(): Promise<HfModelStatus[]> {
    if (isTauriRuntime()) return tauriInvoke("list_hf_models");
    const mockCatalog: CustomHfModel[] = [
      {
        id: "whisper-tiny-q4",
        name: "Whisper Tiny (Q4_0 · 99 idiomas)",
        description: "Ultraligero y muy rápido incluso en Android y laptops sin GPU.",
        repo_id: "oxide-lab/whisper-tiny-GGUF",
        engine: "whisper",
        format: "gguf",
        quantization: "Q4_0",
        languages: ["multi", "es", "en"],
        size_mb: 23.5,
        files: [],
        custom: false,
      },
      {
        id: "whisper-base-q4",
        name: "Whisper Base (Q4_0 · 99 idiomas)",
        description: "Gran equilibrio entre velocidad y precisión en español latino e inglés.",
        repo_id: "oxide-lab/whisper-base-GGUF",
        engine: "whisper",
        format: "gguf",
        quantization: "Q4_0",
        languages: ["multi", "es", "en"],
        size_mb: 42.7,
        files: [],
        custom: false,
      },
      {
        id: "whisper-small-q4",
        name: "Whisper Small (Q4_0 · Alta precisión)",
        description: "Excelente con ruido de fondo, acentos regionales y reuniones técnicas.",
        repo_id: "oxide-lab/whisper-small-GGUF",
        engine: "whisper",
        format: "gguf",
        quantization: "Q4_0",
        languages: ["multi", "es", "en"],
        size_mb: 135.0,
        files: [],
        custom: false,
      },
      {
        id: "whisper-large-v3-turbo-q4",
        name: "Whisper Large-v3-Turbo (Q4_0 · Estudio)",
        description: "Máxima calidad multilingüe de OpenAI en 4-bit cuantizado.",
        repo_id: "oxide-lab/whisper-large-v3-turbo-GGUF",
        engine: "whisper",
        format: "gguf",
        quantization: "Q4_0",
        languages: ["multi", "es", "en"],
        size_mb: 444.0,
        files: [],
        custom: false,
      },
      {
        id: "moonshine-tiny-en",
        name: "Moonshine Tiny (ONNX · Inglés edge)",
        description: "Arquitectura RoPE sin relleno de 30s para latencia mínima.",
        repo_id: "onnx-community/moonshine-tiny-ONNX",
        engine: "moonshine",
        format: "onnx",
        quantization: "FP32",
        languages: ["en"],
        size_mb: 104.0,
        files: [],
        custom: false,
      },
      {
        id: "moonshine-base-en",
        name: "Moonshine Base (ONNX · Inglés pro)",
        description: "61M parámetros con RoPE para mayor precisión en inglés técnico.",
        repo_id: "onnx-community/moonshine-base-ONNX",
        engine: "moonshine",
        format: "onnx",
        quantization: "FP32",
        languages: ["en"],
        size_mb: 235.0,
        files: [],
        custom: false,
      },
    ];
    return mockCatalog.map((model) => ({
      model,
      installed: mockInstalled.has(model.id),
      size_on_disk_bytes: mockInstalled.has(model.id) ? Math.round(model.size_mb * 1024 * 1024) : 0,
      active:
        mockSettings.asr_engine === model.engine && mockSettings.active_model_id === model.id,
    }));
  },
  async searchHuggingFace(query: string, engine: AsrEngineKind | null): Promise<HfSearchHit[]> {
    if (isTauriRuntime()) return tauriInvoke("search_huggingface", { query, engine });
    const q = query.trim().toLowerCase();
    const samples: HfSearchHit[] = [
      {
        repo_id: "oxide-lab/whisper-tiny-GGUF",
        author: "oxide-lab",
        downloads: 18500,
        likes: 42,
        detected_engine: "whisper",
        tags: ["whisper", "gguf", "candle", "multilingual"],
      },
      {
        repo_id: "openai/whisper-small",
        author: "openai",
        downloads: 2400000,
        likes: 1120,
        detected_engine: "whisper",
        tags: ["whisper", "safetensors", "es", "en"],
      },
      {
        repo_id: "onnx-community/moonshine-tiny-ONNX",
        author: "onnx-community",
        downloads: 65300,
        likes: 39,
        detected_engine: "moonshine",
        tags: ["moonshine", "onnx", "en"],
      },
      {
        repo_id: "TelegramMessenger/TinyASR",
        author: "TelegramMessenger",
        downloads: 12400,
        likes: 310,
        detected_engine: "tiny_asr",
        tags: ["tinyasr", "zipformer", "int4", "75-langs"],
      },
    ];
    return samples.filter(
      (s) =>
        (!engine || s.detected_engine === engine) &&
        (!q || s.repo_id.toLowerCase().includes(q) || s.tags.some((t) => t.includes(q)))
    );
  },
  async inspectHuggingFaceRepo(repoInput: string): Promise<HfRepoInspection> {
    if (isTauriRuntime()) return tauriInvoke("inspect_huggingface_repo", { repoInput });
    const clean = repoInput.replace(/^https?:\/\/(huggingface\.co|hf\.co)\//, "").replace(/\/+$/, "");
    const isMoonshine = clean.toLowerCase().includes("moonshine");
    return {
      repo_id: clean,
      candidates: [
        {
          id: `hf_${clean.replace(/[^a-zA-Z0-9]/g, "_")}`,
          name: `${clean.split("/")[1] || clean} (${isMoonshine ? "ONNX" : "Q4_0"})`,
          description: `Modelo importado de Hugging Face (${clean})`,
          repo_id: clean,
          engine: isMoonshine ? "moonshine" : "whisper",
          format: isMoonshine ? "onnx" : "gguf",
          quantization: isMoonshine ? "FP32" : "Q4_0",
          languages: isMoonshine ? ["en"] : ["multi", "es", "en"],
          size_mb: isMoonshine ? 104 : 42.7,
          files: [],
          custom: true,
        },
      ],
      note: null,
    };
  },
  async importAndDownloadHfModel(model: CustomHfModel): Promise<CustomHfModel> {
    if (isTauriRuntime()) return tauriInvoke("import_and_download_hf_model", { model });
    await api.downloadModel(model.id);
    return model;
  },
  async deleteHfModel(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("delete_hf_model", { id });
    mockInstalled.delete(id);
    if (mockSettings.active_model_id === id) {
      mockSettings = { ...mockSettings, asr_engine: "tiny_asr", active_model_id: null };
    }
  },
  async selectAsrModel(engine: AsrEngineKind, modelId: string | null): Promise<Settings> {
    if (isTauriRuntime()) return tauriInvoke("select_asr_model", { engine, modelId });
    mockSettings = {
      ...mockSettings,
      asr_engine: engine,
      active_model_id: engine === "tiny_asr" ? null : modelId,
    };
    return { ...mockSettings };
  },
  async listAudioDevices(): Promise<AudioDeviceInfo[]> {
    if (isTauriRuntime()) return tauriInvoke("list_audio_devices");
    return [
      { name: "Micrófono predeterminado del sistema", is_default: true },
      { name: "Micrófono USB / Auriculares", is_default: false },
    ];
  },
  async listOutputAudioDevices(): Promise<AudioDeviceInfo[]> {
    if (isTauriRuntime()) return tauriInvoke("list_output_audio_devices");
    return [
      { name: "Altavoces / Salida predeterminada (WASAPI Loopback)", is_default: true },
      { name: "Audífonos Bluetooth", is_default: false },
    ];
  },
  async startDictation(autoPaste: boolean): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("start_dictation", { autoPaste });
    emitMock<DictationStatusEvent>("dictation-status", {
      state: "listening",
      mode: "manual",
      language: mockSettings.language,
      message: null,
      final_text: null,
    });
    let tick = 0;
    if (mockWaveTimer) window.clearInterval(mockWaveTimer);
    mockWaveTimer = window.setInterval(() => {
      tick++;
      const bars = Array.from({ length: 12 }, (_, i) => {
        const wave = Math.sin(tick * 0.4 + i * 0.7) * 0.35 + 0.45;
        return Math.max(0.1, Math.min(1, wave * (0.7 + Math.random() * 0.4)));
      });
      emitMock<AudioLevelEvent>("audio-level", { rms: 0.42, bars });
      if (tick === 12) {
        emitMock<PartialTranscriptEvent>("dictation-partial", {
          committed: "",
          open: "Probando el dictado local con TinyASR",
          tail: "en tiempo real...",
          full_preview: "Probando el dictado local con TinyASR en tiempo real...",
          language: mockSettings.language,
        });
      }
    }, 80);
  },
  async startPcmDictation(autoPaste: boolean): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("start_pcm_dictation", { autoPaste });
    return api.startDictation(autoPaste);
  },
  async pushPcmChunk(samples: number[], sampleRate: number): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("push_pcm_chunk", { samples, sampleRate });
  },
  async stopDictation(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("stop_dictation");
    if (mockWaveTimer) {
      window.clearInterval(mockWaveTimer);
      mockWaveTimer = null;
    }
    const raw = "eh probando el dictado local con tiny asr y mi correo.";
    const cleaned = localPreviewCleanup(raw);
    const item: HistoryItem = {
      id: `h-${Date.now()}`,
      timestamp: new Date().toISOString(),
      raw_text: cleaned.raw_text,
      final_text: cleaned.final_text,
      language: mockSettings.language === "auto" ? "es" : mockSettings.language,
      model_file: "en-es-it-pt.tzf",
      duration_ms: 3400,
      word_count: cleaned.final_text.split(/\s+/).length,
      wpm: 158,
      pipeline_mode: mockSettings.pipeline_mode,
      llm_used: false,
    };
    mockHistory = [item, ...mockHistory];
    emitMock("dictation-completed", item);
    emitMock<DictationStatusEvent>("dictation-status", {
      state: "done",
      mode: "manual",
      language: item.language,
      message: null,
      final_text: item.final_text,
    });
  },
  async cancelDictation(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("cancel_dictation");
    if (mockWaveTimer) {
      window.clearInterval(mockWaveTimer);
      mockWaveTimer = null;
    }
    emitMock<DictationStatusEvent>("dictation-status", {
      state: "idle",
      mode: "manual",
      language: mockSettings.language,
      message: "Cancelado",
      final_text: null,
    });
  },
  async getDictationStatus(): Promise<DictationStatusEvent> {
    if (isTauriRuntime()) return tauriInvoke("get_dictation_status");
    return { state: "idle", mode: "manual", language: mockSettings.language, message: null, final_text: null };
  },

  // ────────────────────── Sessions / Meetings / Audio Files ──────────────────────
  async startMeetingSession(title?: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("start_meeting_session", { title: title ?? null });
    const started = Date.now();
    emitMock<MeetingStatusEvent>("meeting-status", {
      state: "recording",
      title: title || "Sesión de prueba",
      has_system_audio: true,
      elapsed_ms: 0,
      message: "Grabando Micrófono (Tú) + Audio del sistema",
      session_id: null,
    });
    if (mockMeetingTimer) window.clearInterval(mockMeetingTimer);
    mockMeetingTimer = window.setInterval(() => {
      emitMock<MeetingStatusEvent>("meeting-status", {
        state: "recording",
        title: title || "Sesión de prueba",
        has_system_audio: true,
        elapsed_ms: Date.now() - started,
        message: null,
        session_id: null,
      });
    }, 1000);
  },
  async startMeetingPcmSession(title?: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("start_meeting_pcm_session", { title: title ?? null });
    return api.startMeetingSession(title);
  },
  async pushMeetingPcmChunk(samples: number[], sampleRate: number): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("push_meeting_pcm_chunk", { samples, sampleRate });
  },
  async stopMeetingSession(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("stop_meeting_session");
    if (mockMeetingTimer) {
      window.clearInterval(mockMeetingTimer);
      mockMeetingTimer = null;
    }
    const created: SessionRecord = {
      ...mockSessions[0],
      id: `sess-${Date.now()}`,
      title: `Sesión ${new Date().toLocaleTimeString("es", { hour: "2-digit", minute: "2-digit" })}`,
      created_at: new Date().toISOString(),
    };
    mockSessions = [created, ...mockSessions];
    emitMock("session-completed", created);
    emitMock<MeetingStatusEvent>("meeting-status", {
      state: "done",
      title: created.title,
      has_system_audio: true,
      elapsed_ms: created.duration_ms,
      message: "Transcripción lista",
      session_id: created.id,
    });
  },
  async cancelMeetingSession(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("cancel_meeting_session");
    if (mockMeetingTimer) {
      window.clearInterval(mockMeetingTimer);
      mockMeetingTimer = null;
    }
    emitMock<MeetingStatusEvent>("meeting-status", {
      state: "idle",
      title: "",
      has_system_audio: false,
      elapsed_ms: 0,
      message: "Cancelado",
      session_id: null,
    });
  },
  async getMeetingStatus(): Promise<MeetingStatusEvent> {
    if (isTauriRuntime()) return tauriInvoke("get_meeting_status");
    return {
      state: "idle",
      title: "",
      has_system_audio: false,
      elapsed_ms: 0,
      message: null,
      session_id: null,
    };
  },
  async transcribeAudioFile(
    fileName: string,
    audioBase64: string,
    diarizationMode?: DiarizationMode,
    language?: string
  ): Promise<SessionRecord> {
    if (isTauriRuntime()) {
      return tauriInvoke("transcribe_audio_file", {
        fileName,
        audioBase64,
        diarizationMode: diarizationMode ?? null,
        language: language ?? null,
      });
    }
    const rec: SessionRecord = {
      ...mockSessions[0],
      id: `file-${Date.now()}`,
      title: fileName.replace(/\.[^.]+$/, ""),
      source: "audio_file",
      file_name: fileName,
      created_at: new Date().toISOString(),
      diarization_mode: diarizationMode ?? mockSettings.diarization_mode,
    };
    mockSessions = [rec, ...mockSessions];
    return rec;
  },
  async listSessions(): Promise<SessionRecord[]> {
    if (isTauriRuntime()) return tauriInvoke("list_sessions");
    return structuredClone(mockSessions);
  },
  async renameSessionSpeaker(
    sessionId: string,
    speakerId: string,
    newName: string
  ): Promise<SessionRecord> {
    if (isTauriRuntime()) {
      return tauriInvoke("rename_session_speaker", { sessionId, speakerId, newName });
    }
    mockSessions = mockSessions.map((s) =>
      s.id === sessionId
        ? {
            ...s,
            speakers: s.speakers.map((sp) => (sp.id === speakerId ? { ...sp, name: newName } : sp)),
            segments: s.segments.map((sg) =>
              sg.speaker_id === speakerId ? { ...sg, speaker_name: newName } : sg
            ),
          }
        : s
    );
    return mockSessions.find((s) => s.id === sessionId)!;
  },
  async renameSessionTitle(sessionId: string, newTitle: string): Promise<SessionRecord> {
    if (isTauriRuntime()) return tauriInvoke("rename_session_title", { sessionId, newTitle });
    mockSessions = mockSessions.map((s) => (s.id === sessionId ? { ...s, title: newTitle } : s));
    return mockSessions.find((s) => s.id === sessionId)!;
  },
  async deleteSession(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("delete_session", { id });
    mockSessions = mockSessions.filter((s) => s.id !== id);
  },
  async getSessionAudio(sessionId: string): Promise<SessionAudioPayload> {
    if (isTauriRuntime()) return tauriInvoke("get_session_audio", { sessionId });
    throw new Error("Audio original disponible solo en la app nativa.");
  },
  async retranscribeSession(
    sessionId: string,
    diarizationMode?: DiarizationMode,
    language?: string
  ): Promise<SessionRecord> {
    if (isTauriRuntime()) {
      return tauriInvoke("retranscribe_session", {
        sessionId,
        diarizationMode: diarizationMode ?? null,
        language: language ?? null,
      });
    }
    return mockSessions.find((s) => s.id === sessionId)!;
  },
  async exportSessionTranscript(sessionId: string, format: string): Promise<ExportedFileResult> {
    if (isTauriRuntime()) return tauriInvoke("export_session_transcript", { sessionId, format });
    const found = mockSessions.find((s) => s.id === sessionId)!;
    return {
      path: `transcripts/${found.title}.${format}`,
      format,
      content: formatMockSession(found, format),
    };
  },
  async listLocalLlms(): Promise<LocalLlmStatus[]> {
    if (isTauriRuntime()) return tauriInvoke("list_local_llms");
    const items = [
      {
        id: "qwen2.5-0.5b-q4",
        name: "Qwen 2.5 · 0.5B Instruct (Q4_K_M)",
        description: "Ultra-ligero y rápido para resúmenes cortos y puntos clave. Funciona incluso en Android.",
        repo_id: "Qwen/Qwen2.5-0.5B-Instruct-GGUF",
        gguf_path: "qwen2.5-0.5b-instruct-q4_k_m.gguf",
        tokenizer_repo_id: "Qwen/Qwen2.5-0.5B-Instruct",
        tokenizer_path: "tokenizer.json",
        arch: "qwen2" as const,
        quantization: "Q4_K_M",
        size_mb: 475,
        recommended_for: "Android y PC rápidos",
      },
      {
        id: "llama-3.2-1b-q4",
        name: "Llama 3.2 · 1B Instruct (Q4_K_M)",
        description: "Redacción fluida en español e inglés para minutas, correos y tareas offline.",
        repo_id: "bartowski/Llama-3.2-1B-Instruct-GGUF",
        gguf_path: "Llama-3.2-1B-Instruct-Q4_K_M.gguf",
        tokenizer_repo_id: "unsloth/Llama-3.2-1B-Instruct",
        tokenizer_path: "tokenizer.json",
        arch: "llama3" as const,
        quantization: "Q4_K_M",
        size_mb: 786,
        recommended_for: "Balance PC / Android gama alta",
      },
      {
        id: "qwen2.5-1.5b-q4",
        name: "Qwen 2.5 · 1.5B Instruct (Q4_K_M)",
        description: "Excelente comprensión en español para minutas ejecutivas, tareas por hablante y Q&A.",
        repo_id: "Qwen/Qwen2.5-1.5B-Instruct-GGUF",
        gguf_path: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        tokenizer_repo_id: "Qwen/Qwen2.5-1.5B-Instruct",
        tokenizer_path: "tokenizer.json",
        arch: "qwen2" as const,
        quantization: "Q4_K_M",
        size_mb: 1072,
        recommended_for: "Recomendado en Windows 11 / PC",
      },
    ];
    return items.map((model) => ({
      model,
      installed: mockInstalled.has(model.id),
      size_on_disk_bytes: mockInstalled.has(model.id) ? Math.round(model.size_mb * 1024 * 1024) : 0,
      active: mockSettings.active_local_llm_id === model.id,
    }));
  },
  async downloadLocalLlm(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("download_local_llm", { id });
    await api.downloadModel(id);
  },
  async deleteLocalLlm(id: string): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("delete_local_llm", { id });
    mockInstalled.delete(id);
    if (mockSettings.active_local_llm_id === id) {
      mockSettings = { ...mockSettings, active_local_llm_id: null };
    }
  },
  async selectLocalLlm(id: string): Promise<Settings> {
    if (isTauriRuntime()) return tauriInvoke("select_local_llm", { id });
    mockSettings = {
      ...mockSettings,
      active_local_llm_id: id,
      llm: { ...mockSettings.llm, provider: "embedded_local" },
    };
    return { ...mockSettings };
  },
  async listAiTemplates(): Promise<AiTemplateSpec[]> {
    if (isTauriRuntime()) return tauriInvoke("list_ai_templates");
    return [
      {
        id: "executive_minutes",
        name: "Minuta ejecutiva",
        description: "Resumen claro, temas tratados, decisiones y aportes por hablante.",
        system_prompt: "",
        user_instruction: "Genera una minuta ejecutiva estructurada.",
      },
      {
        id: "action_items",
        name: "Tareas y acuerdos",
        description: "Checklist de tareas con responsable y plazo.",
        system_prompt: "",
        user_instruction: "Extrae las tareas y responsables en formato checklist.",
      },
      {
        id: "key_bullets",
        name: "Puntos clave (compartir)",
        description: "5–8 viñetas cortas listas para WhatsApp, Slack o correo.",
        system_prompt: "",
        user_instruction: "Resume en 5 a 8 puntos clave.",
      },
      {
        id: "clean_article",
        name: "Redacción limpia",
        description: "Reescribe el audio en texto fluido sin muletillas.",
        system_prompt: "",
        user_instruction: "Convierte esta transcripción en texto redactado limpio.",
      },
      {
        id: "study_notes",
        name: "Notas de estudio",
        description: "Conceptos clave, citas y preguntas de repaso.",
        system_prompt: "",
        user_instruction: "Organiza en notas de estudio estructuradas.",
      },
      {
        id: "custom",
        name: "Pregunta libre / Prompt",
        description: "Pregunta cualquier cosa o da una instrucción personalizada.",
        system_prompt: "",
        user_instruction: "",
      },
    ];
  },
  async buildSessionAiPrompt(
    sessionId: string,
    templateId: string,
    customPrompt?: string
  ): Promise<string> {
    if (isTauriRuntime()) {
      return tauriInvoke("build_session_ai_prompt", {
        sessionId,
        templateId,
        customPrompt: customPrompt ?? null,
      });
    }
    const found = mockSessions.find((s) => s.id === sessionId);
    const body = found ? formatMockSession(found, "txt") : "";
    return `${customPrompt?.trim() || "Resume esta transcripción con decisiones y tareas por hablante:"}\n\n${body}`;
  },
  async processSessionAi(
    sessionId: string,
    templateId: string,
    customPrompt?: string,
    providerOverride?: LlmProvider | null
  ): Promise<SessionRecord> {
    if (isTauriRuntime()) {
      return tauriInvoke("process_session_ai", {
        sessionId,
        templateId,
        customPrompt: customPrompt ?? null,
        providerOverride: providerOverride ?? null,
      });
    }
    const found = mockSessions.find((s) => s.id === sessionId)!;
    const analysis = {
      id: `an-${Date.now()}`,
      template_id: templateId,
      template_name: templateId === "action_items" ? "Tareas y acuerdos" : "Minuta ejecutiva",
      prompt_used: customPrompt || templateId,
      output_markdown:
        "### Resumen (Vista previa)\n- Se revisó el avance de Higuaca multiplataforma.\n- **Tareas:**\n  - [ ] **Tú**: Probar actualización Android y Windows 11.\n  - [ ] **Hablante 1**: Compartir minuta Markdown con el equipo.",
      provider_label: "IA Local (Vista previa)",
      model_name: mockSettings.active_local_llm_id || mockSettings.llm.model,
      created_at: new Date().toISOString(),
    };
    const updated: SessionRecord = {
      ...found,
      analyses: [analysis, ...(found.analyses ?? [])],
    };
    mockSessions = mockSessions.map((s) => (s.id === sessionId ? updated : s));
    return updated;
  },
  async deleteSessionAnalysis(sessionId: string, analysisId: string): Promise<SessionRecord> {
    if (isTauriRuntime()) {
      return tauriInvoke("delete_session_analysis", { sessionId, analysisId });
    }
    mockSessions = mockSessions.map((s) =>
      s.id === sessionId
        ? { ...s, analyses: (s.analyses ?? []).filter((a) => a.id !== analysisId) }
        : s
    );
    return mockSessions.find((s) => s.id === sessionId)!;
  },

  async previewPipeline(sampleText: string, language: string): Promise<PipelineOutput> {
    if (isTauriRuntime()) return tauriInvoke("preview_pipeline", { sampleText, language });
    return localPreviewCleanup(sampleText);
  },
  async testLlm(config: LlmConfig): Promise<string> {
    if (isTauriRuntime()) return tauriInvoke("test_llm", { config });
    return "Conexión simulada en modo vista previa web.";
  },
  async copyText(text: string): Promise<void> {
    if (navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(text);
      } catch {
        // Fallback to native desktop clipboard
      }
    }
    if (isTauriRuntime()) {
      await tauriInvoke("copy_text", { text });
    }
  },
  async pasteTextNow(text: string): Promise<void> {
    if (isTauriRuntime()) {
      await tauriInvoke("paste_text_now", { text });
    } else {
      await api.copyText(text);
    }
  },
  async showPillPreview(): Promise<void> {
    if (isTauriRuntime()) return tauriInvoke("show_pill_preview");
  },
};
