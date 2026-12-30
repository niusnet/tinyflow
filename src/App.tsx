import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import {
  BookOpen,
  Check,
  Clock,
  Copy,
  Download,
  Globe,
  Mic,
  Settings as SettingsIcon,
  Share2,
  Sliders,
  Square,
  Users,
  X,
} from "lucide-react";
import { api, isTauriRuntime, listenEvent } from "./lib/tauriBridge";
import type {
  AsrEngineKind,
  AudioDeviceInfo,
  AudioLevelEvent,
  CustomHfModel,
  DictationStatusEvent,
  DownloadProgressEvent,
  HfModelStatus,
  HistoryItem,
  LocalLlmStatus,
  ModelCatalogOverview,
  PartialTranscriptEvent,
  PlatformInfo,
  Settings,
  UsageStats,
  VocabularyData,
} from "./lib/types";
import type { ModelsEngineTab } from "./components/ModelsView";
import { WebAudioStreamer } from "./lib/webAudioCapture";

const HistoryView = lazy(() =>
  import("./components/HistoryView").then((m) => ({ default: m.HistoryView }))
);
const ModelsView = lazy(() =>
  import("./components/ModelsView").then((m) => ({ default: m.ModelsView }))
);
const PillOverlay = lazy(() =>
  import("./components/PillOverlay").then((m) => ({ default: m.PillOverlay }))
);
const PipelineView = lazy(() =>
  import("./components/PipelineView").then((m) => ({ default: m.PipelineView }))
);
const SessionsView = lazy(() =>
  import("./components/SessionsView").then((m) => ({ default: m.SessionsView }))
);
const SettingsView = lazy(() =>
  import("./components/SettingsView").then((m) => ({ default: m.SettingsView }))
);
const VocabularyView = lazy(() =>
  import("./components/VocabularyView").then((m) => ({ default: m.VocabularyView }))
);

type TabId =
  | "dictate"
  | "sessions"
  | "history"
  | "vocabulary"
  | "pipeline"
  | "models"
  | "settings";

const DEFAULT_BARS = [0.12, 0.2, 0.3, 0.42, 0.52, 0.62, 0.52, 0.42, 0.3, 0.2, 0.16, 0.12];

export function App() {
  const [hash, setHash] = useState(() => window.location.hash);

  useEffect(() => {
    const onHash = () => setHash(window.location.hash);
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  if (hash === "#/pill") {
    return (
      <Suspense fallback={null}>
        <PillOverlay />
      </Suspense>
    );
  }

  return <MainStudio />;
}

function MainStudio() {
  const [tab, setTab] = useState<TabId>("dictate");
  const [platform, setPlatform] = useState<PlatformInfo | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [vocabulary, setVocabulary] = useState<VocabularyData>({ dictionary: [], snippets: [] });
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [stats, setStats] = useState<UsageStats>({
    total_dictations: 0,
    total_words: 0,
    total_duration_ms: 0,
    average_wpm: 0,
    estimated_minutes_saved: 0,
    words_today: 0,
    streak_days: 0,
  });
  const [catalog, setCatalog] = useState<ModelCatalogOverview | null>(null);
  const [hfModels, setHfModels] = useState<HfModelStatus[]>([]);
  const [localLlms, setLocalLlms] = useState<LocalLlmStatus[]>([]);
  const [modelsInitialTab, setModelsInitialTab] = useState<ModelsEngineTab | undefined>(undefined);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [outputDevices, setOutputDevices] = useState<AudioDeviceInfo[]>([]);
  const [downloads, setDownloads] = useState<Record<string, DownloadProgressEvent>>({});

  const [status, setStatus] = useState<DictationStatusEvent>({
    state: "idle",
    mode: "manual",
    language: "es",
    message: null,
    final_text: null,
  });
  const [partial, setPartial] = useState<PartialTranscriptEvent | null>(null);
  const [bars, setBars] = useState<number[]>(DEFAULT_BARS);
  const [latestText, setLatestText] = useState<string>("");
  const [copiedLatest, setCopiedLatest] = useState(false);

  const webStreamerRef = useRef<WebAudioStreamer | null>(null);
  const mainRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    mainRef.current?.scrollTo({ top: 0 });
    if (tab !== "models") {
      setModelsInitialTab(undefined);
    }
  }, [tab]);

  const refreshHistoryAndStats = useCallback(async () => {
    const [h, st] = await Promise.all([api.getHistory(), api.getStats()]);
    setHistory(h);
    setStats(st);
  }, []);

  const refreshCatalog = useCallback(async () => {
    const [cat, hf, llms] = await Promise.all([
      api.listModels(),
      api.listHfModels(),
      api.listLocalLlms(),
    ]);
    setCatalog(cat);
    setHfModels(hf);
    setLocalLlms(llms);
  }, []);

  useEffect(() => {
    let unlisteners: Array<() => void> = [];

    void (async () => {
      const [plat, cfg, vocab, hist, st, cat, hf, llms, devs, outDevs, curStatus] =
        await Promise.all([
          api.getPlatformInfo(),
          api.getSettings(),
          api.getVocabulary(),
          api.getHistory(),
          api.getStats(),
          api.listModels(),
          api.listHfModels(),
          api.listLocalLlms(),
          api.listAudioDevices(),
          api.listOutputAudioDevices(),
          api.getDictationStatus(),
        ]);
      setPlatform(plat);
      setSettings(cfg);
      setVocabulary(vocab);
      setHistory(hist);
      setStats(st);
      setCatalog(cat);
      setHfModels(hf);
      setLocalLlms(llms);
      setDevices(devs);
      setOutputDevices(outDevs);
      setStatus(curStatus);
      if (hist[0]) setLatestText(hist[0].final_text);

      const u1 = await listenEvent<DictationStatusEvent>("dictation-status", (ev) => {
        setStatus(ev);
        if (ev.state === "listening") setPartial(null);
        if (ev.state === "done" && ev.final_text) {
          setLatestText(ev.final_text);
        }
      });
      const u2 = await listenEvent<PartialTranscriptEvent>("dictation-partial", (ev) => {
        setPartial(ev);
      });
      const u3 = await listenEvent<AudioLevelEvent>("audio-level", (ev) => {
        if (ev.bars.length > 0) setBars(ev.bars);
      });
      const u4 = await listenEvent<HistoryItem>("dictation-completed", (item) => {
        setLatestText(item.final_text);
        void refreshHistoryAndStats();
      });
      const u5 = await listenEvent<DownloadProgressEvent>("model-download-progress", (ev) => {
        setDownloads((prev) => ({ ...prev, [ev.id]: ev }));
        if (ev.stage === "done") {
          void refreshCatalog();
        }
      });
      unlisteners = [u1, u2, u3, u4, u5];
    })();

    return () => {
      unlisteners.forEach((fn) => fn());
      void webStreamerRef.current?.stop();
    };
  }, [refreshCatalog, refreshHistoryAndStats]);

  useEffect(() => {
    if (!settings) return;
    document.documentElement.setAttribute("data-theme", settings.theme);
  }, [settings?.theme]);

  const updateSettings = async (patch: Partial<Settings>) => {
    if (!settings) return;
    const next: Settings = { ...settings, ...patch };
    setSettings(next);
    const saved = await api.saveSettings(next);
    setSettings(saved);
  };

  const handleSaveVocabulary = async (next: VocabularyData) => {
    setVocabulary(next);
    await api.saveVocabulary(next);
  };

  const handleDownloadModel = async (id: string) => {
    setDownloads((prev) => ({
      ...prev,
      [id]: {
        id,
        file: id,
        downloaded_bytes: 0,
        total_bytes: null,
        stage: "downloading",
        error: null,
      },
    }));
    try {
      await api.downloadModel(id);
      await refreshCatalog();
    } catch (e) {
      setDownloads((prev) => ({
        ...prev,
        [id]: {
          id,
          file: id,
          downloaded_bytes: 0,
          total_bytes: null,
          stage: "error",
          error: String(e),
        },
      }));
    }
  };

  const handleDeleteModel = async (id: string) => {
    await api.deleteModel(id);
    await refreshCatalog();
  };

  const handleDownloadHfModel = async (model: CustomHfModel) => {
    setDownloads((prev) => ({
      ...prev,
      [model.id]: {
        id: model.id,
        file: model.name,
        downloaded_bytes: 0,
        total_bytes: Math.round(model.size_mb * 1024 * 1024),
        stage: "downloading",
        error: null,
      },
    }));
    try {
      await api.importAndDownloadHfModel(model);
      await refreshCatalog();
    } catch (e) {
      setDownloads((prev) => ({
        ...prev,
        [model.id]: {
          id: model.id,
          file: model.name,
          downloaded_bytes: 0,
          total_bytes: null,
          stage: "error",
          error: String(e),
        },
      }));
    }
  };

  const handleDeleteHfModel = async (id: string) => {
    await api.deleteHfModel(id);
    const [cfg] = await Promise.all([api.getSettings(), refreshCatalog()]);
    setSettings(cfg);
  };

  const handleSelectAsrModel = async (engine: AsrEngineKind, modelId: string | null) => {
    const saved = await api.selectAsrModel(engine, modelId);
    setSettings(saved);
    await refreshCatalog();
  };

  const handleDownloadLocalLlm = async (id: string) => {
    const target = localLlms.find((m) => m.model.id === id);
    setDownloads((prev) => ({
      ...prev,
      [id]: {
        id,
        file: target?.model.name ?? id,
        downloaded_bytes: 0,
        total_bytes: target ? Math.round(target.model.size_mb * 1024 * 1024) : null,
        stage: "downloading",
        error: null,
      },
    }));
    try {
      await api.downloadLocalLlm(id);
      await refreshCatalog();
    } catch (e) {
      setDownloads((prev) => ({
        ...prev,
        [id]: {
          id,
          file: target?.model.name ?? id,
          downloaded_bytes: 0,
          total_bytes: null,
          stage: "error",
          error: String(e),
        },
      }));
    }
  };

  const handleDeleteLocalLlm = async (id: string) => {
    await api.deleteLocalLlm(id);
    const [cfg] = await Promise.all([api.getSettings(), refreshCatalog()]);
    setSettings(cfg);
  };

  const handleSelectLocalLlm = async (id: string) => {
    const saved = await api.selectLocalLlm(id);
    setSettings(saved);
    await refreshCatalog();
  };

  const isMobile = Boolean(platform?.is_mobile);
  const isListening = status.state === "listening";
  const isProcessing = status.state === "processing";

  const startManualDictation = async () => {
    if (isListening || isProcessing) return;
    if (navigator.vibrate) navigator.vibrate(15);

    try {
      if (isMobile && isTauriRuntime()) {
        await api.startPcmDictation(false);
        const streamer = new WebAudioStreamer();
        webStreamerRef.current = streamer;
        await streamer.start("dictation");
      } else {
        await api.startDictation(false);
      }
    } catch (err) {
      await webStreamerRef.current?.stop();
      setStatus({
        state: "error",
        mode: "manual",
        language: settings?.language ?? "es",
        message: String(err),
        final_text: null,
      });
    }
  };

  const stopManualDictation = async () => {
    if (navigator.vibrate) navigator.vibrate(10);
    await webStreamerRef.current?.stop();
    await api.stopDictation();
  };

  const cancelManualDictation = async () => {
    await webStreamerRef.current?.stop();
    await api.cancelDictation();
  };

  const copyLatest = async () => {
    if (!latestText) return;
    await api.copyText(latestText);
    setCopiedLatest(true);
    window.setTimeout(() => setCopiedLatest(false), 1400);
  };

  const shareLatest = async () => {
    if (!latestText) return;
    if (navigator.share) {
      try {
        await navigator.share({ text: latestText });
        return;
      } catch {
        // Dismissed
      }
    }
    await copyLatest();
  };

  // Auto-copy on Android/Web when manual dictation completes and toggle is ON
  useEffect(() => {
    if (status.state === "done" && status.final_text && settings?.auto_copy_transcript) {
      void api.copyText(status.final_text);
      setCopiedLatest(true);
      const t = window.setTimeout(() => setCopiedLatest(false), 1400);
      return () => window.clearTimeout(t);
    }
  }, [status.state, status.final_text, settings?.auto_copy_transcript]);

  const installedPacksCount = catalog?.packs.filter((p) => p.installed).length ?? 0;

  const navItems: Array<{ id: TabId; label: string; icon: typeof Mic; badge?: string }> = [
    { id: "dictate", label: "Dictar", icon: Mic },
    { id: "sessions", label: "Sesiones", icon: Users },
    {
      id: "history",
      label: "Historial",
      icon: Clock,
      badge: history.length > 0 ? String(history.length) : undefined,
    },
    {
      id: "vocabulary",
      label: "Diccionario",
      icon: BookOpen,
      badge: String(vocabulary.dictionary.length + vocabulary.snippets.length),
    },
    { id: "pipeline", label: "Limpieza", icon: Sliders },
    {
      id: "models",
      label: "Idiomas",
      icon: Globe,
      badge: installedPacksCount > 0 ? String(installedPacksCount) : "0",
    },
    { id: "settings", label: "Ajustes", icon: SettingsIcon },
  ];

  return (
    <div className="app-shell">
      {/* Desktop Sidebar */}
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark" aria-hidden="true">
            <span style={{ height: 8 }} />
            <span style={{ height: 15 }} />
            <span style={{ height: 11 }} />
            <span style={{ height: 6 }} />
          </div>
          <div>
            <div className="brand-title">TinyFlow</div>
            <div className="brand-sub">TinyASR · local</div>
          </div>
        </div>

        <nav className="nav-list" aria-label="Navegación principal">
          {navItems.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                className={`nav-item ${tab === item.id ? "active" : ""}`}
                onClick={() => setTab(item.id)}
              >
                <Icon size={16} />
                <span>{item.label}</span>
                {item.badge !== undefined && <span className="nav-badge">{item.badge}</span>}
              </button>
            );
          })}
        </nav>

        <div className="sidebar-footer">
          <div className="hotkey-hint-card">
            <div className="hotkey-hint-row">
              <span>Dictar</span>
              <span className="kbd">{settings?.shortcut ?? "Ctrl+Shift+Space"}</span>
            </div>
            <div className="hotkey-hint-row">
              <span>Reunión</span>
              <span className="kbd">{settings?.meeting_shortcut ?? "Ctrl+Shift+M"}</span>
            </div>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="main-area" ref={mainRef}>
        {!isTauriRuntime() && (
          <div className="banner-notice">
            <span>
              <strong>Vista previa web:</strong> Ejecuta <span className="mono">npm run tauri dev</span>{" "}
              (Windows/macOS/Linux) o <span className="mono">npm run tauri android dev</span> (Android)
              para activar TinyASR nativo, micrófono real y atajos globales.
            </span>
          </div>
        )}

        {installedPacksCount === 0 && catalog && tab !== "models" && (
          <div className="banner-notice">
            <span>
              Aún no has descargado ningún modelo de idioma (~32 MB). Descarga Español o Inglés para
              empezar a dictar offline.
            </span>
            <button
              className="btn btn-sm btn-primary"
              onClick={() => {
                setTab("models");
                void handleDownloadModel("en-es-it-pt");
              }}
            >
              <Download size={13} />
              Descargar Español (32 MB)
            </button>
          </div>
        )}

        {tab === "dictate" && settings && (
          <>
            <div className="page-header">
              <div>
                <h1>Dicta en cualquier lugar</h1>
                <p>
                  {isMobile
                    ? "Voz a texto 100% local en Android con TinyASR. Toca el botón de abajo para dictar o ve a Sesiones para subir audios."
                    : `Mantén pulsado ${settings.shortcut} en cualquier app, habla con naturalidad y suelta para pegar el texto limpio.`}
                </p>
              </div>

              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <button className="btn btn-sm" onClick={() => setTab("models")}>
                  <Globe size={13} />
                  {settings.language === "auto"
                    ? "Auto (TinyLID)"
                    : settings.language.toUpperCase()}
                </button>
                <button className="btn btn-sm" onClick={() => setTab("pipeline")}>
                  <Sliders size={13} />
                  {settings.pipeline_mode === "hybrid" ? "Híbrido" : "Directo"}
                </button>
                <button
                  className={`btn btn-sm ${settings.auto_copy_transcript ? "btn-primary" : ""}`}
                  title="Activar o desactivar copiado automático al portapapeles"
                  onClick={() =>
                    void updateSettings({ auto_copy_transcript: !settings.auto_copy_transcript })
                  }
                >
                  <Copy size={12} />
                  Auto-copiar: {settings.auto_copy_transcript ? "ON" : "OFF"}
                </button>
              </div>
            </div>

            {/* Hero Dictation Pad */}
            <section className="card hero-dictate">
              <div className="hero-top">
                <div
                  className={`status-chip ${
                    isListening ? "listening" : isProcessing ? "processing" : "ready"
                  }`}
                >
                  <span className="status-dot" />
                  {isListening
                    ? "Escuchando en tiempo real..."
                    : isProcessing
                      ? status.message || "Refinando transcripción..."
                      : installedPacksCount > 0
                        ? "Listo · 100% en tu dispositivo"
                        : "Falta descargar un idioma"}
                </div>

                {!isMobile && (
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <span className="stat-label">Atajo global</span>
                    <span className="kbd">{settings.shortcut}</span>
                  </div>
                )}
              </div>

              <div className="dictate-stage">
                {isListening && partial?.full_preview ? (
                  <div className="dictate-live-text">
                    <span>{partial.committed}</span>
                    {partial.committed && partial.open ? " " : ""}
                    <span>{partial.open}</span>
                    {(partial.committed || partial.open) && partial.tail ? " " : ""}
                    <span className="tail">{partial.tail}</span>
                  </div>
                ) : status.state === "error" && status.message ? (
                  <div style={{ color: "var(--accent-rec)", fontSize: 13.5 }}>{status.message}</div>
                ) : latestText ? (
                  <div className="dictate-live-text">{latestText}</div>
                ) : (
                  <div className="dictate-placeholder">
                    {isMobile ? (
                      <>
                        Toca <strong>Dictar prueba</strong> o el botón flotante de abajo para dictar
                        offline. Para grabar una reunión o subir un audio con hablantes, usa la
                        pestaña <strong>Sesiones</strong>.
                      </>
                    ) : (
                      <>
                        Prueba dictar aquí ahora mismo, o cambia a cualquier otra app y usa{" "}
                        <span className="kbd">{settings.shortcut}</span>. Para grabar una llamada o
                        subir un audio con hablantes, usa la pestaña <strong>Sesiones</strong>.
                      </>
                    )}
                  </div>
                )}

                <div className="dictate-controls">
                  <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap", maxWidth: "100%" }}>
                    {!isListening ? (
                      <button
                        className="btn btn-record"
                        disabled={isProcessing}
                        onClick={() => void startManualDictation()}
                      >
                        <Mic size={15} />
                        {isProcessing ? "Procesando..." : "Dictar prueba"}
                      </button>
                    ) : (
                      <>
                        <button
                          className="btn btn-record"
                          onClick={() => void stopManualDictation()}
                        >
                          <Square size={13} fill="currentColor" />
                          Detener y limpiar
                        </button>
                        <button
                          className="btn btn-ghost btn-sm"
                          onClick={() => void cancelManualDictation()}
                        >
                          <X size={14} />
                          Cancelar
                        </button>
                      </>
                    )}

                    {isListening && (
                      <div className="waveform-inline" aria-hidden="true">
                        {bars.map((v, i) => (
                          <span key={i} style={{ height: `${Math.round(5 + v * 21)}px` }} />
                        ))}
                      </div>
                    )}
                  </div>

                  {latestText && !isListening && (
                    <div style={{ display: "flex", gap: 6 }}>
                      <button className="btn btn-sm" onClick={() => void copyLatest()}>
                        {copiedLatest ? (
                          <Check size={13} color="var(--accent-ready)" />
                        ) : (
                          <Copy size={13} />
                        )}
                        {copiedLatest ? "Copiado" : "Copiar"}
                      </button>
                      {isMobile && (
                        <button className="btn btn-sm" onClick={() => void shareLatest()}>
                          <Share2 size={13} />
                          Compartir
                        </button>
                      )}
                    </div>
                  )}
                </div>
              </div>
            </section>

            {/* Compact Stats Strip */}
            <div className="stats-strip">
              <div className="stat-tile">
                <span className="stat-label">Palabras dictadas</span>
                <span className="stat-value">{stats.total_words.toLocaleString()}</span>
                <span className="stat-sub">{stats.words_today} hoy</span>
              </div>
              <div className="stat-tile">
                <span className="stat-label">Velocidad media</span>
                <span className="stat-value">{stats.average_wpm} WPM</span>
                <span className="stat-sub">Tiempo real local</span>
              </div>
              <div className="stat-tile">
                <span className="stat-label">Tiempo ahorrado</span>
                <span className="stat-value">{stats.estimated_minutes_saved} min</span>
                <span className="stat-sub">{stats.total_dictations} sesiones</span>
              </div>
              <div className="stat-tile">
                <span className="stat-label">Idiomas instalados</span>
                <span className="stat-value">{installedPacksCount}</span>
                <span className="stat-sub">De 75 disponibles</span>
              </div>
            </div>

            {history.length > 0 && (
              <div className="card">
                <div className="card-header">
                  <div>
                    <div className="card-title">Dictados recientes</div>
                    <div className="card-subtitle">Últimas transcripciones guardadas localmente.</div>
                  </div>
                  <button className="btn btn-sm btn-ghost" onClick={() => setTab("history")}>
                    Ver todo →
                  </button>
                </div>
                <div className="row-list">
                  {history.slice(0, 3).map((item) => (
                    <div className="model-row" key={item.id}>
                      <div className="model-info">
                        <div style={{ fontSize: 13.5, lineHeight: 1.45 }}>{item.final_text}</div>
                        <div className="lang-chips">
                          <span className="tag mono">{item.language.toUpperCase()}</span>
                          <span className="tag mono">{item.word_count} pal.</span>
                          <span className="tag mono">{item.wpm} WPM</span>
                        </div>
                      </div>
                      <button
                        className="btn btn-sm btn-ghost"
                        onClick={() => void api.copyText(item.final_text)}
                      >
                        <Copy size={13} />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </>
        )}

        <Suspense fallback={<div className="empty-state">Cargando vista...</div>}>
          {tab === "sessions" && settings && (
            <SessionsView
              settings={settings}
              catalog={catalog}
              localLlms={localLlms}
              inputDevices={devices}
              outputDevices={outputDevices}
              isMobile={isMobile}
              onUpdateSettings={(p) => void updateSettings(p)}
              onDownloadModel={(id) => void handleDownloadModel(id)}
              onOpenLocalLlmCatalog={() => {
                setModelsInitialTab("local_llm");
                setTab("models");
              }}
              onOpenPipelineSettings={() => setTab("pipeline")}
            />
          )}

          {tab === "history" && (
            <HistoryView
              history={history}
              stats={stats}
              isMobile={isMobile}
              onDelete={async (id) => {
                await api.deleteHistoryItem(id);
                await refreshHistoryAndStats();
              }}
              onClearAll={async () => {
                await api.clearHistory();
                await refreshHistoryAndStats();
              }}
            />
          )}

          {tab === "vocabulary" && (
            <VocabularyView vocabulary={vocabulary} onSave={handleSaveVocabulary} />
          )}

          {tab === "pipeline" && settings && (
            <PipelineView settings={settings} onUpdate={updateSettings} />
          )}

          {tab === "models" && settings && (
            <ModelsView
              catalog={catalog}
              hfModels={hfModels}
              localLlms={localLlms}
              settings={settings}
              downloads={downloads}
              initialTab={modelsInitialTab}
              onDownload={handleDownloadModel}
              onDelete={handleDeleteModel}
              onDownloadHfModel={handleDownloadHfModel}
              onDeleteHfModel={handleDeleteHfModel}
              onDownloadLocalLlm={handleDownloadLocalLlm}
              onDeleteLocalLlm={handleDeleteLocalLlm}
              onSelectLocalLlm={handleSelectLocalLlm}
              onSelectAsrModel={handleSelectAsrModel}
              onSelectLanguage={(code) => void updateSettings({ language: code })}
            />
          )}

          {tab === "settings" && settings && (
            <SettingsView
              settings={settings}
              devices={devices}
              outputDevices={outputDevices}
              platform={platform}
              onUpdate={updateSettings}
            />
          )}
        </Suspense>
      </main>

      {/* Android / Mobile Floating Voice Pill */}
      <div className="mobile-fab-pill">
        <div className="mobile-fab-inner">
          {isListening ? (
            <>
              <div className="pill-wave" style={{ height: 22 }}>
                {bars.slice(0, 8).map((v, i) => (
                  <span key={i} style={{ height: `${Math.round(4 + v * 18)}px` }} />
                ))}
              </div>
              <div className="pill-body">
                <div className="pill-caption">
                  {partial?.full_preview || "Escuchando..."}
                </div>
              </div>
              <button
                className="btn btn-record btn-sm"
                onClick={() => void stopManualDictation()}
              >
                <Square size={12} fill="currentColor" />
                Listo
              </button>
            </>
          ) : (
            <>
              <div className="pill-body">
                <div className="pill-caption" style={{ fontSize: 12.5 }}>
                  TinyASR · {(settings?.language ?? "es").toUpperCase()}
                </div>
                <div className="pill-sub">Toca para dictar offline</div>
              </div>
              <button
                className="btn btn-record btn-sm"
                disabled={isProcessing}
                onClick={() => void startManualDictation()}
              >
                <Mic size={14} />
                {isProcessing ? "..." : "Dictar"}
              </button>
            </>
          )}
        </div>
      </div>

      {/* Android / Mobile Bottom Navigation */}
      <nav className="mobile-bar" aria-label="Navegación móvil">
        {(
          [
            ["dictate", "Dictar", Mic],
            ["sessions", "Sesiones", Users],
            ["history", "Historial", Clock],
            ["pipeline", "Limpieza", Sliders],
            ["models", "Idiomas", Globe],
            ["settings", "Ajustes", SettingsIcon],
          ] as Array<[TabId, string, typeof Mic]>
        ).map(([id, label, Icon]) => (
          <button
            key={id}
            className={`mobile-tab ${tab === id ? "active" : ""}`}
            onClick={() => setTab(id)}
          >
            <Icon size={17} />
            <span>{label}</span>
          </button>
        ))}
      </nav>
    </div>
  );
}
