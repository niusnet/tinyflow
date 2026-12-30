import { useState } from "react";
import { Keyboard, Mic, Monitor, Moon, Smartphone, Sun } from "lucide-react";
import { api } from "../lib/tauriBridge";
import type {
  AudioDeviceInfo,
  HotkeyMode,
  PasteMode,
  PlatformInfo,
  Settings,
} from "../lib/types";

interface SettingsViewProps {
  settings: Settings;
  devices: AudioDeviceInfo[];
  platform: PlatformInfo | null;
  onUpdate: (patch: Partial<Settings>) => void;
}

const SHORTCUT_PRESETS = ["Alt+Space", "Ctrl+Shift+Space", "Alt+D", "F8", "Ctrl+Alt+V"];

export function SettingsView({
  settings,
  devices,
  platform,
  onUpdate,
}: SettingsViewProps) {
  const [capturingKey, setCapturingKey] = useState(false);
  const isMobile = Boolean(platform?.is_mobile);

  const handleKeyCapture = (ev: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!capturingKey) return;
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

    onUpdate({ shortcut: parts.join("+") });
    setCapturingKey(false);
  };

  return (
    <>
      <div className="page-header">
        <div>
          <h1>Ajustes</h1>
          <p>
            Configura el atajo global, comportamiento de pegado, rendimiento de TinyASR y apariencia.
          </p>
        </div>
        {platform && (
          <span className="tag mono">
            {platform.os} · {platform.arch} · TinyASR v{platform.tinyasr_version}
          </span>
        )}
      </div>

      {/* Desktop Hotkey & Paste settings */}
      {!isMobile ? (
        <div className="card">
          <div className="card-header">
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Keyboard size={16} />
              <div>
                <div className="card-title">Atajo global y auto-pegado</div>
                <div className="card-subtitle">
                  Inspirado en Hex: funciona desde cualquier aplicación (Slack, VS Code, navegador,
                  terminal).
                </div>
              </div>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-meta">
              <h3>Combinación de teclas</h3>
              <p>Haz clic para grabar un nuevo atajo o elige un ajuste rápido.</p>
            </div>
            <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 8 }}>
              <button
                className={`btn ${capturingKey ? "btn-record" : ""}`}
                onClick={() => setCapturingKey((v) => !v)}
                onKeyDown={handleKeyCapture}
              >
                {capturingKey ? "Pulsa las teclas..." : settings.shortcut}
              </button>
              <div className="lang-chips">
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
              <h3>Modo de activación</h3>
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

          {settings.paste_mode === "clipboard_paste" && (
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
                  TinyASR corre con aceleración ARM NEON/i8mm directamente en tu teléfono sin conexión.
                </div>
              </div>
            </div>
          </div>
          <p className="card-subtitle" style={{ lineHeight: 1.55 }}>
            Mantén pulsada o toca la pastilla flotante inferior para dictar con transcripción en vivo.
            Al terminar, el texto se copia automáticamente o puedes compartirlo a cualquier app. También
            incluimos la plantilla de <strong>Teclado de Voz Android (IME)</strong> en{" "}
            <span className="mono">android-ime/</span> para dictar directo en WhatsApp, Telegram o
            cualquier campo de texto.
          </p>
        </div>
      )}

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
