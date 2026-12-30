import { useState } from "react";
import { Keyboard, Mic, Monitor, Moon, Smartphone, Sun, Users } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type {
  AudioDeviceInfo,
  DiarizationApiProvider,
  DiarizationMode,
  HotkeyMode,
  PasteMode,
  PlatformInfo,
  Settings,
} from "../lib/types";

interface SettingsViewProps {
  settings: Settings;
  devices: AudioDeviceInfo[];
  outputDevices: AudioDeviceInfo[];
  platform: PlatformInfo | null;
  onUpdate: (patch: Partial<Settings>) => void;
}

const SHORTCUT_PRESETS = ["Ctrl+Shift+Space", "Alt+Space", "Alt+D", "F8"];
const MEETING_PRESETS = ["Ctrl+Shift+M", "Alt+M", "Ctrl+Alt+R", "F9"];

export function SettingsView({
  settings,
  devices,
  outputDevices,
  platform,
  onUpdate,
}: SettingsViewProps) {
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
      <div className="page-header">
        <div>
          <h1>Ajustes</h1>
          <p>
            Configura tus atajos globales (dictado rápido y reuniones), copiado automático, los 3
            motores de hablantes y el rendimiento de TinyASR.
          </p>
        </div>
        {platform && (
          <span className="tag mono">
            {platform.os} · {platform.arch} · TinyASR v{platform.tinyasr_version}
          </span>
        )}
      </div>

      {/* Desktop Hotkeys & Paste settings */}
      {!isMobile ? (
        <div className="card">
          <div className="card-header">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Keyboard size={16} />
              <div>
                <div className="card-title">Atajos globales y comportamiento de salida</div>
                <div className="card-subtitle">
                  Asigna una tecla rápida para dictado instantáneo y otra para grabar sesiones/llamadas.
                </div>
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Atajo de dictado rápido</h3>
              <p>Haz clic para grabar tu combinación preferida o elige un ajuste rápido.</p>
            </div>
            <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 8 }}>
              <button
                className={`btn ${capturingTarget === "dictation" ? "btn-record" : ""}`}
                onClick={() =>
                  setCapturingTarget((v) => (v === "dictation" ? null : "dictation"))
                }
                onKeyDown={handleKeyCapture}
              >
                {capturingTarget === "dictation" ? "Pulsa las teclas..." : settings.shortcut}
              </button>
              <div className="lang-chips" style={{ justifyContent: "flex-end" }}>
                {SHORTCUT_PRESETS.map((preset) => (
                  <button
                    key={preset}
                    className={`btn btn-sm ${settings.shortcut === preset ? "btn-primary" : "btn-ghost"}`}
                    onClick={() => onUpdate({ shortcut: preset })}
                  >
                    {preset}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Atajo de Sesiones / Reuniones</h3>
              <p>Inicia o detiene al instante una grabación con detección de hablantes desde cualquier app.</p>
            </div>
            <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 8 }}>
              <button
                className={`btn ${capturingTarget === "meeting" ? "btn-record" : ""}`}
                onClick={() => setCapturingTarget((v) => (v === "meeting" ? null : "meeting"))}
                onKeyDown={handleKeyCapture}
              >
                {capturingTarget === "meeting"
                  ? "Pulsa las teclas..."
                  : settings.meeting_shortcut}
              </button>
              <div className="lang-chips" style={{ justifyContent: "flex-end" }}>
                {MEETING_PRESETS.map((preset) => (
                  <button
                    key={preset}
                    className={`btn btn-sm ${settings.meeting_shortcut === preset ? "btn-primary" : "btn-ghost"}`}
                    onClick={() => onUpdate({ meeting_shortcut: preset })}
                  >
                    {preset}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Modo de activación (dictado)</h3>
              <p>
                <strong>Inteligente</strong>: mantener = hablar y soltar; doble toque = manos libres.
              </p>
            </div>
            <div className="segmented">
              {(
                [
                  ["smart", "Inteligente (Hex)"],
                  ["push_to_talk", "Push-to-Talk"],
                  ["toggle", "Toggle"],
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

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Inserción en la app activa</h3>
              <p>Cómo coloca TinyFlow el texto final donde está tu cursor.</p>
            </div>
            <div className="segmented">
              {(
                [
                  ["clipboard_paste", "Pegar (Cmd/Ctrl+V)"],
                  ["direct_type", "Escribir teclas"],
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

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Copiar automáticamente la transcripción</h3>
              <p>
                Copia al portapapeles cada transcripción al terminar (tanto dictados como sesiones y
                archivos de audio).
              </p>
            </div>
            <button
              className={`toggle ${settings.auto_copy_transcript ? "on" : ""}`}
              onClick={() =>
                onUpdate({ auto_copy_transcript: !settings.auto_copy_transcript })
              }
            />
          </div>

          {settings.paste_mode === "clipboard_paste" && !settings.auto_copy_transcript && (
            <div className="setting-row">
              <div className="setting-meta">
                <h3>Restaurar portapapeles anterior</h3>
                <p>Conserva lo que tenías copiado antes de dictar (tras {settings.restore_clipboard_delay_ms} ms).</p>
              </div>
              <button
                className={`toggle ${settings.restore_clipboard ? "on" : ""}`}
                onClick={() => onUpdate({ restore_clipboard: !settings.restore_clipboard })}
              />
            </div>
          )}

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Pastilla flotante animada</h3>
              <p>Muestra el HUD flotante con onda de audio y subtítulos en tiempo real.</p>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <button className="btn btn-sm" onClick={() => void api.showPillPreview()}>
                Probar pastilla
              </button>
              <button
                className={`toggle ${settings.show_pill ? "on" : ""}`}
                onClick={() => onUpdate({ show_pill: !settings.show_pill })}
              />
            </div>
          </div>
        </div>
      ) : (
        <div className="card">
          <div className="card-header">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Smartphone size={16} />
              <div>
                <div className="card-title">Modo Android nativo</div>
                <div className="card-subtitle">
                  TinyASR corre con aceleración ARM NEON directamente en tu teléfono sin conexión.
                </div>
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Copiar automáticamente la transcripción</h3>
              <p>Copia al portapapeles de Android cada dictado o audio transcrito al finalizar.</p>
            </div>
            <button
              className={`toggle ${settings.auto_copy_transcript ? "on" : ""}`}
              onClick={() =>
                onUpdate({ auto_copy_transcript: !settings.auto_copy_transcript })
              }
            />
          </div>
        </div>
      )}

      {/* Speaker Diarization (All 3 Options) */}
      <div className="card">
        <div className="card-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Users size={16} />
            <div>
              <div className="card-title">Detección de hablantes (Sesiones y Audios)</div>
              <div className="card-subtitle">
                Elige cualquiera de las 3 opciones disponibles según tu dispositivo y privacidad.
              </div>
            </div>
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Motor de diarización predeterminado</h3>
            <p>Puedes cambiarlo también al vuelo dentro de la pestaña Sesiones.</p>
          </div>
          <div className="segmented" style={{ flexWrap: "wrap" }}>
            {(
              [
                ["neural_local", "1. Neural Local"],
                ["lightweight_acoustic", "2. Ligero (0 MB)"],
                ["external_api", "3. API Externa"],
              ] as Array<[DiarizationMode, string]>
            ).map(([mode, label]) => (
              <button
                key={mode}
                className={settings.diarization_mode === mode ? "active" : ""}
                onClick={() => onUpdate({ diarization_mode: mode })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {!isMobile && (
          <div className="setting-row">
            <div className="setting-meta">
              <h3>Capturar audio del sistema en llamadas (WASAPI Loopback)</h3>
              <p>
                Graba tu micrófono (<strong>Tú</strong>) y el audio de Zoom/Teams/Meet/WhatsApp por
                separado en Windows 11, sin unir ningún bot.
              </p>
            </div>
            <button
              className={`toggle ${settings.capture_system_audio ? "on" : ""}`}
              onClick={() =>
                onUpdate({ capture_system_audio: !settings.capture_system_audio })
              }
            />
          </div>
        )}

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Máximo de hablantes a detectar</h3>
            <p>Límite superior para el agrupamiento local (Opción 1 y Opción 2).</p>
          </div>
          <div className="segmented">
            {[2, 4, 6, 8].map((n) => (
              <button
                key={n}
                className={settings.diarization_max_speakers === n ? "active" : ""}
                onClick={() => onUpdate({ diarization_max_speakers: n })}
              >
                {n}
              </button>
            ))}
          </div>
        </div>

        {settings.diarization_mode === "external_api" && (
          <div className="row-list" style={{ marginTop: 14 }}>
            <div className="setting-row" style={{ paddingTop: 0 }}>
              <div className="setting-meta">
                <h3>Proveedor API externa (Opción 3)</h3>
                <p>Deepgram Nova-2 con diarización o tu propio servidor HTTP/Pyannote.</p>
              </div>
              <div className="segmented">
                {(
                  [
                    ["deepgram", "Deepgram"],
                    ["custom_endpoint", "Endpoint propio"],
                  ] as Array<[DiarizationApiProvider, string]>
                ).map(([prov, label]) => (
                  <button
                    key={prov}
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
                <label className="stat-label">URL del Endpoint</label>
                <input
                  className="input mono"
                  style={{ marginTop: 4 }}
                  value={settings.diarization_api.endpoint}
                  onChange={(e) => updateDiarApi({ endpoint: e.target.value })}
                />
              </div>
              <div>
                <label className="stat-label">API Key / Bearer Token</label>
                <input
                  type="password"
                  className="input mono"
                  style={{ marginTop: 4 }}
                  placeholder="Token de acceso..."
                  value={settings.diarization_api.api_key}
                  onChange={(e) => updateDiarApi({ api_key: e.target.value })}
                />
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Microphone & TinyASR Engine */}
      <div className="card">
        <div className="card-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Mic size={16} />
            <div>
              <div className="card-title">Audio y motor TinyASR</div>
              <div className="card-subtitle">Ajusta el micrófono y los hilos de inferencia local en CPU.</div>
            </div>
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Micrófono de entrada</h3>
            <p>Dispositivo utilizado para capturar tu voz a 16 kHz mono.</p>
          </div>
          <select
            className="select"
            style={{ maxWidth: 280 }}
            value={settings.microphone ?? ""}
            onChange={(e) => onUpdate({ microphone: e.target.value || null })}
          >
            <option value="">Predeterminado del sistema</option>
            {devices.map((d) => (
              <option key={d.name} value={d.name}>
                {d.name} {d.is_default ? "(Predeterminado)" : ""}
              </option>
            ))}
          </select>
        </div>

        {!isMobile && (
          <div className="setting-row">
            <div className="setting-meta">
              <h3>Dispositivo de salida (Audio del sistema / Loopback)</h3>
              <p>
                Selecciona qué altavoces o audífonos escuchar durante llamadas y sesiones (WASAPI
                Loopback en Windows 11).
              </p>
            </div>
            <select
              className="select"
              style={{ maxWidth: 280 }}
              value={settings.system_audio_device ?? ""}
              onChange={(e) => onUpdate({ system_audio_device: e.target.value || null })}
            >
              <option value="">Salida predeterminada del sistema</option>
              {outputDevices.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} {d.is_default ? "(Predeterminado)" : ""}
                </option>
              ))}
            </select>
          </div>
        )}

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Párrafos automáticos (TinyPar)</h3>
            <p>Divide dictados largos (&gt;300 caracteres) en párrafos legibles usando el modelo de 700 KB.</p>
          </div>
          <button
            className={`toggle ${settings.use_tinypar ? "on" : ""}`}
            onClick={() => onUpdate({ use_tinypar: !settings.use_tinypar })}
          />
        </div>

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Precisión de segunda pasada (Beam width)</h3>
            <p>Beam 4 ofrece máxima precisión en el re-decodificado final; Beam 1 es modo ultra-rápido.</p>
          </div>
          <div className="segmented">
            {[1, 2, 4].map((b) => (
              <button
                key={b}
                className={settings.beam_size === b ? "active" : ""}
                onClick={() => onUpdate({ beam_size: b })}
              >
                Beam {b}
              </button>
            ))}
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Hilos de CPU para TinyASR</h3>
            <p>Recomendado: 2 a 4 hilos en núcleos de alto rendimiento.</p>
          </div>
          <div className="segmented">
            {[1, 2, 4, 6].map((t) => (
              <button
                key={t}
                className={settings.threads === t ? "active" : ""}
                onClick={() => onUpdate({ threads: t })}
              >
                {t}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* Appearance */}
      <div className="card">
        <div className="card-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Monitor size={16} />
            <div className="card-title">Apariencia</div>
          </div>
        </div>

        <div className="setting-row">
          <div className="setting-meta">
            <h3>Tema visual</h3>
            <p>Obsidiana cálida oscura (estilo Hex) o porcelana clara.</p>
          </div>
          <div className="segmented">
            <button
              className={settings.theme === "dark" ? "active" : ""}
              onClick={() => onUpdate({ theme: "dark" })}
            >
              <Moon size={12} style={{ marginRight: 5, verticalAlign: "-1px" }} />
              Oscuro
            </button>
            <button
              className={settings.theme === "light" ? "active" : ""}
              onClick={() => onUpdate({ theme: "light" })}
            >
              <Sun size={12} style={{ marginRight: 5, verticalAlign: "-1px" }} />
              Claro
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
