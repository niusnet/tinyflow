import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import type { VocabularyData } from "../lib/types";

interface VocabularyViewProps {
  vocabulary: VocabularyData;
  onSave: (next: VocabularyData) => void;
}

export function VocabularyView({ vocabulary, onSave }: VocabularyViewProps) {
  const [term, setTerm] = useState("");
  const [aliasesRaw, setAliasesRaw] = useState("");
  const [trigger, setTrigger] = useState("");
  const [replacement, setReplacement] = useState("");

  const addTerm = () => {
    const clean = term.trim();
    if (!clean) return;
    const aliases = aliasesRaw
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    onSave({
      ...vocabulary,
      dictionary: [
        { id: crypto.randomUUID(), term: clean, aliases, enabled: true },
        ...vocabulary.dictionary,
      ],
    });
    setTerm("");
    setAliasesRaw("");
  };

  const addSnippet = () => {
    const cleanTrigger = trigger.trim();
    const cleanRepl = replacement.trim();
    if (!cleanTrigger || !cleanRepl) return;
    onSave({
      ...vocabulary,
      snippets: [
        {
          id: crypto.randomUUID(),
          trigger: cleanTrigger,
          replacement: cleanRepl,
          enabled: true,
        },
        ...vocabulary.snippets,
      ],
    });
    setTrigger("");
    setReplacement("");
  };

  return (
    <>
      <section className="section-block">
        <div className="section-bar">
          <span className="section-title">
            Diccionario personal ({vocabulary.dictionary.length})
          </span>
          <span className="row-meta">Ayuda a TinyASR a reconocer nombres y términos propios.</span>
        </div>

        <div className="form-grid-2">
          <input
            className="input"
            placeholder="Término exacto (ej. PostgreSQL)"
            aria-label="Término exacto"
            value={term}
            onChange={(e) => setTerm(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && addTerm()}
          />
          <div style={{ display: "flex", gap: 8 }}>
            <input
              className="input"
              placeholder="Alias (con comas)"
              aria-label="Alias separados por coma"
              value={aliasesRaw}
              onChange={(e) => setAliasesRaw(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && addTerm()}
            />
            <button className="btn btn-primary btn-sm" onClick={addTerm}>
              <Plus size={13} />
              Añadir
            </button>
          </div>
        </div>

        {vocabulary.dictionary.length > 0 && (
          <div className="hairline-list">
            {vocabulary.dictionary.map((entry) => (
              <div className="hairline-row" key={entry.id}>
                <div className="row-main">
                  <div className="row-title">{entry.term}</div>
                  {entry.aliases.length > 0 && (
                    <div className="row-meta">{entry.aliases.join(" · ")}</div>
                  )}
                </div>
                <div className="row-actions">
                  <button
                    className={`toggle ${entry.enabled ? "on" : ""}`}
                    role="switch" aria-checked={entry.enabled} aria-label={`Activar término ${entry.term}`}
                    onClick={() =>
                      onSave({
                        ...vocabulary,
                        dictionary: vocabulary.dictionary.map((d) =>
                          d.id === entry.id ? { ...d, enabled: !d.enabled } : d
                        ),
                      })
                    }
                  />
                  <button
                    className="btn btn-xs btn-ghost"
                    aria-label={`Eliminar término ${entry.term}`}
                    onClick={() =>
                      onSave({
                        ...vocabulary,
                        dictionary: vocabulary.dictionary.filter((d) => d.id !== entry.id),
                      })
                    }
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="section-block">
        <div className="section-bar">
          <span className="section-title">Snippets por voz ({vocabulary.snippets.length})</span>
          <span className="row-meta">Expansión automática de frases</span>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          <input
            className="input"
            placeholder='Frase disparadora (ej. "mi correo")'
            value={trigger}
            onChange={(e) => setTrigger(e.target.value)}
          />
          <textarea
            className="textarea"
            placeholder="Texto expandido..."
            value={replacement}
            onChange={(e) => setReplacement(e.target.value)}
          />
          <div>
            <button className="btn btn-primary btn-sm" onClick={addSnippet}>
              <Plus size={13} />
              Guardar snippet
            </button>
          </div>
        </div>

        {vocabulary.snippets.length > 0 && (
          <div className="hairline-list">
            {vocabulary.snippets.map((snip) => (
              <div className="hairline-row" key={snip.id} style={{ alignItems: "flex-start" }}>
                <div className="row-main">
                  <div className="row-title">
                    <span className="kbd">{snip.trigger}</span>
                  </div>
                  <div className="row-sub" style={{ whiteSpace: "pre-wrap" }}>
                    {snip.replacement}
                  </div>
                </div>
                <div className="row-actions">
                  <button
                    className={`toggle ${snip.enabled ? "on" : ""}`}
                    role="switch" aria-checked={snip.enabled} aria-label={`Activar snippet ${snip.trigger}`}
                    onClick={() =>
                      onSave({
                        ...vocabulary,
                        snippets: vocabulary.snippets.map((s) =>
                          s.id === snip.id ? { ...s, enabled: !s.enabled } : s
                        ),
                      })
                    }
                  />
                  <button
                    className="btn btn-xs btn-ghost"
                    aria-label={`Eliminar snippet ${snip.trigger}`}
                    onClick={() =>
                      onSave({
                        ...vocabulary,
                        snippets: vocabulary.snippets.filter((s) => s.id !== snip.id),
                      })
                    }
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}
