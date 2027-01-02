#[cfg(target_os = "android")]
mod android_dictation;
pub mod audio;
pub mod audio_file;
pub mod catalog;
pub mod diarizer;
pub mod engine;
pub mod hf_hub;
pub mod hotkey;
pub mod injector;
pub mod local_llm;
pub mod model_manager;
pub mod multi_engine;
pub mod pipeline;
pub mod security;
pub mod session_ai;
pub mod sessions;
pub mod storage;

use crate::audio::{AudioCapture, AudioDeviceInfo, AudioLevelEvent, analyze_waveform};
use crate::engine::{PartialTranscriptEvent, TinyAsrRuntime, TranscriptionResult};
use crate::hf_hub::{HfModelStatus, HfRepoInspection, HfSearchHit};
use crate::local_llm::LocalLlmStatus;
use crate::model_manager::ModelCatalogOverview;
use crate::multi_engine::MultiEngineRuntime;
use crate::pipeline::PipelineOutput;
use crate::session_ai::AiTemplateSpec;
use crate::sessions::ExportedFileResult;
use crate::storage::{
    AsrEngineKind, CustomHfModel, DiarizationMode, HistoryItem, LlmConfig, LlmProvider,
    SessionRecord, Settings, Storage, UsageStats, VocabularyData, compute_stats,
};
use base64::Engine as _;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformInfo {
    pub os: String,
    pub arch: String,
    pub is_mobile: bool,
    pub tinyasr_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictationStatusEvent {
    /// "idle" | "listening" | "processing" | "done" | "error"
    pub state: String,
    /// "hold" | "locked" | "manual" | "mobile"
    pub mode: String,
    pub language: String,
    pub message: Option<String>,
    pub final_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeetingStatusEvent {
    /// "idle" | "recording" | "processing" | "done" | "error"
    pub state: String,
    pub title: String,
    pub has_system_audio: bool,
    pub elapsed_ms: u64,
    pub message: Option<String>,
    pub session_id: Option<String>,
}

struct ActiveDictation {
    _capture: Option<AudioCapture>,
    pcm_tx: Option<Sender<Vec<f32>>>,
    cancelled: Arc<AtomicBool>,
    mode: String,
}

struct ActiveMeeting {
    title: String,
    started_at: std::time::Instant,
    _mic_capture: Option<AudioCapture>,
    _sys_capture: Option<AudioCapture>,
    mic_buf: Arc<Mutex<Vec<f32>>>,
    sys_buf: Arc<Mutex<Vec<f32>>>,
    has_system_audio: bool,
    stop_flag: Arc<AtomicBool>,
}

/// Shared by the whole process: the Android voice keyboard can dictate before
/// any activity has created the Tauri app.
#[derive(Clone)]
pub struct AppState(Arc<AppCore>);

impl std::ops::Deref for AppState {
    type Target = AppCore;
    fn deref(&self) -> &AppCore {
        &self.0
    }
}

pub struct AppCore {
    app: OnceLock<AppHandle>,
    pub storage: Storage,
    pub settings: Mutex<Settings>,
    pub vocabulary: Mutex<VocabularyData>,
    pub history: Mutex<Vec<HistoryItem>>,
    pub sessions: Mutex<Vec<SessionRecord>>,
    pub custom_models: Mutex<Vec<CustomHfModel>>,
    pub runtime: Arc<Mutex<TinyAsrRuntime>>,
    pub multi_runtime: Arc<Mutex<MultiEngineRuntime>>,
    active: Mutex<Option<ActiveDictation>>,
    active_meeting: Mutex<Option<ActiveMeeting>>,
    current_status: Mutex<DictationStatusEvent>,
    meeting_status: Mutex<MeetingStatusEvent>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    hotkey_sm: Arc<Mutex<hotkey::HotkeyStateMachine>>,
}

impl AppState {
    fn new(storage: Storage) -> Self {
        let settings = storage.load_settings();
        let vocabulary = storage.load_vocabulary();
        let history = storage.load_history();
        let sessions = storage.load_sessions();
        let custom_models = storage.load_custom_models();
        let runtime = Arc::new(Mutex::new(TinyAsrRuntime::new(
            storage.models_dir(),
            settings.threads,
            settings.use_tinypar,
        )));
        let multi_runtime = Arc::new(Mutex::new(MultiEngineRuntime::default()));

        let initial_lang = settings.language.clone();
        Self(Arc::new(AppCore {
            app: OnceLock::new(),
            storage,
            settings: Mutex::new(settings),
            vocabulary: Mutex::new(vocabulary),
            history: Mutex::new(history),
            sessions: Mutex::new(sessions),
            custom_models: Mutex::new(custom_models),
            runtime,
            multi_runtime,
            active: Mutex::new(None),
            active_meeting: Mutex::new(None),
            current_status: Mutex::new(DictationStatusEvent {
                state: "idle".to_string(),
                mode: "manual".to_string(),
                language: initial_lang,
                message: None,
                final_text: None,
            }),
            meeting_status: Mutex::new(MeetingStatusEvent {
                state: "idle".to_string(),
                title: String::new(),
                has_system_audio: false,
                elapsed_ms: 0,
                message: None,
                session_id: None,
            }),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            hotkey_sm: Arc::new(Mutex::new(hotkey::HotkeyStateMachine::default())),
        }))
    }

    fn emit<T: Serialize + Clone>(&self, event: &str, payload: T) {
        if let Some(app) = self.app.get() {
            let _ = app.emit(event, payload);
        }
    }
}

fn emit_status(state: &AppState, status: DictationStatusEvent) {
    if let Ok(mut cur) = state.current_status.lock() {
        *cur = status.clone();
    }
    #[cfg(target_os = "android")]
    if android_dictation::is_native(&status.mode) {
        android_dictation::notify(&status);
    }
    state.emit("dictation-status", status);
}

fn emit_meeting_status(app: &AppHandle, status: MeetingStatusEvent) {
    if let Some(state) = app.try_state::<AppState>()
        && let Ok(mut cur) = state.meeting_status.lock() {
            *cur = status.clone();
        }
    let _ = app.emit("meeting-status", status);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn position_and_show_pill(state: &AppState) {
    let Some(app) = state.app.get() else { return };
    let show_pill = app
        .try_state::<AppState>()
        .and_then(|s| s.settings.lock().ok().map(|c| c.show_pill))
        .unwrap_or(true);
    if !show_pill {
        return;
    }

    if let Some(pill) = app.get_webview_window("pill") {
        if let Ok(Some(monitor)) = pill.current_monitor().or_else(|_| pill.primary_monitor()) {
            let mon_size = monitor.size();
            let mon_pos = monitor.position();
            let scale = monitor.scale_factor();
            let pill_w = (440.0 * scale) as i32;
            let pill_h = (96.0 * scale) as i32;
            let margin_bottom = (42.0 * scale) as i32;
            let x = mon_pos.x + ((mon_size.width as i32 - pill_w) / 2);
            let y = mon_pos.y + (mon_size.height as i32 - pill_h - margin_bottom);
            let _ = pill.set_position(tauri::PhysicalPosition::new(x, y));
        }
        let _ = pill.show();
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn position_and_show_pill(_state: &AppState) {}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn hide_pill_delayed(state: &AppState, delay_ms: u64) {
    let Some(app) = state.app.get().cloned() else { return };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        let still_idle_or_done = app
            .try_state::<AppState>()
            .and_then(|s| s.current_status.lock().ok().map(|st| st.state.clone()))
            .map(|st| st == "done" || st == "idle" || st == "error")
            .unwrap_or(true);
        if still_idle_or_done
            && let Some(pill) = app.get_webview_window("pill") {
                let _ = pill.hide();
            }
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn hide_pill_delayed(_state: &AppState, _delay_ms: u64) {}

// ─────────────────────────────── Quick Dictation Engine ───────────────────────────────

fn begin_dictation_session(
    state: &AppState,
    mode: &str,
    auto_paste: bool,
    use_native_mic: bool,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    let _start = android_dictation::CAPTURE.lock().map_err(|_| "Error de captura")?;
    #[cfg(target_os = "android")]
    android_dictation::check_available(state)?;

    {
        let guard = state.active.lock().map_err(|_| "State lock error")?;
        if guard.is_some() {
            return Ok(());
        }
    }

    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let vocab = state
        .vocabulary
        .lock()
        .map_err(|_| "Vocabulary lock error")?
        .clone();

    let installed = model_manager::installed_packs(&state.storage.models_dir());
    if installed.is_empty() && settings.asr_engine == AsrEngineKind::TinyAsr {
        let msg = "Descarga al menos un idioma en 'Idiomas' para empezar a dictar.".to_string();
        position_and_show_pill(state);
        emit_status(
            state,
            DictationStatusEvent {
                state: "error".to_string(),
                mode: mode.to_string(),
                language: settings.language.clone(),
                message: Some(msg.clone()),
                final_text: None,
            },
        );
        hide_pill_delayed(state, 2800);
        return Err(msg);
    }

    let (pcm_tx, pcm_rx) = mpsc::channel::<Vec<f32>>();
    let cancelled = Arc::new(AtomicBool::new(false));

    let capture = if use_native_mic {
        let state_for_level = state.clone();
        let last_emit = Arc::new(Mutex::new(std::time::Instant::now()));
        let cap = audio::start_capture(settings.microphone.as_deref(), pcm_tx.clone(), move |ev| {
            if let Ok(mut t) = last_emit.lock()
                && t.elapsed().as_millis() >= 38 {
                    *t = std::time::Instant::now();
                    state_for_level.emit("audio-level", ev);
                }
        })?;
        Some(cap)
    } else {
        None
    };

    {
        let mut active = state.active.lock().map_err(|_| "Active lock error")?;
        *active = Some(ActiveDictation {
            _capture: capture,
            pcm_tx: Some(pcm_tx),
            cancelled: cancelled.clone(),
            mode: mode.to_string(),
        });
    }

    position_and_show_pill(state);
    emit_status(
        state,
        DictationStatusEvent {
            state: "listening".to_string(),
            mode: mode.to_string(),
            language: settings.language.clone(),
            message: None,
            final_text: None,
        },
    );

    let runtime = state.runtime.clone();
    let multi_runtime = state.multi_runtime.clone();
    let models_dir = state.storage.models_dir();
    let custom_models = state
        .custom_models
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let session_state = state.clone();
    let mode_owned = mode.to_string();

    std::thread::spawn(move || {
        let partial_state = session_state.clone();
        let result = if settings.asr_engine != AsrEngineKind::TinyAsr
            && let Some(model_id) = settings.active_model_id.as_deref()
            && let Some(hf_model) = hf_hub::find_hf_model(model_id, &custom_models)
            && hf_model.engine == settings.asr_engine
        {
            let started = std::time::Instant::now();
            let engine_label = match hf_model.engine {
                AsrEngineKind::Whisper => "Whisper",
                AsrEngineKind::Moonshine => "Moonshine",
                AsrEngineKind::TinyAsr => "TinyASR",
            };
            partial_state.emit(
                "dictation-partial",
                PartialTranscriptEvent {
                    committed: String::new(),
                    open: format!("Grabando para {engine_label} ({})...", hf_model.name),
                    tail: String::new(),
                    full_preview: format!("Grabando para {engine_label}..."),
                    language: settings.language.clone(),
                },
            );
            let mut pcm_buf = Vec::<f32>::new();
            while let Ok(chunk) = pcm_rx.recv() {
                if cancelled.load(Ordering::Relaxed) {
                    break;
                }
                if pcm_buf.len() < security::MAX_MEETING_SAMPLES {
                    let rem = security::MAX_MEETING_SAMPLES - pcm_buf.len();
                    pcm_buf.extend_from_slice(&chunk[..chunk.len().min(rem)]);
                }
            }
            if cancelled.load(Ordering::Relaxed) {
                Ok(TranscriptionResult {
                    raw_text: String::new(),
                    language: settings.language.clone(),
                    model_file: hf_model.id.clone(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    word_count: 0,
                })
            } else {
                emit_status(
                    &session_state,
                    DictationStatusEvent {
                        state: "processing".to_string(),
                        mode: mode_owned.clone(),
                        language: settings.language.clone(),
                        message: Some(format!("Transcribiendo con {engine_label}...")),
                        final_text: None,
                    },
                );
                let dur_ms = started.elapsed().as_millis() as u64;
                multi_runtime
                    .lock()
                    .map_err(|_| "Multi-engine lock poisoned".to_string())
                    .and_then(|mut rt| {
                        rt.transcribe(&models_dir, &hf_model, &pcm_buf, &settings.language)
                    })
                    .map(|out| {
                        let wc = out.raw_text.split_whitespace().count();
                        TranscriptionResult {
                            raw_text: out.raw_text,
                            language: out.language,
                            model_file: out.model_label,
                            duration_ms: dur_ms,
                            word_count: wc,
                        }
                    })
            }
        } else {
            engine::run_streaming_session(
                runtime,
                pcm_rx,
                settings.clone(),
                vocab.clone(),
                cancelled.clone(),
                move |partial: PartialTranscriptEvent| {
                    partial_state.emit("dictation-partial", partial);
                },
            )
        };

        // Model initialization can fail before the Android recorder has stopped.
        #[cfg(target_os = "android")]
        if result.is_err()
            && let Ok(mut active) = session_state.active.lock()
            && active.as_ref().is_some_and(|s| Arc::ptr_eq(&s.cancelled, &cancelled))
        {
            active.take();
        }
        if cancelled.load(Ordering::Relaxed) {
            emit_status(
                &session_state,
                DictationStatusEvent {
                    state: "idle".to_string(),
                    mode: mode_owned,
                    language: settings.language,
                    message: Some("Cancelado".to_string()),
                    final_text: None,
                },
            );
            hide_pill_delayed(&session_state, 400);
            return;
        }

        match result {
            Ok(tr) => {
                if tr.raw_text.trim().is_empty() {
                    emit_status(
                        &session_state,
                        DictationStatusEvent {
                            state: "idle".to_string(),
                            mode: mode_owned,
                            language: tr.language,
                            message: Some("No se detectó voz".to_string()),
                            final_text: None,
                        },
                    );
                    hide_pill_delayed(&session_state, 1200);
                    return;
                }

                emit_status(
                    &session_state,
                    DictationStatusEvent {
                        state: "processing".to_string(),
                        mode: mode_owned.clone(),
                        language: tr.language.clone(),
                        message: Some("Refinando texto...".to_string()),
                        final_text: None,
                    },
                );

                tauri::async_runtime::spawn(async move {
                    let processed =
                        pipeline::process_transcript(&tr.raw_text, &tr.language, &settings, &vocab)
                            .await;

                    let final_text = processed.final_text.clone();
                    let word_count = final_text.split_whitespace().count();
                    let wpm = if tr.duration_ms > 200 {
                        ((word_count as f64) / (tr.duration_ms as f64 / 60_000.0)).round() as u32
                    } else {
                        0
                    };

                    if !final_text.is_empty() {
                        if auto_paste {
                            if let Err(err) = injector::inject_text(
                                &final_text,
                                settings.paste_mode,
                                settings.restore_clipboard && !settings.auto_copy_transcript,
                                settings.restore_clipboard_delay_ms,
                            ) {
                                log::warn!("Auto-paste failed: {err}");
                            }
                        } else if settings.auto_copy_transcript {
                            let _ = injector::copy_to_clipboard(&final_text);
                        }
                    }

                    let item = HistoryItem {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now(),
                        raw_text: processed.raw_text,
                        final_text: final_text.clone(),
                        language: tr.language.clone(),
                        model_file: tr.model_file,
                        duration_ms: tr.duration_ms,
                        word_count,
                        wpm,
                        pipeline_mode: settings.pipeline_mode,
                        llm_used: processed.llm_used,
                    };

                    if let Ok(mut hist) = session_state.history.lock() {
                        hist.insert(0, item.clone());
                        if hist.len() > 500 {
                            hist.truncate(500);
                        }
                        let _ = session_state.storage.save_history(&hist);
                    }

                    session_state.emit("dictation-completed", &item);
                    emit_status(
                        &session_state,
                        DictationStatusEvent {
                            state: "done".to_string(),
                            mode: mode_owned,
                            language: tr.language,
                            message: None,
                            final_text: Some(final_text),
                        },
                    );
                    hide_pill_delayed(&session_state, 1600);
                });
            }
            Err(err) => {
                emit_status(
                    &session_state,
                    DictationStatusEvent {
                        state: "error".to_string(),
                        mode: mode_owned,
                        language: settings.language,
                        message: Some(err),
                        final_text: None,
                    },
                );
                hide_pill_delayed(&session_state, 3000);
            }
        }
    });

    Ok(())
}

fn finish_dictation_session(state: &AppState, cancel: bool) {
    let dropped = {
        let mut active = match state.active.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        active.take()
    };

    if let Some(mut session) = dropped {
        if cancel {
            session.cancelled.store(true, Ordering::Relaxed);
        } else {
            emit_status(
                state,
                DictationStatusEvent {
                    state: "processing".to_string(),
                    mode: session.mode.clone(),
                    language: state
                        .settings
                        .lock()
                        .map(|s| s.language.clone())
                        .unwrap_or_else(|_| "es".to_string()),
                    message: Some("Finalizando transcripción...".to_string()),
                    final_text: None,
                },
            );
        }
        let _ = session.pcm_tx.take();
        let _ = session._capture.take();
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if cancel
        && let Ok(mut sm) = state.hotkey_sm.lock() {
            sm.reset();
        }
}

// ─────────────────────────────── Live Meeting / Session Engine ───────────────────────────────

fn begin_meeting_session(
    app: &AppHandle,
    title: Option<String>,
    use_native_audio: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    #[cfg(target_os = "android")]
    let _start = android_dictation::CAPTURE.lock().map_err(|_| "Error de captura")?;
    #[cfg(target_os = "android")]
    android_dictation::check_available(&state)?;
    {
        let guard = state
            .active_meeting
            .lock()
            .map_err(|_| "Meeting lock error")?;
        if guard.is_some() {
            return Ok(());
        }
    }

    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();

    let installed = model_manager::installed_packs(&state.storage.models_dir());
    if installed.is_empty() {
        return Err(
            "Descarga al menos un modelo de idioma en 'Idiomas' antes de grabar una sesión."
                .to_string(),
        );
    }

    let session_title = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| format!("Sesión {}", Utc::now().format("%d/%m %H:%M")));

    let mic_buf = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sys_buf = Arc::new(Mutex::new(Vec::<f32>::new()));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let want_mic = matches!(
        settings.session_audio_source,
        crate::storage::SessionAudioSource::Both | crate::storage::SessionAudioSource::MicOnly
    );
    let want_sys = matches!(
        settings.session_audio_source,
        crate::storage::SessionAudioSource::Both | crate::storage::SessionAudioSource::SystemOnly
    ) && settings.capture_system_audio;

    let (mic_capture, sys_capture, has_sys) = if use_native_audio {
        // Track A: Selected Microphone input (Tú)
        let mic_cap = if want_mic {
            let (mic_tx, mic_rx) = mpsc::channel::<Vec<f32>>();
            let mic_buf_bg = mic_buf.clone();
            std::thread::spawn(move || {
                while let Ok(chunk) = mic_rx.recv() {
                    if let Ok(mut b) = mic_buf_bg.lock()
                        && b.len() < security::MAX_MEETING_SAMPLES
                    {
                        let remaining = security::MAX_MEETING_SAMPLES - b.len();
                        b.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                    }
                }
            });
            let app_lvl = app.clone();
            let last_emit = Arc::new(Mutex::new(std::time::Instant::now()));
            Some(audio::start_capture(
                settings.microphone.as_deref(),
                mic_tx,
                move |ev| {
                    if let Ok(mut t) = last_emit.lock()
                        && t.elapsed().as_millis() >= 60 {
                            *t = std::time::Instant::now();
                            let _ = app_lvl.emit("meeting-audio-level", ev);
                        }
                },
            )?)
        } else {
            None
        };

        // Track B: Selected System Output Audio (Windows 11 WASAPI Loopback / Monitor)
        let sys_cap = if want_sys {
            let (sys_tx, sys_rx) = mpsc::channel::<Vec<f32>>();
            let sys_buf_bg = sys_buf.clone();
            std::thread::spawn(move || {
                while let Ok(chunk) = sys_rx.recv() {
                    if let Ok(mut b) = sys_buf_bg.lock()
                        && b.len() < security::MAX_MEETING_SAMPLES
                    {
                        let remaining = security::MAX_MEETING_SAMPLES - b.len();
                        b.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                    }
                }
            });
            let app_lvl_sys = app.clone();
            let emit_sys_lvl = !want_mic;
            let last_emit_sys = Arc::new(Mutex::new(std::time::Instant::now()));
            audio::start_system_loopback_capture(
                settings.system_audio_device.as_deref(),
                sys_tx,
                move |ev| {
                    if emit_sys_lvl
                        && let Ok(mut t) = last_emit_sys.lock()
                            && t.elapsed().as_millis() >= 60 {
                                *t = std::time::Instant::now();
                                let _ = app_lvl_sys.emit("meeting-audio-level", ev);
                            }
                },
            )?
        } else {
            None
        };

        if mic_cap.is_none() && sys_cap.is_none() {
            return Err(
                "No se pudo abrir el dispositivo de salida seleccionado (WASAPI Loopback / Monitor). Selecciona otro dispositivo o activa el Micrófono."
                    .to_string(),
            );
        }

        let has_sys = sys_cap.is_some();
        (mic_cap, sys_cap, has_sys)
    } else {
        (None, None, false)
    };

    let started_at = std::time::Instant::now();
    {
        let mut active = state
            .active_meeting
            .lock()
            .map_err(|_| "Meeting lock error")?;
        *active = Some(ActiveMeeting {
            title: session_title.clone(),
            started_at,
            _mic_capture: mic_capture,
            _sys_capture: sys_capture,
            mic_buf,
            sys_buf,
            has_system_audio: has_sys,
            stop_flag: stop_flag.clone(),
        });
    }

    emit_meeting_status(
        app,
        MeetingStatusEvent {
            state: "recording".to_string(),
            title: session_title.clone(),
            has_system_audio: has_sys,
            elapsed_ms: 0,
            message: Some(if has_sys {
                "Grabando Micrófono (Tú) + Audio del sistema".to_string()
            } else {
                "Grabando sesión por micrófono".to_string()
            }),
            session_id: None,
        },
    );

    // Emit elapsed timer every second while recording
    let app_timer = app.clone();
    tauri::async_runtime::spawn(async move {
        while !stop_flag.load(Ordering::Relaxed) {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            emit_meeting_status(
                &app_timer,
                MeetingStatusEvent {
                    state: "recording".to_string(),
                    title: session_title.clone(),
                    has_system_audio: has_sys,
                    elapsed_ms: started_at.elapsed().as_millis() as u64,
                    message: None,
                    session_id: None,
                },
            );
        }
    });

    Ok(())
}

fn finish_meeting_session(app: &AppHandle, cancel: bool) {
    let state = app.state::<AppState>();
    let active = {
        let mut guard = match state.active_meeting.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        guard.take()
    };

    let Some(meeting) = active else {
        return;
    };

    meeting.stop_flag.store(true, Ordering::Relaxed);
    let elapsed_ms = meeting.started_at.elapsed().as_millis() as u64;
    let title = meeting.title.clone();
    let has_sys = meeting.has_system_audio;
    let mic_pcm = meeting
        .mic_buf
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default();
    let sys_pcm = if has_sys {
        meeting.sys_buf.lock().ok().map(|v| v.clone())
    } else {
        None
    };
    drop(meeting);

    if cancel {
        emit_meeting_status(
            app,
            MeetingStatusEvent {
                state: "idle".to_string(),
                title,
                has_system_audio: has_sys,
                elapsed_ms,
                message: Some("Sesión cancelada".to_string()),
                session_id: None,
            },
        );
        return;
    }

    emit_meeting_status(
        app,
        MeetingStatusEvent {
            state: "processing".to_string(),
            title: title.clone(),
            has_system_audio: has_sys,
            elapsed_ms,
            message: Some("Transcribiendo con TinyASR y detectando hablantes...".to_string()),
            session_id: None,
        },
    );

    let settings = state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let vocab = state
        .vocabulary
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default();
    let runtime = state.runtime.clone();
    let multi_runtime = state.multi_runtime.clone();
    let custom_models = state
        .custom_models
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let models_dir = state.storage.models_dir();
    let recordings_dir = state.storage.recordings_dir();
    let app_done = app.clone();

    tauri::async_runtime::spawn(async move {
        match sessions::build_session_record(
            runtime,
            multi_runtime,
            &models_dir,
            &recordings_dir,
            custom_models,
            title.clone(),
            "live_meeting",
            None,
            None,
            mic_pcm,
            sys_pcm,
            settings.clone(),
            vocab,
            None,
            None,
        )
        .await
        {
            Ok(mut record) => {
                if settings.auto_process_sessions
                    && settings.llm.provider != LlmProvider::None
                    && let Ok(analysis) = session_ai::process_session_with_ai(
                        &models_dir,
                        &record,
                        &settings,
                        &settings.default_session_template,
                        None,
                        None,
                    )
                    .await
                {
                    record.analyses.insert(0, analysis);
                }
                if settings.auto_copy_transcript {
                    let md = sessions::format_session_markdown(&record);
                    let _ = injector::copy_to_clipboard(&md);
                }
                if let Some(st) = app_done.try_state::<AppState>() {
                    // Auto-save Markdown transcript file to disk
                    let _ = sessions::export_session_to_disk(
                        &st.storage.transcripts_dir(),
                        &record,
                        "md",
                    );
                    if let Ok(mut list) = st.sessions.lock() {
                        list.insert(0, record.clone());
                        let _ = st.storage.save_sessions(&list);
                    }
                }
                let _ = app_done.emit("session-completed", &record);
                emit_meeting_status(
                    &app_done,
                    MeetingStatusEvent {
                        state: "done".to_string(),
                        title: record.title,
                        has_system_audio: has_sys,
                        elapsed_ms: record.duration_ms,
                        message: Some("Transcripción lista".to_string()),
                        session_id: Some(record.id),
                    },
                );
            }
            Err(err) => {
                emit_meeting_status(
                    &app_done,
                    MeetingStatusEvent {
                        state: "error".to_string(),
                        title,
                        has_system_audio: has_sys,
                        elapsed_ms,
                        message: Some(err),
                        session_id: None,
                    },
                );
            }
        }
    });
}

fn toggle_meeting_from_hotkey(app: &AppHandle) {
    let is_recording = app
        .try_state::<AppState>()
        .and_then(|s| s.active_meeting.lock().ok().map(|g| g.is_some()))
        .unwrap_or(false);
    if is_recording {
        finish_meeting_session(app, false);
    } else {
        let _ = begin_meeting_session(app, None, true);
    }
}

// ─────────────────────────────── Tauri Commands ───────────────────────────────

#[tauri::command]
fn get_platform_info() -> PlatformInfo {
    PlatformInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        is_mobile: cfg!(any(target_os = "android", target_os = "ios")),
        tinyasr_version: tinyasr::version(),
    }
}

#[tauri::command]
async fn global_pill(window: tauri::WebviewWindow, action: String) -> Result<String, String> {
    #[cfg(target_os = "android")]
    return android_dictation::control(window, "globalPill", action).await;
    #[cfg(not(target_os = "android"))]
    {
        let _ = (window, action);
        Err("Solo disponible en Android".into())
    }
}

#[tauri::command]
async fn voice_keyboard(window: tauri::WebviewWindow, action: String) -> Result<String, String> {
    #[cfg(target_os = "android")]
    return android_dictation::control(window, "voiceKeyboard", action).await;
    #[cfg(not(target_os = "android"))]
    {
        let _ = (window, action);
        Err("Solo disponible en Android".into())
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock error".to_string())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    let (old_shortcut, old_meeting) = state
        .settings
        .lock()
        .map(|s| (s.shortcut.clone(), s.meeting_shortcut.clone()))
        .unwrap_or_default();

    state.storage.save_settings(&settings)?;
    {
        let mut cur = state
            .settings
            .lock()
            .map_err(|_| "Settings lock error".to_string())?;
        *cur = settings.clone();
    }
    if let Ok(mut rt) = state.runtime.lock() {
        rt.update_config(settings.threads, settings.use_tinypar);
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if old_shortcut != settings.shortcut || old_meeting != settings.meeting_shortcut {
        let _ = bind_global_hotkeys(&app, &settings.shortcut, &settings.meeting_shortcut);
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = (&app, old_shortcut, old_meeting);

    let _ = app.emit("settings-updated", &settings);
    Ok(settings)
}

#[tauri::command]
fn get_vocabulary(state: State<'_, AppState>) -> Result<VocabularyData, String> {
    state
        .vocabulary
        .lock()
        .map(|v| v.clone())
        .map_err(|_| "Vocabulary lock error".to_string())
}

#[tauri::command]
fn save_vocabulary(
    state: State<'_, AppState>,
    vocabulary: VocabularyData,
) -> Result<VocabularyData, String> {
    state.storage.save_vocabulary(&vocabulary)?;
    let mut cur = state
        .vocabulary
        .lock()
        .map_err(|_| "Vocabulary lock error".to_string())?;
    *cur = vocabulary.clone();
    Ok(vocabulary)
}

#[tauri::command]
fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryItem>, String> {
    state
        .history
        .lock()
        .map(|h| h.clone())
        .map_err(|_| "History lock error".to_string())
}

#[tauri::command]
fn delete_history_item(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut hist = state
        .history
        .lock()
        .map_err(|_| "History lock error".to_string())?;
    hist.retain(|item| item.id != id);
    state.storage.save_history(&hist)
}

#[tauri::command]
fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    let mut hist = state
        .history
        .lock()
        .map_err(|_| "History lock error".to_string())?;
    hist.clear();
    state.storage.save_history(&hist)
}

#[tauri::command]
fn get_stats(state: State<'_, AppState>) -> Result<UsageStats, String> {
    let hist = state
        .history
        .lock()
        .map_err(|_| "History lock error".to_string())?;
    Ok(compute_stats(&hist))
}

#[tauri::command]
fn list_models(state: State<'_, AppState>) -> ModelCatalogOverview {
    model_manager::list_catalog(&state.storage.models_dir())
}

#[tauri::command]
async fn download_model(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let dir = state.storage.models_dir();
    model_manager::download_model(&app, &dir, &id).await?;
    Ok(())
}

#[tauri::command]
fn delete_model(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let file = model_manager::resolve_model_file_for_id(&id)?;
    if let Ok(mut rt) = state.runtime.lock() {
        rt.evict_model(&file);
    }
    model_manager::delete_model(&state.storage.models_dir(), &id)
}

#[tauri::command]
fn list_hf_models(state: State<'_, AppState>) -> Result<Vec<HfModelStatus>, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let custom = state
        .custom_models
        .lock()
        .map_err(|_| "Custom models lock error")?
        .clone();
    Ok(hf_hub::list_hf_model_statuses(
        &state.storage.models_dir(),
        &custom,
        settings.asr_engine,
        settings.active_model_id.as_deref(),
    ))
}

#[tauri::command]
async fn search_huggingface(
    query: String,
    engine: Option<AsrEngineKind>,
) -> Result<Vec<HfSearchHit>, String> {
    hf_hub::search_huggingface_models(&query, engine).await
}

#[tauri::command]
async fn inspect_huggingface_repo(repo_input: String) -> Result<HfRepoInspection, String> {
    hf_hub::inspect_huggingface_repo(&repo_input).await
}

#[tauri::command]
async fn import_and_download_hf_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model: CustomHfModel,
) -> Result<CustomHfModel, String> {
    // Validate repo & paths before touching disk
    let safe_repo = security::validate_hf_repo_id(&model.repo_id)?;
    let mut sanitized = model;
    sanitized.repo_id = safe_repo;
    sanitized.id = security::sanitize_filename(&sanitized.id, "hf_model");

    if sanitized.custom {
        let mut custom = state
            .custom_models
            .lock()
            .map_err(|_| "Custom models lock error")?;
        if let Some(existing) = custom.iter_mut().find(|m| m.id == sanitized.id) {
            *existing = sanitized.clone();
        } else {
            custom.push(sanitized.clone());
        }
        state.storage.save_custom_models(&custom)?;
    }

    let models_dir = state.storage.models_dir();
    let app_ev = app.clone();
    hf_hub::download_hf_model(&models_dir, &sanitized, move |ev| {
        let _ = app_ev.emit("model-download-progress", ev);
    })
    .await?;

    Ok(sanitized)
}

#[tauri::command]
fn delete_hf_model(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let custom_snapshot = state
        .custom_models
        .lock()
        .map_err(|_| "Custom models lock error")?
        .clone();
    let model = hf_hub::find_hf_model(&id, &custom_snapshot)
        .ok_or_else(|| format!("Modelo '{id}' no encontrado."))?;

    if let Ok(mut mrt) = state.multi_runtime.lock() {
        mrt.clear_cache();
    }
    hf_hub::delete_hf_model_files(&state.storage.models_dir(), &model)?;

    if model.custom {
        let mut custom = state
            .custom_models
            .lock()
            .map_err(|_| "Custom models lock error")?;
        custom.retain(|m| m.id != id);
        state.storage.save_custom_models(&custom)?;
    }

    // If this model was active, revert gracefully to TinyASR
    if let Ok(mut cfg) = state.settings.lock()
        && cfg.active_model_id.as_deref() == Some(id.as_str())
    {
        cfg.asr_engine = AsrEngineKind::TinyAsr;
        cfg.active_model_id = None;
        let _ = state.storage.save_settings(&cfg);
    }

    Ok(())
}

#[tauri::command]
fn select_asr_model(
    state: State<'_, AppState>,
    engine: AsrEngineKind,
    model_id: Option<String>,
) -> Result<Settings, String> {
    let mut cfg = state.settings.lock().map_err(|_| "Settings lock error")?;
    cfg.asr_engine = engine;
    cfg.active_model_id = if engine == AsrEngineKind::TinyAsr {
        None
    } else {
        model_id
    };
    state.storage.save_settings(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    audio::list_input_devices()
}

#[tauri::command]
fn list_output_audio_devices() -> Vec<AudioDeviceInfo> {
    audio::list_output_devices()
}

#[tauri::command]
fn start_dictation(app: AppHandle, auto_paste: bool) -> Result<(), String> {
    let use_native = !cfg!(any(target_os = "android", target_os = "ios"));
    let mode = if use_native { "manual" } else { "mobile" };
    begin_dictation_session(&app.state::<AppState>(), mode, auto_paste, use_native)
}

#[tauri::command]
fn start_pcm_dictation(app: AppHandle, auto_paste: bool) -> Result<(), String> {
    let mode = if cfg!(any(target_os = "android", target_os = "ios")) {
        "mobile"
    } else {
        "manual"
    };
    begin_dictation_session(&app.state::<AppState>(), mode, auto_paste, false)
}

#[tauri::command]
fn push_pcm_chunk(
    app: AppHandle,
    state: State<'_, AppState>,
    samples: Vec<f32>,
    sample_rate: u32,
) -> Result<(), String> {
    if samples.is_empty() {
        return Ok(());
    }
    let (rms, bars) = analyze_waveform(&samples, 12);
    let _ = app.emit("audio-level", AudioLevelEvent { rms, bars });

    let pcm_16k = if sample_rate == tinyasr::SAMPLE_RATE || sample_rate == 0 {
        samples
    } else {
        tinyasr::lid::resample(&samples, sample_rate, tinyasr::SAMPLE_RATE)
    };

    let guard = state
        .active
        .lock()
        .map_err(|_| "Active dictation lock error".to_string())?;
    if let Some(active) = guard.as_ref()
        && !matches!(active.mode.as_str(), "overlay" | "keyboard")
        && let Some(tx) = active.pcm_tx.as_ref() {
            let _ = tx.send(pcm_16k);
        }
    Ok(())
}

#[tauri::command]
fn stop_dictation(app: AppHandle) {
    finish_dictation_session(&app.state::<AppState>(), false);
}

#[tauri::command]
fn cancel_dictation(app: AppHandle) {
    finish_dictation_session(&app.state::<AppState>(), true);
}

#[tauri::command]
fn get_dictation_status(state: State<'_, AppState>) -> Result<DictationStatusEvent, String> {
    state
        .current_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Status lock error".to_string())
}

// ─────────────────────── Meeting & Audio File Session Commands ───────────────────────

#[tauri::command]
async fn start_meeting_session(
    app: AppHandle,
    window: tauri::WebviewWindow,
    title: Option<String>,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let state = app.state::<AppState>();
        android_dictation::check_available(&state)?;
        let session_title = title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Sesión {}", chrono::Utc::now().format("%Y-%m-%d %H:%M")));
        let res = android_dictation::control(
            window,
            "sessionRecorder",
            format!("start|{session_title}"),
        )
        .await?;
        if res == "microphone" {
            return Err("Concede el permiso de micrófono para grabar la sesión.".to_string());
        }
        emit_meeting_status(
            &app,
            MeetingStatusEvent {
                state: "recording".to_string(),
                title: session_title,
                has_system_audio: false,
                elapsed_ms: 0,
                message: Some("Grabando audio WAV nativo (micrófono del dispositivo)...".to_string()),
                session_id: None,
            },
        );
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = window;
        let use_native = !cfg!(target_os = "ios");
        begin_meeting_session(&app, title, use_native)
    }
}

#[tauri::command]
fn start_meeting_pcm_session(app: AppHandle, title: Option<String>) -> Result<(), String> {
    begin_meeting_session(&app, title, false)
}

#[tauri::command]
fn push_meeting_pcm_chunk(
    app: AppHandle,
    state: State<'_, AppState>,
    samples: Vec<f32>,
    sample_rate: u32,
) -> Result<(), String> {
    if samples.is_empty() {
        return Ok(());
    }
    let (rms, bars) = analyze_waveform(&samples, 12);
    let _ = app.emit("meeting-audio-level", AudioLevelEvent { rms, bars });

    let pcm_16k = if sample_rate == tinyasr::SAMPLE_RATE || sample_rate == 0 {
        samples
    } else {
        tinyasr::lid::resample(&samples, sample_rate, tinyasr::SAMPLE_RATE)
    };

    let guard = state
        .active_meeting
        .lock()
        .map_err(|_| "Active meeting lock error".to_string())?;
    if let Some(meeting) = guard.as_ref()
        && let Ok(mut buf) = meeting.mic_buf.lock()
        && buf.len() < security::MAX_MEETING_SAMPLES
    {
        let remaining = security::MAX_MEETING_SAMPLES - buf.len();
        buf.extend_from_slice(&pcm_16k[..pcm_16k.len().min(remaining)]);
    }
    Ok(())
}

#[tauri::command]
async fn stop_meeting_session(app: AppHandle, window: tauri::WebviewWindow) {
    #[cfg(target_os = "android")]
    {
        if let Ok(res) = android_dictation::control(window, "sessionRecorder", "stop".into()).await
            && res == "stopping"
        {
            let prev = app
                .try_state::<AppState>()
                .and_then(|s| s.meeting_status.lock().ok().map(|m| m.clone()));
            emit_meeting_status(
                &app,
                MeetingStatusEvent {
                    state: "processing".to_string(),
                    title: prev.as_ref().map(|p| p.title.clone()).unwrap_or_default(),
                    has_system_audio: false,
                    elapsed_ms: prev.map(|p| p.elapsed_ms).unwrap_or(0),
                    message: Some("Finalizando archivo WAV y transcribiendo...".to_string()),
                    session_id: None,
                },
            );
            return;
        }
        finish_meeting_session(&app, false);
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = window;
        finish_meeting_session(&app, false);
    }
}

#[tauri::command]
async fn cancel_meeting_session(app: AppHandle, window: tauri::WebviewWindow) {
    #[cfg(target_os = "android")]
    {
        let _ = android_dictation::control(window, "sessionRecorder", "cancel".into()).await;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = window;
    }
    finish_meeting_session(&app, true);
}

#[tauri::command]
fn get_meeting_status(state: State<'_, AppState>) -> Result<MeetingStatusEvent, String> {
    state
        .meeting_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Meeting status lock error".to_string())
}

#[tauri::command]
async fn transcribe_audio_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_name: String,
    audio_base64: String,
    diarization_mode: Option<DiarizationMode>,
    language: Option<String>,
) -> Result<SessionRecord, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let vocab = state
        .vocabulary
        .lock()
        .map_err(|_| "Vocabulary lock error")?
        .clone();
    let runtime = state.runtime.clone();
    let multi_runtime = state.multi_runtime.clone();
    let custom_models = state
        .custom_models
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let models_dir = state.storage.models_dir();
    let recordings_dir = state.storage.recordings_dir();
    let transcripts_dir = state.storage.transcripts_dir();

    security::validate_audio_upload_base64(&audio_base64)?;

    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(audio_base64.trim())
        .map_err(|e| format!("No se pudo leer el archivo codificado: {e}"))?;

    let fname_clone = file_name.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        audio_file::decode_audio_bytes(raw_bytes, Some(&fname_clone))
    })
    .await
    .map_err(|e| format!("Error decodificando archivo de audio: {e}"))??;

    let clean_title = std::path::Path::new(&file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Audio subido")
        .to_string();

    let mut record = sessions::build_session_record(
        runtime,
        multi_runtime,
        &models_dir,
        &recordings_dir,
        custom_models,
        clean_title,
        "audio_file",
        Some(file_name),
        None,
        decoded.pcm_16k,
        None,
        settings.clone(),
        vocab,
        diarization_mode,
        language,
    )
    .await?;

    if settings.auto_process_sessions
        && settings.llm.provider != LlmProvider::None
        && let Ok(analysis) = session_ai::process_session_with_ai(
            &models_dir,
            &record,
            &settings,
            &settings.default_session_template,
            None,
            None,
        )
        .await
    {
        record.analyses.insert(0, analysis);
    }

    if settings.auto_copy_transcript {
        let md = sessions::format_session_markdown(&record);
        let _ = injector::copy_to_clipboard(&md);
    }

    let _ = sessions::export_session_to_disk(&transcripts_dir, &record, "md");

    {
        let mut list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        list.insert(0, record.clone());
        state.storage.save_sessions(&list)?;
    }

    let _ = app.emit("session-completed", &record);
    Ok(record)
}

#[tauri::command]
fn list_sessions(state: State<'_, AppState>) -> Result<Vec<SessionRecord>, String> {
    state
        .sessions
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Sessions lock error".to_string())
}

#[tauri::command]
fn rename_session_speaker(
    state: State<'_, AppState>,
    session_id: String,
    speaker_id: String,
    new_name: String,
) -> Result<SessionRecord, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("El nombre del hablante no puede estar vacío.".to_string());
    }
    let mut list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let session = list
        .iter_mut()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Sesión no encontrada.".to_string())?;

    for spk in &mut session.speakers {
        if spk.id == speaker_id {
            spk.name = trimmed.to_string();
        }
    }
    for seg in &mut session.segments {
        if seg.speaker_id == speaker_id {
            seg.speaker_name = trimmed.to_string();
        }
    }
    let updated = session.clone();
    state.storage.save_sessions(&list)?;
    Ok(updated)
}

#[tauri::command]
fn rename_session_title(
    state: State<'_, AppState>,
    session_id: String,
    new_title: String,
) -> Result<SessionRecord, String> {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return Err("El título no puede estar vacío.".to_string());
    }
    let mut list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let session = list
        .iter_mut()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Sesión no encontrada.".to_string())?;
    session.title = trimmed.to_string();
    let updated = session.clone();
    state.storage.save_sessions(&list)?;
    Ok(updated)
}

#[tauri::command]
fn delete_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let audio_to_remove: Vec<String> = list
        .iter()
        .filter(|s| s.id == id)
        .filter_map(|s| s.audio_file.clone())
        .collect();
    list.retain(|s| s.id != id);
    state.storage.save_sessions(&list)?;
    let recordings_dir = state.storage.recordings_dir();
    for file_name in audio_to_remove {
        if let Ok(path) = security::safe_join_under(&recordings_dir, &file_name) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionAudioPayload {
    pub file_name: String,
    pub mime_type: String,
    pub base64: String,
}

#[tauri::command]
fn get_session_audio(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionAudioPayload, String> {
    let audio_file = {
        let list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        list.iter()
            .find(|s| s.id == session_id)
            .ok_or_else(|| "Sesión no encontrada.".to_string())?
            .audio_file
            .clone()
            .ok_or_else(|| "Esta sesión no tiene archivo de audio original guardado.".to_string())?
    };

    let path = security::safe_join_under(&state.storage.recordings_dir(), &audio_file)?;
    let bytes = std::fs::read(&path)
        .map_err(|e| format!("No se encontró el archivo de audio original ({e})."))?;

    Ok(SessionAudioPayload {
        file_name: audio_file,
        mime_type: "audio/wav".to_string(),
        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

#[tauri::command]
async fn retranscribe_session(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    diarization_mode: Option<DiarizationMode>,
    language: Option<String>,
) -> Result<SessionRecord, String> {
    let existing = {
        let list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        list.iter()
            .find(|s| s.id == session_id)
            .cloned()
            .ok_or_else(|| "Sesión no encontrada.".to_string())?
    };

    let audio_file = existing
        .audio_file
        .clone()
        .ok_or_else(|| "Esta sesión no tiene audio original guardado para re-transcribir.".to_string())?;

    let recordings_dir = state.storage.recordings_dir();
    let wav_path = security::safe_join_under(&recordings_dir, &audio_file)?;
    let raw_bytes = std::fs::read(&wav_path)
        .map_err(|e| format!("No se pudo leer el audio guardado: {e}"))?;

    let fname_decode = audio_file.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        audio_file::decode_audio_bytes(raw_bytes, Some(&fname_decode))
    })
    .await
    .map_err(|e| format!("Error decodificando audio: {e}"))??;

    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let vocab = state
        .vocabulary
        .lock()
        .map_err(|_| "Vocabulary lock error")?
        .clone();
    let custom_models = state
        .custom_models
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let models_dir = state.storage.models_dir();
    let transcripts_dir = state.storage.transcripts_dir();

    let mut rebuilt = sessions::build_session_record(
        state.runtime.clone(),
        state.multi_runtime.clone(),
        &models_dir,
        &recordings_dir,
        custom_models,
        existing.title.clone(),
        &existing.source,
        existing.file_name.clone(),
        Some(audio_file),
        decoded.pcm_16k,
        None,
        settings,
        vocab,
        diarization_mode.or(Some(existing.diarization_mode)),
        language,
    )
    .await?;

    // Preserve identity, timestamp, and any existing AI analyses
    rebuilt.id = existing.id;
    rebuilt.created_at = existing.created_at;
    rebuilt.analyses = existing.analyses;

    let _ = sessions::export_session_to_disk(&transcripts_dir, &rebuilt, "md");

    {
        let mut list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        if let Some(slot) = list.iter_mut().find(|s| s.id == rebuilt.id) {
            *slot = rebuilt.clone();
        } else {
            list.insert(0, rebuilt.clone());
        }
        state.storage.save_sessions(&list)?;
    }

    let _ = app.emit("session-completed", &rebuilt);
    Ok(rebuilt)
}

#[tauri::command]
fn export_session_transcript(
    state: State<'_, AppState>,
    session_id: String,
    format: String,
) -> Result<ExportedFileResult, String> {
    let list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let session = list
        .iter()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Sesión no encontrada.".to_string())?;
    sessions::export_session_to_disk(&state.storage.transcripts_dir(), session, &format)
}

#[tauri::command]
fn list_local_llms(state: State<'_, AppState>) -> Result<Vec<LocalLlmStatus>, String> {
    let active_id = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .active_local_llm_id
        .clone();
    Ok(local_llm::list_local_llm_statuses(
        &state.storage.models_dir(),
        active_id.as_deref(),
    ))
}

#[tauri::command]
async fn download_local_llm(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let models_dir = state.storage.models_dir();
    let app_ev = app.clone();
    local_llm::download_local_llm(&models_dir, &id, move |ev| {
        let _ = app_ev.emit("model-download-progress", ev);
    })
    .await
}

#[tauri::command]
fn delete_local_llm(state: State<'_, AppState>, id: String) -> Result<(), String> {
    local_llm::delete_local_llm(&state.storage.models_dir(), &id)?;
    if let Ok(mut cfg) = state.settings.lock()
        && cfg.active_local_llm_id.as_deref() == Some(id.as_str())
    {
        cfg.active_local_llm_id = None;
        let _ = state.storage.save_settings(&cfg);
    }
    Ok(())
}

#[tauri::command]
fn select_local_llm(state: State<'_, AppState>, id: String) -> Result<Settings, String> {
    let mut cfg = state.settings.lock().map_err(|_| "Settings lock error")?;
    cfg.active_local_llm_id = Some(id);
    cfg.llm.provider = LlmProvider::EmbeddedLocal;
    state.storage.save_settings(&cfg)?;
    Ok(cfg.clone())
}

#[tauri::command]
fn list_ai_templates() -> Vec<AiTemplateSpec> {
    session_ai::list_ai_templates()
}

#[tauri::command]
fn build_session_ai_prompt(
    state: State<'_, AppState>,
    session_id: String,
    template_id: String,
    custom_prompt: Option<String>,
) -> Result<String, String> {
    let list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let session = list
        .iter()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Sesión no encontrada.".to_string())?;
    Ok(session_ai::build_ready_prompt(
        session,
        &template_id,
        custom_prompt.as_deref(),
    ))
}

#[tauri::command]
async fn process_session_ai(
    state: State<'_, AppState>,
    session_id: String,
    template_id: String,
    custom_prompt: Option<String>,
    provider_override: Option<LlmProvider>,
) -> Result<SessionRecord, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let session_snapshot = {
        let list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        list.iter()
            .find(|s| s.id == session_id)
            .cloned()
            .ok_or_else(|| "Sesión no encontrada.".to_string())?
    };

    let models_dir = state.storage.models_dir();
    let analysis = session_ai::process_session_with_ai(
        &models_dir,
        &session_snapshot,
        &settings,
        &template_id,
        custom_prompt,
        provider_override,
    )
    .await?;

    let updated = {
        let mut list = state
            .sessions
            .lock()
            .map_err(|_| "Sessions lock error")?;
        let session = list
            .iter_mut()
            .find(|s| s.id == session_id)
            .ok_or_else(|| "Sesión no encontrada.".to_string())?;
        session.analyses.insert(0, analysis.clone());
        let cloned = session.clone();
        state.storage.save_sessions(&list)?;
        cloned
    };

    if settings.auto_copy_transcript {
        let _ = injector::copy_to_clipboard(&analysis.output_markdown);
    }
    let _ = sessions::export_session_to_disk(&state.storage.transcripts_dir(), &updated, "md");

    Ok(updated)
}

#[tauri::command]
fn delete_session_analysis(
    state: State<'_, AppState>,
    session_id: String,
    analysis_id: String,
) -> Result<SessionRecord, String> {
    let mut list = state
        .sessions
        .lock()
        .map_err(|_| "Sessions lock error")?;
    let session = list
        .iter_mut()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Sesión no encontrada.".to_string())?;
    session.analyses.retain(|a| a.id != analysis_id);
    let updated = session.clone();
    state.storage.save_sessions(&list)?;
    Ok(updated)
}

#[tauri::command]
async fn preview_pipeline(
    state: State<'_, AppState>,
    sample_text: String,
    language: String,
) -> Result<PipelineOutput, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    let vocab = state
        .vocabulary
        .lock()
        .map_err(|_| "Vocabulary lock error")?
        .clone();
    Ok(pipeline::process_transcript(&sample_text, &language, &settings, &vocab).await)
}

#[tauri::command]
async fn test_llm(config: LlmConfig) -> Result<String, String> {
    pipeline::test_llm_connection(&config).await
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    injector::copy_to_clipboard(&text)
}

#[tauri::command]
fn paste_text_now(
    state: State<'_, AppState>,
    text: String,
) -> Result<injector::InjectionResult, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error")?
        .clone();
    injector::inject_text(
        &text,
        settings.paste_mode,
        settings.restore_clipboard,
        settings.restore_clipboard_delay_ms,
    )
}

#[tauri::command]
fn show_pill_preview(app: AppHandle) {
    let state = app.state::<AppState>().inner().clone();
    position_and_show_pill(&state);
    emit_status(
        &state,
        DictationStatusEvent {
            state: "listening".to_string(),
            mode: "hold".to_string(),
            language: "es".to_string(),
            message: Some("Vista previa de la pastilla flotante".to_string()),
            final_text: None,
        },
    );
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(2600)).await;
        emit_status(
            &state,
            DictationStatusEvent {
                state: "idle".to_string(),
                mode: "hold".to_string(),
                language: "es".to_string(),
                message: None,
                final_text: None,
            },
        );
        hide_pill_delayed(&state, 250);
    });
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn bind_global_hotkeys(
    app: &AppHandle,
    dictation_shortcut: &str,
    meeting_shortcut: &str,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let sm = state.hotkey_sm.clone();
    let app_dict = app.clone();
    let app_meet = app.clone();
    hotkey::register_shortcuts(
        app,
        dictation_shortcut,
        meeting_shortcut,
        sm,
        move |action| match action {
            hotkey::HotkeyAction::StartHold => {
                let _ = begin_dictation_session(&app_dict.state::<AppState>(), "hold", true, true);
            }
            hotkey::HotkeyAction::StartLocked => {
                let _ = begin_dictation_session(&app_dict.state::<AppState>(), "locked", true, true);
            }
            hotkey::HotkeyAction::Stop => {
                finish_dictation_session(&app_dict.state::<AppState>(), false);
            }
            hotkey::HotkeyAction::None => {}
        },
        move || {
            toggle_meeting_from_hotkey(&app_meet);
        },
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let open_item = MenuItemBuilder::with_id("open", "Abrir Higuaca").build(app)?;
    let dictate_item = MenuItemBuilder::with_id("dictate", "Iniciar / Detener dictado").build(app)?;
    let meeting_item =
        MenuItemBuilder::with_id("meeting", "Grabar / Detener reunión").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Salir").build(app)?;

    let menu = MenuBuilder::new(app)
        .items(&[&dictate_item, &meeting_item, &open_item, &quit_item])
        .build()?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Higuaca — Dictado y reuniones locales con TinyASR")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "dictate" => {
                let is_active = app
                    .try_state::<AppState>()
                    .and_then(|s| s.active.lock().ok().map(|g| g.is_some()))
                    .unwrap_or(false);
                if is_active {
                    finish_dictation_session(&app.state::<AppState>(), false);
                } else {
                    let _ = begin_dictation_session(&app.state::<AppState>(), "locked", true, true);
                }
            }
            "meeting" => {
                toggle_meeting_from_hotkey(app);
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }

    builder
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| Storage::default_root());
            let storage = Storage::new(data_dir).map_err(std::io::Error::other)?;
            let cfg = storage.load_settings();
            let initial_shortcut = cfg.shortcut;
            let initial_meeting = cfg.meeting_shortcut;
            #[cfg(target_os = "android")]
            let state = android_dictation::shared_state(storage);
            #[cfg(not(target_os = "android"))]
            let state = AppState::new(storage);
            let _ = state.app.set(app.handle().clone());
            app.manage(state);

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                if let Err(err) = setup_tray(app) {
                    log::warn!("Tray icon unavailable in this desktop environment: {err}");
                }
                if let Err(err) =
                    bind_global_hotkeys(app.handle(), &initial_shortcut, &initial_meeting)
                {
                    log::warn!("Initial global hotkey binding skipped: {err}");
                }
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let _ = (initial_shortcut, initial_meeting);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_platform_info,
            global_pill,
            voice_keyboard,
            get_settings,
            save_settings,
            get_vocabulary,
            save_vocabulary,
            get_history,
            delete_history_item,
            clear_history,
            get_stats,
            list_models,
            download_model,
            delete_model,
            list_hf_models,
            search_huggingface,
            inspect_huggingface_repo,
            import_and_download_hf_model,
            delete_hf_model,
            select_asr_model,
            list_audio_devices,
            list_output_audio_devices,
            start_dictation,
            start_pcm_dictation,
            push_pcm_chunk,
            stop_dictation,
            cancel_dictation,
            get_dictation_status,
            start_meeting_session,
            start_meeting_pcm_session,
            push_meeting_pcm_chunk,
            stop_meeting_session,
            cancel_meeting_session,
            get_meeting_status,
            transcribe_audio_file,
            list_sessions,
            rename_session_speaker,
            rename_session_title,
            delete_session,
            get_session_audio,
            retranscribe_session,
            export_session_transcript,
            list_local_llms,
            download_local_llm,
            delete_local_llm,
            select_local_llm,
            list_ai_templates,
            build_session_ai_prompt,
            process_session_ai,
            delete_session_analysis,
            preview_pipeline,
            test_llm,
            copy_text,
            paste_text_now,
            show_pill_preview,
        ])
        .run(tauri::generate_context!())
        .expect("Error ejecutando Higuaca");
}
