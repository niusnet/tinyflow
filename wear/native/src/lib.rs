//! The native side of DictationRecorder.kt on the watch: TinyASR alone, without Tauri.

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JShortArray, JString, JValue},
    sys::{jboolean, jint, jstring},
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

struct Capture {
    pcm: Sender<Vec<f32>>,
    cancelled: Arc<AtomicBool>,
}

static MODELS: OnceLock<tinyasr::Models> = OnceLock::new();
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
// Stays set after the microphone stops, until the result is delivered.
static BUSY: AtomicBool = AtomicBool::new(false);

fn models(dir: &Path) -> Result<&'static tinyasr::Models, String> {
    if let Some(models) = MODELS.get() {
        return Ok(models);
    }
    let mut models =
        tinyasr::Models::load_file(dir.join("en-es-it-pt.tzf"), dir.join("silero_vad.onnx"))
            .map_err(|e| format!("No se pudo cargar el modelo: {e}"))?;
    models.set_threads(std::thread::available_parallelism().map_or(2, |n| n.get().min(4)));
    Ok(MODELS.get_or_init(|| models))
}

/// Lead silence for the second attempt.
const LEAD: usize = tinyasr::SAMPLE_RATE as usize / 4;

/// Transcribes until the sender closes. Returns `None` when cancelled.
pub fn transcribe(
    dir: &Path,
    lang: &str,
    pcm: Receiver<Vec<f32>>,
    cancelled: &AtomicBool,
) -> Result<Option<String>, String> {
    let models = models(dir)?;
    let mut session = tinyasr::Session::new(models, lang, Default::default())?;
    let mut audio = vec![0.0; LEAD];
    let mut words = Vec::new();
    let mut apply = |events: Vec<tinyasr::Event>| {
        for event in events {
            match event {
                tinyasr::Event::Commit(new) => words.extend(new),
                tinyasr::Event::Replace(all) => words = all,
                _ => {}
            }
        }
    };
    for samples in pcm {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        apply(session.push(&samples));
        audio.extend(samples);
    }
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    apply(session.finish());
    if words.is_empty() {
        // The model sometimes writes nothing for a short sentence. A second pass with silence before it
        // often recovers the text, though not always. Audio without speech stays empty.
        let mut again = tinyasr::Transcription::new(models, lang, tinyasr::DEFAULT_BEAM)?;
        again.push(&audio);
        again.finish();
        words = again.flatten().collect();
    }
    Ok(Some(join(&words)))
}

fn join(words: &[tinyasr::Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !word.join && !text.is_empty() && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text.trim().to_string()
}

fn deliver(vm: &JavaVM, target: &GlobalRef, state: &str, text: &str) {
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let sent = (|| -> jni::errors::Result<()> {
        let state = env.new_string(state)?;
        let text = env.new_string(text)?;
        env.call_method(
            target,
            "onDictation",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&state), JValue::Object(&text)],
        )?;
        Ok(())
    })();
    if sent.is_err() {
        let _ = env.exception_clear();
    }
}

/// On the watch, `mode` is the language to transcribe.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_begin(
    mut env: JNIEnv,
    this: JObject,
    mode: JString,
    data_dir: JString,
) -> jstring {
    let start = || -> Result<(), String> {
        let lang: String = env.get_string(&mode).map_err(|e| e.to_string())?.into();
        let data_dir: String = env.get_string(&data_dir).map_err(|e| e.to_string())?.into();
        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let target = env.new_global_ref(this).map_err(|e| e.to_string())?;
        if BUSY.swap(true, Ordering::AcqRel) {
            return Err("Espera al dictado anterior".into());
        }
        let (pcm, receiver) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        *CAPTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Capture {
            pcm,
            cancelled: cancelled.clone(),
        });
        std::thread::spawn(move || {
            let dir = PathBuf::from(data_dir).join("files/models");
            let result = std::panic::catch_unwind(|| transcribe(&dir, &lang, receiver, &cancelled))
                .unwrap_or_else(|_| Err("Falló la transcripción".into()));
            CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).take();
            BUSY.store(false, Ordering::Release);
            match result {
                Ok(Some(text)) if text.is_empty() => {
                    deliver(&vm, &target, "idle", "No se detectó voz")
                }
                Ok(Some(text)) => deliver(&vm, &target, "done", &text),
                Ok(None) => deliver(&vm, &target, "idle", "Cancelado"),
                Err(e) => deliver(&vm, &target, "error", &e),
            }
        });
        Ok(())
    };
    match start() {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_push(
    env: JNIEnv,
    _: JObject,
    samples: JShortArray,
    count: jint,
) -> jboolean {
    if !(1..=4096).contains(&count) {
        return 0;
    }
    let mut buffer = [0i16; 4096];
    let pcm = &mut buffer[..count as usize];
    if env.get_short_array_region(&samples, 0, pcm).is_err() {
        return 0;
    }
    let capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    capture.as_ref().is_some_and(|c| {
        c.pcm
            .send(pcm.iter().map(|&v| v as f32 / 32768.0).collect())
            .is_ok()
    }) as jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_tinyflow_dictation_DictationRecorder_finish(
    _: JNIEnv,
    _: JObject,
    cancel: jboolean,
) {
    // Dropping the sender ends the transcription.
    if let Some(capture) = CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        capture.cancelled.store(cancel != 0, Ordering::Relaxed);
    }
}
