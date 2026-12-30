use crate::storage::PasteMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InjectionResult {
    pub injected: bool,
    pub clipboard_updated: bool,
    pub note: Option<String>,
}

/// Injects transcribed text into the currently focused application on Desktop,
/// or delegates cleanly to Android's clipboard/IME layer on mobile.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn inject_text(
    text: &str,
    mode: PasteMode,
    restore_clipboard: bool,
    restore_delay_ms: u64,
) -> Result<InjectionResult, String> {
    use arboard::Clipboard;
    use enigo::{Enigo, Keyboard, Settings as EnigoSettings};
    use std::thread;
    use std::time::Duration;

    if text.is_empty() {
        return Ok(InjectionResult {
            injected: false,
            clipboard_updated: false,
            note: None,
        });
    }

    match mode {
        PasteMode::ClipboardOnly => {
            let mut clipboard =
                Clipboard::new().map_err(|e| format!("Portapapeles no disponible: {e}"))?;
            clipboard
                .set_text(text.to_string())
                .map_err(|e| format!("No se pudo copiar al portapapeles: {e}"))?;
            Ok(InjectionResult {
                injected: false,
                clipboard_updated: true,
                note: Some("Copiado al portapapeles".to_string()),
            })
        }
        PasteMode::DirectType => {
            thread::sleep(Duration::from_millis(45));
            let mut enigo = Enigo::new(&EnigoSettings::default())
                .map_err(|e| format!("Simulador de teclado no disponible: {e}"))?;
            enigo
                .text(text)
                .map_err(|e| format!("Error al escribir texto: {e}"))?;
            Ok(InjectionResult {
                injected: true,
                clipboard_updated: false,
                note: None,
            })
        }
        PasteMode::ClipboardPaste => {
            let mut clipboard =
                Clipboard::new().map_err(|e| format!("Portapapeles no disponible: {e}"))?;
            let previous = if restore_clipboard {
                clipboard.get_text().ok()
            } else {
                None
            };

            clipboard
                .set_text(text.to_string())
                .map_err(|e| format!("Error escribiendo portapapeles: {e}"))?;

            thread::sleep(Duration::from_millis(55));
            simulate_paste_keystroke()?;

            if let Some(prev_text) = previous {
                let delay = restore_delay_ms.clamp(120, 2000);
                let pasted_snapshot = text.to_string();
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(delay));
                    if let Ok(mut cb) = Clipboard::new() {
                        if cb.get_text().ok().as_deref() == Some(pasted_snapshot.as_str()) {
                            let _ = cb.set_text(prev_text);
                        }
                    }
                });
            }
            Ok(InjectionResult {
                injected: true,
                clipboard_updated: !restore_clipboard,
                note: None,
            })
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn inject_text(
    text: &str,
    _mode: PasteMode,
    _restore_clipboard: bool,
    _restore_delay_ms: u64,
) -> Result<InjectionResult, String> {
    if text.is_empty() {
        return Ok(InjectionResult {
            injected: false,
            clipboard_updated: false,
            note: None,
        });
    }
    // On Android, the WebView copies to Android ClipboardManager / shares,
    // or TinyFlowImeService commits text directly into the active Android text field.
    Ok(InjectionResult {
        injected: false,
        clipboard_updated: false,
        note: Some("Listo para copiar o insertar en Android".to_string()),
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Portapapeles no disponible: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("Error copiando texto: {e}"))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn copy_to_clipboard(_text: &str) -> Result<(), String> {
    // Handled via Android WebView navigator.clipboard.writeText
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn simulate_paste_keystroke() -> Result<(), String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings as EnigoSettings};

    let mut enigo = Enigo::new(&EnigoSettings::default())
        .map_err(|e| format!("Simulador de teclado no disponible: {e}"))?;

    // On Windows 11, release any shortcut modifier keys that may still be settling
    #[cfg(target_os = "windows")]
    {
        let _ = enigo.key(Key::Shift, Direction::Release);
        let _ = enigo.key(Key::Alt, Direction::Release);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    #[cfg(target_os = "macos")]
    let modifier = Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = Key::Control;

    enigo
        .key(modifier, Direction::Press)
        .map_err(|e| format!("Error presionando modificador de pegado: {e}"))?;
    enigo
        .key(Key::Unicode('v'), Direction::Click)
        .map_err(|e| format!("Error simulando tecla V: {e}"))?;
    enigo
        .key(modifier, Direction::Release)
        .map_err(|e| format!("Error soltando modificador de pegado: {e}"))?;
    Ok(())
}
