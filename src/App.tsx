import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import { version } from "../src-tauri/tauri.conf.json";
import {
  AudioLines,
  Check,
  ChevronDown,
  ClipboardCheck,
  Copy,
  Download,
  Layers,
  Mic,
  Share2,
  SlidersHorizontal,
  Square,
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
import type { SettingsSubTab } from "./components/SettingsView";
import { HistoryView } from "./components/HistoryView";
import { DictationPill, PillOverlay } from "./components/PillOverlay";
import { WebAudioStreamer } from "./lib/webAudioCapture";

const ModelsView = lazy(() =>
  import("./components/ModelsView").then((m) => ({ default: m.ModelsView }))
);
const SessionsView = lazy(() =>
  import("./components/SessionsView").then((m) => ({ default: m.SessionsView }))
);
const SettingsView = lazy(() =>
  import("./components/SettingsView").then((m) => ({ default: m.SettingsView }))
);

type TabId = "dictate" | "sessions" | "models" | "settings";

const DEFAULT_BARS = [0.12, 0.2, 0.3, 0.42, 0.52, 0.62, 0.52, 0.42, 0.3, 0.2, 0.16, 0.12];

export function App() {
  const [hash, setHash] = useState(() => window.location.hash);

  useEffect(() => {
    const onHash = () => setHash(window.location.hash);
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  if (hash === "#/pill") return <PillOverlay />;

  return <MainStudio />;
}

function MainStudio() {
  const [tab, setTab] = useState<TabId>("dictate");
  const [modelsInitialTab, setModelsInitialTab] = useState<ModelsEngineTab | undefined>(undefined);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsSubTab | undefined>(
    undefined
  );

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
  const [showOptions, setShowOptions] = useState(false);

  const webStreamerRef = useRef<WebAudioStreamer | null>(null);
  const mainRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    mainRef.current?.scrollTo({ top: 0 });
    if (tab !== "models") setModelsInitialTab(undefined);
    if (tab !== "settings") setSettingsInitialTab(undefined);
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
    setShowOptions(false);
    if (isMobile) mainRef.current?.scrollTo({ top: 0 });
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

  useEffect(() => {
    if (status.mode !== "overlay" && status.mode !== "keyboard" && status.state === "done" && status.final_text && settings?.auto_copy_transcript) {
      void api.copyText(status.final_text);
      setCopiedLatest(true);
      const t = window.setTimeout(() => setCopiedLatest(false), 1400);
      return () => window.clearTimeout(t);
    }
  }, [status.mode, status.state, status.final_text, settings?.auto_copy_transcript]);

  const installedPacksCount = catalog?.packs.filter((p) => p.installed).length ?? 0;
  const activeHf = hfModels.find((m) => m.active)?.model ?? null;
  const activeEngineLabel =
    settings?.asr_engine === "tiny_asr" || !activeHf
      ? `TinyASR · ${settings?.language === "auto" ? "AUTO" : (settings?.language ?? "es").toUpperCase()}`
      : activeHf.name.split("(")[0].trim();

  const hasReadyAsr =
    settings?.asr_engine === "tiny_asr" ? installedPacksCount > 0 : Boolean(activeHf);

  const navItems: Array<{ id: TabId; label: string; icon: typeof Mic; count?: number }> = [
    { id: "dictate", label: "Dictar", icon: Mic },
    { id: "sessions", label: "Sesiones", icon: AudioLines },
    {
      id: "models",
      label: "Modelos",
      icon: Layers,
      count:
        installedPacksCount +
        hfModels.filter((m) => m.installed).length +
        localLlms.filter((m) => m.installed).length,
    },
    { id: "settings", label: "Ajustes", icon: SlidersHorizontal },
  ];

  return (
    <div className="app-shell">
      {/* Desktop Sidebar */}
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark" aria-hidden="true">
            <span style={{ height: 6 }} />
            <span style={{ height: 13 }} />
            <span style={{ height: 9 }} />
          </div>
          <div>
            <div className="brand-title">Higuaca</div>
            <div className="brand-sub">v{version} · local</div>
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
                <Icon size={15} />
                <span>{item.label}</span>
                {item.count !== undefined && item.count > 0 && (
                  <span className="nav-count">{item.count}</span>
                )}
              </button>
            );
          })}
        </nav>

        <div className="sidebar-footer">
          <div className="shortcut-line">
            <span>Dictar</span>
            <span className="kbd">{settings?.shortcut ?? "Ctrl+Shift+Space"}</span>
          </div>
          <div className="shortcut-line">
            <span>Sesión</span>
            <span className="kbd">{settings?.meeting_shortcut ?? "Ctrl+Shift+M"}</span>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="main-area" ref={mainRef}>
        {tab === "dictate" && settings && (
          <div className={`workspace-narrow dictate-page ${showOptions ? "options-open" : ""}`}>
            {/* Compact Utility Header */}
            <div className="dictate-toolbar">
              <h1 className="mobile-brand"><AudioLines aria-hidden="true" />Higuaca</h1>
              <button
                className="btn options-toggle"
                aria-label="Opciones y estadísticas de dictado"
                aria-expanded={showOptions}
                onClick={() => setShowOptions(!showOptions)}
              >
                <SlidersHorizontal size={19} />
              </button>
              <div className="dictate-toolbar-group">
                <button className="btn btn-sm engine-button" onClick={() => setTab("models")}>
                  <span className={`rec-dot ${hasReadyAsr ? "" : "off"}`} />
                  {activeEngineLabel}
                  <ChevronDown className="mobile-icon" size={16} />
                </button>
                <button
                  className="btn btn-sm btn-ghost"
                  onClick={() => {
                    setSettingsInitialTab("pipeline");
                    setTab("settings");
                  }}
                >
                  <SlidersHorizontal className="mobile-icon" size={16} />
                  {settings.pipeline_mode === "hybrid" ? "Limpieza híbrida" : "Salida directa"}
                </button>
              </div>

              <div className="dictate-toolbar-group">
                <button
                  className={`btn btn-sm ${settings.auto_copy_transcript ? "btn-active-subtle" : "btn-ghost"}`}
                  title="Copiar automáticamente al portapapeles al finalizar"
                  aria-pressed={settings.auto_copy_transcript}
                  onClick={() =>
                    void updateSettings({ auto_copy_transcript: !settings.auto_copy_transcript })
                  }
                >
                  <ClipboardCheck className="mobile-icon" size={16} />
                  Auto-copiar: {settings.auto_copy_transcript ? "Sí" : "No"}
                </button>
                {!isMobile && <span className="kbd desktop-only">{settings.shortcut}</span>}
              </div>
            </div>

            {installedPacksCount === 0 && settings.asr_engine === "tiny_asr" && catalog && (
              <div className="inline-strip warn">
                <span>
                  Descarga un idioma base (<strong>32 MB</strong>) para dictar sin conexión.
                </span>
                <button
                  className="btn btn-sm btn-primary"
                  onClick={() => {
                    setTab("models");
                    void handleDownloadModel("en-es-it-pt");
                  }}
                >
                  <Download size={13} />
                  Descargar Español
                </button>
              </div>
            )}

            {/* Focal Dictation Sheet */}
            <section className={`dictate-sheet ${isListening ? "recording" : ""}`}>
              <div className="dictate-canvas">
                <div className="dictate-state" role="status">
                  {isListening ? "Escuchando" : isProcessing ? "Procesando" : status.state === "error" ? "Error de dictado" : latestText ? "Último dictado" : "Nuevo dictado"}
                  <span className="voice-print" aria-hidden="true">
                    {(isListening ? bars : DEFAULT_BARS).map((level, i) => (
                      <span key={i} style={{ height: 3 + level * 26 }} />
                    ))}
                  </span>
                </div>
                {(isListening || isProcessing) && partial?.full_preview ? (
                  <div className="dictate-text">
                    <span>{partial.committed}</span>
                    {partial.committed && partial.open ? " " : ""}
                    <span>{partial.open}</span>
                    {(partial.committed || partial.open) && partial.tail ? " " : ""}
                    <span className="tail">{partial.tail}</span>
                  </div>
                ) : isListening || isProcessing ? (
                  <div className="dictate-placeholder">{isListening ? "Habla para empezar…" : "Terminando la transcripción…"}</div>
                ) : status.state === "error" && status.message ? (
                  <div className="dictate-error">{status.message}</div>
                ) : latestText ? (
                  <div className="dictate-text">{latestText}</div>
                ) : (
                  <div className="dictate-placeholder">
                    {isMobile
                      ? "Toca Dictar para transcribir sin conexión."
                      : `Mantén ${settings.shortcut} en cualquier app, o pulsa Dictar aquí.`}
                  </div>
                )}
              </div>

              <div className="dictate-bar">
                <div className="dictate-bar-left">
                  {(status.mode === "overlay" || status.mode === "keyboard") && isListening ? (
                    <span className="row-sub">Finaliza o cancela desde {status.mode === "overlay" ? "la pastilla global" : "el teclado de voz"}.</span>
                  ) : isMobile && (isListening || isProcessing) ? (
                    <DictationPill
                      status={status}
                      bars={bars}
                      preview={partial?.full_preview ?? ""}
                      onCancel={cancelManualDictation}
                      onStop={stopManualDictation}
                    />
                  ) : !isListening ? (
                    <button
                      className="btn btn-record"
                      disabled={isProcessing}
                      onClick={() => void startManualDictation()}
                    >
                      <Mic size={14} />
                      {isProcessing ? "Procesando..." : "Dictar"}
                    </button>
                  ) : (
                    <>
                      <button
                        className="btn btn-record"
                        onClick={() => void stopManualDictation()}
                      >
                        <Square size={12} fill="currentColor" />
                        Detener
                      </button>
                      <button
                        className="btn btn-ghost btn-sm"
                        onClick={() => void cancelManualDictation()}
                      >
                        <X size={13} />
                        Cancelar
                      </button>
                      <div className="waveform-inline" aria-hidden="true">
                        {bars.slice(0, 10).map((v, i) => (
                          <span key={i} style={{ height: `${Math.round(4 + v * 17)}px` }} />
                        ))}
                      </div>
                    </>
                  )}
                </div>

                {latestText && !isListening && !isProcessing && status.state !== "error" && (
                  <div className="row-actions">
                    <button className="btn btn-sm" onClick={() => void copyLatest()}>
                      {copiedLatest ? (
                        <Check size={13} color="var(--signal-ok)" />
                      ) : (
                        <Copy size={13} />
                      )}
                      {copiedLatest ? "Copiado" : "Copiar"}
                    </button>
                    {isMobile && (
                      <button className="btn btn-sm" aria-label="Compartir dictado" onClick={() => void shareLatest()}>
                        <Share2 size={13} />
                        Compartir
                      </button>
                    )}
                  </div>
                )}
              </div>
            </section>

            <div className="metrics-line">
              <span>
                <strong>{stats.words_today.toLocaleString()}</strong> palabras hoy
              </span>
              <span>
                <strong>{stats.average_wpm}</strong> pal/min
              </span>
              <span>
                <strong>{stats.estimated_minutes_saved} min</strong> ahorrados
              </span>
              <span>
                <strong>{stats.total_words.toLocaleString()}</strong> totales
              </span>
            </div>

            {/* Integrated Searchable History */}
            <HistoryView
              history={history}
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
          </div>
        )}

        <Suspense fallback={<div className="empty-state">Cargando...</div>}>
          {tab === "sessions" && settings && (
            <div className="workspace-wide">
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
                onOpenPipelineSettings={() => {
                  setSettingsInitialTab("pipeline");
                  setTab("settings");
                }}
              />
            </div>
          )}

          {tab === "models" && settings && (
            <div className="workspace-narrow models-page">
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
            </div>
          )}

          {tab === "settings" && settings && (
            <div className="workspace-narrow settings-page">
              <SettingsView
                settings={settings}
                vocabulary={vocabulary}
                devices={devices}
                outputDevices={outputDevices}
                platform={platform}
                initialTab={settingsInitialTab}
                onUpdate={updateSettings}
                onSaveVocabulary={handleSaveVocabulary}
                onOpenLocalLlmCatalog={() => {
                  setModelsInitialTab("local_llm");
                  setTab("models");
                }}
              />
            </div>
          )}
        </Suspense>
      </main>

      {/* Clean 4-Tab Mobile Bottom Bar */}
      <nav className="mobile-bar" aria-label="Navegación">
        {navItems.map((item) => {
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              className={`mobile-tab ${tab === item.id ? "active" : ""}`}
              aria-current={tab === item.id ? "page" : undefined}
              onClick={() => setTab(item.id)}
            >
              <Icon size={22} />
              <span>{item.label}</span>
            </button>
          );
        })}
      </nav>
    </div>
  );
}
