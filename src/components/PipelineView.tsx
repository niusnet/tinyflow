import { useState } from "react";
import { Play, Sparkles, Wand2 } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type { LlmProvider, PipelineOutput, Settings } from "../lib/types";

interface PipelineViewProps {
  settings: Settings;
  onUpdate: (patch: Partial<Settings>) => void;
}

export function PipelineView({ settings, onUpdate }: PipelineViewProps) {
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
      setLlmStatus(`Conexión OK → "${out}"`);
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
      <div className="page-header">
        <div>
          <h1>Pipeline de limpieza</h1>
          <p>
            Elige entre usar la transcripción directa de TinyASR (ya puntuada) o el modo híbrido con
            limpieza local instantánea y refinamiento opcional por LLM.
          </p>
        </div>
      </div>

      {/* Mode Switcher */}
      <div className="card">
        <div className="setting-row">
          <div className="setting-meta">
            <h3>Modo de salida</h3>
            <p>
              <strong>Directo</strong> entrega TinyASR sin alterar; <strong>Híbrido</strong> aplica
              reglas rápidas offline y opcionalmente Ollama o una API externa.
            </p>
          </div>
          <div className="segmented">
            <button
              className={settings.pipeline_mode === "direct" ? "active" : ""}
              onClick={() => onUpdate({ pipeline_mode: "direct" })}
            >
              Directo (TinyASR)
            </button>
            <button
              className={settings.pipeline_mode === "hybrid" ? "active" : ""}
              onClick={() => onUpdate({ pipeline_mode: "hybrid" })}
            >
              Híbrido inteligente
            </button>
          </div>
        </div>

        {settings.pipeline_mode === "direct" ? (
          <div className="setting-row">
            <div className="setting-meta">
              <h3>Aplicar diccionario y snippets en modo Directo</h3>
              <p>
                Mantiene intacto el texto de TinyASR pero expande tus snippets de voz y mayúsculas del
                diccionario.
              </p>
            </div>
            <button
              className={`toggle ${settings.apply_snippets_in_direct ? "on" : ""}`}
              onClick={() =>
                onUpdate({ apply_snippets_in_direct: !settings.apply_snippets_in_direct })
              }
            />
          </div>
        ) : (
          <>
            <div className="setting-row">
              <div className="setting-meta">
                <h3>Eliminar muletillas locales (&lt;1 ms)</h3>
                <p>Limpia automáticamente pausas como &ldquo;eh&rdquo;, &ldquo;em&rdquo;, &ldquo;um&rdquo;, &ldquo;uh&rdquo;, &ldquo;o sea&rdquo;.</p>
              </div>
              <button
                className={`toggle ${settings.remove_fillers ? "on" : ""}`}
                onClick={() => onUpdate({ remove_fillers: !settings.remove_fillers })}
              />
            </div>

            <div className="setting-row">
              <div className="setting-meta">
                <h3>Autocorrecciones habladas</h3>
                <p>
                  Detecta frases como &ldquo;el martes, perdón, el jueves&rdquo; o &ldquo;wait no&rdquo; y conserva solo la corrección.
                </p>
              </div>
              <button
                className={`toggle ${settings.apply_self_corrections ? "on" : ""}`}
                onClick={() =>
                  onUpdate({ apply_self_corrections: !settings.apply_self_corrections })
                }
              />
            </div>

            <div className="setting-row">
              <div className="setting-meta">
                <h3>Eliminar tartamudeos y palabras repetidas</h3>
                <p>Compacta repeticiones inmediatas (&ldquo;el el archivo&rdquo; → &ldquo;el archivo&rdquo;).</p>
              </div>
              <button
                className={`toggle ${settings.fix_repetitions ? "on" : ""}`}
                onClick={() => onUpdate({ fix_repetitions: !settings.fix_repetitions })}
              />
            </div>
          </>
        )}
      </div>

      {/* Optional LLM Refinement */}
      {settings.pipeline_mode === "hybrid" && (
        <div className="card">
          <div className="card-header">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Sparkles size={16} />
              <div>
                <div className="card-title">Refinamiento opcional con LLM</div>
                <div className="card-subtitle">
                  Si el LLM no responde dentro del tiempo límite, TinyFlow cae automáticamente a las
                  reglas locales sin perder tu dictado.
                </div>
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Proveedor de IA (Dictado y Sesiones)</h3>
              <p>
                Usa el <strong>LLM Local embebido</strong> (100% offline sin Ollama, en PC y Android),{" "}
                <strong>Ollama</strong> o cualquier <strong>API compatible con OpenAI/Gemini/Groq</strong>.
              </p>
            </div>
            <div className="segmented" style={{ flexWrap: "wrap" }}>
              {(
                [
                  ["none", "Desactivado"],
                  ["embedded_local", "IA Local (GGUF)"],
                  ["ollama", "Ollama local"],
                  ["open_ai_compatible", "API externa"],
                ] as Array<[LlmProvider, string]>
              ).map(([prov, label]) => (
                <button
                  key={prov}
                  className={settings.llm.provider === prov ? "active" : ""}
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
            <div className="banner-notice" style={{ marginTop: 12 }}>
              <div>
                <strong>IA Local embebida activa (Rust puro · Candle GGUF)</strong>
                <div className="card-subtitle" style={{ marginTop: 2 }}>
                  Modelo seleccionado:{" "}
                  <span className="mono">
                    {settings.active_local_llm_id || "Ninguno todavía"}
                  </span>
                  . Descarga o cambia entre <strong>Qwen 2.5 (0.5B / 1.5B)</strong> y{" "}
                  <strong>Llama 3.2 (1B)</strong> en <strong>Idiomas y Modelos → IA Local (GGUF)</strong>.
                </div>
              </div>
            </div>
          )}

          {(settings.llm.provider === "ollama" ||
            settings.llm.provider === "open_ai_compatible") && (
            <div className="row-list" style={{ marginTop: 14 }}>
              <div className="form-grid-2">
                <div>
                  <label className="stat-label">Endpoint</label>
                  <input
                    className="input mono"
                    style={{ marginTop: 4 }}
                    value={settings.llm.endpoint}
                    onChange={(e) => updateLlm({ endpoint: e.target.value })}
                  />
                </div>
                <div>
                  <label className="stat-label">Modelo</label>
                  <input
                    className="input mono"
                    style={{ marginTop: 4 }}
                    value={settings.llm.model}
                    onChange={(e) => updateLlm({ model: e.target.value })}
                  />
                </div>
              </div>

              {settings.llm.provider === "open_ai_compatible" && (
                <div>
                  <label className="stat-label">API Key</label>
                  <input
                    type="password"
                    className="input mono"
                    style={{ marginTop: 4 }}
                    placeholder="sk-..."
                    value={settings.llm.api_key}
                    onChange={(e) => updateLlm({ api_key: e.target.value })}
                  />
                </div>
              )}

              <div>
                <label className="stat-label">Instrucciones de estilo (System prompt)</label>
                <textarea
                  className="textarea"
                  style={{ marginTop: 4 }}
                  value={settings.llm.system_prompt}
                  onChange={(e) => updateLlm({ system_prompt: e.target.value })}
                />
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <button className="btn" disabled={testingLlm} onClick={() => void runLlmTest()}>
                  <Wand2 size={14} />
                  {testingLlm ? "Probando..." : "Probar conexión"}
                </button>
                {llmStatus && (
                  <span style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
                    {llmStatus}
                  </span>
                )}
              </div>
            </div>
          )}

          <div className="setting-row" style={{ marginTop: 14 }}>
            <div className="setting-meta">
              <h3>Auto-procesar sesiones al terminar</h3>
              <p>
                Al detener una reunión o subir un audio, genera automáticamente tu plantilla
                favorita y la incluye en el Markdown exportado.
              </p>
            </div>
            <button
              className={`toggle ${settings.auto_process_sessions ? "on" : ""}`}
              aria-pressed={settings.auto_process_sessions}
              onClick={() => onUpdate({ auto_process_sessions: !settings.auto_process_sessions })}
            />
          </div>

          {settings.auto_process_sessions && (
            <div className="setting-row">
              <div className="setting-meta">
                <h3>Plantilla automática por defecto</h3>
                <p>Formato que se generará automáticamente tras cada sesión.</p>
              </div>
              <select
                className="select"
                style={{ width: 220 }}
                value={settings.default_session_template}
                onChange={(e) => onUpdate({ default_session_template: e.target.value })}
              >
                <option value="executive_minutes">Minuta ejecutiva</option>
                <option value="action_items">Tareas y acuerdos</option>
                <option value="key_bullets">Puntos clave (compartir)</option>
                <option value="clean_article">Redacción limpia</option>
                <option value="study_notes">Notas de estudio</option>
              </select>
            </div>
          )}
        </div>
      )}

      {/* Interactive Sandbox */}
      <div className="card">
        <div className="card-header">
          <div>
            <div className="card-title">Simulador de limpieza en vivo</div>
            <div className="card-subtitle">
              Prueba cómo se transformará un dictado con tu configuración actual de reglas, snippets y
              diccionario.
            </div>
          </div>
          <button
            className="btn btn-primary btn-sm"
            disabled={runningPreview}
            onClick={() => void runPreview()}
          >
            <Play size={13} />
            {runningPreview ? "Procesando..." : "Ejecutar prueba"}
          </button>
        </div>

        <textarea
          className="textarea"
          value={sample}
          onChange={(e) => setSample(e.target.value)}
        />

        {preview && (
          <div style={{ marginTop: 12, display: "flex", flexDirection: "column", gap: 8 }}>
            <div className="dictate-stage" style={{ minHeight: 0, padding: 14 }}>
              <div className="dictate-live-text">{preview.final_text}</div>
              <div className="lang-chips">
                {preview.applied_steps.length === 0 ? (
                  <span className="tag">Sin modificaciones (salida directa)</span>
                ) : (
                  preview.applied_steps.map((st) => (
                    <span key={st} className="tag installed mono">
                      {st}
                    </span>
                  ))
                )}
              </div>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
