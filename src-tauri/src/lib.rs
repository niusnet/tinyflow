pub mod audio;
pub mod catalog;
pub mod engine;
pub mod hotkey;
pub mod injector;
pub mod model_manager;
pub mod pipeline;
pub mod storage;

use crate::audio::{AudioCapture, AudioDeviceInfo, AudioLevelEvent, analyze_waveform};
use crate::engine::{PartialTranscriptEvent, TinyAsrRuntime};
use crate::model_manager::ModelCatalogOverview;
use crate::pipeline::PipelineOutput;
use crate::storage::{
    HistoryItem, LlmConfig, Settings, Storage, UsageStats, VocabularyData, compute_stats,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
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

struct ActiveDictation {
    _capture: Option<AudioCapture>,
    pcm_tx: Option<Sender<Vec<f32>>>,
    cancelled: Arc<AtomicBool>,
    mode: String,
}

pub struct AppState {
    pub storage: Storage,
    pub settings: Mutex<Settings>,
    pub vocabulary: Mutex<VocabularyData>,
    pub history: Mutex<Vec<HistoryItem>>,
    pub runtime: Arc<Mutex<TinyAsrRuntime>>,
    active: Mutex<Option<ActiveDictation>>,
    current_status: Mutex<DictationStatusEvent>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    hotkey_sm: Arc<Mutex<hotkey::HotkeyStateMachine>>,
}

impl AppState {
    fn new(storage: Storage) -> Self {
        let settings = storage.load_settings();
        let vocabulary = storage.load_vocabulary();
        let history = storage.load_history();
        let runtime = Arc::new(Mutex::new(TinyAsrRuntime::new(
            storage.models_dir(),
            settings.threads,
            settings.use_tinypar,
        )));

        let initial_lang = settings.language.clone();
        Self {
            storage,
            settings: Mutex::new(settings),
            vocabulary: Mutex::new(vocabulary),
            history: Mutex::new(history),
            runtime,
            active: Mutex::new(None),
            current_status: Mutex::new(DictationStatusEvent {
                state: "idle".to_string(),
                mode: "manual".to_string(),
                language: initial_lang,
                message: None,
                final_text: None,
            }),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            hotkey_sm: Arc::new(Mutex::new(hotkey::HotkeyStateMachine::default())),
        }
    }
}

fn emit_status(app: &AppHandle, status: DictationStatusEvent) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut cur) = state.current_status.lock() {
            *cur = status.clone();
        }
    }
    let _ = app.emit("dictation-status", status);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn position_and_show_pill(app: &AppHandle) {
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
fn position_and_show_pill(_app: &AppHandle) {}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn hide_pill_delayed(app: AppHandle, delay_ms: u64) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        let still_idle_or_done = app
            .try_state::<AppState>()
            .and_then(|s| s.current_status.lock().ok().map(|st| st.state.clone()))
            .map(|st| st == "done" || st == "idle" || st == "error")
            .unwrap_or(true);
        if still_idle_or_done {
            if let Some(pill) = app.get_webview_window("pill") {
                let _ = pill.hide();
            }
        }
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn hide_pill_delayed(_app: AppHandle, _delay_ms: u64) {}

fn begin_dictation_session(
    app: &AppHandle,
    mode: &str,
    auto_paste: bool,
    use_native_mic: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();

    // Ensure no session is already active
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

    // Quick pre-flight check so users get an instant helpful message if no model is installed
    let installed = model_manager::installed_packs(&state.storage.models_dir());
    if installed.is_empty() {
        let msg = "Descarga al menos un idioma en 'Idiomas y Modelos' para empezar a dictar."
            .to_string();
        position_and_show_pill(app);
        emit_status(
            app,
            DictationStatusEvent {
                state: "error".to_string(),
                mode: mode.to_string(),
                language: settings.language.clone(),
                message: Some(msg.clone()),
                final_text: None,
            },
        );
        hide_pill_delayed(app.clone(), 2800);
        return Err(msg);
    }

    let (pcm_tx, pcm_rx) = mpsc::channel::<Vec<f32>>();
    let cancelled = Arc::new(AtomicBool::new(false));

    let capture = if use_native_mic {
        let app_for_level = app.clone();
        let last_emit = Arc::new(Mutex::new(std::time::Instant::now()));
        let cap = audio::start_capture(settings.microphone.as_deref(), pcm_tx.clone(), move |ev| {
            if let Ok(mut t) = last_emit.lock() {
                if t.elapsed().as_millis() >= 38 {
                    *t = std::time::Instant::now();
                    let _ = app_for_level.emit("audio-level", ev);
                }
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

    position_and_show_pill(app);
    emit_status(
        app,
        DictationStatusEvent {
            state: "listening".to_string(),
            mode: mode.to_string(),
            language: settings.language.clone(),
            message: None,
            final_text: None,
        },
    );

    let runtime = state.runtime.clone();
    let app_handle = app.clone();
    let mode_owned = mode.to_string();

    std::thread::spawn(move || {
        let app_partial = app_handle.clone();
        let result = engine::run_streaming_session(
            runtime,
            pcm_rx,
            settings.clone(),
            vocab.clone(),
            cancelled.clone(),
            move |partial: PartialTranscriptEvent| {
                let _ = app_partial.emit("dictation-partial", partial);
            },
        );

        if cancelled.load(Ordering::Relaxed) {
            emit_status(
                &app_handle,
                DictationStatusEvent {
                    state: "idle".to_string(),
                    mode: mode_owned,
                    language: settings.language,
                    message: Some("Cancelado".to_string()),
                    final_text: None,
                },
            );
            hide_pill_delayed(app_handle.clone(), 400);
            return;
        }

        match result {
            Ok(tr) => {
                if tr.raw_text.trim().is_empty() {
                    emit_status(
                        &app_handle,
                        DictationStatusEvent {
                            state: "idle".to_string(),
                            mode: mode_owned,
                            language: tr.language,
                            message: Some("No se detectó voz".to_string()),
                            final_text: None,
                        },
                    );
                    hide_pill_delayed(app_handle.clone(), 1200);
                    return;
                }

                emit_status(
                    &app_handle,
                    DictationStatusEvent {
                        state: "processing".to_string(),
                        mode: mode_owned.clone(),
                        language: tr.language.clone(),
                        message: Some("Refinando texto...".to_string()),
                        final_text: None,
                    },
                );

                let app_done = app_handle.clone();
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

                    if auto_paste && !final_text.is_empty() {
                        if let Err(err) = injector::inject_text(
                            &final_text,
                            settings.paste_mode,
                            settings.restore_clipboard,
                            settings.restore_clipboard_delay_ms,
                        ) {
                            log::warn!("Auto-paste failed: {err}");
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

                    if let Some(st) = app_done.try_state::<AppState>() {
                        if let Ok(mut hist) = st.history.lock() {
                            hist.insert(0, item.clone());
                            if hist.len() > 500 {
                                hist.truncate(500);
                            }
                            let _ = st.storage.save_history(&hist);
                        }
                    }

                    let _ = app_done.emit("dictation-completed", &item);
                    emit_status(
                        &app_done,
                        DictationStatusEvent {
                            state: "done".to_string(),
                            mode: mode_owned,
                            language: tr.language,
                            message: None,
                            final_text: Some(final_text),
                        },
                    );
                    hide_pill_delayed(app_done.clone(), 1600);
                });
            }
            Err(err) => {
                emit_status(
                    &app_handle,
                    DictationStatusEvent {
                        state: "error".to_string(),
                        mode: mode_owned,
                        language: settings.language,
                        message: Some(err),
                        final_text: None,
                    },
                );
                hide_pill_delayed(app_handle.clone(), 3000);
            }
        }
    });

    Ok(())
}

fn finish_dictation_session(app: &AppHandle, cancel: bool) {
    let state = app.state::<AppState>();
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
                app,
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
        // Dropping pcm_tx signals the TinyASR worker thread to run session.finish()
        let _ = session.pcm_tx.take();
        let _ = session._capture.take();
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if cancel {
        if let Ok(mut sm) = state.hotkey_sm.lock() {
            sm.reset();
        }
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
    let old_shortcut = state
        .settings
        .lock()
        .map(|s| s.shortcut.clone())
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
    if old_shortcut != settings.shortcut {
        let _ = bind_global_hotkey(&app, &settings.shortcut);
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = (&app, old_shortcut);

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
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    audio::list_input_devices()
}

#[tauri::command]
fn start_dictation(app: AppHandle, auto_paste: bool) -> Result<(), String> {
    let use_native = !cfg!(any(target_os = "android", target_os = "ios"));
    let mode = if use_native { "manual" } else { "mobile" };
    begin_dictation_session(&app, mode, auto_paste, use_native)
}

/// Cross-platform / Android audio streaming entrypoint: frontend captures WebAudio PCM and pushes chunks.
#[tauri::command]
fn start_pcm_dictation(app: AppHandle, auto_paste: bool) -> Result<(), String> {
    let mode = if cfg!(any(target_os = "android", target_os = "ios")) {
        "mobile"
    } else {
        "manual"
    };
    begin_dictation_session(&app, mode, auto_paste, false)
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
    if let Some(active) = guard.as_ref() {
        if let Some(tx) = active.pcm_tx.as_ref() {
            let _ = tx.send(pcm_16k);
        }
    }
    Ok(())
}

#[tauri::command]
fn stop_dictation(app: AppHandle) {
    finish_dictation_session(&app, false);
}

#[tauri::command]
fn cancel_dictation(app: AppHandle) {
    finish_dictation_session(&app, true);
}

#[tauri::command]
fn get_dictation_status(state: State<'_, AppState>) -> Result<DictationStatusEvent, String> {
    state
        .current_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Status lock error".to_string())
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
fn paste_text_now(state: State<'_, AppState>, text: String) -> Result<injector::InjectionResult, String> {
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
    position_and_show_pill(&app);
    emit_status(
        &app,
        DictationStatusEvent {
            state: "listening".to_string(),
            mode: "hold".to_string(),
            language: "es".to_string(),
            message: Some("Vista previa de la pastilla flotante".to_string()),
            final_text: None,
        },
    );
    let app_c = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(2600)).await;
        emit_status(
            &app_c,
            DictationStatusEvent {
                state: "idle".to_string(),
                mode: "hold".to_string(),
                language: "es".to_string(),
                message: None,
                final_text: None,
            },
        );
        hide_pill_delayed(app_c, 250);
    });
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn bind_global_hotkey(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let sm = state.hotkey_sm.clone();
    let app_cb = app.clone();
    hotkey::register_shortcut(app, shortcut, sm, move |action| match action {
        hotkey::HotkeyAction::StartHold => {
            let _ = begin_dictation_session(&app_cb, "hold", true, true);
        }
        hotkey::HotkeyAction::StartLocked => {
            let _ = begin_dictation_session(&app_cb, "locked", true, true);
        }
        hotkey::HotkeyAction::Stop => {
            finish_dictation_session(&app_cb, false);
        }
        hotkey::HotkeyAction::None => {}
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let open_item = MenuItemBuilder::with_id("open", "Abrir TinyFlow").build(app)?;
    let dictate_item = MenuItemBuilder::with_id("dictate", "Iniciar / Detener dictado").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Salir").build(app)?;

    let menu = MenuBuilder::new(app)
        .items(&[&dictate_item, &open_item, &quit_item])
        .build()?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("TinyFlow — Dictado local con TinyASR")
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
                    finish_dictation_session(app, false);
                } else {
                    let _ = begin_dictation_session(app, "locked", true, true);
                }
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
            let initial_shortcut = storage.load_settings().shortcut;
            app.manage(AppState::new(storage));

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                if let Err(err) = setup_tray(app) {
                    log::warn!("Tray icon unavailable in this desktop environment: {err}");
                }
                if let Err(err) = bind_global_hotkey(app.handle(), &initial_shortcut) {
                    log::warn!("Initial global hotkey binding skipped: {err}");
                }
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let _ = initial_shortcut;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_platform_info,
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
            list_audio_devices,
            start_dictation,
            start_pcm_dictation,
            push_pcm_chunk,
            stop_dictation,
            cancel_dictation,
            get_dictation_status,
            preview_pipeline,
            test_llm,
            copy_text,
            paste_text_now,
            show_pill_preview,
        ])
        .run(tauri::generate_context!())
        .expect("Error ejecutando TinyFlow");
}
