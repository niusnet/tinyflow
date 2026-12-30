#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::storage::HotkeyMode;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::{Arc, Mutex};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::time::{Duration, Instant};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    StartHold,
    StartLocked,
    Stop,
    None,
}

/// Hex-inspired dual hotkey state machine:
/// - Smart mode: Hold (> 320 ms) = push-to-talk; quick double-tap (< 380 ms) = hands-free lock.
/// - PushToTalk mode: Press starts, release stops.
/// - Toggle mode: Press starts, next press stops.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Default)]
pub struct HotkeyStateMachine {
    pressed_at: Option<Instant>,
    last_quick_tap_at: Option<Instant>,
    recording: bool,
    locked: bool,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl HotkeyStateMachine {
    pub fn on_press(&mut self, mode: HotkeyMode, now: Instant) -> HotkeyAction {
        if self.pressed_at.is_some() {
            // Ignore OS key-repeat events while held down
            return HotkeyAction::None;
        }
        self.pressed_at = Some(now);

        match mode {
            HotkeyMode::PushToTalk => {
                if !self.recording {
                    self.recording = true;
                    self.locked = false;
                    HotkeyAction::StartHold
                } else {
                    HotkeyAction::None
                }
            }
            HotkeyMode::Toggle => {
                if !self.recording {
                    self.recording = true;
                    self.locked = true;
                    HotkeyAction::StartLocked
                } else {
                    self.recording = false;
                    self.locked = false;
                    HotkeyAction::Stop
                }
            }
            HotkeyMode::Smart => {
                if self.recording && self.locked {
                    // Already locked in hands-free mode -> tap finishes dictation
                    self.recording = false;
                    self.locked = false;
                    self.last_quick_tap_at = None;
                    HotkeyAction::Stop
                } else if !self.recording {
                    // Check if this is the second tap of a quick double-tap
                    if let Some(prev) = self.last_quick_tap_at
                        && now.duration_since(prev) <= Duration::from_millis(380) {
                            self.recording = true;
                            self.locked = true;
                            self.last_quick_tap_at = None;
                            return HotkeyAction::StartLocked;
                        }
                    self.recording = true;
                    self.locked = false;
                    HotkeyAction::StartHold
                } else {
                    HotkeyAction::None
                }
            }
        }
    }

    pub fn on_release(&mut self, mode: HotkeyMode, now: Instant) -> HotkeyAction {
        let Some(pressed_at) = self.pressed_at.take() else {
            return HotkeyAction::None;
        };

        match mode {
            HotkeyMode::PushToTalk => {
                if self.recording {
                    self.recording = false;
                    self.locked = false;
                    HotkeyAction::Stop
                } else {
                    HotkeyAction::None
                }
            }
            HotkeyMode::Toggle => HotkeyAction::None,
            HotkeyMode::Smart => {
                if !self.recording || self.locked {
                    return HotkeyAction::None;
                }
                let held = now.duration_since(pressed_at);
                if held < Duration::from_millis(260) {
                    // Quick tap: remember timestamp in case the user double-taps to lock hands-free,
                    // and stop the brief hold session cleanly.
                    self.last_quick_tap_at = Some(now);
                    self.recording = false;
                    HotkeyAction::Stop
                } else {
                    // Normal push-to-talk hold released
                    self.recording = false;
                    self.last_quick_tap_at = None;
                    HotkeyAction::Stop
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.pressed_at = None;
        self.recording = false;
        self.locked = false;
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn register_shortcuts(
    app: &tauri::AppHandle,
    dictation_shortcut_str: &str,
    meeting_shortcut_str: &str,
    machine: Arc<Mutex<HotkeyStateMachine>>,
    on_dictation: impl Fn(HotkeyAction) + Send + Sync + 'static,
    on_meeting_toggle: impl Fn() + Send + Sync + 'static,
) -> Result<(), String> {
    use tauri::Manager;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let dictation_sc: Shortcut = dictation_shortcut_str
        .parse()
        .map_err(|e| format!("Atajo de dictado inválido '{dictation_shortcut_str}': {e}"))?;

    let callback = Arc::new(on_dictation);
    gs.on_shortcut(dictation_sc, move |app_handle, _sc, event| {
        let mode = app_handle
            .try_state::<crate::AppState>()
            .and_then(|s| s.settings.lock().ok().map(|cfg| cfg.hotkey_mode))
            .unwrap_or(HotkeyMode::Smart);

        let action = if let Ok(mut sm) = machine.lock() {
            let now = Instant::now();
            match event.state() {
                ShortcutState::Pressed => sm.on_press(mode, now),
                ShortcutState::Released => sm.on_release(mode, now),
            }
        } else {
            HotkeyAction::None
        };

        if action != HotkeyAction::None {
            callback(action);
        }
    })
    .map_err(|e| format!("No se pudo registrar el atajo global '{dictation_shortcut_str}': {e}"))?;

    let meeting_trimmed = meeting_shortcut_str.trim();
    if !meeting_trimmed.is_empty() && !meeting_trimmed.eq_ignore_ascii_case(dictation_shortcut_str.trim())
        && let Ok(meeting_sc) = meeting_trimmed.parse::<Shortcut>() {
            let meeting_cb = Arc::new(on_meeting_toggle);
            if let Err(err) = gs.on_shortcut(meeting_sc, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    meeting_cb();
                }
            }) {
                log::warn!("No se pudo registrar atajo de reuniones '{meeting_trimmed}': {err}");
            }
        }

    Ok(())
}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;

    #[test]
    fn smart_mode_supports_hold_and_double_tap_lock() {
        let mut sm = HotkeyStateMachine::default();
        let t0 = Instant::now();

        // Hold 500ms -> push-to-talk
        assert_eq!(sm.on_press(HotkeyMode::Smart, t0), HotkeyAction::StartHold);
        assert_eq!(
            sm.on_release(HotkeyMode::Smart, t0 + Duration::from_millis(500)),
            HotkeyAction::Stop
        );

        // Double tap within 200ms -> lock hands-free
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(sm.on_press(HotkeyMode::Smart, t1), HotkeyAction::StartHold);
        assert_eq!(
            sm.on_release(HotkeyMode::Smart, t1 + Duration::from_millis(80)),
            HotkeyAction::Stop
        );
        let t2 = t1 + Duration::from_millis(200);
        assert_eq!(sm.on_press(HotkeyMode::Smart, t2), HotkeyAction::StartLocked);
        assert_eq!(
            sm.on_release(HotkeyMode::Smart, t2 + Duration::from_millis(90)),
            HotkeyAction::None
        );
        // Next tap stops hands-free recording
        let t3 = t2 + Duration::from_secs(4);
        assert_eq!(sm.on_press(HotkeyMode::Smart, t3), HotkeyAction::Stop);
    }

    #[test]
    fn push_to_talk_toggle_repeat_debounce_and_reset() {
        let mut sm = HotkeyStateMachine::default();
        let t0 = Instant::now();

        // PushToTalk ignores OS key-repeat events while held
        assert_eq!(sm.on_press(HotkeyMode::PushToTalk, t0), HotkeyAction::StartHold);
        assert_eq!(
            sm.on_press(HotkeyMode::PushToTalk, t0 + Duration::from_millis(50)),
            HotkeyAction::None
        );
        assert_eq!(
            sm.on_release(HotkeyMode::PushToTalk, t0 + Duration::from_millis(400)),
            HotkeyAction::Stop
        );

        // Toggle starts on first press, ignores release, stops on second press
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(sm.on_press(HotkeyMode::Toggle, t1), HotkeyAction::StartLocked);
        assert_eq!(
            sm.on_release(HotkeyMode::Toggle, t1 + Duration::from_millis(100)),
            HotkeyAction::None
        );
        let t2 = t1 + Duration::from_secs(2);
        assert_eq!(sm.on_press(HotkeyMode::Toggle, t2), HotkeyAction::Stop);
        assert_eq!(
            sm.on_release(HotkeyMode::Toggle, t2 + Duration::from_millis(80)),
            HotkeyAction::None
        );

        // Reset clears active state cleanly
        assert_eq!(
            sm.on_press(HotkeyMode::Toggle, t2 + Duration::from_secs(1)),
            HotkeyAction::StartLocked
        );
        sm.reset();
        assert_eq!(
            sm.on_press(HotkeyMode::Toggle, t2 + Duration::from_secs(2)),
            HotkeyAction::StartLocked
        );
    }
}

