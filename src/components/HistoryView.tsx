import { useMemo, useState } from "react";
import { Check, Copy, Eye, Search, Share2, Trash2 } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type { HistoryItem, UsageStats } from "../lib/types";

interface HistoryViewProps {
  history: HistoryItem[];
  stats: UsageStats;
  isMobile: boolean;
  onDelete: (id: string) => void;
  onClearAll: () => void;
}

function formatRelative(iso: string): string {
  const diffMin = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60000));
  if (diffMin < 1) return "Hace un momento";
  if (diffMin < 60) return `Hace ${diffMin} min`;
  const diffHr = Math.round(diffMin / 60);
  if (diffHr < 24) return `Hace ${diffHr} h`;
  return new Date(iso).toLocaleDateString("es", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

export function HistoryView({
  history,
  stats,
  isMobile,
  onDelete,
  onClearAll,
}: HistoryViewProps) {
  const [query, setQuery] = useState("");
  const [langFilter, setLangFilter] = useState("all");
  const [expandedRaw, setExpandedRaw] = useState<Record<string, boolean>>({});
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const languages = useMemo(() => {
    const set = new Set(history.map((h) => h.language));
    return Array.from(set).sort();
  }, [history]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return history.filter((item) => {
      if (langFilter !== "all" && item.language !== langFilter) return false;
      if (!q) return true;
      return (
        item.final_text.toLowerCase().includes(q) ||
        item.raw_text.toLowerCase().includes(q)
      );
    });
  }, [history, query, langFilter]);

  const handleCopy = async (item: HistoryItem) => {
    await api.copyText(item.final_text);
    setCopiedId(item.id);
    window.setTimeout(() => setCopiedId((cur) => (cur === item.id ? null : cur)), 1400);
  };

  const handleShare = async (item: HistoryItem) => {
    if (navigator.share) {
      try {
        await navigator.share({ text: item.final_text });
        return;
      } catch {
        // User cancelled share sheet
      }
    }
    await handleCopy(item);
  };

  return (
    <>
      <div className="page-header">
        <div>
          <h1>Historial y Estadísticas</h1>
          <p>Todos tus dictados se guardan localmente en tu dispositivo. Nada se sube a la nube.</p>
        </div>
        {history.length > 0 && (
          <button className="btn btn-sm btn-danger" onClick={onClearAll}>
            <Trash2 size={13} />
            Vaciar historial
          </button>
        )}
      </div>

      <div className="stats-strip">
        <div className="stat-tile">
          <span className="stat-label">Palabras dictadas</span>
          <span className="stat-value">{stats.total_words.toLocaleString()}</span>
          <span className="stat-sub">{stats.words_today} hoy</span>
        </div>
        <div className="stat-tile">
          <span className="stat-label">Velocidad media</span>
          <span className="stat-value">{stats.average_wpm} WPM</span>
          <span className="stat-sub">vs ~40 WPM tecleando</span>
        </div>
        <div className="stat-tile">
          <span className="stat-label">Tiempo ahorrado</span>
          <span className="stat-value">{stats.estimated_minutes_saved} min</span>
          <span className="stat-sub">{stats.total_dictations} dictados</span>
        </div>
        <div className="stat-tile">
          <span className="stat-label">Racha activa</span>
          <span className="stat-value">{stats.streak_days} d</span>
          <span className="stat-sub">100% privado local</span>
        </div>
      </div>

      <div style={{ display: "flex", gap: 10, flexWrap: "wrap", alignItems: "center" }}>
        <div style={{ position: "relative", flex: 1, minWidth: 220 }}>
          <Search
            size={14}
            style={{
              position: "absolute",
              left: 11,
              top: "50%",
              transform: "translateY(-50%)",
              color: "var(--text-muted)",
            }}
          />
          <input
            className="input"
            style={{ paddingLeft: 32 }}
            placeholder="Buscar en tu historial de dictados..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>

        <select
          className="select"
          style={{ width: 150 }}
          value={langFilter}
          onChange={(e) => setLangFilter(e.target.value)}
        >
          <option value="all">Todos los idiomas</option>
          {languages.map((lang) => (
            <option key={lang} value={lang}>
              {lang.toUpperCase()}
            </option>
          ))}
        </select>
      </div>

      {filtered.length === 0 ? (
        <div className="card" style={{ textAlign: "center", padding: "36px 20px" }}>
          <div className="card-title">Sin dictados todavía</div>
          <p className="card-subtitle" style={{ marginTop: 6 }}>
            Mantén pulsado tu atajo global o usa el botón de micrófono para grabar tu primer dictado.
          </p>
        </div>
      ) : (
        <div className="row-list">
          {filtered.map((item) => {
            const changed = item.raw_text.trim() !== item.final_text.trim();
            const showRaw = Boolean(expandedRaw[item.id]);
            return (
              <div className="history-item" key={item.id}>
                <div className="history-meta">
                  <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                    <span>{formatRelative(item.timestamp)}</span>
                    <span className="tag mono">{item.language.toUpperCase()}</span>
                    <span className="mono">{item.word_count} palabras</span>
                    <span className="mono">{item.wpm} WPM</span>
                    {item.llm_used && <span className="tag installed">LLM</span>}
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                    {changed && (
                      <button
                        className="btn btn-sm btn-ghost"
                        title="Ver texto original de TinyASR"
                        onClick={() =>
                          setExpandedRaw((prev) => ({ ...prev, [item.id]: !prev[item.id] }))
                        }
                      >
                        <Eye size={13} />
                        {showRaw ? "Ocultar original" : "Ver original"}
                      </button>
                    )}
                    <button className="btn btn-sm btn-ghost" onClick={() => void handleCopy(item)}>
                      {copiedId === item.id ? <Check size={13} color="var(--accent-ready)" /> : <Copy size={13} />}
                      {copiedId === item.id ? "Copiado" : "Copiar"}
                    </button>
                    {isMobile && (
                      <button className="btn btn-sm btn-ghost" onClick={() => void handleShare(item)}>
                        <Share2 size={13} />
                      </button>
                    )}
                    <button
                      className="btn btn-sm btn-ghost"
                      title="Eliminar"
                      onClick={() => onDelete(item.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>

                <div className="history-text">{item.final_text}</div>

                {showRaw && changed && (
                  <div className="history-raw">
                    <span className="mono" style={{ fontSize: 10.5, opacity: 0.7 }}>
                      ORIGINAL TINYASR:{" "}
                    </span>
                    {item.raw_text}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </>
  );
}
