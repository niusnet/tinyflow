import { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  FileAudio,
  FileText,
  Mic,
  Pencil,
  Radio,
  Share2,
  Sparkles,
  Square,
  Trash2,
  Upload,
  Users,
  X,
} from "lucide-react";
import { api, isTauriRuntime, listenEvent } from "../lib/tauriBridge";
import type {
  AiTemplateSpec,
  AudioDeviceInfo,
  AudioLevelEvent,
  DiarizationMode,
  LlmProvider,
  LocalLlmStatus,
  MeetingStatusEvent,
  ModelCatalogOverview,
  SessionAnalysis,
  SessionAudioSource,
  SessionRecord,
  Settings,
} from "../lib/types";
import { WebAudioStreamer } from "../lib/webAudioCapture";

interface SessionsViewProps {
  settings: Settings;
  catalog: ModelCatalogOverview | null;
  localLlms: LocalLlmStatus[];
  inputDevices: AudioDeviceInfo[];
  outputDevices: AudioDeviceInfo[];
  isMobile: boolean;
  onUpdateSettings: (patch: Partial<Settings>) => void;
  onDownloadModel: (id: string) => void;
  onOpenLocalLlmCatalog: () => void;
  onOpenPipelineSettings: () => void;
}

function formatClock(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) {
    return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function formatSec(sec: number): string {
  return formatClock(sec * 1000);
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function sessionToMarkdown(session: SessionRecord): string {
  const header = `# ${session.title}\n\n- Idioma: ${session.language.toUpperCase()} · Duración: ${formatClock(session.duration_ms)} · Palabras: ${session.word_count}\n\n`;
  const analysesBlock =
    session.analyses && session.analyses.length > 0
      ? `## Análisis con IA\n\n` +
        session.analyses
          .map(
            (a) =>
              `### ${a.template_name}\n*${a.provider_label} · ${a.model_name}*\n\n${a.output_markdown}`
          )
          .join("\n\n---\n\n") +
        "\n\n---\n\n## Transcripción completa\n\n"
      : "---\n\n";
  return (
    header +
    analysesBlock +
    session.segments
      .map((seg) => `[${formatSec(seg.start_sec)}] **${seg.speaker_name}:** ${seg.text}`)
      .join("\n\n")
  );
}

const DIARIZATION_LABELS: Record<DiarizationMode, { title: string; desc: string }> = {
  neural_local: {
    title: "Opción 1 · Neural Local (WeSpeaker)",
    desc: "Embeddings de voz ONNX en Rust puro (~25 MB). Máxima precisión offline en múltiples voces.",
  },
  lightweight_acoustic: {
    title: "Opción 2 · Ligero (0 MB extra)",
    desc: "Doble pista Micrófono (Tú) + Llamada + clustering acústico MFCC/tono 100% offline.",
  },
  external_api: {
    title: "Opción 3 · Híbrido API externa",
    desc: "TinyASR local + diarización Deepgram o servidor Pyannote propio (con respaldo local).",
  },
};

export function SessionsView({
  settings,
  catalog,
  localLlms,
  inputDevices,
  outputDevices,
  isMobile,
  onUpdateSettings,
  onDownloadModel,
  onOpenLocalLlmCatalog,
  onOpenPipelineSettings,
}: SessionsViewProps) {
  const [sessions, setSessions] = useState<SessionRecord[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [meetingStatus, setMeetingStatus] = useState<MeetingStatusEvent>({
    state: "idle",
    title: "",
    has_system_audio: false,
    elapsed_ms: 0,
    message: null,
    session_id: null,
  });
  const [bars, setBars] = useState<number[]>(Array(12).fill(0.14));
  const [newTitle, setNewTitle] = useState("");
  const [uploading, setUploading] = useState(false);
  const [uploadError, setUploadError] = useState<string | null>(null);
  const [exportNotice, setExportNotice] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [editingSpeaker, setEditingSpeaker] = useState<{ id: string; name: string } | null>(null);

  // AI Processing Studio state
  const [aiTemplates, setAiTemplates] = useState<AiTemplateSpec[]>([]);
  const [selectedTemplateId, setSelectedTemplateId] = useState<string>(
    settings.default_session_template || "executive_minutes"
  );
  const [aiProvider, setAiProvider] = useState<LlmProvider>(() =>
    settings.llm.provider !== "none" ? settings.llm.provider : "embedded_local"
  );
  const [customPrompt, setCustomPrompt] = useState("");
  const [processingAi, setProcessingAi] = useState(false);
  const [aiError, setAiError] = useState<string | null>(null);
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [copiedAnalysisId, setCopiedAnalysisId] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const streamerRef = useRef<WebAudioStreamer | null>(null);

  const loadSessions = async () => {
    const list = await api.listSessions();
    setSessions(list);
    setSelectedId((prev) => prev ?? list[0]?.id ?? null);
  };

  useEffect(() => {
    let unlisteners: Array<() => void> = [];
    void (async () => {
      await loadSessions();
      const [st, tpls] = await Promise.all([api.getMeetingStatus(), api.listAiTemplates()]);
      setMeetingStatus(st);
      setAiTemplates(tpls);

      const u1 = await listenEvent<MeetingStatusEvent>("meeting-status", (ev) => {
        setMeetingStatus(ev);
        if (ev.state === "done" && ev.session_id) {
          setSelectedId(ev.session_id);
        }
      });
      const u2 = await listenEvent<AudioLevelEvent>("meeting-audio-level", (ev) => {
        if (ev.bars.length > 0) setBars(ev.bars);
      });
      const u3 = await listenEvent<SessionRecord>("session-completed", (rec) => {
        setSessions((prev) => [rec, ...prev.filter((s) => s.id !== rec.id)]);
        setSelectedId(rec.id);
        if (settings.auto_copy_transcript && !isTauriRuntime()) {
          void api.copyText(sessionToMarkdown(rec));
        }
      });
      unlisteners = [u1, u2, u3];
    })();

    return () => {
      unlisteners.forEach((fn) => fn());
      void streamerRef.current?.stop();
    };
  }, [settings.auto_copy_transcript]);

  const neuralInstalled = Boolean(
    catalog?.core.some((c) => c.id === "speaker_embed" && c.installed)
  );
  const hasInstalledLocalLlm = localLlms.some((m) => m.installed);
  const activeLocalLlm =
    localLlms.find((m) => m.active && m.installed) ?? localLlms.find((m) => m.installed) ?? null;
  const selected = sessions.find((s) => s.id === selectedId) ?? sessions[0] ?? null;
  const isRecording = meetingStatus.state === "recording";
  const isProcessing = meetingStatus.state === "processing";
  const activeTemplate =
    aiTemplates.find((t) => t.id === selectedTemplateId) ?? aiTemplates[0] ?? null;

  const handleRunAi = async () => {
    if (!selected) return;
    if (selectedTemplateId === "custom" && !customPrompt.trim()) {
      setAiError("Escribe una pregunta o instrucción personalizada antes de procesar.");
      return;
    }
    setAiError(null);
    setProcessingAi(true);
    try {
      const updated = await api.processSessionAi(
        selected.id,
        selectedTemplateId,
        customPrompt.trim() || undefined,
        aiProvider
      );
      setSessions((prev) => prev.map((s) => (s.id === updated.id ? updated : s)));
    } catch (e) {
      setAiError(e instanceof Error ? e.message : String(e));
    } finally {
      setProcessingAi(false);
    }
  };

  const handleCopyReadyPrompt = async () => {
    if (!selected) return;
    setAiError(null);
    try {
      const ready = await api.buildSessionAiPrompt(
        selected.id,
        selectedTemplateId,
        customPrompt.trim() || undefined
      );
      await api.copyText(ready);
      setCopiedPrompt(true);
      window.setTimeout(() => setCopiedPrompt(false), 1800);
    } catch (e) {
      setAiError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleCopyAnalysis = async (analysis: SessionAnalysis) => {
    await api.copyText(analysis.output_markdown);
    setCopiedAnalysisId(analysis.id);
    window.setTimeout(
      () => setCopiedAnalysisId((cur) => (cur === analysis.id ? null : cur)),
      1600
    );
  };

  const handleDeleteAnalysis = async (analysisId: string) => {
    if (!selected) return;
    try {
      const updated = await api.deleteSessionAnalysis(selected.id, analysisId);
      setSessions((prev) => prev.map((s) => (s.id === updated.id ? updated : s)));
    } catch (e) {
      setAiError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleStartMeeting = async () => {
    setUploadError(null);
    try {
      if (isMobile && isTauriRuntime()) {
        await api.startMeetingPcmSession(newTitle.trim() || undefined);
        const streamer = new WebAudioStreamer();
        streamerRef.current = streamer;
        await streamer.start("meeting");
      } else {
        await api.startMeetingSession(newTitle.trim() || undefined);
      }
      setNewTitle("");
    } catch (e) {
      await streamerRef.current?.stop();
      setUploadError(String(e));
    }
  };

  const handleStopMeeting = async () => {
    await streamerRef.current?.stop();
    await api.stopMeetingSession();
  };

  const handleCancelMeeting = async () => {
    await streamerRef.current?.stop();
    await api.cancelMeetingSession();
  };

  const handleFileSelected = async (file: File | null) => {
    if (!file) return;
    setUploadError(null);
    setUploading(true);
    try {
      const buf = await file.arrayBuffer();
      const b64 = arrayBufferToBase64(buf);
      const record = await api.transcribeAudioFile(
        file.name,
        b64,
        settings.diarization_mode,
        settings.language
      );
      setSessions((prev) => [record, ...prev.filter((s) => s.id !== record.id)]);
      setSelectedId(record.id);
      if (settings.auto_copy_transcript) {
        await api.copyText(sessionToMarkdown(record));
        setExportNotice("Transcripción lista y copiada automáticamente al portapapeles.");
      } else {
        setExportNotice("Transcripción generada y guardada en tu equipo.");
      }
      window.setTimeout(() => setExportNotice(null), 4000);
    } catch (e) {
      setUploadError(String(e));
    } finally {
      setUploading(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const handleExport = async (session: SessionRecord, format: "md" | "txt" | "srt" | "json") => {
    try {
      const res = await api.exportSessionTranscript(session.id, format);
      // Also trigger direct browser/webview download so the user gets the file right away on Android or Web
      const blob = new Blob([res.content], { type: "text/plain;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${session.title.replace(/[^\w\-]+/g, "_")}.${format}`;
      a.click();
      URL.revokeObjectURL(url);

      setExportNotice(`Guardado en ${res.path}`);
      window.setTimeout(() => setExportNotice(null), 4000);
    } catch (e) {
      setUploadError(String(e));
    }
  };

  const handleCopySession = async (session: SessionRecord) => {
    await api.copyText(sessionToMarkdown(session));
    setCopiedId(session.id);
    window.setTimeout(() => setCopiedId((cur) => (cur === session.id ? null : cur)), 1500);
  };

  const handleShareSession = async (session: SessionRecord) => {
    const md = sessionToMarkdown(session);
    if (navigator.share) {
      try {
        await navigator.share({ title: session.title, text: md });
        return;
      } catch {
        // Cancelled
      }
    }
    await handleCopySession(session);
  };

  const commitSpeakerRename = async () => {
    if (!selected || !editingSpeaker) return;
    const trimmed = editingSpeaker.name.trim();
    if (!trimmed) {
      setEditingSpeaker(null);
      return;
    }
    const updated = await api.renameSessionSpeaker(selected.id, editingSpeaker.id, trimmed);
    setSessions((prev) => prev.map((s) => (s.id === updated.id ? updated : s)));
    setEditingSpeaker(null);
  };

  return (
    <>
      <div className="page-header">
        <div>
          <h1>Sesiones, Llamadas y Audios</h1>
          <p>
            Graba llamadas/sesiones en vivo o sube archivos de audio (MP3, WAV, M4A, OGG, FLAC).
            TinyASR detecta hablantes y genera el transcript listo para exportar o resumir con IA.
          </p>
        </div>
        {!isMobile && (
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <span className="stat-label">Atajo reunión</span>
            <span className="kbd">{settings.meeting_shortcut}</span>
          </div>
        )}
      </div>

      {/* Controls: Record Live Session + Upload Audio File */}
      <div className="card">
        <div className="form-grid-2" style={{ gap: 14 }}>
          {/* Live Meeting / Session Recorder */}
          <div className="dictate-stage" style={{ minHeight: 132 }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                <Radio size={15} color={isRecording ? "var(--accent-rec)" : "var(--text-secondary)"} />
                <span className="card-title">Grabar sesión o llamada</span>
              </div>
              {isRecording && (
                <span className="status-chip listening mono" style={{ padding: "3px 9px" }}>
                  <span className="status-dot" />
                  {formatClock(meetingStatus.elapsed_ms)}
                </span>
              )}
            </div>

            {isRecording ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                <div style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
                  {meetingStatus.has_system_audio
                    ? "Capturando Micrófono (Tú) + Audio del sistema (sin bot)"
                    : "Capturando sesión por micrófono (detección multi-hablante)"}
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                  <button className="btn btn-record btn-sm" onClick={() => void handleStopMeeting()}>
                    <Square size={12} fill="currentColor" />
                    Finalizar y transcribir
                  </button>
                  <button className="btn btn-ghost btn-sm" onClick={() => void handleCancelMeeting()}>
                    <X size={13} />
                    Cancelar
                  </button>
                  <div className="waveform-inline" style={{ height: 20 }}>
                    {bars.slice(0, 10).map((v, i) => (
                      <span key={i} style={{ height: `${Math.round(4 + v * 16)}px` }} />
                    ))}
                  </div>
                </div>
              </div>
            ) : (
              <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                <input
                  className="input"
                  placeholder="Título opcional (ej. Daily equipo, Llamada cliente)"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                />
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
                  <button
                    className="btn btn-record btn-sm"
                    disabled={isProcessing || uploading}
                    onClick={() => void handleStartMeeting()}
                  >
                    <Mic size={14} />
                    {isProcessing ? "Transcribiendo sesión..." : "Iniciar sesión"}
                  </button>
                  <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                    {isMobile
                      ? "Micrófono Android"
                      : settings.capture_system_audio
                        ? "Mic + Audio sistema"
                        : "Solo micrófono"}
                  </span>
                </div>
              </div>
            )}
          </div>

          {/* Upload Audio File */}
          <div className="dictate-stage" style={{ minHeight: 132 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
              <FileAudio size={15} color="var(--text-secondary)" />
              <span className="card-title">Subir archivo de audio</span>
            </div>
            <p className="card-subtitle">
              Decodificación nativa en Rust (sin FFmpeg): WAV, MP3, M4A, OGG, FLAC. Funciona igual en
              Windows 11, Android, macOS y Linux.
            </p>
            <div>
              <input
                ref={fileInputRef}
                type="file"
                accept="audio/*,.mp3,.wav,.m4a,.ogg,.flac,.mp4"
                style={{ display: "none" }}
                onChange={(e) => void handleFileSelected(e.target.files?.[0] ?? null)}
              />
              <button
                className="btn btn-primary btn-sm"
                disabled={uploading || isRecording || isProcessing}
                onClick={() => fileInputRef.current?.click()}
              >
                <Upload size={14} />
                {uploading ? "Transcribiendo y detectando hablantes..." : "Seleccionar audio..."}
              </button>
            </div>
          </div>
        </div>

        {/* Audio Source & Device Selectors (Entrada / Salida / Ambos) + Diarization + Auto-copy */}
        <div style={{ marginTop: 16, paddingTop: 14, borderTop: "1px solid var(--border-subtle)" }}>
          {!isMobile && (
            <>
              <div className="setting-row" style={{ paddingTop: 0 }}>
                <div className="setting-meta">
                  <h3>Fuente de audio para sesiones</h3>
                  <p>
                    Elige si quieres escuchar tu micrófono, el audio que sale del equipo (llamadas,
                    videos, webinars) o ambos en pistas separadas.
                  </p>
                </div>
                <div className="segmented">
                  {(
                    [
                      ["both", "Ambos (Mic + Salida)"],
                      ["mic_only", "Solo Micrófono"],
                      ["system_only", "Solo Salida"],
                    ] as Array<[SessionAudioSource, string]>
                  ).map(([src, label]) => (
                    <button
                      key={src}
                      className={settings.session_audio_source === src ? "active" : ""}
                      onClick={() =>
                        onUpdateSettings({
                          session_audio_source: src,
                          capture_system_audio: src !== "mic_only",
                        })
                      }
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="form-grid-2" style={{ padding: "10px 0 14px", borderBottom: "1px solid var(--border-subtle)" }}>
                <div>
                  <label className="stat-label">Entrada (Micrófono)</label>
                  <select
                    className="select"
                    style={{ marginTop: 4 }}
                    disabled={settings.session_audio_source === "system_only"}
                    value={settings.microphone ?? ""}
                    onChange={(e) => onUpdateSettings({ microphone: e.target.value || null })}
                  >
                    <option value="">Micrófono predeterminado</option>
                    {inputDevices.map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name} {d.is_default ? "(Predeterminado)" : ""}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="stat-label">Salida del equipo (Altavoces / Audífonos / Loopback)</label>
                  <select
                    className="select"
                    style={{ marginTop: 4 }}
                    disabled={settings.session_audio_source === "mic_only"}
                    value={settings.system_audio_device ?? ""}
                    onChange={(e) =>
                      onUpdateSettings({ system_audio_device: e.target.value || null })
                    }
                  >
                    <option value="">Salida predeterminada del sistema</option>
                    {outputDevices.map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name} {d.is_default ? "(Predeterminado)" : ""}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            </>
          )}

          <div className="setting-row" style={{ paddingTop: isMobile ? 0 : 12 }}>
            <div className="setting-meta">
              <h3>Motor de detección de hablantes (Diarización)</h3>
              <p>{DIARIZATION_LABELS[settings.diarization_mode].desc}</p>
            </div>
            <div className="segmented">
              {(
                [
                  ["neural_local", "1. Neural"],
                  ["lightweight_acoustic", "2. Ligero"],
                  ["external_api", "3. API"],
                ] as Array<[DiarizationMode, string]>
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  className={settings.diarization_mode === mode ? "active" : ""}
                  onClick={() => onUpdateSettings({ diarization_mode: mode })}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {settings.diarization_mode === "neural_local" && !neuralInstalled && (
            <div className="banner-notice" style={{ marginTop: 10 }}>
              <span>
                Para usar la <strong>Opción 1 (Neural Local)</strong>, descarga el modelo de embeddings
                de voz <strong>WeSpeaker ResNet34 ONNX</strong> (25.3 MB). Mientras tanto se usa
                automáticamente el respaldo acústico local.
              </span>
              <button
                className="btn btn-sm btn-primary"
                onClick={() => onDownloadModel("speaker_embed")}
              >
                <Download size={13} />
                Descargar WeSpeaker (25 MB)
              </button>
            </div>
          )}

          <div className="setting-row" style={{ paddingBottom: 0 }}>
            <div className="setting-meta">
              <h3>Copiar automáticamente la transcripción al terminar</h3>
              <p>
                Si está activo, copia el transcript al portapapeles apenas termina (funciona en
                dictados y sesiones).
              </p>
            </div>
            <button
              className={`toggle ${settings.auto_copy_transcript ? "on" : ""}`}
              aria-label="Copiar transcripción automáticamente"
              onClick={() =>
                onUpdateSettings({ auto_copy_transcript: !settings.auto_copy_transcript })
              }
            />
          </div>
        </div>

        {(uploadError || exportNotice || (meetingStatus.state === "error" && meetingStatus.message)) && (
          <div
            style={{
              marginTop: 12,
              fontSize: 12.5,
              color: uploadError || meetingStatus.state === "error" ? "var(--accent-rec)" : "var(--accent-ready)",
            }}
          >
            {uploadError || (meetingStatus.state === "error" ? meetingStatus.message : exportNotice)}
          </div>
        )}
      </div>

      {/* Sessions List + Selected Transcript Viewer */}
      {sessions.length === 0 ? (
        <div className="card" style={{ textAlign: "center", padding: "34px 20px" }}>
          <Users size={22} color="var(--text-muted)" style={{ marginBottom: 8 }} />
          <div className="card-title">Sin sesiones ni audios transcritos todavía</div>
          <p className="card-subtitle" style={{ marginTop: 6 }}>
            Pulsa <strong>Iniciar sesión</strong> (o tu atajo <span className="kbd">{settings.meeting_shortcut}</span>) o sube un archivo MP3/WAV/M4A para generar tu primer transcript con hablantes.
          </p>
        </div>
      ) : (
        <div className="sessions-layout">
          {/* Session selector list */}
          <div className="card" style={{ padding: 12 }}>
            <div className="stat-label" style={{ padding: "4px 6px 10px" }}>
              Transcripciones ({sessions.length})
            </div>
            <div className="row-list" style={{ gap: 6 }}>
              {sessions.map((s) => (
                <button
                  key={s.id}
                  className={`session-list-btn ${selected?.id === s.id ? "active" : ""}`}
                  onClick={() => setSelectedId(s.id)}
                >
                  <div style={{ fontWeight: 600, fontSize: 13, textAlign: "left" }}>{s.title}</div>
                  <div className="lang-chips" style={{ marginTop: 4 }}>
                    <span className="tag mono">{s.language.toUpperCase()}</span>
                    <span className="tag mono">{formatClock(s.duration_ms)}</span>
                    <span className="tag mono">{s.speakers.length} spk</span>
                    {s.analyses && s.analyses.length > 0 && (
                      <span className="tag installed mono">IA · {s.analyses.length}</span>
                    )}
                  </div>
                </button>
              ))}
            </div>
          </div>

          {/* Active Transcript Detail */}
          {selected && (
            <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
              <div className="card-header" style={{ marginBottom: 0, flexWrap: "wrap" }}>
                <div>
                  <div className="card-title" style={{ fontSize: 16 }}>
                    {selected.title}
                  </div>
                  <div className="card-subtitle">
                    {formatClock(selected.duration_ms)} · {selected.word_count} palabras ·{" "}
                    {selected.source === "audio_file"
                      ? `Archivo (${selected.file_name ?? "audio"})`
                      : "Sesión en vivo"}
                  </div>
                </div>

                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button className="btn btn-sm" onClick={() => void handleCopySession(selected)}>
                    {copiedId === selected.id ? (
                      <Check size={13} color="var(--accent-ready)" />
                    ) : (
                      <Copy size={13} />
                    )}
                    {copiedId === selected.id ? "Copiado" : "Copiar MD"}
                  </button>
                  {isMobile && (
                    <button className="btn btn-sm" onClick={() => void handleShareSession(selected)}>
                      <Share2 size={13} />
                    </button>
                  )}
                  <button
                    className="btn btn-sm btn-danger"
                    title="Eliminar sesión"
                    onClick={async () => {
                      await api.deleteSession(selected.id);
                      const next = sessions.filter((x) => x.id !== selected.id);
                      setSessions(next);
                      setSelectedId(next[0]?.id ?? null);
                    }}
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>

              {selected.diarization_note && (
                <div className="tag" style={{ width: "fit-content", fontSize: 11.5 }}>
                  {selected.diarization_note}
                </div>
              )}

              {/* Editable Speaker Badges */}
              <div>
                <div className="stat-label" style={{ marginBottom: 6 }}>
                  Hablantes detectados (haz clic en cualquiera para renombrarlo):
                </div>
                <div className="lang-chips">
                  {selected.speakers.map((spk) =>
                    editingSpeaker?.id === spk.id ? (
                      <div key={spk.id} style={{ display: "flex", gap: 4, alignItems: "center" }}>
                        <input
                          className="input"
                          style={{ width: 130, padding: "4px 8px", fontSize: 12 }}
                          autoFocus
                          value={editingSpeaker.name}
                          onChange={(e) =>
                            setEditingSpeaker({ id: spk.id, name: e.target.value })
                          }
                          onKeyDown={(e) => {
                            if (e.key === "Enter") void commitSpeakerRename();
                            if (e.key === "Escape") setEditingSpeaker(null);
                          }}
                        />
                        <button
                          className="btn btn-sm btn-primary"
                          onClick={() => void commitSpeakerRename()}
                        >
                          <Check size={12} />
                        </button>
                      </div>
                    ) : (
                      <button
                        key={spk.id}
                        className="btn btn-sm"
                        style={{ gap: 6 }}
                        onClick={() => setEditingSpeaker({ id: spk.id, name: spk.name })}
                      >
                        <span
                          style={{
                            width: 8,
                            height: 8,
                            borderRadius: "50%",
                            background: spk.color,
                          }}
                        />
                        {spk.name}
                        <Pencil size={11} style={{ opacity: 0.6 }} />
                      </button>
                    )
                  )}
                </div>
              </div>

              {/* Export Bar */}
              <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                <span className="stat-label" style={{ marginRight: 4 }}>
                  Generar archivo:
                </span>
                {(["md", "txt", "srt", "json"] as const).map((fmt) => (
                  <button
                    key={fmt}
                    className="btn btn-sm"
                    onClick={() => void handleExport(selected, fmt)}
                  >
                    <FileText size={12} />.{fmt.toUpperCase()}
                  </button>
                ))}
              </div>

              {/* AI Processing Studio */}
              <div
                className="dictate-stage"
                style={{
                  minHeight: "auto",
                  gap: 12,
                  padding: 14,
                  borderColor: "var(--border-strong)",
                }}
              >
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    flexWrap: "wrap",
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                    <Sparkles size={15} style={{ color: "var(--accent-teal)" }} />
                    <span className="card-title">Procesar transcript con IA</span>
                  </div>

                  <div className="segmented">
                    {(
                      [
                        ["embedded_local", "IA Local (GGUF)"],
                        ["ollama", "Ollama"],
                        ["open_ai_compatible", "API externa"],
                      ] as Array<[LlmProvider, string]>
                    ).map(([prov, label]) => (
                      <button
                        key={prov}
                        className={aiProvider === prov ? "active" : ""}
                        onClick={() => {
                          setAiProvider(prov);
                          setAiError(null);
                        }}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                {/* Provider Readiness Hint */}
                {aiProvider === "embedded_local" && !hasInstalledLocalLlm && (
                  <div className="banner-notice" style={{ margin: 0 }}>
                    <span>
                      Para procesar 100% offline sin instalar nada externo, descarga{" "}
                      <strong>Qwen 2.5 (0.5B o 1.5B)</strong> o <strong>Llama 3.2 (1B)</strong> en
                      Modelos → IA Local (GGUF). Mientras tanto puedes usar{" "}
                      <strong>Copiar con prompt listo</strong>.
                    </span>
                    <button className="btn btn-sm btn-primary" onClick={onOpenLocalLlmCatalog}>
                      <Download size={13} />
                      Descargar modelo IA
                    </button>
                  </div>
                )}

                {aiProvider === "embedded_local" && activeLocalLlm && (
                  <div style={{ fontSize: 12, color: "var(--text-secondary)" }}>
                    Modelo local activo:{" "}
                    <strong className="mono">{activeLocalLlm.model.name}</strong> (100% offline ·
                    Map-Reduce automático para sesiones largas)
                  </div>
                )}

                {aiProvider === "open_ai_compatible" && !settings.llm.api_key && (
                  <div className="banner-notice" style={{ margin: 0 }}>
                    <span>
                      Configura tu endpoint y API key (OpenAI, Gemini, Groq, DeepSeek u OpenRouter)
                      en la pestaña <strong>Limpieza</strong>.
                    </span>
                    <button className="btn btn-sm" onClick={onOpenPipelineSettings}>
                      Configurar API
                    </button>
                  </div>
                )}

                {/* Template Chips */}
                <div className="lang-chips">
                  {aiTemplates.map((tpl) => (
                    <button
                      key={tpl.id}
                      className={`btn btn-sm ${selectedTemplateId === tpl.id ? "btn-primary" : ""}`}
                      onClick={() => {
                        setSelectedTemplateId(tpl.id);
                        setAiError(null);
                      }}
                    >
                      {tpl.name}
                    </button>
                  ))}
                </div>

                {activeTemplate && (
                  <div className="card-subtitle" style={{ marginTop: -4 }}>
                    {activeTemplate.description}
                  </div>
                )}

                {/* Custom prompt / Q&A + Run & Copy Ready Prompt */}
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  <input
                    className="input"
                    style={{ flex: 1, minWidth: 210 }}
                    placeholder={
                      selectedTemplateId === "custom"
                        ? "Pregunta algo sobre esta sesión o da una instrucción..."
                        : "Instrucción extra opcional (ej. enfócate en fechas y responsables)..."
                    }
                    value={customPrompt}
                    onChange={(e) => setCustomPrompt(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !processingAi) void handleRunAi();
                    }}
                  />
                  <button
                    className="btn btn-primary btn-sm"
                    disabled={processingAi}
                    onClick={() => void handleRunAi()}
                  >
                    <Sparkles size={13} />
                    {processingAi ? "Procesando con IA..." : "Procesar con IA"}
                  </button>
                  <button
                    className="btn btn-sm"
                    title="Copia la plantilla + el transcript completo para pegarlo directo en Gemini, ChatGPT o Claude sin configurar nada"
                    onClick={() => void handleCopyReadyPrompt()}
                  >
                    {copiedPrompt ? (
                      <Check size={13} color="var(--accent-ready)" />
                    ) : (
                      <Copy size={13} />
                    )}
                    {copiedPrompt ? "Prompt copiado" : "Copiar con prompt listo"}
                  </button>
                </div>

                {aiError && (
                  <div style={{ fontSize: 12.5, color: "var(--accent-rec)" }}>{aiError}</div>
                )}

                {/* Saved AI Analyses */}
                {selected.analyses && selected.analyses.length > 0 && (
                  <div style={{ display: "flex", flexDirection: "column", gap: 10, marginTop: 4 }}>
                    <div className="stat-label">
                      Resultados generados ({selected.analyses.length}) — incluidos al exportar .MD
                    </div>
                    {selected.analyses.map((analysis) => (
                      <div
                        key={analysis.id}
                        style={{
                          padding: 12,
                          borderRadius: 10,
                          border: "1px solid var(--border-subtle)",
                          background: "var(--bg-surface)",
                          display: "flex",
                          flexDirection: "column",
                          gap: 8,
                        }}
                      >
                        <div
                          style={{
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "space-between",
                            gap: 8,
                            flexWrap: "wrap",
                          }}
                        >
                          <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                            <strong style={{ fontSize: 13 }}>{analysis.template_name}</strong>
                            <span className="tag mono" style={{ fontSize: 10.5 }}>
                              {analysis.provider_label}
                            </span>
                            <span className="tag mono" style={{ fontSize: 10.5 }}>
                              {analysis.model_name}
                            </span>
                          </div>
                          <div style={{ display: "flex", gap: 4 }}>
                            <button
                              className="btn btn-sm btn-ghost"
                              onClick={() => void handleCopyAnalysis(analysis)}
                            >
                              {copiedAnalysisId === analysis.id ? (
                                <Check size={12} color="var(--accent-ready)" />
                              ) : (
                                <Copy size={12} />
                              )}
                              {copiedAnalysisId === analysis.id ? "Copiado" : "Copiar"}
                            </button>
                            <button
                              className="btn btn-sm btn-ghost"
                              title="Eliminar análisis"
                              onClick={() => void handleDeleteAnalysis(analysis.id)}
                            >
                              <Trash2 size={12} />
                            </button>
                          </div>
                        </div>
                        <div
                          style={{
                            whiteSpace: "pre-wrap",
                            fontSize: 13,
                            lineHeight: 1.55,
                            color: "var(--text-primary)",
                            wordBreak: "break-word",
                          }}
                        >
                          {analysis.output_markdown}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* Speaker-Attributed Transcript Timeline */}
              <div className="transcript-timeline">
                {selected.segments.map((seg) => {
                  const color =
                    selected.speakers.find((sp) => sp.id === seg.speaker_id)?.color ?? "#E85D3F";
                  return (
                    <div className="transcript-turn" key={seg.id}>
                      <div className="transcript-turn-head">
                        <span
                          className="speaker-dot-label"
                          style={{ color }}
                        >
                          <span className="dot" style={{ background: color }} />
                          {seg.speaker_name}
                        </span>
                        <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                          {formatSec(seg.start_sec)} – {formatSec(seg.end_sec)}
                        </span>
                      </div>
                      <div className="history-text">{seg.text}</div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </>
  );
}
