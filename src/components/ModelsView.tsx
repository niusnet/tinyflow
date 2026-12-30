import { useMemo, useState } from "react";
import {
  Check,
  Cpu,
  Download,
  ExternalLink,
  Globe,
  Search,
  Sparkles,
  Trash2,
  Zap,
} from "lucide-react";
import { api } from "../lib/tauriBridge";
import type {
  AsrEngineKind,
  CustomHfModel,
  DownloadProgressEvent,
  HfModelStatus,
  HfRepoInspection,
  HfSearchHit,
  LocalLlmStatus,
  ModelCatalogOverview,
  Settings,
} from "../lib/types";

export type ModelsEngineTab = "tiny_asr" | "whisper" | "moonshine" | "hf_hub" | "local_llm";

interface ModelsViewProps {
  catalog: ModelCatalogOverview | null;
  hfModels: HfModelStatus[];
  localLlms: LocalLlmStatus[];
  settings: Settings;
  downloads: Record<string, DownloadProgressEvent>;
  initialTab?: ModelsEngineTab;
  onDownload: (id: string) => void;
  onDelete: (id: string) => void;
  onDownloadHfModel: (model: CustomHfModel) => Promise<void>;
  onDeleteHfModel: (id: string) => Promise<void>;
  onDownloadLocalLlm: (id: string) => Promise<void>;
  onDeleteLocalLlm: (id: string) => Promise<void>;
  onSelectLocalLlm: (id: string) => Promise<void>;
  onSelectAsrModel: (engine: AsrEngineKind, modelId: string | null) => Promise<void>;
  onSelectLanguage: (langCode: string) => void;
}

type EngineTab = ModelsEngineTab;

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(1)} MB`;
}

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function engineDisplayName(engine: AsrEngineKind): string {
  if (engine === "whisper") return "Whisper (Candle Rust)";
  if (engine === "moonshine") return "Moonshine (ONNX Edge)";
  return "TinyASR (INT4 Zipformer)";
}

export function ModelsView({
  catalog,
  hfModels,
  localLlms,
  settings,
  downloads,
  initialTab,
  onDownload,
  onDelete,
  onDownloadHfModel,
  onDeleteHfModel,
  onDownloadLocalLlm,
  onDeleteLocalLlm,
  onSelectLocalLlm,
  onSelectAsrModel,
  onSelectLanguage,
}: ModelsViewProps) {
  const [engineTab, setEngineTab] = useState<EngineTab>(() => {
    if (initialTab) return initialTab;
    return settings.asr_engine === "whisper"
      ? "whisper"
      : settings.asr_engine === "moonshine"
        ? "moonshine"
        : "tiny_asr";
  });
  const [query, setQuery] = useState("");
  const [onlyInstalled, setOnlyInstalled] = useState(false);

  // Hugging Face Hub Explorer state
  const [hfQuery, setHfQuery] = useState("");
  const [hfFilter, setHfFilter] = useState<AsrEngineKind | "all">("all");
  const [hfHits, setHfHits] = useState<HfSearchHit[]>([]);
  const [searchingHf, setSearchingHf] = useState(false);
  const [repoInput, setRepoInput] = useState("");
  const [inspecting, setInspecting] = useState(false);
  const [inspection, setInspection] = useState<HfRepoInspection | null>(null);
  const [hfError, setHfError] = useState<string | null>(null);

  const installedLanguages = useMemo(() => {
    if (!catalog) return [];
    return catalog.packs.filter((p) => p.installed).flatMap((p) => p.langs);
  }, [catalog]);

  const filteredPacks = useMemo(() => {
    if (!catalog) return [];
    const q = query.trim().toLowerCase();
    return catalog.packs.filter((p) => {
      if (onlyInstalled && !p.installed) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.id.toLowerCase().includes(q) ||
        p.langs.some(
          (l) => l.code.toLowerCase().includes(q) || l.label.toLowerCase().includes(q)
        )
      );
    });
  }, [catalog, query, onlyInstalled]);

  const whisperModels = useMemo(
    () => hfModels.filter((m) => m.model.engine === "whisper"),
    [hfModels]
  );
  const moonshineModels = useMemo(
    () => hfModels.filter((m) => m.model.engine === "moonshine"),
    [hfModels]
  );
  const customImportedModels = useMemo(
    () => hfModels.filter((m) => m.model.custom),
    [hfModels]
  );

  const totalHfBytes = useMemo(
    () => hfModels.reduce((acc, m) => acc + (m.installed ? m.size_on_disk_bytes : 0), 0),
    [hfModels]
  );

  const totalLocalLlmBytes = useMemo(
    () => localLlms.reduce((acc, m) => acc + (m.installed ? m.size_on_disk_bytes : 0), 0),
    [localLlms]
  );

  const activeHfModel = useMemo(
    () => hfModels.find((m) => m.active)?.model ?? null,
    [hfModels]
  );

  const handleSearchHf = async () => {
    setSearchingHf(true);
    setHfError(null);
    try {
      const results = await api.searchHuggingFace(
        hfQuery,
        hfFilter === "all" ? null : hfFilter
      );
      setHfHits(results);
    } catch (e) {
      setHfError(e instanceof Error ? e.message : String(e));
    } finally {
      setSearchingHf(false);
    }
  };

  const handleInspectRepo = async (target?: string) => {
    const val = (target ?? repoInput).trim();
    if (!val) return;
    setRepoInput(val);
    setInspecting(true);
    setHfError(null);
    setInspection(null);
    try {
      const res = await api.inspectHuggingFaceRepo(val);
      setInspection(res);
    } catch (e) {
      setHfError(e instanceof Error ? e.message : String(e));
    } finally {
      setInspecting(false);
    }
  };

  const renderHfModelRow = (item: HfModelStatus) => {
    const { model, installed, active, size_on_disk_bytes } = item;
    const prog = downloads[model.id];
    const isBusy = prog && (prog.stage === "downloading" || prog.stage === "extracting");
    const pct =
      prog?.total_bytes && prog.total_bytes > 0
        ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
        : 25;

    return (
      <div className="model-row" key={model.id}>
        <div className="model-info">
          <div className="model-name-line">
            <span className="model-name">{model.name}</span>
            <span className="tag mono">{model.quantization}</span>
            <span className="tag mono">
              {installed && size_on_disk_bytes > 0
                ? formatBytes(size_on_disk_bytes)
                : `${model.size_mb.toFixed(0)} MB`}
            </span>
            {active && (
              <span className="tag installed">
                <Check size={11} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                Activo
              </span>
            )}
            {!active && installed && <span className="tag">Instalado</span>}
            {model.custom && <span className="tag">Hugging Face</span>}
          </div>
          <div className="card-subtitle">{model.description}</div>
          <div className="lang-chips" style={{ marginTop: 4 }}>
            <span className="tag mono" style={{ fontSize: 10.5 }}>
              hf.co/{model.repo_id}
            </span>
            <span className="tag mono" style={{ fontSize: 10.5 }}>
              {model.format.toUpperCase()}
            </span>
          </div>
          {prog?.stage === "error" && prog.error && (
            <div style={{ fontSize: 12, color: "var(--accent-rec)" }}>{prog.error}</div>
          )}
        </div>

        {isBusy ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 4, alignItems: "flex-end" }}>
            <span className="mono" style={{ fontSize: 11, color: "var(--text-secondary)" }}>
              {pct}%
            </span>
            <div className="progress-track">
              <div className="progress-fill" style={{ width: `${pct}%` }} />
            </div>
          </div>
        ) : installed ? (
          <div style={{ display: "flex", gap: 6 }}>
            <button
              className={`btn btn-sm ${active ? "btn-primary" : ""}`}
              onClick={() => void onSelectAsrModel(model.engine, model.id)}
            >
              {active ? "En uso" : "Usar modelo"}
            </button>
            <button
              className="btn btn-sm btn-danger"
              title="Eliminar modelo del disco"
              onClick={() => void onDeleteHfModel(model.id)}
            >
              <Trash2 size={13} />
            </button>
          </div>
        ) : (
          <button
            className="btn btn-sm btn-primary"
            onClick={() => void onDownloadHfModel(model)}
          >
            <Download size={13} />
            Descargar
          </button>
        )}
      </div>
    );
  };

  if (!catalog) {
    return (
      <div className="card">
        <p className="card-subtitle">Cargando catálogo multi-motor...</p>
      </div>
    );
  }

  const tinylidInstalled = catalog.core.some((c) => c.id === "tinylid" && c.installed);

  return (
    <>
      <div className="page-header">
        <div>
          <h1>Modelos e Idiomas (Multi-Motor)</h1>
          <p>
            Al estilo Hex: elige entre <strong>TinyASR</strong>, <strong>Whisper</strong>,{" "}
            <strong>Moonshine</strong> o importa modelos compatibles directamente desde{" "}
            <strong>Hugging Face</strong>. Todo corre 100% local en Rust puro.
          </p>
        </div>
        <div className="tag mono">
          Espacio total:{" "}
          {formatBytes(catalog.total_installed_bytes + totalHfBytes + totalLocalLlmBytes)}
        </div>
      </div>

      {/* Active Engine Banner */}
      <div className="card">
        <div className="card-header" style={{ marginBottom: 12 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <Cpu size={18} style={{ color: "var(--accent-teal)" }} />
            <div>
              <div className="card-title">
                Motor activo: {engineDisplayName(settings.asr_engine)}
              </div>
              <div className="card-subtitle">
                {settings.asr_engine === "tiny_asr"
                  ? `Idioma activo: ${settings.language === "auto" ? "Auto-detección (TinyLID)" : settings.language.toUpperCase()} · Streaming en vivo + 2.ª pasada`
                  : activeHfModel
                    ? `Modelo: ${activeHfModel.name} (${activeHfModel.repo_id}) · Idioma sugerido: ${settings.language.toUpperCase()}`
                    : "Selecciona y descarga un modelo abajo para activarlo."}
              </div>
            </div>
          </div>
          {settings.asr_engine !== "tiny_asr" && (
            <button
              className="btn btn-sm"
              onClick={() => void onSelectAsrModel("tiny_asr", null)}
            >
              Volver a TinyASR
            </button>
          )}
        </div>

        {/* 5-Tab Segmented Switcher */}
        <div className="segmented" style={{ width: "100%", display: "flex", flexWrap: "wrap" }}>
          <button
            className={engineTab === "tiny_asr" ? "active" : ""}
            style={{ flex: 1 }}
            onClick={() => setEngineTab("tiny_asr")}
          >
            <Zap size={13} style={{ verticalAlign: "-2px", marginRight: 5 }} />
            TinyASR (75 idiomas)
          </button>
          <button
            className={engineTab === "whisper" ? "active" : ""}
            style={{ flex: 1 }}
            onClick={() => setEngineTab("whisper")}
          >
            Whisper · HF ({whisperModels.length})
          </button>
          <button
            className={engineTab === "moonshine" ? "active" : ""}
            style={{ flex: 1 }}
            onClick={() => setEngineTab("moonshine")}
          >
            Moonshine · ONNX ({moonshineModels.length})
          </button>
          <button
            className={engineTab === "hf_hub" ? "active" : ""}
            style={{ flex: 1 }}
            onClick={() => setEngineTab("hf_hub")}
          >
            <Globe size={13} style={{ verticalAlign: "-2px", marginRight: 5 }} />
            Hugging Face Hub
          </button>
          <button
            className={engineTab === "local_llm" ? "active" : ""}
            style={{ flex: 1 }}
            onClick={() => setEngineTab("local_llm")}
          >
            <Sparkles size={13} style={{ verticalAlign: "-2px", marginRight: 5 }} />
            IA Local (GGUF) ({localLlms.length})
          </button>
        </div>
      </div>

      {/* ────────────── TAB 1: TinyASR ────────────── */}
      {engineTab === "tiny_asr" && (
        <>
          <div className="card">
            <div className="card-header">
              <div>
                <div className="card-title">Idioma activo de dictado</div>
                <div className="card-subtitle">
                  Elige un idioma fijo para máxima velocidad o Auto-Detección usando TinyLID entre
                  tus paquetes instalados.
                </div>
              </div>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                {settings.asr_engine !== "tiny_asr" && (
                  <button
                    className="btn btn-sm btn-primary"
                    onClick={() => void onSelectAsrModel("tiny_asr", null)}
                  >
                    Activar TinyASR
                  </button>
                )}
                <span className="tag installed mono">
                  {settings.language === "auto"
                    ? "AUTO (TinyLID)"
                    : settings.language.toUpperCase()}
                </span>
              </div>
            </div>

            <div className="lang-chips">
              <button
                className={`btn btn-sm ${settings.language === "auto" ? "btn-primary" : ""}`}
                onClick={() => {
                  if (!tinylidInstalled) onDownload("tinylid");
                  onSelectLanguage("auto");
                  if (settings.asr_engine !== "tiny_asr") {
                    void onSelectAsrModel("tiny_asr", null);
                  }
                }}
              >
                <Sparkles size={13} />
                Auto-detectar (TinyLID)
              </button>

              {installedLanguages.map((lang) => (
                <button
                  key={lang.code}
                  className={`btn btn-sm ${settings.language === lang.code ? "btn-primary" : ""}`}
                  onClick={() => {
                    onSelectLanguage(lang.code);
                    if (settings.asr_engine !== "tiny_asr") {
                      void onSelectAsrModel("tiny_asr", null);
                    }
                  }}
                >
                  {lang.label}{" "}
                  <span className="mono" style={{ opacity: 0.7 }}>
                    {lang.code}
                  </span>
                </button>
              ))}

              {installedLanguages.length === 0 && (
                <span className="card-subtitle">
                  Descarga abajo el paquete de Español o Inglés para comenzar.
                </span>
              )}
            </div>
          </div>

          <div className="card">
            <div className="card-header">
              <div>
                <div className="card-title">Módulos base compartidos</div>
                <div className="card-subtitle">
                  Silero VAD, detección de idioma TinyLID, párrafos TinyPar y diarización neural
                  WeSpeaker ResNet34.
                </div>
              </div>
            </div>

            <div className="model-grid">
              {catalog.core.map((mod) => {
                const prog = downloads[mod.id];
                const isBusy =
                  prog && (prog.stage === "downloading" || prog.stage === "extracting");
                const pct =
                  prog?.total_bytes && prog.total_bytes > 0
                    ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
                    : 40;

                return (
                  <div className="model-row" key={mod.id}>
                    <div className="model-info">
                      <div className="model-name-line">
                        <span className="model-name">{mod.name}</span>
                        <span className="tag mono">{mod.size_mb.toFixed(1)} MB</span>
                        {mod.required && <span className="tag">Requerido</span>}
                        {mod.installed && <span className="tag installed">Instalado</span>}
                      </div>
                      <div className="card-subtitle">{mod.description}</div>
                    </div>

                    {isBusy ? (
                      <div
                        style={{
                          display: "flex",
                          flexDirection: "column",
                          gap: 4,
                          alignItems: "flex-end",
                        }}
                      >
                        <span
                          className="mono"
                          style={{ fontSize: 11, color: "var(--text-secondary)" }}
                        >
                          {prog.stage === "extracting" ? "Descomprimiendo..." : `${pct}%`}
                        </span>
                        <div className="progress-track">
                          <div className="progress-fill" style={{ width: `${pct}%` }} />
                        </div>
                      </div>
                    ) : mod.installed ? (
                      <button
                        className="btn btn-sm btn-ghost"
                        disabled={mod.required}
                        title={mod.required ? "Requerido por TinyASR" : "Eliminar módulo"}
                        onClick={() => onDelete(mod.id)}
                      >
                        <Trash2 size={13} />
                      </button>
                    ) : (
                      <button className="btn btn-sm" onClick={() => onDownload(mod.id)}>
                        <Download size={13} />
                        Descargar
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          <div className="card">
            <div className="card-header" style={{ flexWrap: "wrap" }}>
              <div>
                <div className="card-title">
                  Paquetes TinyASR ({catalog.packs.length} paquetes · 75 idiomas)
                </div>
                <div className="card-subtitle">
                  Descarga bajo demanda desde Hugging Face (TelegramMessenger/TinyASR) con respaldo
                  automático.
                </div>
              </div>
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <div style={{ position: "relative", width: 220 }}>
                  <Search
                    size={14}
                    style={{
                      position: "absolute",
                      left: 10,
                      top: "50%",
                      transform: "translateY(-50%)",
                      color: "var(--text-muted)",
                    }}
                  />
                  <input
                    className="input"
                    style={{ paddingLeft: 30 }}
                    placeholder="Buscar idioma o código..."
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                </div>
                <button
                  className={`btn btn-sm ${onlyInstalled ? "btn-primary" : ""}`}
                  onClick={() => setOnlyInstalled((v) => !v)}
                >
                  Solo instalados
                </button>
              </div>
            </div>

            <div className="model-grid">
              {filteredPacks.map((pack) => {
                const prog = downloads[pack.id];
                const isBusy =
                  prog && (prog.stage === "downloading" || prog.stage === "extracting");
                const pct =
                  prog?.total_bytes && prog.total_bytes > 0
                    ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
                    : 35;

                return (
                  <div className="model-row" key={pack.id}>
                    <div className="model-info">
                      <div className="model-name-line">
                        <span className="model-name">{pack.name}</span>
                        <span className="tag mono">{pack.size_mb.toFixed(1)} MB</span>
                        {pack.installed && (
                          <span className="tag installed">
                            <Check size={11} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                            Listo
                          </span>
                        )}
                      </div>
                      <div className="lang-chips">
                        {pack.langs.map((l) => (
                          <span key={l.code} className="tag" style={{ fontSize: 10.5 }}>
                            {l.label} ({l.code})
                          </span>
                        ))}
                      </div>
                      {prog?.stage === "error" && prog.error && (
                        <div style={{ fontSize: 12, color: "var(--accent-rec)" }}>
                          {prog.error}
                        </div>
                      )}
                    </div>

                    {isBusy ? (
                      <div
                        style={{
                          display: "flex",
                          flexDirection: "column",
                          gap: 4,
                          alignItems: "flex-end",
                        }}
                      >
                        <span
                          className="mono"
                          style={{ fontSize: 11, color: "var(--text-secondary)" }}
                        >
                          {prog.stage === "extracting" ? "Extrayendo .tzf..." : `${pct}%`}
                        </span>
                        <div className="progress-track">
                          <div className="progress-fill" style={{ width: `${pct}%` }} />
                        </div>
                      </div>
                    ) : pack.installed ? (
                      <div style={{ display: "flex", gap: 6 }}>
                        {pack.langs[0] && (
                          <button
                            className="btn btn-sm"
                            onClick={() => {
                              onSelectLanguage(pack.langs[0].code);
                              void onSelectAsrModel("tiny_asr", null);
                            }}
                          >
                            Usar
                          </button>
                        )}
                        <button
                          className="btn btn-sm btn-danger"
                          title="Eliminar paquete del disco"
                          onClick={() => onDelete(pack.id)}
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    ) : (
                      <button
                        className="btn btn-sm btn-primary"
                        onClick={() => onDownload(pack.id)}
                      >
                        <Download size={13} />
                        Descargar
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </>
      )}

      {/* ────────────── TAB 2: Whisper (Candle GGUF & Safetensors) ────────────── */}
      {engineTab === "whisper" && (
        <div className="card">
          <div className="card-header">
            <div>
              <div className="card-title">Modelos Whisper desde Hugging Face (99 idiomas)</div>
              <div className="card-subtitle">
                Ejecución 100% local en Rust puro vía <strong>Candle</strong> (cuantizados Q4_0
                GGUF y Safetensors). Funcionan en Windows 11, Android ARM64, macOS y Linux.
              </div>
            </div>
            <button className="btn btn-sm" onClick={() => setEngineTab("hf_hub")}>
              + Importar otro Whisper de HF
            </button>
          </div>
          <div className="model-grid">{whisperModels.map(renderHfModelRow)}</div>
        </div>
      )}

      {/* ────────────── TAB 3: Moonshine (ONNX Edge) ────────────── */}
      {engineTab === "moonshine" && (
        <div className="card">
          <div className="card-header">
            <div>
              <div className="card-title">Modelos Moonshine ONNX (RoPE Edge)</div>
              <div className="card-subtitle">
                Sin relleno fijo de 30s: ideales para comandos cortos y dictado rápido en CPU
                mediante <strong>tract-onnx</strong> en Rust puro.
              </div>
            </div>
            <button className="btn btn-sm" onClick={() => setEngineTab("hf_hub")}>
              + Importar otro Moonshine de HF
            </button>
          </div>
          <div className="model-grid">{moonshineModels.map(renderHfModelRow)}</div>
        </div>
      )}

      {/* ────────────── TAB 4: Hugging Face Hub Explorer & Custom Importer ────────────── */}
      {engineTab === "hf_hub" && (
        <>
          <div className="card">
            <div className="card-header">
              <div>
                <div className="card-title">Importar repositorio directo desde Hugging Face</div>
                <div className="card-subtitle">
                  Pega cualquier <code>usuario/repositorio</code> o URL de{" "}
                  <code>huggingface.co</code> (Whisper GGUF/Safetensors, Moonshine ONNX o packs
                  TinyASR <code>.tzf</code>).
                </div>
              </div>
            </div>

            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <input
                className="input mono"
                style={{ flex: 1, minWidth: 240 }}
                placeholder="Ej: oxide-lab/whisper-base-GGUF o openai/whisper-tiny"
                value={repoInput}
                onChange={(e) => setRepoInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleInspectRepo();
                }}
              />
              <button
                className="btn btn-primary"
                disabled={inspecting || !repoInput.trim()}
                onClick={() => void handleInspectRepo()}
              >
                <Search size={14} />
                {inspecting ? "Inspeccionando..." : "Inspeccionar repo"}
              </button>
            </div>

            <div className="lang-chips" style={{ marginTop: 10 }}>
              {[
                "oxide-lab/whisper-tiny-GGUF",
                "oxide-lab/whisper-small-GGUF",
                "openai/whisper-tiny",
                "onnx-community/moonshine-tiny-ONNX",
                "onnx-community/moonshine-tiny-ko-ONNX",
              ].map((sample) => (
                <button
                  key={sample}
                  className="btn btn-sm btn-ghost mono"
                  onClick={() => void handleInspectRepo(sample)}
                >
                  {sample}
                </button>
              ))}
            </div>

            {hfError && (
              <div style={{ marginTop: 10, fontSize: 12.5, color: "var(--accent-rec)" }}>
                {hfError}
              </div>
            )}

            {inspection && (
              <div style={{ marginTop: 14 }}>
                <div className="card-subtitle" style={{ marginBottom: 8 }}>
                  Resultados en <strong className="mono">{inspection.repo_id}</strong>:
                </div>
                {inspection.note && (
                  <div className="card-subtitle" style={{ color: "var(--accent-amber)" }}>
                    {inspection.note}
                  </div>
                )}
                <div className="model-grid">
                  {inspection.candidates.map((cand) => {
                    const prog = downloads[cand.id];
                    const isBusy =
                      prog && (prog.stage === "downloading" || prog.stage === "extracting");
                    const pct =
                      prog?.total_bytes && prog.total_bytes > 0
                        ? Math.min(
                            100,
                            Math.round((prog.downloaded_bytes / prog.total_bytes) * 100)
                          )
                        : 30;
                    const existing = hfModels.find((m) => m.model.id === cand.id);

                    return (
                      <div className="model-row" key={cand.id}>
                        <div className="model-info">
                          <div className="model-name-line">
                            <span className="model-name">{cand.name}</span>
                            <span className="tag mono">{cand.quantization}</span>
                            <span className="tag mono">{cand.size_mb.toFixed(1)} MB</span>
                            <span className="tag">{engineDisplayName(cand.engine)}</span>
                          </div>
                          <div className="card-subtitle">{cand.description}</div>
                        </div>

                        {isBusy ? (
                          <div
                            style={{
                              display: "flex",
                              flexDirection: "column",
                              gap: 4,
                              alignItems: "flex-end",
                            }}
                          >
                            <span className="mono" style={{ fontSize: 11 }}>
                              {pct}%
                            </span>
                            <div className="progress-track">
                              <div className="progress-fill" style={{ width: `${pct}%` }} />
                            </div>
                          </div>
                        ) : existing?.installed ? (
                          <button
                            className="btn btn-sm btn-primary"
                            onClick={() => void onSelectAsrModel(cand.engine, cand.id)}
                          >
                            Usar
                          </button>
                        ) : (
                          <button
                            className="btn btn-sm btn-primary"
                            onClick={async () => {
                              await onDownloadHfModel(cand);
                              await onSelectAsrModel(cand.engine, cand.id);
                            }}
                          >
                            <Download size={13} />
                            Descargar y usar
                          </button>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>

          {/* Live Hugging Face Search */}
          <div className="card">
            <div className="card-header" style={{ flexWrap: "wrap" }}>
              <div>
                <div className="card-title">Explorar Hugging Face Hub (ASR)</div>
                <div className="card-subtitle">
                  Busca modelos públicos de reconocimiento de voz ordenados por descargas y
                  analízalos en 1 clic.
                </div>
              </div>
            </div>

            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 10 }}>
              <input
                className="input"
                style={{ flex: 1, minWidth: 200 }}
                placeholder="Buscar en Hugging Face (ej. whisper-spanish, moonshine, gguf)..."
                value={hfQuery}
                onChange={(e) => setHfQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleSearchHf();
                }}
              />
              <select
                className="select"
                style={{ width: 170 }}
                value={hfFilter}
                onChange={(e) => setHfFilter(e.target.value as AsrEngineKind | "all")}
              >
                <option value="all">Todos los motores</option>
                <option value="whisper">Solo Whisper</option>
                <option value="moonshine">Solo Moonshine</option>
                <option value="tiny_asr">Solo TinyASR</option>
              </select>
              <button
                className="btn btn-primary"
                disabled={searchingHf}
                onClick={() => void handleSearchHf()}
              >
                <Search size={14} />
                {searchingHf ? "Buscando..." : "Buscar en HF"}
              </button>
            </div>

            {hfHits.length > 0 && (
              <div className="model-grid">
                {hfHits.map((hit) => (
                  <div className="model-row" key={hit.repo_id}>
                    <div className="model-info">
                      <div className="model-name-line">
                        <span className="model-name mono">{hit.repo_id}</span>
                        {hit.detected_engine && (
                          <span className="tag installed">
                            {hit.detected_engine.toUpperCase()}
                          </span>
                        )}
                        <span className="tag mono">↓ {formatDownloads(hit.downloads)}</span>
                        <span className="tag mono">♥ {hit.likes}</span>
                      </div>
                      <div className="lang-chips">
                        {hit.tags.slice(0, 4).map((t) => (
                          <span key={t} className="tag" style={{ fontSize: 10 }}>
                            {t}
                          </span>
                        ))}
                      </div>
                    </div>
                    <button
                      className="btn btn-sm"
                      onClick={() => void handleInspectRepo(hit.repo_id)}
                    >
                      <ExternalLink size={12} />
                      Ver archivos
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Custom imported models saved by user */}
          {customImportedModels.length > 0 && (
            <div className="card">
              <div className="card-header">
                <div>
                  <div className="card-title">
                    Mis modelos importados de Hugging Face ({customImportedModels.length})
                  </div>
                </div>
              </div>
              <div className="model-grid">{customImportedModels.map(renderHfModelRow)}</div>
            </div>
          )}
        </>
      )}

      {/* ────────────── TAB 5: IA Local Embebida (GGUF · Candle Rust) ────────────── */}
      {engineTab === "local_llm" && (
        <div className="card">
          <div className="card-header" style={{ flexWrap: "wrap" }}>
            <div>
              <div className="card-title">
                Modelos de IA Local para procesar transcripts (100% offline)
              </div>
              <div className="card-subtitle">
                Ejecución nativa en Rust puro vía <strong>Candle GGUF</strong> (Qwen 2.5 y Llama
                3.2). Sin instalar Ollama ni enviar datos a la nube; funciona en Windows 11,
                Android, macOS y Linux.
              </div>
            </div>
            <span className="tag installed mono">
              {settings.llm.provider === "embedded_local" ? "Proveedor activo" : "Listo para activar"}
            </span>
          </div>

          <div className="model-grid">
            {localLlms.map((item) => {
              const { model, installed, active, size_on_disk_bytes } = item;
              const prog = downloads[model.id];
              const isBusy =
                prog && (prog.stage === "downloading" || prog.stage === "extracting");
              const pct =
                prog?.total_bytes && prog.total_bytes > 0
                  ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
                  : 15;

              return (
                <div className="model-row" key={model.id}>
                  <div className="model-info">
                    <div className="model-name-line">
                      <span className="model-name">{model.name}</span>
                      <span className="tag mono">{model.quantization}</span>
                      <span className="tag mono">
                        {installed && size_on_disk_bytes > 0
                          ? formatBytes(size_on_disk_bytes)
                          : `${model.size_mb.toFixed(0)} MB`}
                      </span>
                      {active && (
                        <span className="tag installed">
                          <Check size={11} style={{ verticalAlign: "-1px", marginRight: 3 }} />
                          Activo para IA
                        </span>
                      )}
                      {!active && installed && <span className="tag">Instalado</span>}
                    </div>
                    <div className="card-subtitle">{model.description}</div>
                    <div className="lang-chips" style={{ marginTop: 4 }}>
                      <span className="tag" style={{ fontSize: 10.5 }}>
                        {model.recommended_for}
                      </span>
                      <span className="tag mono" style={{ fontSize: 10.5 }}>
                        hf.co/{model.repo_id}
                      </span>
                      <span className="tag mono" style={{ fontSize: 10.5 }}>
                        {model.arch.toUpperCase()} · GGUF
                      </span>
                    </div>
                    {prog?.stage === "error" && prog.error && (
                      <div style={{ fontSize: 12, color: "var(--accent-rec)", marginTop: 4 }}>
                        {prog.error}
                      </div>
                    )}
                  </div>

                  {isBusy ? (
                    <div
                      style={{
                        display: "flex",
                        flexDirection: "column",
                        gap: 4,
                        alignItems: "flex-end",
                      }}
                    >
                      <span
                        className="mono"
                        style={{ fontSize: 11, color: "var(--text-secondary)" }}
                      >
                        {pct}%
                      </span>
                      <div className="progress-track">
                        <div className="progress-fill" style={{ width: `${pct}%` }} />
                      </div>
                    </div>
                  ) : installed ? (
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className={`btn btn-sm ${active ? "btn-primary" : ""}`}
                        onClick={() => void onSelectLocalLlm(model.id)}
                      >
                        {active ? "En uso" : "Usar para IA"}
                      </button>
                      <button
                        className="btn btn-sm btn-danger"
                        title="Eliminar modelo local del disco"
                        onClick={() => void onDeleteLocalLlm(model.id)}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  ) : (
                    <button
                      className="btn btn-sm btn-primary"
                      onClick={async () => {
                        await onDownloadLocalLlm(model.id);
                        await onSelectLocalLlm(model.id);
                      }}
                    >
                      <Download size={13} />
                      Descargar
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </>
  );
}
