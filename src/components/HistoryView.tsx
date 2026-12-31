import { useMemo, useState } from "react";
import { Check, Copy, Eye, Search, Share2, Trash2 } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type { HistoryItem } from "../lib/types";

interface HistoryViewProps {
  history: HistoryItem[];
  isMobile: boolean;
  onDelete: (id: string) => void;
  onClearAll: () => void;
}

function formatRelative(iso: string): string {
  const diffMin = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60000));
  if (diffMin < 1) return "ahora";
  if (diffMin < 60) return `hace ${diffMin}m`;
  const diffHr = Math.round(diffMin / 60);
  if (diffHr < 24) return `hace ${diffHr}h`;
  return new Date(iso).toLocaleDateString("es", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function HistoryView({
  history,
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
    <section className="section-block">
      <div className="section-bar">
        <span className="section-title">Historial ({history.length})</span>
        {history.length > 0 && (
          <button className="btn btn-xs btn-danger" aria-label="Vaciar historial" onClick={onClearAll}>
            Vaciar
          </button>
        )}
      </div>

      {history.length > 0 && (
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <div style={{ position: "relative", flex: 1 }}>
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
              placeholder="Buscar en dictados..."
              aria-label="Buscar en dictados"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>

          {languages.length > 1 && (
            <select
              className="select"
              style={{ width: 96, padding: "5px 8px", fontSize: 12.5, flexShrink: 0 }}
              value={langFilter}
              aria-label="Filtrar por idioma"
              onChange={(e) => setLangFilter(e.target.value)}
            >
              <option value="all">Todos</option>
              {languages.map((lang) => (
                <option key={lang} value={lang}>
                  {lang.toUpperCase()}
                </option>
              ))}
            </select>
          )}
        </div>
      )}

      {filtered.length === 0 ? (
        <div className="empty-state" style={{ borderTop: "1px solid var(--line-subtle)" }}>
          <span>{history.length === 0 ? "Aún no hay dictados guardados." : "Sin resultados."}</span>
        </div>
      ) : (
        <div className="hairline-list">
          {filtered.map((item) => {
            const changed = item.raw_text.trim() !== item.final_text.trim();
            const showRaw = Boolean(expandedRaw[item.id]);
            return (
              <div className="hairline-row stacked" key={item.id}>
                <div className="history-text">{item.final_text}</div>

                {showRaw && changed && (
                  <div className="history-raw">
                    <span className="mono" style={{ fontSize: 10.5, color: "var(--ink-3)" }}>
                      RAW:{" "}
                    </span>
                    {item.raw_text}
                  </div>
                )}

                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    flexWrap: "wrap",
                  }}
                >
                  <div className="row-meta">
                    <span>{formatRelative(item.timestamp)}</span>
                    <span>·</span>
                    <span>{item.language.toUpperCase()}</span>
                    <span>·</span>
                    <span>{item.word_count} pal.</span>
                    <span>·</span>
                    <span>{item.wpm} WPM</span>
                    {item.llm_used && (
                      <>
                        <span>·</span>
                        <span style={{ color: "var(--signal-ok)" }}>LLM</span>
                      </>
                    )}
                  </div>

                  <div className="row-actions">
                    {changed && (
                      <button
                        className="btn btn-xs btn-ghost"
                        onClick={() =>
                          setExpandedRaw((prev) => ({ ...prev, [item.id]: !prev[item.id] }))
                        }
                      >
                        <Eye size={12} />
                        {showRaw ? "Ocultar" : "Original"}
                      </button>
                    )}
                    <button
                      className="btn btn-xs btn-ghost"
                      onClick={() => void handleCopy(item)}
                    >
                      {copiedId === item.id ? (
                        <Check size={12} color="var(--signal-ok)" />
                      ) : (
                        <Copy size={12} />
                      )}
                      {copiedId === item.id ? "Copiado" : "Copiar"}
                    </button>
                    {isMobile && (
                      <button
                        className="btn btn-xs btn-ghost"
                        aria-label="Compartir dictado del historial"
                        onClick={() => void handleShare(item)}
                      >
                        <Share2 size={12} />
                      </button>
                    )}
                    <button
                      className="btn btn-xs btn-ghost"
                      title="Eliminar"
                      onClick={() => onDelete(item.id)}
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
