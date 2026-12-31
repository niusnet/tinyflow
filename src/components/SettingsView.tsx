import { useEffect, useState } from "react";
import { AudioLines, BookOpen, Keyboard, Moon, Settings2, SlidersHorizontal, Sparkles, Sun } from "lucide-react";
import { api, type GlobalPillState, type VoiceKeyboardState } from "../lib/tauriBridge";
import type {
  AudioDeviceInfo,
  DiarizationApiProvider,
  DiarizationMode,
  HotkeyMode,
  PasteMode,
  PlatformInfo,
  SessionAudioSource,
  Settings,
  VocabularyData,
} from "../lib/types";
import { PipelineView } from "./PipelineView";
import { VocabularyView } from "./VocabularyView";

export type SettingsSubTab = "general" | "audio" | "pipeline" | "vocabulary";

interface SettingsViewProps {
  settings: Settings;
  vocabulary: VocabularyData;
  devices: AudioDeviceInfo[];
  outputDevices: AudioDeviceInfo[];
  platform: PlatformInfo | null;
  initialTab?: SettingsSubTab;
  onUpdate: (patch: Partial<Settings>) => void;
  onSaveVocabulary: (next: VocabularyData) => void;
  onOpenLocalLlmCatalog: () => void;
}

const SHORTCUT_PRESETS = ["Ctrl+Shift+Space", "Alt+Space", "Alt+D", "F8"];
const MEETING_PRESETS = ["Ctrl+Shift+M", "Alt+M", "Ctrl+Alt+R", "F9"];

function GlobalPillSettings() {
  const [state, setState] = useState<GlobalPillState | "error" | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (busy) return;
    let disposed = false;
    const refresh = () => {
      if (document.hidden) return;
      api.globalPill("status").then(
        next => { if (!disposed) setState(next); },
        () => { if (!disposed) setState("error"); },
      );
    };
    if (!state) refresh();
    const timer = window.setInterval(refresh, state === "starting" ? 400 : 2500);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      disposed = true;
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [busy, state]);

  const active = state === "on";
  const change = async (action: "enable" | "disable" | "status") => {
    setBusy(true);
    try {
      setState(await api.globalPill(action));
    } catch {
      setState("error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="section-block preferences">
      <div className="section-bar">
        <span className="section-title">Pastilla global</span>
        <AudioLines size={20} color="var(--signal-rec)" />
      </div>
      <div className="row-main" aria-live="polite">
        <div className="row-title">{active ? "Activa sobre otras apps" : "Dicta sin cambiar de app"}</div>
        <div className="row-sub">
          {state === "overlay" ? "En Android, elige TinyFlow, permite mostrar sobre otras apps y vuelve aquí."
            : state === "microphone" ? "Permite el acceso al micrófono. Solo se enciende al tocar Dictar."
            : state === "error" ? "No se pudo conectar con Android. Revisa los permisos de TinyFlow."
            : "Toca la onda para compactar o expandir. Arrástrala para moverla. Cada dictado dura hasta 2 min."}
        </div>
        <div className="row-sub">Cada dictado global reemplaza el portapapeles. Usa Pegar en la otra app.</div>
      </div>
      <button className={`btn ${active ? "" : "btn-primary"}`} disabled={!state || busy || state === "starting"} onClick={() => change(active ? "disable" : state === "error" ? "status" : "enable")}>
        {active ? "Desactivar pastilla" : state === "overlay" ? "Abrir permisos de Android" : state === "microphone" ? "Permitir micrófono"
          : state === "error" ? "Reintentar" : state === "off" ? "Activar pastilla" : "Conectando…"}
      </button>
    </section>
  );
}

function VoiceKeyboardSettings() {
  const [state, setState] = useState<VoiceKeyboardState | "error" | null>(null);
  const run = (action: "status" | "open") =>
    api.voiceKeyboard(action).then(setState, () => setState("error"));
  useEffect(() => {
    // Permissions and keyboards change in Android's own screens.
    const refresh = () => { if (!document.hidden) void run("status"); };
    refresh();
    const timer = window.setInterval(refresh, 2500);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);

  return (
    <section className="section-block preferences">
      <div className="section-bar">
        <span className="section-title">Teclado de voz</span>
        <Keyboard size={20} color="var(--signal-rec)" />
      </div>
      <div className="row-main" aria-live="polite">
        <div className="row-title">{state === "ready" ? "Listo para usar" : "Escribe tu voz en el cursor"}</div>
        <div className="row-sub">
          {state === "disabled" ? "Activa «TinyFlow Voz» en la lista de teclados de Android y vuelve aquí."
            : state === "microphone" ? "Permite el acceso al micrófono. Solo se enciende al tocar Dictar."
            : state === "error" ? "No se pudo conectar con Android."
            : "Elige TinyFlow Voz en el selector de teclados. La tecla ABC vuelve a tu teclado habitual."}
        </div>
        <div className="row-sub">Inserta el texto sin usar el portapapeles. No dicta en contraseñas.</div>
      </div>
      <button className={`btn ${state === "ready" ? "" : "btn-primary"}`} disabled={!state} onClick={() => void run(state === "error" ? "status" : "open")}>
        {state === "ready" ? "Elegir teclado" : state === "microphone" ? "Permitir micrófono" : state === "error" ? "Reintentar" : "Activar teclado"}
      </button>
    </section>
  );
}

export function SettingsView({
  settings,
  vocabulary,
  devices,
  outputDevices,
  platform,
  initialTab,
  onUpdate,
  onSaveVocabulary,
  onOpenLocalLlmCatalog,
}: SettingsViewProps) {
  const [subTab, setSubTab] = useState<SettingsSubTab>(initialTab ?? "general");
  const [capturingTarget, setCapturingTarget] = useState<"dictation" | "meeting" | null>(null);
  const isMobile = Boolean(platform?.is_mobile);

  const handleKeyCapture = (ev: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!capturingTarget) return;
    ev.preventDefault();
    ev.stopPropagation();

    const parts: string[] = [];
    if (ev.ctrlKey) parts.push("Ctrl");
    if (ev.altKey) parts.push("Alt");
    if (ev.shiftKey) parts.push("Shift");
    if (ev.metaKey) parts.push("Super");

    const rawKey = ev.key;
    if (["Control", "Alt", "Shift", "Meta"].includes(rawKey)) return;

    const normalized =
      rawKey === " "
        ? "Space"
        : rawKey.length === 1
          ? rawKey.toUpperCase()
          : rawKey;
    parts.push(normalized);

    const combo = parts.join("+");
    if (capturingTarget === "dictation") {
      onUpdate({ shortcut: combo });
    } else {
      onUpdate({ meeting_shortcut: combo });
    }
    setCapturingTarget(null);
  };

  const updateDiarApi = (patch: Partial<Settings["diarization_api"]>) => {
    onUpdate({ diarization_api: { ...settings.diarization_api, ...patch } });
  };

  return (
    <>
      <div className="view-head">
        <div>
          <h1><SlidersHorizontal size={22} className="mobile-icon" />Ajustes</h1>
          {platform && (
            <div className="view-head-meta mono">
              {platform.os} · {platform.arch} · TinyASR v{platform.tinyasr_version}
            </div>
          )}
        </div>
      </div>

      <div className="tab-strip" role="group" aria-label="Secciones de ajustes">
        <button
          aria-pressed={subTab === "general"}
          className={`tab-btn ${subTab === "general" ? "active" : ""}`}
          onClick={() => setSubTab("general")}
        >
          <Settings2 className="mobile-icon" size={17} />
          General
        </button>
        <button
          aria-pressed={subTab === "audio"}
          className={`tab-btn ${subTab === "audio" ? "active" : ""}`}
          onClick={() => setSubTab("audio")}
        >
          <AudioLines className="mobile-icon" size={17} />
          Audio y hablantes
        </button>
        <button
          aria-pressed={subTab === "pipeline"}
          className={`tab-btn ${subTab === "pipeline" ? "active" : ""}`}
          onClick={() => setSubTab("pipeline")}
        >
          <Sparkles className="mobile-icon" size={17} />
          Limpieza e IA
        </button>
        <button
          aria-pressed={subTab === "vocabulary"}
          className={`tab-btn ${subTab === "vocabulary" ? "active" : ""}`}
          onClick={() => setSubTab("vocabulary")}
        >
          <BookOpen className="mobile-icon" size={17} />
          Diccionario
          <span className="tab-count">
            {vocabulary.dictionary.length + vocabulary.snippets.length}
          </span>
        </button>
      </div>

      {/* SUB-TAB 1: General & Hotkeys */}
      {subTab === "general" && (
        <>
          {platform?.os === "android" && <><VoiceKeyboardSettings /><GlobalPillSettings /></>}
          {!isMobile && (
            <section className="section-block">
              <span className="section-title">Atajos globales</span>
              <div className="hairline-list">
                <div className="hairline-row">
                  <div className="row-main">
                    <div className="row-title">Dictado rápido</div>
                    <div className="row-sub">Haz clic para grabar tu combinación o elige un preset.</div>
                  </div>
                  <div
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "flex-end",
                      gap: 6,
                    }}
                  >
                    <button
                      className={`btn btn-sm ${capturingTarget === "dictation" ? "btn-record" : ""}`}
                      onClick={() =>
                        setCapturingTarget((v) => (v === "dictation" ? null : "dictation"))
                      }
                      onKeyDown={handleKeyCapture}
                    >
                      {capturingTarget === "dictation" ? "Pulsa teclas..." : settings.shortcut}
                    </button>
                    <div className="chip-row" style={{ justifyContent: "flex-end" }}>
                      {SHORTCUT_PRESETS.map((preset) => (
                        <button
                          key={preset}
                          className={`btn btn-xs ${
                            settings.shortcut === preset ? "btn-active-subtle" : "btn-ghost"
                          }`}
                          onClick={() => onUpdate({ shortcut: preset })}
                        >
                          {preset}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="hairline-row">
                  <div className="row-main">
                    <div className="row-title">Sesiones y reuniones</div>
                    <div className="row-sub">Inicia o detiene grabación con diarización.</div>
                  </div>
                  <div
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "flex-end",
                      gap: 6,
                    }}
                  >
                    <button
                      className={`btn btn-sm ${capturingTarget === "meeting" ? "btn-record" : ""}`}
                      onClick={() =>
                        setCapturingTarget((v) => (v === "meeting" ? null : "meeting"))
                      }
                      onKeyDown={handleKeyCapture}
                    >
                      {capturingTarget === "meeting"
                        ? "Pulsa teclas..."
                        : settings.meeting_shortcut}
                    </button>
                    <div className="chip-row" style={{ justifyContent: "flex-end" }}>
                      {MEETING_PRESETS.map((preset) => (
                        <button
                          key={preset}
                          className={`btn btn-xs ${
                            settings.meeting_shortcut === preset ? "btn-active-subtle" : "btn-ghost"
                          }`}
                          onClick={() => onUpdate({ meeting_shortcut: preset })}
                        >
                          {preset}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="hairline-row">
                  <div className="row-main">
                    <div className="row-title">Modo de activación</div>
                    <div className="row-sub">
                      Inteligente: mantener = hablar; doble toque = manos libres.
                    </div>
                  </div>
                  <div className="segmented">
                    {(
                      [
                        ["smart", "Inteligente"],
                        ["push_to_talk", "Mantener"],
                        ["toggle", "Alternar"],
                      ] as Array<[HotkeyMode, string]>
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        className={settings.hotkey_mode === mode ? "active" : ""}
                        onClick={() => onUpdate({ hotkey_mode: mode })}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="hairline-row">
                  <div className="row-main">
                    <div className="row-title">Inserción en la app activa</div>
                  </div>
                  <div className="segmented">
                    {(
                      [
                        ["clipboard_paste", "Pegar"],
                        ["direct_type", "Teclas"],
                        ["clipboard_only", "Solo copiar"],
                      ] as Array<[PasteMode, string]>
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        className={settings.paste_mode === mode ? "active" : ""}
                        onClick={() => onUpdate({ paste_mode: mode })}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </section>
          )}

          <section className="section-block preferences">
            <span className="section-title">Preferencias</span>
            <div className="hairline-list">
              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Copiar al terminar</div>
                  <div className="row-sub">Copia el texto de dictados, sesiones y archivos al portapapeles.</div>
                </div>
                <button
                  role="switch"
                  aria-checked={settings.auto_copy_transcript}
                  aria-label="Copiar al terminar"
                  className={`toggle ${settings.auto_copy_transcript ? "on" : ""}`}
                  onClick={() =>
                    onUpdate({ auto_copy_transcript: !settings.auto_copy_transcript })
                  }
                />
              </div>

              {!isMobile &&
                settings.paste_mode === "clipboard_paste" &&
                !settings.auto_copy_transcript && (
                  <div className="hairline-row">
                    <div className="row-main">
                      <div className="row-title">Restaurar portapapeles anterior</div>
                      <div className="row-sub">
                        Tras {settings.restore_clipboard_delay_ms} ms de pegar.
                      </div>
                    </div>
                    <button
                      className={`toggle ${settings.restore_clipboard ? "on" : ""}`}
                      onClick={() => onUpdate({ restore_clipboard: !settings.restore_clipboard })}
                    />
                  </div>
                )}

              {!isMobile && (
                <div className="hairline-row">
                  <div className="row-main">
                    <div className="row-title">Pastilla flotante al dictar</div>
                    <div className="row-sub">Indicador minimalista con onda y subtítulos.</div>
                  </div>
                  <div className="row-actions">
                    <button className="btn btn-xs" onClick={() => void api.showPillPreview()}>
                      Probar
                    </button>
                    <button
                      className={`toggle ${settings.show_pill ? "on" : ""}`}
                      onClick={() => onUpdate({ show_pill: !settings.show_pill })}
                    />
                  </div>
                </div>
              )}

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Tema</div>
                </div>
                <div className="segmented theme-picker" role="group" aria-label="Tema">
                  <button
                    aria-pressed={settings.theme === "dark"}
                    className={settings.theme === "dark" ? "active" : ""}
                    onClick={() => onUpdate({ theme: "dark" })}
                  >
                    <Moon className="mobile-icon" size={16} />
                    Oscuro
                  </button>
                  <button
                    aria-pressed={settings.theme === "light"}
                    className={settings.theme === "light" ? "active" : ""}
                    onClick={() => onUpdate({ theme: "light" })}
                  >
                    <Sun className="mobile-icon" size={16} />
                    Claro
                  </button>
                </div>
              </div>
            </div>
          </section>
        </>
      )}

      {/* SUB-TAB 2: Audio & Speaker Diarization */}
      {subTab === "audio" && (
        <>
          <section className="section-block">
            <span className="section-title">Dispositivos de audio</span>
            <div className="hairline-list">
              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Micrófono</div>
                  <div className="row-sub">Captura mono a 16 kHz.</div>
                </div>
                <select
                  className="select"
                  style={{ maxWidth: 260 }}
                  aria-label="Micrófono"
                  value={settings.microphone ?? ""}
                  onChange={(e) => onUpdate({ microphone: e.target.value || null })}
                >
                  <option value="">Predeterminado</option>
                  {devices.map((d) => (
                    <option key={d.name} value={d.name}>
                      {d.name} {d.is_default ? "(Predet.)" : ""}
                    </option>
                  ))}
                </select>
              </div>

              {!isMobile && (
                <>
                  <div className="hairline-row">
                    <div className="row-main">
                      <div className="row-title">Salida del equipo (WASAPI Loopback)</div>
                      <div className="row-sub">Altavoces o audífonos a escuchar en llamadas.</div>
                    </div>
                    <select
                      className="select"
                      style={{ maxWidth: 260 }}
                      value={settings.system_audio_device ?? ""}
                      onChange={(e) =>
                        onUpdate({ system_audio_device: e.target.value || null })
                      }
                    >
                      <option value="">Salida predeterminada</option>
                      {outputDevices.map((d) => (
                        <option key={d.name} value={d.name}>
                          {d.name} {d.is_default ? "(Predet.)" : ""}
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="hairline-row">
                    <div className="row-main">
                      <div className="row-title">Fuente predeterminada en sesiones</div>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          ["both", "Mic + Salida"],
                          ["mic_only", "Solo Mic"],
                          ["system_only", "Solo Salida"],
                        ] as Array<[SessionAudioSource, string]>
                      ).map(([src, label]) => (
                        <button
                          key={src}
                          className={settings.session_audio_source === src ? "active" : ""}
                          onClick={() =>
                            onUpdate({
                              session_audio_source: src,
                              capture_system_audio: src !== "mic_only",
                            })
                          }
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>
                </>
              )}
            </div>
          </section>

          <section className="section-block">
            <span className="section-title">Detección de hablantes</span>
            <div className="hairline-list">
              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Método de detección</div>
                  <div className="row-sub">Neural y Ligero funcionan en el dispositivo. La API usa un servicio externo.</div>
                </div>
                <div className="segmented">
                  {(
                    [
                      ["neural_local", "Neural"],
                      ["lightweight_acoustic", "Ligero"],
                      ["external_api", "API"],
                    ] as Array<[DiarizationMode, string]>
                  ).map(([mode, label]) => (
                    <button
                      key={mode}
                      aria-pressed={settings.diarization_mode === mode}
                      className={settings.diarization_mode === mode ? "active" : ""}
                      onClick={() => onUpdate({ diarization_mode: mode })}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Máximo de hablantes</div>
                </div>
                <div className="segmented">
                  {[2, 4, 6, 8].map((n) => (
                    <button
                      key={n}
                      aria-pressed={settings.diarization_max_speakers === n}
                      className={settings.diarization_max_speakers === n ? "active" : ""}
                      onClick={() => onUpdate({ diarization_max_speakers: n })}
                    >
                      {n}
                    </button>
                  ))}
                </div>
              </div>

              {settings.diarization_mode === "external_api" && (
                <div className="hairline-row stacked">
                  <div className="section-bar">
                    <span className="row-title">Proveedor API</span>
                    <div className="segmented">
                      {(
                        [
                          ["deepgram", "Deepgram"],
                          ["custom_endpoint", "Propio"],
                        ] as Array<[DiarizationApiProvider, string]>
                      ).map(([prov, label]) => (
                        <button
                          key={prov}
                          aria-pressed={settings.diarization_api.provider === prov}
                          className={settings.diarization_api.provider === prov ? "active" : ""}
                          onClick={() =>
                            updateDiarApi({
                              provider: prov,
                              endpoint:
                                prov === "deepgram"
                                  ? "https://api.deepgram.com/v1/listen"
                                  : "http://localhost:8000/diarize",
                            })
                          }
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="form-grid-2">
                    <div>
                      <label className="field-label" htmlFor="speaker-endpoint">URL del servicio</label>
                      <input
                        id="speaker-endpoint"
                        className="input mono"
                        value={settings.diarization_api.endpoint}
                        onChange={(e) => updateDiarApi({ endpoint: e.target.value })}
                      />
                    </div>
                    <div>
                      <label className="field-label" htmlFor="speaker-key">Clave de API</label>
                      <input
                        id="speaker-key"
                        type="password"
                        className="input mono"
                        value={settings.diarization_api.api_key}
                        onChange={(e) => updateDiarApi({ api_key: e.target.value })}
                      />
                    </div>
                  </div>
                </div>
              )}
            </div>
          </section>

          <section className="section-block">
            <span className="section-title">Rendimiento TinyASR</span>
            <div className="hairline-list">
              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Párrafos automáticos (TinyPar)</div>
                  <div className="row-sub">Divide dictados largos en párrafos legibles.</div>
                </div>
                <button
                  role="switch"
                  aria-checked={settings.use_tinypar}
                  aria-label="Párrafos automáticos"
                  className={`toggle ${settings.use_tinypar ? "on" : ""}`}
                  onClick={() => onUpdate({ use_tinypar: !settings.use_tinypar })}
                />
              </div>

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Precisión (Beam width)</div>
                </div>
                <div className="segmented">
                  {[1, 2, 4].map((b) => (
                    <button
                      key={b}
                      aria-pressed={settings.beam_size === b}
                      className={settings.beam_size === b ? "active" : ""}
                      onClick={() => onUpdate({ beam_size: b })}
                    >
                      Beam {b}
                    </button>
                  ))}
                </div>
              </div>

              <div className="hairline-row">
                <div className="row-main">
                  <div className="row-title">Hilos de CPU</div>
                </div>
                <div className="segmented">
                  {[1, 2, 4, 6].map((t) => (
                    <button
                      key={t}
                      aria-pressed={settings.threads === t}
                      className={settings.threads === t ? "active" : ""}
                      onClick={() => onUpdate({ threads: t })}
                    >
                      {t}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </section>
        </>
      )}

      {/* SUB-TAB 3: Pipeline & AI */}
      {subTab === "pipeline" && (
        <PipelineView
          settings={settings}
          onUpdate={onUpdate}
          onOpenLocalLlmCatalog={onOpenLocalLlmCatalog}
        />
      )}

      {/* SUB-TAB 4: Dictionary & Snippets */}
      {subTab === "vocabulary" && (
        <VocabularyView vocabulary={vocabulary} onSave={onSaveVocabulary} />
      )}
    </>
  );
}
