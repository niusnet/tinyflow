import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AlertCircle, AudioLines, Check, Loader2, Square, X } from "lucide-react";
import { api, listenEvent } from "../lib/tauriBridge";
import type { AudioLevelEvent, DictationStatusEvent, PartialTranscriptEvent, Settings } from "../lib/types";

const IDLE_BARS = [0.18, 0.28, 0.42, 0.56, 0.72, 0.85, 0.72, 0.56, 0.42, 0.28, 0.22, 0.16];

export function PillOverlay() {
  const [status, setStatus] = useState<DictationStatusEvent>({
    state: "idle", mode: "hold", language: "es", message: null, final_text: null,
  });
  const [theme, setTheme] = useState<Settings["theme"]>("dark");
  const [bars, setBars] = useState(IDLE_BARS);
  const [preview, setPreview] = useState("");

  useEffect(() => {
    document.documentElement.classList.add("pill-mode");
    let pendingStatus = true;
    let pendingTheme = true;
    const subscriptions = [
      listenEvent<Settings>("settings-updated", (ev) => {
        pendingTheme = false;
        setTheme(ev.theme);
      }),
      listenEvent<DictationStatusEvent>("dictation-status", (ev) => {
        pendingStatus = false;
        setStatus(ev);
        if (ev.state === "listening") {
          setPreview("");
          setBars(IDLE_BARS);
        }
      }),
      listenEvent<AudioLevelEvent>("audio-level", (ev) => {
        if (ev.bars.length) setBars(ev.bars);
      }),
      listenEvent<PartialTranscriptEvent>("dictation-partial", (ev) => setPreview(ev.full_preview)),
    ];
    void api.getDictationStatus().then((cur) => { if (pendingStatus) setStatus(cur); }).catch(console.error);
    void api.getSettings().then((cur) => { if (pendingTheme) setTheme(cur.theme); }).catch(console.error);
    return () => {
      pendingStatus = pendingTheme = false;
      document.documentElement.classList.remove("pill-mode");
      subscriptions.forEach((sub) => void sub.then((off) => off()));
    };
  }, []);

  return (
    <div className="pill-viewport" data-theme={theme} data-tauri-drag-region>
      <DictationPill status={status} bars={bars} preview={preview} onCancel={api.cancelDictation} />
    </div>
  );
}

interface PillProps {
  status: DictationStatusEvent;
  bars: number[];
  preview: string;
  onCancel: () => void;
  onStop?: () => void;
}

export function DictationPill({ status, bars, preview, onCancel, onStop }: PillProps) {
  const { state, mode, language, message, final_text } = status;
  const listening = state === "listening";
  const labels = {
    idle: "Listo",
    listening: mode === "locked" ? "Manos libres" : "Escuchando",
    processing: "Procesando",
    done: "Dictado listo",
    error: "Error de dictado",
  };
  const captions = {
    idle: message || "Mantén pulsado el atajo para dictar",
    listening: preview || message || (mode === "hold" ? "Suelta el atajo para terminar" : "Habla ahora…"),
    processing: message || "Terminando la transcripción…",
    done: final_text || "Transcripción completada",
    error: message || "No se pudo transcribir el audio",
  };
  const caption = captions[state];
  const line = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = line.current;
    if (!el) return;
    const followSpeech = () => {
      el.scrollLeft = listening && preview ? el.scrollWidth : 0;
      el.classList.toggle("has-prefix", el.scrollLeft > 0);
    };
    followSpeech();
    window.addEventListener("resize", followSpeech);
    return () => window.removeEventListener("resize", followSpeech);
  }, [caption, listening, preview]);

  return (
    <div className="pill-capsule" data-state={state} data-tauri-drag-region>
      <div className="pill-signal" aria-hidden="true">
        {listening && bars.slice(0, 12).map((level, i) => (
          <span key={i} style={{ height: 4 + level * 24 }} />
        ))}
        {state === "idle" && <AudioLines />}
        {state === "processing" && <Loader2 />}
        {state === "done" && <Check />}
        {state === "error" && <AlertCircle />}
      </div>
      <div className="pill-body" data-tauri-drag-region>
        <div className="pill-sub" role="status" data-tauri-drag-region>
          {labels[state]} <span>{language.toUpperCase()}</span>
        </div>
        <div ref={line} className="pill-caption" title={caption} data-tauri-drag-region>{caption}</div>
      </div>
      {listening && (
        <>
          <button className="pill-close" aria-label="Cancelar dictado" title="Cancelar dictado" onClick={onCancel}>
            <X size={18} />
          </button>
          {onStop && (
            <button className="pill-stop" aria-label="Detener dictado" title="Detener dictado" onClick={onStop}>
              <Square size={16} fill="currentColor" />
            </button>
          )}
        </>
      )}
    </div>
  );
}
