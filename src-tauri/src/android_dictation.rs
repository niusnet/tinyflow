use super::{
    AppState, DictationStatusEvent, Storage, begin_dictation_session, finish_dictation_session,
};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jint, jstring},
};
use std::sync::{Mutex, OnceLock};
use tauri::WebviewWindow;

static STATE: OnceLock<AppState> = OnceLock::new();
// Serialize starts from the WebView, the pill and the keyboard, not audio delivery.
pub static CAPTURE: Mutex<()> = Mutex::new(());
static RECORDER: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);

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
