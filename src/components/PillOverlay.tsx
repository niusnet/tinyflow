import { useEffect, useState } from "react";
import { Check, Loader2, X, AlertCircle } from "lucide-react";
import { api, listenEvent } from "../lib/tauriBridge";
import type {
  AudioLevelEvent,
  DictationStatusEvent,
  PartialTranscriptEvent,
} from "../lib/types";

const IDLE_BARS = [0.18, 0.28, 0.42, 0.56, 0.72, 0.85, 0.72, 0.56, 0.42, 0.28, 0.22, 0.16];

export function PillOverlay() {
  const [status, setStatus] = useState<DictationStatusEvent>({
    state: "listening",
    mode: "hold",
    language: "es",
    message: null,
    final_text: null,
  });
  const [bars, setBars] = useState<number[]>(IDLE_BARS);
  const [partial, setPartial] = useState<PartialTranscriptEvent | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("pill-mode");

    let unlisteners: Array<() => void> = [];
    void (async () => {
      try {
        const cur = await api.getDictationStatus();
        setStatus(cur);
      } catch {
        // Ignore on first paint
      }
      const u1 = await listenEvent<DictationStatusEvent>("dictation-status", (ev) => {
        setStatus(ev);
        if (ev.state === "listening") {
          setPartial(null);
        }
      });
      const u2 = await listenEvent<AudioLevelEvent>("audio-level", (ev) => {
        if (ev.bars.length > 0) setBars(ev.bars);
      });
      const u3 = await listenEvent<PartialTranscriptEvent>("dictation-partial", (ev) => {
        setPartial(ev);
      });
      unlisteners = [u1, u2, u3];
    })();

    return () => {
      document.documentElement.classList.remove("pill-mode");
      unlisteners.forEach((fn) => fn());
    };
  }, []);

  const modeBadge =
    status.mode === "locked"
      ? "MANOS LIBRES"
      : status.mode === "hold"
        ? "MANTÉN"
        : "DICTANDO";

  const isWaveState = status.state === "listening" || status.state === "idle";

  const caption =
    status.state === "error"
      ? status.message || "Error de dictado"
      : status.state === "processing"
        ? status.message || "Refinando con TinyASR..."
        : status.state === "done"
          ? status.final_text || "Texto insertado"
          : partial?.full_preview ||
            status.message ||
            (status.state === "listening"
              ? "Escuchando..."
              : "Mantén pulsado el atajo para dictar...");

  const stateLabel =
    status.state === "listening"
      ? modeBadge
      : status.state === "processing"
        ? "PROCESANDO"
        : status.state === "done"
          ? "PEGADO"
          : status.state === "idle"
            ? "LISTO"
            : "ERROR";

  return (
    <div className="pill-viewport" data-tauri-drag-region>
      <div className="pill-capsule" data-tauri-drag-region>
        {isWaveState && (
          <div className="pill-wave" aria-hidden="true">
            {bars.slice(0, 10).map((level, idx) => (
              <span
                key={idx}
                style={{
                  height: `${Math.round(5 + level * 22)}px`,
                  opacity: status.state === "listening" ? 0.55 + level * 0.45 : 0.45,
                }}
              />
            ))}
          </div>
        )}

        {status.state === "processing" && (
          <Loader2
            size={18}
            color="#d98a2b"
            style={{ animation: "spin 1s linear infinite", flexShrink: 0 }}
          />
        )}

        {status.state === "done" && (
          <Check size={18} color="#2ea06c" style={{ flexShrink: 0 }} />
        )}

        {status.state === "error" && (
          <AlertCircle size={18} color="#e85d3f" style={{ flexShrink: 0 }} />
        )}

        <div className="pill-body" data-tauri-drag-region>
          <div className="pill-caption" title={caption}>
            {caption}
          </div>
          <div className="pill-sub">
            <span>{status.language.toUpperCase()}</span>
            <span>·</span>
            <span>{stateLabel}</span>
          </div>
        </div>

        {isWaveState && (
          <button
            className="pill-close"
            title="Cancelar dictado"
            onClick={() => void api.cancelDictation()}
          >
            <X size={13} />
          </button>
        )}
      </div>

      <style>{`
        @keyframes spin {
          from { transform: rotate(0deg); }
          to { transform: rotate(360deg); }
        }
      `}</style>
    </div>
  );
}
