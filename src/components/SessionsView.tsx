import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  AudioLines,
  Check,
  ChevronRight,
  Copy,
  Download,
  Mic,
  Pencil,
  Play,
  RefreshCw,
  Search,
  Share2,
  SlidersHorizontal,
  Square,
  Trash2,
  Upload,
  Volume2,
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

function formatSessionDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const now = new Date();
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  const time = d.toLocaleTimeString("es", { hour: "2-digit", minute: "2-digit" });
  if (sameDay) return `Hoy, ${time}`;
  return `${d.toLocaleDateString("es", { day: "numeric", month: "short" })} · ${time}`;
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

function base64ToBlob(base64: string, mimeType: string): Blob {
  const binary = atob(base64);
  const len = binary.length;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new Blob([bytes], { type: mimeType });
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
  const [reading, setReading] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [docTab, setDocTab] = useState<"transcript" | "ai">("transcript");
  const [showAudioConfig, setShowAudioConfig] = useState(false);
  const [showExportMenu, setShowExportMenu] = useState(false);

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
  const [notice, setNotice] = useState<{ text: string; isError?: boolean } | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [editingSpeaker, setEditingSpeaker] = useState<{ id: string; name: string } | null>(null);

  // Original WAV playback & re-transcription state
  const [audioPlayer, setAudioPlayer] = useState<{
    sessionId: string;
    url: string;
    fileName: string;
  } | null>(null);
  const [loadingAudio, setLoadingAudio] = useState(false);
  const [retranscribing, setRetranscribing] = useState(false);

  // AI Workbench state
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

  useEffect(() => {
    return () => {
      if (audioPlayer?.url) URL.revokeObjectURL(audioPlayer.url);
    };
  }, [audioPlayer]);

  const openSession = (id: string, newlyCreated = false) => {
    setSelectedId(id);
    if (newlyCreated) setSearchQuery("");
    if (isMobile) {
      setShowAudioConfig(false);
      setDocTab("transcript");
      setReading(true);
    }
  };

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
        openSession(rec.id, true);
        if (settings.auto_copy_transcript && !isTauriRuntime()) {
          void api.copyText(sessionToMarkdown(rec));
        }
      });
      unlisteners = [u1, u2, u3];
    })();

    return () => {
      unlisteners.forEach((fn) => fn());
    };
  }, [settings.auto_copy_transcript]);

  const filteredSessions = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter(
      (s) =>
        s.title.toLowerCase().includes(q) ||
        s.segments.some(
          (seg) =>
            seg.text.toLowerCase().includes(q) || seg.speaker_name.toLowerCase().includes(q)
        )
    );
  }, [sessions, searchQuery]);

  const neuralInstalled = Boolean(
    catalog?.core.some((c) => c.id === "speaker_embed" && c.installed)
  );
  const hasInstalledLocalLlm = localLlms.some((m) => m.installed);
  const activeLocalLlm =
    localLlms.find((m) => m.active && m.installed) ?? localLlms.find((m) => m.installed) ?? null;

  const selected =
    filteredSessions.find((s) => s.id === selectedId) ?? filteredSessions[0] ?? sessions[0] ?? null;
  const isRecording = meetingStatus.state === "recording";
  const isProcessing = meetingStatus.state === "processing";
  const activeTemplate =
    aiTemplates.find((t) => t.id === selectedTemplateId) ?? aiTemplates[0] ?? null;

  const showTempNotice = (text: string, isError = false) => {
    setNotice({ text, isError });
    window.setTimeout(() => setNotice((cur) => (cur?.text === text ? null : cur)), 4000);
  };

  const handleStartMeeting = async () => {
    setNotice(null);
    try {
      // On Android, startMeetingSession runs native foreground SessionRecorderService directly to WAV;
      // on desktop, it captures via native CPAL + WASAPI loopback.
      await api.startMeetingSession(newTitle.trim() || undefined);
      setNewTitle("");
      setShowAudioConfig(false);
    } catch (e) {
      showTempNotice(String(e), true);
    }
  };

  const handleStopMeeting = async () => {
    await api.stopMeetingSession();
  };

  const handleCancelMeeting = async () => {
    await api.cancelMeetingSession();
  };

  const handleLoadAudio = async (session: SessionRecord) => {
    if (audioPlayer?.sessionId === session.id) return;
    setLoadingAudio(true);
    setNotice(null);
    try {
      const payload = await api.getSessionAudio(session.id);
      const blob = base64ToBlob(payload.base64, payload.mime_type || "audio/wav");
      const url = URL.createObjectURL(blob);
      setAudioPlayer({ sessionId: session.id, url, fileName: payload.file_name });
    } catch (e) {
      showTempNotice(String(e), true);
    } finally {
      setLoadingAudio(false);
    }
  };

  const handleDownloadAudio = async (session: SessionRecord) => {
    setNotice(null);
    try {
      let url = audioPlayer?.sessionId === session.id ? audioPlayer.url : null;
      let revokeAfter = false;
      if (!url) {
        const payload = await api.getSessionAudio(session.id);
        const blob = base64ToBlob(payload.base64, payload.mime_type || "audio/wav");
        url = URL.createObjectURL(blob);
        revokeAfter = true;
      }
      const a = document.createElement("a");
      a.href = url;
      a.download = `${session.title.replace(/[^\w\-]+/g, "_")}.wav`;
      a.click();
      if (revokeAfter) URL.revokeObjectURL(url);
      showTempNotice("Audio WAV original descargado.");
    } catch (e) {
      showTempNotice(String(e), true);
    }
  };

  const handleRetranscribe = async (session: SessionRecord) => {
    setRetranscribing(true);
    setNotice(null);
    try {
      const updated = await api.retranscribeSession(
        session.id,
        settings.diarization_mode,
        settings.language
      );
      setSessions((prev) => prev.map((s) => (s.id === updated.id ? updated : s)));
      showTempNotice(`Re-transcripción completada: ${updated.word_count} palabras.`);
    } catch (e) {
      showTempNotice(String(e), true);
    } finally {
      setRetranscribing(false);
    }
  };

  const handleFileSelected = async (file: File | null) => {
    if (!file) return;
    setNotice(null);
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
      openSession(record.id, true);
      setDocTab("transcript");
      if (settings.auto_copy_transcript) {
        await api.copyText(sessionToMarkdown(record));
        showTempNotice("Transcripción lista y copiada al portapapeles.");
      } else {
        showTempNotice("Transcripción guardada localmente.");
      }
    } catch (e) {
      showTempNotice(String(e), true);
    } finally {
      setUploading(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const handleExport = async (session: SessionRecord, format: "md" | "txt" | "srt" | "json") => {
    setShowExportMenu(false);
    try {
      const res = await api.exportSessionTranscript(session.id, format);
      const blob = new Blob([res.content], { type: "text/plain;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${session.title.replace(/[^\w\-]+/g, "_")}.${format}`;
      a.click();
      URL.revokeObjectURL(url);
      showTempNotice(`Exportado en ${res.path}`);
    } catch (e) {
      showTempNotice(String(e), true);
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

  const handleRunAi = async () => {
    if (!selected) return;
    if (selectedTemplateId === "custom" && !customPrompt.trim()) {
      setAiError("Escribe una pregunta o instrucción personalizada.");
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

  return (
    <div className={`sessions-shell ${isMobile ? "mobile-sessions" : ""} ${reading && selected ? "reading" : ""}`}>
      {/* Hidden file input for audio uploads */}
      <input
        ref={fileInputRef}
        type="file"
        accept="audio/*,.mp3,.wav,.m4a,.ogg,.flac,.mp4"
        style={{ display: "none" }}
        onChange={(e) => void handleFileSelected(e.target.files?.[0] ?? null)}
      />

      {/* Active Recording / Processing Tape Strip */}
      {(isRecording || isProcessing) && (
        <div className="recording-tape">
          <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
            <span className={`rec-dot ${isRecording ? "live" : "busy"}`} />
            <span style={{ fontWeight: 500, fontSize: 13 }}>
              {isRecording
                ? `${meetingStatus.title || "Grabando sesión"} · ${formatClock(meetingStatus.elapsed_ms)}`
                : "Transcribiendo y detectando hablantes..."}
            </span>
            {isRecording && (
              <>
                <span className="row-meta">
                  {meetingStatus.has_system_audio ? "Mic + Audio equipo" : "Solo micrófono"}
                </span>
                <div className="waveform-inline" style={{ height: 18 }}>
                  {bars.slice(0, 10).map((v, i) => (
                    <span key={i} style={{ height: `${Math.round(3 + v * 15)}px` }} />
                  ))}
                </div>
              </>
            )}
          </div>

          {isRecording && (
            <div className="row-actions">
              <button className="btn btn-record btn-sm" onClick={() => void handleStopMeeting()}>
                <Square size={11} fill="currentColor" />
                Finalizar
              </button>
              <button className="btn btn-ghost btn-sm" onClick={() => void handleCancelMeeting()}>
                <X size={13} />
                Cancelar
              </button>
            </div>
          )}
        </div>
      )}

      {/* Collapsible Audio & Diarization Drawer */}
      {showAudioConfig && (
        <div className="sessions-drawer">
          <div className="section-bar">
            <span className="section-title">Audio y hablantes</span>
            <button className="btn btn-xs btn-ghost" aria-label="Cerrar configuración" onClick={() => setShowAudioConfig(false)}>
              <X size={17} />
            </button>
          </div>

          <div className="form-grid-2">
            <div>
              <label className="field-label">Título para la próxima grabación (opcional)</label>
              <input
                className="input"
                placeholder="Ej. Reunión semanal, Entrevista..."
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
              />
            </div>

            <div>
              <label className="field-label">Detección de hablantes</label>
              <div className="segmented">
                {(
                  [
                    ["neural_local", "Neural"],
                    ["lightweight_acoustic", "Ligero"],
                    ["external_api", "API"],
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
          </div>

          {!isMobile && (
            <div className="form-grid-2">
              <div>
                <label className="field-label">Fuente de audio</label>
                <div className="segmented">
                  {(
                    [
                      ["both", "Mic + Salida"],
                      ["mic_only", "Solo Mic"],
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

              <div className="form-grid-2">
                <div>
                  <label className="field-label">Entrada (Mic)</label>
                  <select
                    className="select"
                    disabled={settings.session_audio_source === "system_only"}
                    value={settings.microphone ?? ""}
                    onChange={(e) => onUpdateSettings({ microphone: e.target.value || null })}
                  >
                    <option value="">Predeterminado</option>
                    {inputDevices.map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Salida (Loopback)</label>
                  <select
                    className="select"
                    disabled={settings.session_audio_source === "mic_only"}
                    value={settings.system_audio_device ?? ""}
                    onChange={(e) =>
                      onUpdateSettings({ system_audio_device: e.target.value || null })
                    }
                  >
                    <option value="">Predeterminada</option>
                    {outputDevices.map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            </div>
          )}

          {settings.diarization_mode === "neural_local" && !neuralInstalled && (
            <div className="inline-strip warn">
              <span>
                Falta el modelo <strong>WeSpeaker ONNX (25 MB)</strong> para diarización neural
                local.
              </span>
              <button
                className="btn btn-xs btn-primary"
                onClick={() => onDownloadModel("speaker_embed")}
              >
                <Download size={12} />
                Descargar WeSpeaker
              </button>
            </div>
          )}
        </div>
      )}

      {/* Main Split Master-Detail Workspace */}
      <div className="sessions-split" key={reading && selected ? "detail" : "list"}>
        {/* Middle Column: Sessions List */}
        <aside className="sessions-rail">
          <div className="session-tools">
            <div className="section-bar">
              <div>
                <div className="session-heading">
                  <AudioLines className="mobile-icon" size={23} />
                  Sesiones
                </div>
                <div className="row-meta" style={{ marginTop: 2 }}>
                  {sessions.length} {sessions.length === 1 ? "grabación" : "grabaciones"}
                </div>
              </div>
              <button
                className={`btn btn-xs ${showAudioConfig ? "btn-active-subtle" : "btn-ghost"}`}
                title="Configurar audio y hablantes"
                disabled={isMobile && (isRecording || isProcessing)}
                aria-expanded={showAudioConfig}
                onClick={() => setShowAudioConfig((v) => !v)}
              >
                <SlidersHorizontal size={13} />
              </button>
            </div>

            <div style={{ position: "relative" }}>
              <Search
                size={13}
                style={{
                  position: "absolute",
                  left: 9,
                  top: "50%",
                  transform: "translateY(-50%)",
                  color: "var(--ink-3)",
                }}
              />
              <input
                className="input"
                style={{ padding: "6px 9px 6px 28px", fontSize: 12.5 }}
                placeholder="Buscar en transcripciones..."
                aria-label="Buscar en transcripciones"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
              />
            </div>

            {isMobile && (notice || meetingStatus.state === "error") && (
              <div role="status" className="inline-strip">{notice?.text || meetingStatus.message}</div>
            )}
            {isMobile && !isRecording && !isProcessing && (
              <div className="session-capture">
                <button
                  className="btn btn-record btn-sm"
                  style={{ flex: 1 }}
                  disabled={isRecording || isProcessing || uploading}
                  onClick={() => void handleStartMeeting()}
                >
                  <Mic size={19} />
                  Grabar
                </button>
                <button
                  className="btn btn-sm"
                  disabled={uploading || isRecording || isProcessing}
                  onClick={() => fileInputRef.current?.click()}
                >
                  <Upload size={17} />
                  {uploading ? "Transcribiendo…" : "Subir audio"}
                </button>
              </div>
            )}
          </div>

          <div className="sessions-rail-list">
            {filteredSessions.length === 0 ? (
              <div className="empty-state">
                <span>{sessions.length === 0 ? "Sin sesiones todavía." : "Sin coincidencias."}</span>
              </div>
            ) : (
              filteredSessions.map((s) => {
                const firstLine = s.segments[0]
                  ? `${s.segments[0].speaker_name}: ${s.segments[0].text}`
                  : "";
                const aiCount = s.analyses?.length ?? 0;
                return (
                  <button
                    key={s.id}
                    className={`session-item ${selected?.id === s.id ? "active" : ""}`}
                    onClick={() => openSession(s.id)}
                  >
                    {isMobile && <ChevronRight className="session-arrow" size={18} />}
                    <div className="session-item-title">{s.title}</div>
                    <div className="session-item-meta">
                      <span>{formatSessionDate(s.created_at)}</span>
                      <span>·</span>
                      <span>{formatClock(s.duration_ms)}</span>
                    </div>
                    {firstLine && (
                      <div
                        style={{
                          fontSize: isMobile ? 14 : 12,
                          color: "var(--ink-2)",
                          lineHeight: 1.4,
                          display: "-webkit-box",
                          WebkitLineClamp: 2,
                          WebkitBoxOrient: "vertical",
                          overflow: "hidden",
                          marginTop: 2,
                        }}
                      >
                        {firstLine}
                      </div>
                    )}
                    <div className="session-item-meta" style={{ marginTop: 3 }}>
                      <span>
                        {s.speakers.length} {s.speakers.length === 1 ? "hablante" : "hablantes"}
                      </span>
                      {aiCount > 0 && (
                        <>
                          <span>·</span>
                          <span style={{ color: "var(--signal-ok)" }}>IA ({aiCount})</span>
                        </>
                      )}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </aside>

        {/* Right Full-Bleed Editorial Document Canvas */}
        <section className="session-doc">
          {isMobile && (
            <button className="btn btn-ghost session-back" onClick={() => {
              setReading(false);
              setShowExportMenu(false);
            }}>
              <ArrowLeft size={18} /> Sesiones
            </button>
          )}
          {/* Desktop Top Action Row inside Document Header */}
          {!selected ? (
            <div className="empty-state" style={{ marginTop: 60 }}>
              <strong>Graba una llamada o sube un archivo de audio</strong>
              <span>
                Soporta MP3, WAV, M4A, OGG y FLAC con detección de hablantes 100% local.
              </span>
              <div style={{ display: "flex", gap: 8, marginTop: 12 }}>
                <button
                  className="btn btn-record"
                  disabled={isRecording || isProcessing || uploading}
                  onClick={() => void handleStartMeeting()}
                >
                  Grabar sesión
                </button>
                <button
                  className="btn"
                  disabled={uploading || isRecording || isProcessing}
                  onClick={() => fileInputRef.current?.click()}
                >
                  <Upload size={13} />
                  {uploading ? "Transcribiendo..." : "Subir audio"}
                </button>
              </div>
            </div>
          ) : (
            <>
              <div className="session-doc-head">
                <div style={{ minWidth: 0, flex: 1 }}>
                  <h1 className="session-doc-title">{selected.title}</h1>
                  <div className="row-meta" style={{ marginTop: 4 }}>
                    <span>{formatSessionDate(selected.created_at)}</span>
                    <span>·</span>
                    <span>{formatClock(selected.duration_ms)}</span>
                    <span>·</span>
                    <span>{selected.word_count} palabras</span>
                    <span>·</span>
                    <span>{selected.language.toUpperCase()}</span>
                    <span>·</span>
                    <span>
                      {selected.speakers.length}{" "}
                      {selected.speakers.length === 1 ? "participante" : "participantes"}
                    </span>
                  </div>
                </div>

                {!isMobile && (
                  <div className="row-actions">
                    <button
                      className="btn btn-sm"
                      disabled={uploading || isRecording || isProcessing}
                      onClick={() => fileInputRef.current?.click()}
                    >
                      <Upload size={13} />
                      {uploading ? "Transcribiendo..." : "Subir audio"}
                    </button>
                    <button
                      className="btn btn-record btn-sm"
                      disabled={isRecording || isProcessing || uploading}
                      onClick={() => void handleStartMeeting()}
                    >
                      <span
                        style={{
                          width: 6,
                          height: 6,
                          borderRadius: "50%",
                          background: "#fff",
                        }}
                      />
                      Grabar
                      <span
                        className="mono"
                        style={{ fontSize: 10, opacity: 0.78, marginLeft: 3 }}
                      >
                        {settings.meeting_shortcut}
                      </span>
                    </button>
                  </div>
                )}
              </div>

              {(notice || (meetingStatus.state === "error" && meetingStatus.message)) && (
                <div
                  className={`inline-strip ${
                    notice?.isError || meetingStatus.state === "error" ? "warn" : ""
                  }`}
                >
                  <span
                    style={{
                      color:
                        notice?.isError || meetingStatus.state === "error"
                          ? "var(--signal-rec)"
                          : "var(--ink-1)",
                    }}
                  >
                    {notice?.text || meetingStatus.message}
                  </span>
                </div>
              )}

              {/* Document Tabs + Inline Actions */}
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                  flexWrap: "wrap",
                  borderBottom: "1px solid var(--line-subtle)",
                }}
              >
                <div className="session-tabs">
                  <button
                    className={`tab-btn ${docTab === "transcript" ? "active" : ""}`}
                    onClick={() => setDocTab("transcript")}
                  >
                    Transcripción
                  </button>
                  <button
                    className={`tab-btn ${docTab === "ai" ? "active" : ""}`}
                    onClick={() => setDocTab("ai")}
                  >
                    Procesar con IA
                    {selected.analyses && selected.analyses.length > 0 && (
                      <span className="tab-count">{selected.analyses.length}</span>
                    )}
                  </button>
                </div>

                <div className="row-actions" style={{ paddingBottom: 6, position: "relative" }}>
                  <button
                    className="btn btn-xs btn-ghost"
                    onClick={() => void handleCopySession(selected)}
                  >
                    {copiedId === selected.id ? (
                      <Check size={12} color="var(--signal-ok)" />
                    ) : (
                      <Copy size={12} />
                    )}
                    {copiedId === selected.id ? "Copiado" : "Copiar"}
                  </button>

                  {isMobile && (
                    <button
                      className="btn btn-xs btn-ghost"
                      aria-label="Compartir sesión"
                      onClick={() => void handleShareSession(selected)}
                    >
                      <Share2 size={12} />
                    </button>
                  )}

                  <div style={{ position: "relative" }}>
                    <button
                      className="btn btn-xs btn-ghost"
                      onClick={() => setShowExportMenu((v) => !v)}
                    >
                      <Download size={12} />
                      Exportar
                    </button>
                    {showExportMenu && (
                      <div
                        style={{
                          position: "absolute",
                          right: 0,
                          top: "calc(100% + 4px)",
                          background: "var(--bg-surface)",
                          border: "1px solid var(--line-strong)",
                          borderRadius: "var(--r-sm)",
                          padding: 4,
                          display: "flex",
                          flexDirection: "column",
                          gap: 2,
                          minWidth: 112,
                          zIndex: 30,
                        }}
                      >
                        {(["md", "txt", "srt", "json"] as const).map((fmt) => (
                          <button
                            key={fmt}
                            className="btn btn-xs btn-ghost"
                            style={{ justifyContent: "flex-start" }}
                            onClick={() => void handleExport(selected, fmt)}
                          >
                            .{fmt.toUpperCase()}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>

                  <button
                    className="btn btn-xs btn-ghost"
                    title="Eliminar sesión"
                    onClick={async () => {
                      await api.deleteSession(selected.id);
                      const next = sessions.filter((x) => x.id !== selected.id);
                      setSessions(next);
                      setReading(false);
                      setSelectedId(next[0]?.id ?? null);
                    }}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>

              {/* TAB 1: Editorial Transcript */}
              {docTab === "transcript" && (
                <>
                  {/* Original Audio Source Bar (WAV playback, download, re-transcribe) */}
                  {selected.audio_file && (
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: 8,
                        flexWrap: "wrap",
                        padding: "10px 0",
                        borderBottom: "1px solid var(--line-subtle)",
                      }}
                    >
                      <Volume2 size={14} style={{ color: "var(--ink-3)", flexShrink: 0 }} />
                      {audioPlayer?.sessionId === selected.id ? (
                        <audio
                          controls
                          autoPlay
                          src={audioPlayer.url}
                          style={{ height: 32, flex: "1 1 200px", minWidth: 160 }}
                        />
                      ) : (
                        <button
                          className="btn btn-xs"
                          disabled={loadingAudio}
                          onClick={() => void handleLoadAudio(selected)}
                        >
                          <Play size={11} />
                          {loadingAudio ? "Cargando audio..." : "Escuchar audio original"}
                        </button>
                      )}
                      <button
                        className="btn btn-xs btn-ghost"
                        title="Descargar archivo WAV original"
                        onClick={() => void handleDownloadAudio(selected)}
                      >
                        <Download size={12} />
                        .WAV
                      </button>
                      <button
                        className="btn btn-xs btn-ghost"
                        disabled={retranscribing}
                        title="Re-transcribir desde el archivo WAV original con el idioma y modelo actual"
                        onClick={() => void handleRetranscribe(selected)}
                      >
                        <RefreshCw size={12} />
                        {retranscribing ? "Transcribiendo..." : "Re-transcribir"}
                      </button>
                    </div>
                  )}

                  {/* Subtle inline speaker renamer */}
                  <div className="speakers-strip">
                    {selected.speakers.map((spk) =>
                      editingSpeaker?.id === spk.id ? (
                        <div
                          key={spk.id}
                          style={{ display: "flex", gap: 4, alignItems: "center" }}
                        >
                          <input
                            className="input"
                            style={{ width: 128, padding: "3px 8px", fontSize: 12 }}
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
                            className="btn btn-xs btn-primary"
                            onClick={() => void commitSpeakerRename()}
                          >
                            <Check size={11} />
                          </button>
                        </div>
                      ) : (
                        <button
                          key={spk.id}
                          className="speaker-btn"
                          title="Clic para renombrar hablante"
                          onClick={() => setEditingSpeaker({ id: spk.id, name: spk.name })}
                        >
                          <span className="speaker-dot" style={{ background: spk.color }} />
                          <span>{spk.name}</span>
                          <Pencil size={10} style={{ opacity: 0.45 }} />
                        </button>
                      )
                    )}
                    {selected.diarization_note && (
                      <span className="row-meta" style={{ marginLeft: 4 }}>
                        {selected.diarization_note}
                      </span>
                    )}
                  </div>

                  {/* Flat Editorial Script */}
                  <div className="script-timeline">
                    {selected.segments.length === 0 ? (
                      <div className="empty-state" style={{ padding: "32px 12px" }}>
                        <strong>No se detectó texto en esta grabación.</strong>
                        <span>
                          {selected.audio_file
                            ? "El audio original (.WAV) está guardado arriba: puedes escucharlo o pulsar Re-transcribir tras cambiar el idioma o modelo."
                            : "Asegúrate de tener un modelo de idioma descargado y el micrófono sin silenciar."}
                        </span>
                      </div>
                    ) : (
                      selected.segments.map((seg) => {
                        const color =
                          selected.speakers.find((sp) => sp.id === seg.speaker_id)?.color ??
                          "var(--ink-2)";
                        return (
                          <div className="script-turn" key={seg.id}>
                            <span className="script-time">{formatSec(seg.start_sec)}</span>
                            <div className="script-body">
                              <span className="script-speaker">
                                <span className="speaker-dot" style={{ background: color }} />
                                {seg.speaker_name}
                              </span>
                              <div className="script-prose">{seg.text}</div>
                            </div>
                          </div>
                        );
                      })
                    )}
                  </div>
                </>
              )}

              {/* TAB 2: AI Processing Workbench */}
              {docTab === "ai" && (
                <div className="ai-workbench">
                  <div className="ai-controls-bar">
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: 10,
                        flexWrap: "wrap",
                      }}
                    >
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

                      {aiProvider === "embedded_local" && activeLocalLlm && (
                        <span className="row-meta">{activeLocalLlm.model.name}</span>
                      )}
                    </div>

                    {aiProvider === "embedded_local" && !hasInstalledLocalLlm && (
                      <div className="inline-strip">
                        <span>
                          Descarga <strong>Qwen 2.5</strong> o <strong>Llama 3.2</strong> para
                          procesar 100% offline, o usa <strong>Copiar prompt</strong>.
                        </span>
                        <button className="btn btn-xs btn-primary" onClick={onOpenLocalLlmCatalog}>
                          Ir a Modelos IA
                        </button>
                      </div>
                    )}

                    {aiProvider === "open_ai_compatible" && !settings.llm.api_key && (
                      <div className="inline-strip">
                        <span>Configura tu endpoint y API key en Ajustes → Limpieza e IA.</span>
                        <button className="btn btn-xs" onClick={onOpenPipelineSettings}>
                          Configurar API
                        </button>
                      </div>
                    )}

                    <div className="chip-row">
                      {aiTemplates.map((tpl) => (
                        <button
                          key={tpl.id}
                          className={`btn btn-sm ${
                            selectedTemplateId === tpl.id ? "btn-primary" : ""
                          }`}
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
                      <div className="row-sub" style={{ fontSize: 12 }}>
                        {activeTemplate.description}
                      </div>
                    )}

                    <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                      <input
                        className="input"
                        style={{ flex: 1, minWidth: 220 }}
                        placeholder={
                          selectedTemplateId === "custom"
                            ? "Haz una pregunta o instrucción sobre esta sesión..."
                            : "Instrucción adicional opcional..."
                        }
                        value={customPrompt}
                        onChange={(e) => setCustomPrompt(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" && !processingAi) void handleRunAi();
                        }}
                      />
                      <button
                        className="btn btn-primary"
                        disabled={processingAi}
                        onClick={() => void handleRunAi()}
                      >
                        {processingAi ? "Procesando..." : "Generar"}
                      </button>
                      <button
                        className="btn"
                        title="Copia plantilla + transcripción para pegarlo directo en Gemini, ChatGPT o Claude"
                        onClick={() => void handleCopyReadyPrompt()}
                      >
                        {copiedPrompt ? (
                          <Check size={13} color="var(--signal-ok)" />
                        ) : (
                          <Copy size={13} />
                        )}
                        {copiedPrompt ? "Copiado" : "Copiar prompt"}
                      </button>
                    </div>

                    {aiError && <div className="dictate-error">{aiError}</div>}
                  </div>

                  {/* Generated AI Analyses (Flat editorial documents) */}
                  {selected.analyses && selected.analyses.length > 0 ? (
                    <div>
                      {selected.analyses.map((analysis) => (
                        <article className="ai-analysis-doc" key={analysis.id}>
                          <div className="section-bar">
                            <div style={{ display: "flex", alignItems: "baseline", gap: 10, flexWrap: "wrap" }}>
                              <strong style={{ fontSize: 14, fontWeight: 600 }}>
                                {analysis.template_name}
                              </strong>
                              <span className="row-meta">
                                {analysis.provider_label} · {analysis.model_name}
                              </span>
                            </div>
                            <div className="row-actions">
                              <button
                                className="btn btn-xs btn-ghost"
                                onClick={() => void handleCopyAnalysis(analysis)}
                              >
                                {copiedAnalysisId === analysis.id ? (
                                  <Check size={12} color="var(--signal-ok)" />
                                ) : (
                                  <Copy size={12} />
                                )}
                                {copiedAnalysisId === analysis.id ? "Copiado" : "Copiar"}
                              </button>
                              <button
                                className="btn btn-xs btn-ghost"
                                title="Eliminar"
                                onClick={() => void handleDeleteAnalysis(analysis.id)}
                              >
                                <Trash2 size={12} />
                              </button>
                            </div>
                          </div>
                          <div className="ai-analysis-prose">{analysis.output_markdown}</div>
                        </article>
                      ))}
                    </div>
                  ) : (
                    <div className="empty-state">
                      <span>Elige una plantilla arriba y pulsa Generar o Copiar prompt.</span>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
}
