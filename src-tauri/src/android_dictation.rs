use super::{
    AppState, AudioLevelEvent, DictationStatusEvent, LlmProvider, MeetingStatusEvent, Storage,
    audio_file, begin_dictation_session, finish_dictation_session, injector, security, session_ai,
    sessions,
};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jfloat, jint, jlong, jstring},
};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use tauri::WebviewWindow;

static STATE: OnceLock<AppState> = OnceLock::new();
// Serialize starts from the WebView, the pill and the keyboard, not audio delivery.
pub static CAPTURE: Mutex<()> = Mutex::new(());
static RECORDER: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);
static LAST_PROGRESS_TICK: AtomicU64 = AtomicU64::new(0);

/// The app and the keyboard share one state, whichever starts the process.
pub fn shared_state(storage: Storage) -> AppState {
    STATE.get_or_init(|| AppState::new(storage)).clone()
}

/// Modes whose audio comes from DictationRecorder.kt instead of the WebView.
pub fn is_native(mode: &str) -> bool {
    matches!(mode, "overlay" | "keyboard")
}

pub fn check_available(state: &AppState) -> Result<(), String> {
    let busy = "Termina primero el dictado o la sesión actual";
    if state.active.lock().map_err(|_| busy)?.is_some()
        || state.active_meeting.lock().map_err(|_| busy)?.is_some()
        || matches!(
            state
                .current_status
                .lock()
                .map_err(|_| busy)?
                .state
                .as_str(),
            "processing" | "listening"
        )
        || matches!(
            state
                .meeting_status
                .lock()
                .map_err(|_| busy)?
                .state
                .as_str(),
            "recording" | "processing"
        )
    {
        return Err(busy.into());
    }
    Ok(())
}

pub async fn control(window: WebviewWindow, method: &'static str, action: String) -> Result<String, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .with_webview(move |webview| {
            webview.jni_handle().exec(move |env, activity, _| {
                let result = (|| -> jni::errors::Result<String> {
                    let arg = env.new_string(action)?;
                    let value = env
                        .call_method(
                            activity,
                            method,
                            "(Ljava/lang/String;)Ljava/lang/String;",
                            &[JValue::Object(&arg)],
                        )?
                        .l()?;
                    Ok(env.get_string(&JString::from(value))?.into())
                })();
                if result.is_err() {
                    let _ = env.exception_clear();
                }
                let _ = tx.send(result.map_err(|e| e.to_string()));
            });
        })
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .map_err(|_| "Android no respondió")?
        .map_err(|_| "Actividad no disponible")?
}

// The recognizer can finish on a Rust worker while the WebView is suspended.
pub fn notify(status: &DictationStatusEvent) {
    if status.state == "listening" {
        return;
    }
    let Ok(mut recorder) = RECORDER.lock() else {
        return;
    };
    if let Some((vm, target)) = recorder.as_ref()
        && let Ok(mut env) = vm.attach_current_thread()
        && let Ok(state) = env.new_string(&status.state)
        && let Ok(text) = env.new_string(
            status
                .final_text
                .as_ref()
                .or(status.message.as_ref())
                .map_or("", String::as_str),
        )
        && env
            .call_method(
                target,
                "onDictation",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&state), JValue::Object(&text)],
            )
            .is_err()
    {
        let _ = env.exception_clear();
    }
    if status.state != "processing" {
        recorder.take();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_begin(
    mut env: JNIEnv,
    this: JObject,
    mode: JString,
    data_dir: JString,
) -> jstring {
    let mut start = || -> Result<(), String> {
        let mode: String = env.get_string(&mode).map_err(|e| e.to_string())?.into();
        let data_dir: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let state = match STATE.get() {
            Some(state) => state.clone(),
            None => shared_state(Storage::new(data_dir.into())?),
        };
        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let target = env.new_global_ref(this).map_err(|e| e.to_string())?;
        {
            let mut recorder = RECORDER.lock().map_err(|_| "Servicio no disponible")?;
            if recorder.is_some() {
                return Err("Espera al dictado anterior".into());
            }
            *recorder = Some((vm, target));
        }
        if let Err(e) = begin_dictation_session(&state, &mode, false, false) {
            if let Ok(mut recorder) = RECORDER.lock() {
                recorder.take();
            }
            return Err(e);
        }
        Ok(())
    };
    match start() {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).map(|s| s.into_raw()).unwrap_or_default(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_push(
    env: JNIEnv,
    _: JObject,
    samples: JShortArray,
    count: jint,
) -> jboolean {
    let Some(state) = STATE.get() else { return 0 };
    if !(1..=4096).contains(&count) {
        return 0;
    }
    let mut buffer = [0i16; 4096];
    let pcm = &mut buffer[..count as usize];
    if env.get_short_array_region(&samples, 0, pcm).is_err() {
        return 0;
    }
    let Ok(active) = state.active.lock() else {
        return 0;
    };
    let Some(tx) = active
        .as_ref()
        .filter(|a| is_native(&a.mode))
        .and_then(|a| a.pcm_tx.as_ref())
    else {
        return 0;
    };
    tx.send(pcm.iter().map(|&v| v as f32 / 32768.0).collect())
        .is_ok() as jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_finish(
    _: JNIEnv,
    _: JObject,
    cancel: jboolean,
) {
    let Some(state) = STATE.get() else { return };
    let Ok(_guard) = CAPTURE.lock() else { return };
    if state
        .active
        .lock()
        .is_ok_and(|a| a.as_ref().is_some_and(|s| is_native(&s.mode)))
    {
        finish_dictation_session(state, cancel != 0);
    }
}

/// Receives a dictated note synced over Bluetooth from Higuaca Wear OS and saves it into phone history.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_WatchSyncService_saveWatchNote(
    mut env: JNIEnv,
    _: JObject,
    data_dir: JString,
    id: JString,
    text: JString,
    language: JString,
    duration_ms: jni::sys::jlong,
) -> jboolean {
    let mut run = || -> Result<bool, String> {
        let data_dir: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let raw_id: String = env.get_string(&id).map_err(|e| e.to_string())?.into();
        let text: String = env.get_string(&text).map_err(|e| e.to_string())?.into();
        let lang: String = env.get_string(&language).map_err(|e| e.to_string())?.into();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }

        let state = match STATE.get() {
            Some(state) => state.clone(),
            None => shared_state(Storage::new(data_dir.into())?),
        };

        let item_id = if raw_id.trim().is_empty() {
            format!("watch-{}", uuid::Uuid::new_v4())
        } else {
            format!("watch-{}", raw_id.trim())
        };
        let dur_ms = (duration_ms.max(1000)) as u64;
        let word_count = trimmed.split_whitespace().count();
        let wpm = ((word_count as f64 / (dur_ms as f64 / 60_000.0)).round() as u32).min(450);

        let item = crate::storage::HistoryItem {
            id: item_id.clone(),
            timestamp: chrono::Utc::now(),
            raw_text: trimmed.to_string(),
            final_text: trimmed.to_string(),
            language: if lang.trim().is_empty() {
                "es".to_string()
            } else {
                lang.trim().to_string()
            },
            model_file: "Wear OS · TinyASR".to_string(),
            duration_ms: dur_ms,
            word_count,
            wpm,
            pipeline_mode: crate::storage::PipelineMode::Hybrid,
            llm_used: false,
        };

        let mut hist = state.history.lock().map_err(|_| "History lock error")?;
        if hist.iter().any(|h| h.id == item_id) {
            return Ok(true);
        }
        hist.insert(0, item.clone());
        state.storage.save_history(&hist)?;
        drop(hist);

        state.emit("dictation-completed", item);
        Ok(true)
    };
    run().unwrap_or(false) as jboolean
}

fn update_meeting_status(state: &AppState, status: MeetingStatusEvent) {
    if let Ok(mut cur) = state.meeting_status.lock() {
        *cur = status.clone();
    }
    state.emit("meeting-status", status);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_SessionRecorderService_onProgress(
    _: JNIEnv,
    _: JObject,
    level: jfloat,
    elapsed_ms: jlong,
) {
    let Some(state) = STATE.get() else { return };
    let lvl = level.clamp(0.0, 1.0);
    let mut bars = Vec::with_capacity(12);
    for i in 0..12 {
        let dist = ((i as f32) - 5.5).abs() / 5.5;
        let shape = (1.0 - dist * 0.65).max(0.18);
        bars.push((lvl * shape).clamp(0.04, 1.0));
    }
    state.emit("meeting-audio-level", AudioLevelEvent { rms: lvl, bars });

    let elapsed = elapsed_ms.max(0) as u64;
    let tick = elapsed / 500;
    if LAST_PROGRESS_TICK.swap(tick, Ordering::Relaxed) != tick {
        let title = state
            .meeting_status
            .lock()
            .map(|s| s.title.clone())
            .unwrap_or_default();
        update_meeting_status(
            state,
            MeetingStatusEvent {
                state: "recording".to_string(),
                title,
                has_system_audio: false,
                elapsed_ms: elapsed,
                message: Some("Grabando audio WAV nativo (micrófono del dispositivo)...".to_string()),
                session_id: None,
            },
        );
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_SessionRecorderService_onCancelled(
    _: JNIEnv,
    _: JObject,
) {
    LAST_PROGRESS_TICK.store(0, Ordering::Relaxed);
    let Some(state) = STATE.get() else { return };
    let title = state
        .meeting_status
        .lock()
        .map(|s| s.title.clone())
        .unwrap_or_default();
    update_meeting_status(
        state,
        MeetingStatusEvent {
            state: "idle".to_string(),
            title,
            has_system_audio: false,
            elapsed_ms: 0,
            message: Some("Sesión cancelada".to_string()),
            session_id: None,
        },
    );
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_SessionRecorderService_onError(
    mut env: JNIEnv,
    _: JObject,
    message: JString,
) {
    LAST_PROGRESS_TICK.store(0, Ordering::Relaxed);
    let mut extract = || -> Result<String, String> {
        Ok(env.get_string(&message).map_err(|e| e.to_string())?.into())
    };
    let msg = extract().unwrap_or_else(|_| "Error grabando audio".to_string());
    let Some(state) = STATE.get() else { return };
    let title = state
        .meeting_status
        .lock()
        .map(|s| s.title.clone())
        .unwrap_or_default();
    update_meeting_status(
        state,
        MeetingStatusEvent {
            state: "error".to_string(),
            title,
            has_system_audio: false,
            elapsed_ms: 0,
            message: Some(msg),
            session_id: None,
        },
    );
}

/// Called by `SessionRecorderService` when the user stops a native Android WAV recording.
/// Copies/keeps the `.wav` under `Storage::recordings_dir()`, decodes & normalizes it, transcribes
/// with TinyASR, persists the `SessionRecord`, and notifies the WebView UI.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_SessionRecorderService_completeSession(
    mut env: JNIEnv,
    _: JObject,
    data_dir: JString,
    wav_path: JString,
    title: JString,
    duration_ms: jlong,
) {
    LAST_PROGRESS_TICK.store(0, Ordering::Relaxed);
    let mut extract = || -> Result<(String, String, String), String> {
        let d: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let w: String = env.get_string(&wav_path).map_err(|e| e.to_string())?.into();
        let t: String = env.get_string(&title).map_err(|e| e.to_string())?.into();
        Ok((d, w, t))
    };
    let Ok((data_dir, wav_path, raw_title)) = extract() else {
        return;
    };

    let state = match STATE.get() {
        Some(s) => s.clone(),
        None => match Storage::new(data_dir.into()) {
            Ok(storage) => shared_state(storage),
            Err(_) => return,
        },
    };

    let session_title = if raw_title.trim().is_empty() {
        format!("Sesión {}", chrono::Utc::now().format("%Y-%m-%d %H:%M"))
    } else {
        raw_title.trim().to_string()
    };
    let elapsed_ms = duration_ms.max(0) as u64;

    update_meeting_status(
        &state,
        MeetingStatusEvent {
            state: "processing".to_string(),
            title: session_title.clone(),
            has_system_audio: false,
            elapsed_ms,
            message: Some("Audio WAV guardado. Transcribiendo con TinyASR...".to_string()),
            session_id: None,
        },
    );

    tauri::async_runtime::spawn(async move {
        let recordings_dir = state.storage.recordings_dir();
        let src_path = std::path::PathBuf::from(&wav_path);

        let raw_bytes = match std::fs::read(&src_path) {
            Ok(b) => b,
            Err(e) => {
                update_meeting_status(
                    &state,
                    MeetingStatusEvent {
                        state: "error".to_string(),
                        title: session_title,
                        has_system_audio: false,
                        elapsed_ms,
                        message: Some(format!("No se pudo leer el audio grabado: {e}")),
                        session_id: None,
                    },
                );
                return;
            }
        };

        // Ensure the WAV lives inside Storage::recordings_dir() regardless of Android dataDir vs filesDir
        let file_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| security::sanitize_filename(n, "session.wav"))
            .unwrap_or_else(|| format!("{}.wav", uuid::Uuid::new_v4()));
        let saved_wav_name = if let Ok(dest) = security::safe_join_under(&recordings_dir, &file_name) {
            let _ = std::fs::create_dir_all(&recordings_dir);
            if dest != src_path {
                if std::fs::write(&dest, &raw_bytes).is_ok() {
                    let _ = std::fs::remove_file(&src_path);
                    Some(file_name.clone())
                } else {
                    None
                }
            } else {
                Some(file_name.clone())
            }
        } else {
            None
        };

        let fname_for_decode = file_name.clone();
        let decoded = match tokio::task::spawn_blocking(move || {
            audio_file::decode_audio_bytes(raw_bytes, Some(&fname_for_decode))
        })
        .await
        {
            Ok(Ok(d)) => d,
            Ok(Err(e)) => {
                update_meeting_status(
                    &state,
                    MeetingStatusEvent {
                        state: "error".to_string(),
                        title: session_title,
                        has_system_audio: false,
                        elapsed_ms,
                        message: Some(format!("Error decodificando WAV grabado: {e}")),
                        session_id: None,
                    },
                );
                return;
            }
            Err(e) => {
                update_meeting_status(
                    &state,
                    MeetingStatusEvent {
                        state: "error".to_string(),
                        title: session_title,
                        has_system_audio: false,
                        elapsed_ms,
                        message: Some(format!("Error interno decodificando audio: {e}")),
                        session_id: None,
                    },
                );
                return;
            }
        };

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
        let custom_models = state
            .custom_models
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let models_dir = state.storage.models_dir();
        let transcripts_dir = state.storage.transcripts_dir();

        match sessions::build_session_record(
            state.runtime.clone(),
            state.multi_runtime.clone(),
            &models_dir,
            &recordings_dir,
            custom_models,
            session_title.clone(),
            "live_meeting",
            Some(file_name),
            saved_wav_name,
            decoded.pcm_16k,
            None,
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
                if settings.auto_copy_transcript && record.word_count > 0 {
                    let md = sessions::format_session_markdown(&record);
                    let _ = injector::copy_to_clipboard(&md);
                }
                let _ = sessions::export_session_to_disk(&transcripts_dir, &record, "md");
                if let Ok(mut list) = state.sessions.lock() {
                    list.insert(0, record.clone());
                    let _ = state.storage.save_sessions(&list);
                }
                state.emit("session-completed", record.clone());
                update_meeting_status(
                    &state,
                    MeetingStatusEvent {
                        state: "done".to_string(),
                        title: record.title,
                        has_system_audio: false,
                        elapsed_ms: record.duration_ms,
                        message: Some(format!(
                            "Sesión guardada: {} palabras · audio WAV original disponible",
                            record.word_count
                        )),
                        session_id: Some(record.id),
                    },
                );
            }
            Err(err) => {
                update_meeting_status(
                    &state,
                    MeetingStatusEvent {
                        state: "error".to_string(),
                        title: session_title,
                        has_system_audio: false,
                        elapsed_ms,
                        message: Some(err),
                        session_id: None,
                    },
                );
            }
        }
    });
}
