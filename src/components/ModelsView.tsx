import { useMemo, useState } from "react";
import { Download, ExternalLink, Layers, Search, Trash2 } from "lucide-react";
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

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb.toFixed(1)} MB`;
}

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function engineDisplayName(engine: AsrEngineKind): string {
  if (engine === "whisper") return "Whisper";
  if (engine === "moonshine") return "Moonshine";
  return "TinyASR";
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
  const [engineTab, setEngineTab] = useState<ModelsEngineTab>(() => {
    if (initialTab) return initialTab;
    return settings.asr_engine === "whisper"
      ? "whisper"
      : settings.asr_engine === "moonshine"
        ? "moonshine"
        : "tiny_asr";
  });
  const [query, setQuery] = useState("");
  const [onlyInstalled, setOnlyInstalled] = useState(false);

  // Hugging Face Explorer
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

  const renderProgress = (prog: DownloadProgressEvent, label?: string) => {
    const pct =
      prog.total_bytes && prog.total_bytes > 0
        ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
        : 25;
    return (
      <div style={{ display: "flex", flexDirection: "column", gap: 4, alignItems: "flex-end" }}>
        <span className="row-meta">{label ?? `${pct}%`}</span>
        <div className="progress-track">
          <div className="progress-fill" style={{ width: `${pct}%` }} />
        </div>
      </div>
    );
  };

  const renderHfModelRow = (item: HfModelStatus) => {
    const { model, installed, active, size_on_disk_bytes } = item;
    const prog = downloads[model.id];
    const isBusy = prog && (prog.stage === "downloading" || prog.stage === "extracting");

    return (
      <div className="hairline-row" key={model.id}>
        <div className="row-main">
          <div className="row-title">
            <span>{model.name}</span>
            {active && <span className="status-ok">Activo</span>}
          </div>
          <div className="row-sub">{model.description}</div>
          <div className="row-meta">
            <span>{model.quantization}</span>
            <span>·</span>
            <span>
              {installed && size_on_disk_bytes > 0
                ? formatBytes(size_on_disk_bytes)
                : `${model.size_mb.toFixed(0)} MB`}
            </span>
            <span>·</span>
            <span>{model.repo_id}</span>
          </div>
          {prog?.stage === "error" && prog.error && (
            <div className="dictate-error">{prog.error}</div>
          )}
        </div>

        <div className="row-actions">
          {isBusy ? (
            renderProgress(prog)
          ) : installed ? (
            <>
              <button
                className={`btn btn-sm ${active ? "btn-primary" : ""}`}
                onClick={() => void onSelectAsrModel(model.engine, model.id)}
              >
                {active ? "En uso" : "Usar"}
              </button>
              <button
                className="btn btn-sm btn-ghost"
                title="Eliminar"
                onClick={() => void onDeleteHfModel(model.id)}
              >
                <Trash2 size={13} />
              </button>
            </>
          ) : (
            <button
              className="btn btn-sm"
              onClick={() => void onDownloadHfModel(model)}
            >
              <Download size={13} />
              Descargar
            </button>
          )}
        </div>
      </div>
    );
  };

  if (!catalog) {
    return <div className="empty-state">Cargando catálogo...</div>;
  }

  const tinylidInstalled = catalog.core.some((c) => c.id === "tinylid" && c.installed);
  const totalBytes = catalog.total_installed_bytes + totalHfBytes + totalLocalLlmBytes;
  const tabs: { id: ModelsEngineTab; label: string; count?: number }[] = [
    { id: "tiny_asr", label: "TinyASR", count: catalog.packs.filter((p) => p.installed).length },
    { id: "whisper", label: "Whisper", count: whisperModels.length },
    { id: "moonshine", label: "Moonshine", count: moonshineModels.length },
    { id: "hf_hub", label: "Hugging Face" },
    { id: "local_llm", label: "IA Local (GGUF)", count: localLlms.filter((m) => m.installed).length },
  ];

  return (
    <>
      <div className="view-head">
        <div>
          <h1><Layers className="mobile-icon" size={22} />Modelos</h1>
          <div className="view-head-meta">
            Motor activo: {engineDisplayName(settings.asr_engine)}
            {settings.asr_engine === "tiny_asr"
              ? ` · ${settings.language === "auto" ? "Auto (TinyLID)" : settings.language.toUpperCase()}`
              : activeHfModel
                ? ` · ${activeHfModel.name}`
                : ""}
          </div>
        </div>
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          {settings.asr_engine !== "tiny_asr" && (
            <button
              className="btn btn-xs"
              onClick={() => void onSelectAsrModel("tiny_asr", null)}
            >
              Volver a TinyASR
            </button>
          )}
          <span className="row-meta">{formatBytes(totalBytes)} en disco</span>
        </div>
      </div>

      <label className="model-picker">
        Catálogo
        <select className="select" value={engineTab} onChange={(e) => setEngineTab(e.target.value as ModelsEngineTab)}>
          {tabs.map(({ id, label }) => <option key={id} value={id}>{label}</option>)}
        </select>
      </label>
      <div className="tab-strip">
        {tabs.map(({ id, label, count }) => (
          <button key={id} className={`tab-btn ${engineTab === id ? "active" : ""}`} onClick={() => setEngineTab(id)}>
            {label}
            {count !== undefined && <span className="tab-count">{count}</span>}
          </button>
        ))}
      </div>

      {/* TAB 1: TinyASR */}
      {engineTab === "tiny_asr" && (
        <>
          <section className="section-block language-card">
            <div className="section-bar">
              <span className="section-title">Idioma activo</span>
              {settings.asr_engine !== "tiny_asr" && (
                <button
                  className="btn btn-xs btn-primary"
                  onClick={() => void onSelectAsrModel("tiny_asr", null)}
                >
                  Activar TinyASR
                </button>
              )}
            </div>

            <div className="chip-row">
              <button
                className={`btn btn-sm ${settings.language === "auto" ? "btn-primary" : ""}`}
                aria-pressed={settings.language === "auto"}
                onClick={() => {
                  if (!tinylidInstalled) onDownload("tinylid");
                  onSelectLanguage("auto");
                  if (settings.asr_engine !== "tiny_asr") {
                    void onSelectAsrModel("tiny_asr", null);
                  }
                }}
              >
                Auto (TinyLID)
              </button>
              {installedLanguages.map((lang) => (
                <button
                  key={lang.code}
                  aria-pressed={settings.language === lang.code}
                  className={`btn btn-sm ${settings.language === lang.code ? "btn-primary" : ""}`}
                  onClick={() => {
                    onSelectLanguage(lang.code);
                    if (settings.asr_engine !== "tiny_asr") {
                      void onSelectAsrModel("tiny_asr", null);
                    }
                  }}
                >
                  {lang.label} <span className="mono" style={{ opacity: 0.65 }}>{lang.code}</span>
                </button>
              ))}
              {installedLanguages.length === 0 && (
                <span className="row-sub">Descarga un paquete abajo para comenzar.</span>
              )}
            </div>
          </section>

          <section className={`section-block ${catalog.core.every((m) => !m.required || m.installed) ? "modules-ready" : ""}`}>
            <span className="section-title">Módulos base</span>
            <div className="hairline-list">
              {catalog.core.map((mod) => {
                const prog = downloads[mod.id];
                const isBusy =
                  prog && (prog.stage === "downloading" || prog.stage === "extracting");
                return (
                  <div className="hairline-row" key={mod.id}>
                    <div className="row-main">
                      <div className="row-title">
                        <span>{mod.name}</span>
                        {mod.installed && <span className="status-ok">Instalado</span>}
                      </div>
                      <div className="row-sub">{mod.description}</div>
                      <div className="row-meta">
                        <span>{mod.size_mb.toFixed(1)} MB</span>
                        {mod.required && (
                          <>
                            <span>·</span>
                            <span>Requerido</span>
                          </>
                        )}
                      </div>
                    </div>
                    <div className="row-actions">
                      {isBusy ? (
                        renderProgress(
                          prog,
                          prog.stage === "extracting" ? "Extrayendo..." : undefined
                        )
                      ) : mod.installed ? (
                        <button
                          className="btn btn-sm btn-ghost"
                          disabled={mod.required}
                          title={mod.required ? "Requerido por TinyASR" : "Eliminar"}
                          onClick={() => onDelete(mod.id)}
                        >
                          <Trash2 size={13} />
                        </button>
                      ) : (
                        <button className="btn btn-sm" aria-label={`Descargar ${mod.name}`} onClick={() => onDownload(mod.id)}>
                          <Download size={13} />
                          Descargar
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="section-block">
            <div className="section-bar">
              <span className="section-title">Paquetes de idioma ({catalog.packs.length})</span>
              <div className="pack-filters" style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <div style={{ position: "relative", width: 200 }}>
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
                    style={{ padding: "5px 9px 5px 28px", fontSize: 12.5 }}
                    placeholder="Buscar idioma..."
                    aria-label="Buscar idioma"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                </div>
                <button
                  className={`btn btn-xs ${onlyInstalled ? "btn-primary" : ""}`}
                  aria-pressed={onlyInstalled}
                  onClick={() => setOnlyInstalled((v) => !v)}
                >
                  Instalados
                </button>
              </div>
            </div>

            <div className="hairline-list">
              {filteredPacks.length === 0 && <div className="empty-state" role="status">No hay paquetes que coincidan con estos filtros.</div>}
              {filteredPacks.map((pack) => {
                const prog = downloads[pack.id];
                const isBusy =
                  prog && (prog.stage === "downloading" || prog.stage === "extracting");
                return (
                  <div className="hairline-row" key={pack.id}>
                    <div className="row-main">
                      <div className="row-title">
                        <span>{pack.name}</span>
                        {pack.installed && <span className="status-ok">Listo</span>}
                      </div>
                      <div className="row-meta">
                        <span>{pack.size_mb.toFixed(1)} MB</span>
                        <span>·</span>
                        <span>{pack.langs.map((l) => `${l.label} (${l.code})`).join(", ")}</span>
                      </div>
                      {prog?.stage === "error" && prog.error && (
                        <div className="dictate-error">{prog.error}</div>
                      )}
                    </div>

                    <div className="row-actions">
                      {isBusy ? (
                        renderProgress(
                          prog,
                          prog.stage === "extracting" ? "Extrayendo..." : undefined
                        )
                      ) : pack.installed ? (
                        <>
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
                            className="btn btn-sm btn-ghost"
                            title="Eliminar"
                            aria-label={`Eliminar ${pack.name}`}
                            onClick={() => onDelete(pack.id)}
                          >
                            <Trash2 size={13} />
                          </button>
                        </>
                      ) : (
                        <button className="btn btn-sm" aria-label={`Descargar ${pack.name}`} onClick={() => onDownload(pack.id)}>
                          <Download size={13} />
                          Descargar
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        </>
      )}

      {/* TAB 2: Whisper */}
      {engineTab === "whisper" && (
        <section className="section-block">
          <div className="section-bar">
            <span className="section-title">Whisper · 99 idiomas (Candle Rust)</span>
            <button className="btn btn-xs" onClick={() => setEngineTab("hf_hub")}>
              Importar desde HF
            </button>
          </div>
          <div className="hairline-list">{whisperModels.map(renderHfModelRow)}</div>
        </section>
      )}

      {/* TAB 3: Moonshine */}
      {engineTab === "moonshine" && (
        <section className="section-block">
          <div className="section-bar">
            <span className="section-title">Moonshine · ONNX Edge</span>
            <button className="btn btn-xs" onClick={() => setEngineTab("hf_hub")}>
              Importar desde HF
            </button>
          </div>
          <div className="hairline-list">{moonshineModels.map(renderHfModelRow)}</div>
        </section>
      )}

      {/* TAB 4: Hugging Face Hub */}
      {engineTab === "hf_hub" && (
        <>
          <section className="section-block">
            <span className="section-title">Importar repositorio directo</span>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <input
                className="input mono"
                style={{ flex: 1, minWidth: 230 }}
                placeholder="usuario/repositorio (ej. oxide-lab/whisper-base-GGUF)"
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
                {inspecting ? "Inspeccionando..." : "Inspeccionar"}
              </button>
            </div>

            <div className="chip-row">
              {[
                "oxide-lab/whisper-tiny-GGUF",
                "oxide-lab/whisper-small-GGUF",
                "openai/whisper-tiny",
                "onnx-community/moonshine-tiny-ONNX",
              ].map((sample) => (
                <button
                  key={sample}
                  className="btn btn-xs btn-ghost mono"
                  onClick={() => void handleInspectRepo(sample)}
                >
                  {sample}
                </button>
              ))}
            </div>

            {hfError && <div className="dictate-error">{hfError}</div>}

            {inspection && (
              <div className="hairline-list">
                {inspection.note && (
                  <div className="hairline-row">
                    <span className="row-sub">{inspection.note}</span>
                  </div>
                )}
                {inspection.candidates.map((cand) => {
                  const prog = downloads[cand.id];
                  const isBusy =
                    prog && (prog.stage === "downloading" || prog.stage === "extracting");
                  const existing = hfModels.find((m) => m.model.id === cand.id);
                  return (
                    <div className="hairline-row" key={cand.id}>
                      <div className="row-main">
                        <div className="row-title">{cand.name}</div>
                        <div className="row-meta">
                          <span>{engineDisplayName(cand.engine)}</span>
                          <span>·</span>
                          <span>{cand.quantization}</span>
                          <span>·</span>
                          <span>{cand.size_mb.toFixed(1)} MB</span>
                        </div>
                      </div>
                      <div className="row-actions">
                        {isBusy ? (
                          renderProgress(prog)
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
                            Descargar
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          <section className="section-block">
            <span className="section-title">Buscar en Hugging Face</span>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <input
                className="input"
                style={{ flex: 1, minWidth: 200 }}
                placeholder="whisper-spanish, moonshine, gguf..."
                value={hfQuery}
                onChange={(e) => setHfQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleSearchHf();
                }}
              />
              <select
                className="select"
                style={{ width: 150 }}
                value={hfFilter}
                onChange={(e) => setHfFilter(e.target.value as AsrEngineKind | "all")}
              >
                <option value="all">Todos</option>
                <option value="whisper">Whisper</option>
                <option value="moonshine">Moonshine</option>
                <option value="tiny_asr">TinyASR</option>
              </select>
              <button
                className="btn"
                disabled={searchingHf}
                onClick={() => void handleSearchHf()}
              >
                <Search size={13} />
                {searchingHf ? "Buscando..." : "Buscar"}
              </button>
            </div>

            {hfHits.length > 0 && (
              <div className="hairline-list">
                {hfHits.map((hit) => (
                  <div className="hairline-row" key={hit.repo_id}>
                    <div className="row-main">
                      <div className="row-title mono" style={{ fontSize: 13 }}>
                        {hit.repo_id}
                      </div>
                      <div className="row-meta">
                        {hit.detected_engine && (
                          <>
                            <span>{hit.detected_engine.toUpperCase()}</span>
                            <span>·</span>
                          </>
                        )}
                        <span>↓ {formatDownloads(hit.downloads)}</span>
                        <span>·</span>
                        <span>♥ {hit.likes}</span>
                      </div>
                    </div>
                    <button
                      className="btn btn-xs"
                      onClick={() => void handleInspectRepo(hit.repo_id)}
                    >
                      <ExternalLink size={12} />
                      Inspeccionar
                    </button>
                  </div>
                ))}
              </div>
            )}
          </section>

          {customImportedModels.length > 0 && (
            <section className="section-block">
              <span className="section-title">Importados ({customImportedModels.length})</span>
              <div className="hairline-list">{customImportedModels.map(renderHfModelRow)}</div>
            </section>
          )}
        </>
      )}

      {/* TAB 5: IA Local (GGUF) */}
      {engineTab === "local_llm" && (
        <section className="section-block">
          <div className="section-bar">
            <span className="section-title">Modelos LLM offline (Candle GGUF)</span>
            <span className="row-meta">Sin Ollama · Windows 11, Android, macOS y Linux</span>
          </div>

          <div className="hairline-list">
            {localLlms.map((item) => {
              const { model, installed, active, size_on_disk_bytes } = item;
              const prog = downloads[model.id];
              const isBusy =
                prog && (prog.stage === "downloading" || prog.stage === "extracting");

              return (
                <div className="hairline-row" key={model.id}>
                  <div className="row-main">
                    <div className="row-title">
                      <span>{model.name}</span>
                      {active && <span className="status-ok">Activo</span>}
                    </div>
                    <div className="row-sub">{model.description}</div>
                    <div className="row-meta">
                      <span>{model.quantization}</span>
                      <span>·</span>
                      <span>
                        {installed && size_on_disk_bytes > 0
                          ? formatBytes(size_on_disk_bytes)
                          : `${model.size_mb.toFixed(0)} MB`}
                      </span>
                      <span>·</span>
                      <span>{model.recommended_for}</span>
                      <span>·</span>
                      <span>{model.repo_id}</span>
                    </div>
                    {prog?.stage === "error" && prog.error && (
                      <div className="dictate-error">{prog.error}</div>
                    )}
                  </div>

                  <div className="row-actions">
                    {isBusy ? (
                      renderProgress(prog)
                    ) : installed ? (
                      <>
                        <button
                          className={`btn btn-sm ${active ? "btn-primary" : ""}`}
                          onClick={() => void onSelectLocalLlm(model.id)}
                        >
                          {active ? "En uso" : "Usar"}
                        </button>
                        <button
                          className="btn btn-sm btn-ghost"
                          title="Eliminar"
                          onClick={() => void onDeleteLocalLlm(model.id)}
                        >
                          <Trash2 size={13} />
                        </button>
                      </>
                    ) : (
                      <button
                        className="btn btn-sm"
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
                </div>
              );
            })}
          </div>
        </section>
      )}
    </>
  );
}
