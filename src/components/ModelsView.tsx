import { useMemo, useState } from "react";
import { Check, Download, Search, Sparkles, Trash2 } from "lucide-react";
import type {
  DownloadProgressEvent,
  ModelCatalogOverview,
  Settings,
} from "../lib/types";

interface ModelsViewProps {
  catalog: ModelCatalogOverview | null;
  settings: Settings;
  downloads: Record<string, DownloadProgressEvent>;
  onDownload: (id: string) => void;
  onDelete: (id: string) => void;
  onSelectLanguage: (langCode: string) => void;
}

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(1)} MB`;
}

export function ModelsView({
  catalog,
  settings,
  downloads,
  onDownload,
  onDelete,
  onSelectLanguage,
}: ModelsViewProps) {
  const [query, setQuery] = useState("");
  const [onlyInstalled, setOnlyInstalled] = useState(false);

  const installedLanguages = useMemo(() => {
    if (!catalog) return [];
    return catalog.packs
      .filter((p) => p.installed)
      .flatMap((p) => p.langs);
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
          (l) =>
            l.code.toLowerCase().includes(q) || l.label.toLowerCase().includes(q)
        )
      );
    });
  }, [catalog, query, onlyInstalled]);

  if (!catalog) {
    return (
      <div className="card">
        <p className="card-subtitle">Cargando catálogo de TinyASR...</p>
      </div>
    );
  }

  const tinylidInstalled = catalog.core.some((c) => c.id === "tinylid" && c.installed);

  return (
    <>
      <div className="page-header">
        <div>
          <h1>Idiomas y Modelos TinyASR</h1>
          <p>
            Modelos cuantizados INT4 (~30–38 MB por paquete) que corren 100% en CPU local en
            macOS, Windows, Linux y Android.
          </p>
        </div>
        <div className="tag mono">
          Espacio usado: {formatBytes(catalog.total_installed_bytes)}
        </div>
      </div>

      {/* Active language selector */}
      <div className="card">
        <div className="card-header">
          <div>
            <div className="card-title">Idioma activo de dictado</div>
            <div className="card-subtitle">
              Elige un idioma fijo para máxima velocidad o Auto-Detección usando TinyLID entre tus
              paquetes instalados.
            </div>
          </div>
          <span className="tag installed mono">
            {settings.language === "auto" ? "AUTO (TinyLID)" : settings.language.toUpperCase()}
          </span>
        </div>

        <div className="lang-chips">
          <button
            className={`btn btn-sm ${settings.language === "auto" ? "btn-primary" : ""}`}
            onClick={() => {
              if (!tinylidInstalled) onDownload("tinylid");
              onSelectLanguage("auto");
            }}
          >
            <Sparkles size={13} />
            Auto-detectar (TinyLID)
          </button>

          {installedLanguages.map((lang) => (
            <button
              key={lang.code}
              className={`btn btn-sm ${settings.language === lang.code ? "btn-primary" : ""}`}
              onClick={() => onSelectLanguage(lang.code)}
            >
              {lang.label} <span className="mono" style={{ opacity: 0.7 }}>{lang.code}</span>
            </button>
          ))}

          {installedLanguages.length === 0 && (
            <span className="card-subtitle">
              Descarga abajo el paquete de Español o Inglés para comenzar.
            </span>
          )}
        </div>
      </div>

      {/* Core shared modules */}
      <div className="card">
        <div className="card-header">
          <div>
            <div className="card-title">Módulos base compartidos</div>
            <div className="card-subtitle">
              Detección de voz (Silero VAD), identificación de idioma (TinyLID) y párrafos
              automáticos (TinyPar).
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
                  <div style={{ display: "flex", flexDirection: "column", gap: 4, alignItems: "flex-end" }}>
                    <span className="mono" style={{ fontSize: 11, color: "var(--text-secondary)" }}>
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

      {/* 75 languages catalog */}
      <div className="card">
        <div className="card-header" style={{ flexWrap: "wrap" }}>
          <div>
            <div className="card-title">Paquetes de idiomas ({catalog.packs.length} paquetes · 75 idiomas)</div>
            <div className="card-subtitle">
              Descarga bajo demanda desde HuggingFace (TelegramMessenger/TinyASR) con respaldo automático.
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
                    <div style={{ fontSize: 12, color: "var(--accent-rec)" }}>{prog.error}</div>
                  )}
                </div>

                {isBusy ? (
                  <div style={{ display: "flex", flexDirection: "column", gap: 4, alignItems: "flex-end" }}>
                    <span className="mono" style={{ fontSize: 11, color: "var(--text-secondary)" }}>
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
                        onClick={() => onSelectLanguage(pack.langs[0].code)}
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
                  <button className="btn btn-sm btn-primary" onClick={() => onDownload(pack.id)}>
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
  );
}
