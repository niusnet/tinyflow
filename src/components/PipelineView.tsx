import { useState } from "react";
import { Play } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type { LlmProvider, PipelineOutput, Settings } from "../lib/types";

interface PipelineViewProps {
  settings: Settings;
  onUpdate: (patch: Partial<Settings>) => void;
  onOpenLocalLlmCatalog?: () => void;
}

export function PipelineView({
  settings,
  onUpdate,
  onOpenLocalLlmCatalog,
}: PipelineViewProps) {
  const [sample, setSample] = useState(
    "eh hola hola, nos vemos el martes, perdón, el jueves y escríbelo a mi correo usando tiny asr."
  );
  const [preview, setPreview] = useState<PipelineOutput | null>(null);
  const [runningPreview, setRunningPreview] = useState(false);
  const [llmStatus, setLlmStatus] = useState<string | null>(null);
  const [testingLlm, setTestingLlm] = useState(false);

  const runPreview = async () => {
    setRunningPreview(true);
    try {
      const res = await api.previewPipeline(
        sample,
        settings.language === "auto" ? "es" : settings.language
      );
      setPreview(res);
    } finally {
      setRunningPreview(false);
    }
  };

  const runLlmTest = async () => {
    setTestingLlm(true);
    setLlmStatus(null);
    try {
      const out = await api.testLlm(settings.llm);
      setLlmStatus(`OK → "${out}"`);
    } catch (e) {
      setLlmStatus(`Error: ${String(e)}`);
    } finally {
      setTestingLlm(false);
    }
  };

  const updateLlm = (patch: Partial<Settings["llm"]>) => {
    onUpdate({ llm: { ...settings.llm, ...patch } });
  };

  return (
    <>
      <section className="section-block">
        <span className="section-title">Limpieza de texto</span>
        <div className="hairline-list">
          <div className="hairline-row">
            <div className="row-main">
              <div className="row-title">Modo de salida</div>
              <div className="row-sub">
                Directo conserva la transcripción. Híbrido aplica tus reglas de limpieza y, si lo eliges, un modelo de IA.
              </div>
            </div>
            <div className="segmented">
              <button
                className={settings.pipeline_mode === "direct" ? "active" : ""}
                aria-pressed={settings.pipeline_mode === "direct"}
                onClick={() => onUpdate({ pipeline_mode: "direct" })}
              >
                Directo
              </button>
              <button
                className={settings.pipeline_mode === "hybrid" ? "active" : ""}
                aria-pressed={settings.pipeline_mode === "hybrid"}
                onClick={() => onUpdate({ pipeline_mode: "hybrid" })}
              >
                Híbrido
              </button>
            </div>
          </div>

          {settings.pipeline_mode === "direct" ? (
            <div className="hairline-row">
              <div className="row-main">
                <div className="row-title">Aplicar diccionario y snippets en Directo</div>
                <div className="row-sub">Expande snippets de voz sin alterar el resto.</div>
              </div>
              <button
                className={`toggle ${settings.apply_snippets_in_direct ? "on" : ""}`}
                role="switch" aria-checked={settings.apply_snippets_in_direct} aria-label="Aplicar diccionario y snippets en Directo"
                onClick={() =>
                  onUpdate({ apply_snippets_in_direct: !settings.apply_snippets_in_direct })
                }
              />
            </div>
          ) : (
            <>
              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Eliminar muletillas</div>
                  <div className="row-sub">Limpia pausas como «eh», «em», «um», «o sea».</div>
                </div>
                <button
                  className={`toggle ${settings.remove_fillers ? "on" : ""}`}
                  role="switch" aria-checked={settings.remove_fillers} aria-label="Eliminar muletillas"
                  onClick={() => onUpdate({ remove_fillers: !settings.remove_fillers })}
                />
              </div>

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Autocorrecciones habladas</div>
                  <div className="row-sub">
                    «El martes, perdón, el jueves» → conserva solo la corrección.
                  </div>
                </div>
                <button
                  className={`toggle ${settings.apply_self_corrections ? "on" : ""}`}
                  role="switch" aria-checked={settings.apply_self_corrections} aria-label="Autocorrecciones habladas"
                  onClick={() =>
                    onUpdate({ apply_self_corrections: !settings.apply_self_corrections })
                  }
                />
              </div>

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Eliminar palabras repetidas</div>
                  <div className="row-sub">Compacta tartamudeos inmediatos.</div>
                </div>
                <button
                  className={`toggle ${settings.fix_repetitions ? "on" : ""}`}
                  role="switch" aria-checked={settings.fix_repetitions} aria-label="Eliminar palabras repetidas"
                  onClick={() => onUpdate({ fix_repetitions: !settings.fix_repetitions })}
                />
              </div>
            </>
          )}
        </div>
      </section>

      <section className="section-block">
        <span className="section-title">Motor de IA (Dictado y Sesiones)</span>
        <div className="hairline-list">
          <div className="hairline-row">
            <div className="row-main">
              <div className="row-title">Proveedor</div>
              <div className="row-sub">
                IA Local GGUF offline, Ollama local o API compatible con OpenAI/Gemini/Groq.
              </div>
            </div>
            <div className="segmented">
              {(
                [
                  ["none", "Ninguno"],
                  ["embedded_local", "IA Local"],
                  ["ollama", "Ollama"],
                  ["open_ai_compatible", "API"],
                ] as Array<[LlmProvider, string]>
              ).map(([prov, label]) => (
                <button
                  key={prov}
                  className={settings.llm.provider === prov ? "active" : ""}
                  aria-pressed={settings.llm.provider === prov}
                  onClick={() =>
                    updateLlm({
                      provider: prov,
                      endpoint:
                        prov === "ollama"
                          ? "http://localhost:11434"
                          : prov === "open_ai_compatible"
                            ? "https://api.openai.com/v1"
                            : settings.llm.endpoint,
                      model:
                        prov === "ollama"
                          ? "qwen2.5:3b"
                          : prov === "open_ai_compatible"
                            ? "gpt-4o-mini"
                            : settings.llm.model,
                    })
                  }
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {settings.llm.provider === "embedded_local" && (
            <div className="hairline-row">
              <div className="row-main">
                <div className="row-title">Modelo GGUF local</div>
                <div className="row-meta">
                  {settings.active_local_llm_id || "Sin modelo seleccionado"}
                </div>
              </div>
              {onOpenLocalLlmCatalog && (
                <button className="btn btn-sm" onClick={onOpenLocalLlmCatalog}>
                  Gestionar modelos IA
                </button>
              )}
            </div>
          )}

          {(settings.llm.provider === "ollama" ||
            settings.llm.provider === "open_ai_compatible") && (
            <div className="hairline-row stacked">
              <div className="form-grid-2">
                <div>
                  <label className="field-label">Endpoint</label>
                  <input
                    className="input mono"
                    value={settings.llm.endpoint}
                    onChange={(e) => updateLlm({ endpoint: e.target.value })}
                  />
                </div>
                <div>
                  <label className="field-label">Modelo</label>
                  <input
                    className="input mono"
                    value={settings.llm.model}
                    onChange={(e) => updateLlm({ model: e.target.value })}
                  />
                </div>
              </div>

              {settings.llm.provider === "open_ai_compatible" && (
                <div>
                  <label className="field-label">API Key</label>
                  <input
                    type="password"
                    className="input mono"
                    placeholder="sk-..."
                    value={settings.llm.api_key}
                    onChange={(e) => updateLlm({ api_key: e.target.value })}
                  />
                </div>
              )}

              <div>
                <label className="field-label">System prompt (dictado)</label>
                <textarea
                  className="textarea"
                  value={settings.llm.system_prompt}
                  onChange={(e) => updateLlm({ system_prompt: e.target.value })}
                />
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <button
                  className="btn btn-sm"
                  disabled={testingLlm}
                  onClick={() => void runLlmTest()}
                >
                  {testingLlm ? "Probando..." : "Probar conexión"}
                </button>
                {llmStatus && <span className="row-meta">{llmStatus}</span>}
              </div>
            </div>
          )}

          <div className="hairline-row">
            <div className="row-main">
              <div className="row-title">Auto-procesar sesiones al terminar</div>
              <div className="row-sub">
                Genera automáticamente un resumen e inclúyelo en el archivo .MD.
              </div>
            </div>
            <button
              className={`toggle ${settings.auto_process_sessions ? "on" : ""}`}
              role="switch" aria-checked={settings.auto_process_sessions} aria-label="Procesar sesiones al terminar"
              onClick={() => onUpdate({ auto_process_sessions: !settings.auto_process_sessions })}
            />
          </div>

          {settings.auto_process_sessions && (
            <div className="hairline-row">
              <div className="row-main">
                <div className="row-title">Plantilla predeterminada</div>
              </div>
              <select
                className="select"
                style={{ width: 210 }}
                value={settings.default_session_template}
                onChange={(e) => onUpdate({ default_session_template: e.target.value })}
              >
                <option value="executive_minutes">Minuta ejecutiva</option>
                <option value="action_items">Tareas y acuerdos</option>
                <option value="key_bullets">Puntos clave</option>
                <option value="clean_article">Redacción limpia</option>
                <option value="study_notes">Notas de estudio</option>
              </select>
            </div>
          )}
        </div>
      </section>

      <section className="section-block">
        <div className="section-bar">
          <span className="section-title">Probar reglas</span>
          <button
            className="btn btn-xs btn-primary"
            disabled={runningPreview}
            onClick={() => void runPreview()}
          >
            <Play size={11} />
            {runningPreview ? "Procesando..." : "Probar"}
          </button>
        </div>

        <textarea
          className="textarea"
          value={sample}
          onChange={(e) => setSample(e.target.value)}
        />

        {preview && (
          <div className="inline-strip" style={{ flexDirection: "column", alignItems: "flex-start" }}>
            <div style={{ color: "var(--ink-1)", fontSize: 13.5 }}>{preview.final_text}</div>
            <div className="row-meta">
              {preview.applied_steps.length === 0
                ? "Sin cambios"
                : preview.applied_steps.join(" · ")}
            </div>
          </div>
        )}
      </section>
    </>
  );
}
