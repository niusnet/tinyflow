use super::{AppState, DictationStatusEvent, begin_dictation_session, finish_dictation_session};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jint, jstring},
};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager, WebviewWindow};

pub static APP: OnceLock<AppHandle> = OnceLock::new();
// Serialize starts from the WebView and the foreground service, not audio delivery.
pub static CAPTURE: Mutex<()> = Mutex::new(());
static SERVICE: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);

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

pub async fn control(window: WebviewWindow, action: String) -> Result<String, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .with_webview(move |webview| {
            webview.jni_handle().exec(move |env, activity, _| {
                let result = (|| -> jni::errors::Result<String> {
                    let arg = env.new_string(action)?;
                    let value = env
                        .call_method(
                            activity,
                            "globalPill",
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
    let Ok(mut service) = SERVICE.lock() else {
        return;
    };
    if let Some((vm, target)) = service.as_ref()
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
        service.take();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_GlobalPillService_begin(
    env: JNIEnv,
    this: JObject,
) -> jstring {
    let start = || -> Result<(), String> {
        let app = APP.get().ok_or("Abre TinyFlow de nuevo")?;
        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let target = env.new_global_ref(this).map_err(|e| e.to_string())?;
        {
            let mut service = SERVICE.lock().map_err(|_| "Servicio no disponible")?;
            if service.is_some() {
                return Err("Espera al dictado anterior".into());
            }
            *service = Some((vm, target));
        }
        if let Err(e) = begin_dictation_session(app, "overlay", false, false) {
            if let Ok(mut service) = SERVICE.lock() {
                service.take();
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
pub extern "system" fn Java_app_tinyflow_dictation_GlobalPillService_push(
    env: JNIEnv,
    _: JObject,
    samples: JShortArray,
    count: jint,
) -> jboolean {
    let Some(app) = APP.get() else { return 0 };
    if !(1..=4096).contains(&count) {
        return 0;
    }
    let mut buffer = [0i16; 4096];
    let pcm = &mut buffer[..count as usize];
    if env.get_short_array_region(&samples, 0, pcm).is_err() {
        return 0;
    }
    let state = app.state::<AppState>();
    let Ok(active) = state.active.lock() else {
        return 0;
    };
    let Some(tx) = active
        .as_ref()
        .filter(|a| a.mode == "overlay")
        .and_then(|a| a.pcm_tx.as_ref())
    else {
        return 0;
    };
    tx.send(pcm.iter().map(|&v| v as f32 / 32768.0).collect())
        .is_ok() as jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_GlobalPillService_finish(
    _: JNIEnv,
    _: JObject,
    cancel: jboolean,
) {
    let Some(app) = APP.get() else { return };
    let Ok(_guard) = CAPTURE.lock() else { return };
    let state = app.state::<AppState>();
    if state
        .active
        .lock()
        .is_ok_and(|a| a.as_ref().is_some_and(|s| s.mode == "overlay"))
    {
        finish_dictation_session(app, cancel != 0);
    }
}
