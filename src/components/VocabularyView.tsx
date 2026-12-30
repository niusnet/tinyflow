import { useState } from "react";
import { BookOpen, Plus, Trash2, Zap } from "lucide-react";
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
      <div className="page-header">
        <div>
          <h1>Diccionario y Snippets por voz</h1>
          <p>
            Tus palabras del diccionario se inyectan directamente en el contexto nativo de TinyASR
            para mejorar el reconocimiento y corregir nombres propios o jerga técnica.
          </p>
        </div>
      </div>

      {/* Personal Dictionary */}
      <div className="card">
        <div className="card-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <BookOpen size={16} />
            <div>
              <div className="card-title">Diccionario personal (Context Biasing)</div>
              <div className="card-subtitle">
                Añade marcas, nombres, acrónimos o términos de código y sus variantes habladas.
              </div>
            </div>
          </div>
          <span className="tag mono">{vocabulary.dictionary.length} términos</span>
        </div>

        <div className="form-grid-2" style={{ marginBottom: 12 }}>
          <input
            className="input"
            placeholder="Término exacto (ej. PostgreSQL, TinyASR)"
            value={term}
            onChange={(e) => setTerm(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && addTerm()}
          />
          <div style={{ display: "flex", gap: 8 }}>
            <input
              className="input"
              placeholder="Alias opcionales separados por coma (ej. post gres)"
              value={aliasesRaw}
              onChange={(e) => setAliasesRaw(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && addTerm()}
            />
            <button className="btn btn-primary" onClick={addTerm}>
              <Plus size={14} />
              Añadir
            </button>
          </div>
        </div>

        <div className="model-grid">
          {vocabulary.dictionary.map((entry) => (
            <div className="model-row" key={entry.id}>
              <div className="model-info">
                <div className="model-name-line">
                  <span className="model-name">{entry.term}</span>
                  {entry.aliases.map((a) => (
                    <span key={a} className="tag mono">
                      {a}
                    </span>
                  ))}
                </div>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <button
                  className={`toggle ${entry.enabled ? "on" : ""}`}
                  aria-label="Activar término"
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
                  className="btn btn-sm btn-ghost"
                  onClick={() =>
                    onSave({
                      ...vocabulary,
                      dictionary: vocabulary.dictionary.filter((d) => d.id !== entry.id),
                    })
                  }
                >
                  <Trash2 size={13} />
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* Voice Snippets */}
      <div className="card">
        <div className="card-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Zap size={16} />
            <div>
              <div className="card-title">Snippets por voz</div>
              <div className="card-subtitle">
                Di una frase corta (ej. &ldquo;mi correo&rdquo;) para expandir automáticamente enlaces,
                plantillas o firmas.
              </div>
            </div>
          </div>
          <span className="tag mono">{vocabulary.snippets.length} snippets</span>
        </div>

        <div className="row-list" style={{ marginBottom: 14 }}>
          <input
            className="input"
            placeholder='Frase disparadora (ej. "mi correo", "enlace reunión")'
            value={trigger}
            onChange={(e) => setTrigger(e.target.value)}
          />
          <textarea
            className="textarea"
            placeholder="Texto expandido que se insertará..."
            value={replacement}
            onChange={(e) => setReplacement(e.target.value)}
          />
          <div>
            <button className="btn btn-primary" onClick={addSnippet}>
              <Plus size={14} />
              Guardar snippet
            </button>
          </div>
        </div>

        <div className="model-grid">
          {vocabulary.snippets.map((snip) => (
            <div className="model-row" key={snip.id} style={{ alignItems: "flex-start" }}>
              <div className="model-info">
                <div className="model-name-line">
                  <span className="kbd">&ldquo;{snip.trigger}&rdquo;</span>
                  <span style={{ color: "var(--text-muted)", fontSize: 12 }}>→</span>
                </div>
                <div
                  style={{
                    fontSize: 13,
                    color: "var(--text-secondary)",
                    whiteSpace: "pre-wrap",
                    marginTop: 2,
                  }}
                >
                  {snip.replacement}
                </div>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <button
                  className={`toggle ${snip.enabled ? "on" : ""}`}
                  aria-label="Activar snippet"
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
                  className="btn btn-sm btn-ghost"
                  onClick={() =>
                    onSave({
                      ...vocabulary,
                      snippets: vocabulary.snippets.filter((s) => s.id !== snip.id),
                    })
                  }
                >
                  <Trash2 size={13} />
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}
