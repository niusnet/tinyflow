use serde::{Deserialize, Serialize};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioLevelEvent {
    pub rms: f32,
    pub bars: Vec<f32>,
}

/// Thread-safe handle (`Send + Sync`) to an active microphone capture session.
/// On desktop, the underlying `cpal::Stream` (`!Send`) lives on a dedicated audio control thread
/// and stops cleanly as soon as `AudioCapture` is dropped.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct AudioCapture {
    stop_tx: Option<std::sync::mpsc::SyncSender<()>>,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl Drop for AudioCapture {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.try_send(());
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub struct AudioCapture;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.name().ok());

    let mut out = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                let is_default = default_name.as_deref() == Some(name.as_str());
                out.push(AudioDeviceInfo { name, is_default });
            }
        }
    }
    out
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
    vec![AudioDeviceInfo {
        name: "Micrófono del dispositivo Android".to_string(),
        is_default: true,
    }]
}

/// Lists available system audio output / loopback devices (e.g. Headphones, Speakers, HDMI on Windows 11;
/// Monitor/Loopback/BlackHole inputs on Linux/macOS).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let mut out = Vec::new();

    #[cfg(target_os = "windows")]
    {
        let default_name = host.default_output_device().and_then(|d| d.name().ok());
        if let Ok(devices) = host.output_devices() {
            for dev in devices {
                if let Ok(name) = dev.name() {
                    let is_default = default_name.as_deref() == Some(name.as_str());
                    out.push(AudioDeviceInfo { name, is_default });
                }
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let default_name = host.default_output_device().and_then(|d| d.name().ok());
        if let Ok(devices) = host.input_devices() {
            for dev in devices {
                if let Ok(name) = dev.name() {
                    let low = name.to_lowercase();
                    if low.contains("monitor")
                        || low.contains("loopback")
                        || low.contains("blackhole")
                        || low.contains("stereo mix")
                    {
                        out.push(AudioDeviceInfo {
                            is_default: out.is_empty(),
                            name,
                        });
                    }
                }
            }
        }
        if out.is_empty()
            && let Ok(devices) = host.output_devices() {
                for dev in devices {
                    if let Ok(name) = dev.name() {
                        let is_default = default_name.as_deref() == Some(name.as_str());
                        out.push(AudioDeviceInfo { name, is_default });
                    }
                }
            }
    }

    out
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
    Vec::new()
}

/// Starts capturing audio via native `cpal` on Desktop (macOS, Windows, Linux).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn start_capture(
    preferred_device: Option<&str>,
    pcm_tx: Sender<Vec<f32>>,
    level_cb: impl Fn(AudioLevelEvent) + Send + Sync + 'static,
) -> Result<AudioCapture, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;

    let preferred = preferred_device.map(|s| s.to_string());
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let level_cb = std::sync::Arc::new(level_cb);

    std::thread::spawn(move || {
        let init_result = (|| -> Result<cpal::Stream, String> {
            let host = cpal::default_host();
            let device = if let Some(target_name) = preferred.as_deref().filter(|s| !s.trim().is_empty()) {
                host.input_devices()
                    .ok()
                    .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(target_name)))
                    .or_else(|| host.default_input_device())
            } else {
                host.default_input_device()
            }
            .ok_or_else(|| "No se encontró ningún micrófono disponible en el sistema.".to_string())?;

            let supported = device
                .default_input_config()
                .map_err(|e| format!("Error leyendo configuración del micrófono: {e}"))?;

            let sample_rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let sample_format = supported.sample_format();
            let config: cpal::StreamConfig = supported.into();
            let err_fn = |err| log::error!("Audio input stream error: {err}");

            let stream = match sample_format {
                SampleFormat::F32 => {
                    let tx = pcm_tx.clone();
                    let cb = level_cb.clone();
                    device
                        .build_input_stream(
                            &config,
                            move |data: &[f32], _| {
                                handle_samples(data, channels, sample_rate, &tx, &*cb);
                            },
                            err_fn,
                            None,
                        )
                        .map_err(|e| format!("No se pudo abrir stream de audio f32: {e}"))?
                }
                SampleFormat::I16 => {
                    let tx = pcm_tx.clone();
                    let cb = level_cb.clone();
                    device
                        .build_input_stream(
                            &config,
                            move |data: &[i16], _| {
                                let floats: Vec<f32> =
                                    data.iter().map(|&s| s as f32 / 32768.0).collect();
                                handle_samples(&floats, channels, sample_rate, &tx, &*cb);
                            },
                            err_fn,
                            None,
                        )
                        .map_err(|e| format!("No se pudo abrir stream de audio i16: {e}"))?
                }
                SampleFormat::U16 => {
                    let tx = pcm_tx.clone();
                    let cb = level_cb.clone();
                    device
                        .build_input_stream(
                            &config,
                            move |data: &[u16], _| {
                                let floats: Vec<f32> = data
                                    .iter()
                                    .map(|&s| (s as f32 - 32768.0) / 32768.0)
                                    .collect();
                                handle_samples(&floats, channels, sample_rate, &tx, &*cb);
                            },
                            err_fn,
                            None,
                        )
                        .map_err(|e| format!("No se pudo abrir stream de audio u16: {e}"))?
                }
                other => return Err(format!("Formato de audio no soportado: {other:?}")),
            };

            stream
                .play()
                .map_err(|e| format!("No se pudo iniciar la captura de micrófono: {e}"))?;
            Ok(stream)
        })();

        match init_result {
            Ok(stream) => {
                let _ = ready_tx.send(Ok(()));
                // Keep cpal::Stream alive on this owning thread until stop is signaled
                let _ = stop_rx.recv();
                drop(stream);
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
            }
        }
    });

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(AudioCapture {
            stop_tx: Some(stop_tx),
        }),
        Ok(Err(err)) => Err(err),
        Err(_) => Err("El hilo de captura de audio se cerró inesperadamente.".to_string()),
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn start_capture(
    _preferred_device: Option<&str>,
    _pcm_tx: Sender<Vec<f32>>,
    _level_cb: impl Fn(AudioLevelEvent) + Send + Sync + 'static,
) -> Result<AudioCapture, String> {
    Ok(AudioCapture)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn handle_samples(
    interleaved: &[f32],
    channels: usize,
    sample_rate: u32,
    pcm_tx: &Sender<Vec<f32>>,
    level_cb: &(dyn Fn(AudioLevelEvent) + Send + Sync),
) {
    if interleaved.is_empty() || channels == 0 {
        return;
    }

    let mono: Vec<f32> = if channels == 1 {
        interleaved.to_vec()
    } else {
        interleaved
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect()
    };

    let (rms, bars) = analyze_waveform(&mono, 12);
    level_cb(AudioLevelEvent { rms, bars });

    let pcm_16k = if sample_rate == tinyasr::SAMPLE_RATE {
        mono
    } else {
        tinyasr::lid::resample(&mono, sample_rate, tinyasr::SAMPLE_RATE)
    };

    let _ = pcm_tx.send(pcm_16k);
}

/// Captures system/call output audio on Windows 11 (native WASAPI Loopback via cpal)
/// or from a monitor/loopback virtual input device on Linux/macOS.
/// Returns `Ok(None)` gracefully if system loopback isn't available on the host OS.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn start_system_loopback_capture(
    preferred_output: Option<&str>,
    pcm_tx: Sender<Vec<f32>>,
    level_cb: impl Fn(AudioLevelEvent) + Send + Sync + 'static,
) -> Result<Option<AudioCapture>, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;

    let preferred = preferred_output.map(|s| s.to_string());
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<bool, String>>(1);
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let level_cb = std::sync::Arc::new(level_cb);

    std::thread::spawn(move || {
        let init_result = (|| -> Result<Option<cpal::Stream>, String> {
            let host = cpal::default_host();

            // On Windows 11, opening an input stream on any output device uses WASAPI Loopback natively!
            #[cfg(target_os = "windows")]
            let maybe_device = if let Some(target_name) = preferred.as_deref().filter(|s| !s.trim().is_empty()) {
                host.output_devices()
                    .ok()
                    .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(target_name)))
                    .or_else(|| host.default_output_device())
            } else {
                host.default_output_device()
            };

            // On Linux/macOS, match the chosen monitor/loopback device or auto-detect one
            #[cfg(not(target_os = "windows"))]
            let maybe_device = if let Some(target_name) = preferred.as_deref().filter(|s| !s.trim().is_empty()) {
                host.input_devices()
                    .ok()
                    .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(target_name)))
            } else {
                host.input_devices().ok().and_then(|mut devs| {
                    devs.find(|d| {
                        d.name().ok().is_some_and(|n| {
                            let low = n.to_lowercase();
                            low.contains("monitor")
                                || low.contains("loopback")
                                || low.contains("blackhole")
                                || low.contains("stereo mix")
                        })
                    })
                })
            };

            let Some(device) = maybe_device else {
                return Ok(None);
            };

            #[cfg(target_os = "windows")]
            let supported = match device.default_output_config() {
                Ok(c) => c,
                Err(_) => return Ok(None),
            };
            #[cfg(not(target_os = "windows"))]
            let supported = match device.default_input_config() {
                Ok(c) => c,
                Err(_) => return Ok(None),
            };

            let sample_rate = supported.sample_rate().0;
            let channels = supported.channels() as usize;
            let sample_format = supported.sample_format();
            let config: cpal::StreamConfig = supported.into();
            let err_fn = |err| log::warn!("System loopback audio stream error: {err}");

            let stream = match sample_format {
                SampleFormat::F32 => {
                    let tx = pcm_tx.clone();
                    let cb = level_cb.clone();
                    device
                        .build_input_stream(
                            &config,
                            move |data: &[f32], _| {
                                handle_samples(data, channels, sample_rate, &tx, &*cb);
                            },
                            err_fn,
                            None,
                        )
                        .ok()
                }
                SampleFormat::I16 => {
                    let tx = pcm_tx.clone();
                    let cb = level_cb.clone();
                    device
                        .build_input_stream(
                            &config,
                            move |data: &[i16], _| {
                                let floats: Vec<f32> =
                                    data.iter().map(|&s| s as f32 / 32768.0).collect();
                                handle_samples(&floats, channels, sample_rate, &tx, &*cb);
                            },
                            err_fn,
                            None,
                        )
                        .ok()
                }
                _ => None,
            };

            if let Some(st) = stream
                && st.play().is_ok() {
                    return Ok(Some(st));
                }
            Ok(None)
        })();

        match init_result {
            Ok(Some(stream)) => {
                let _ = ready_tx.send(Ok(true));
                let _ = stop_rx.recv();
                drop(stream);
            }
            Ok(None) => {
                let _ = ready_tx.send(Ok(false));
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err));
            }
        }
    });

    match ready_rx.recv() {
        Ok(Ok(true)) => Ok(Some(AudioCapture {
            stop_tx: Some(stop_tx),
        })),
        Ok(Ok(false)) => Ok(None),
        Ok(Err(err)) => Err(err),
        Err(_) => Ok(None),
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn start_system_loopback_capture(
    _preferred_output: Option<&str>,
    _pcm_tx: Sender<Vec<f32>>,
    _level_cb: impl Fn(AudioLevelEvent) + Send + Sync + 'static,
) -> Result<Option<AudioCapture>, String> {
    Ok(None)
}

/// Computes RMS and N organic center-weighted waveform bars for any mono f32 buffer (Desktop & Android).
pub fn analyze_waveform(mono: &[f32], count: usize) -> (f32, Vec<f32>) {
    if mono.is_empty() || count == 0 {
        return (0.0, vec![0.08; count]);
    }
    let energy: f32 = mono.iter().map(|&x| x * x).sum::<f32>() / mono.len().max(1) as f32;
    let rms = (energy.sqrt() * 5.2).clamp(0.0, 1.0);
    let chunk_size = (mono.len() / count).max(1);
    let bars = (0..count)
        .map(|i| {
            let start = (i * chunk_size).min(mono.len());
            let end = ((i + 1) * chunk_size).min(mono.len());
            if start >= end {
                return 0.08;
            }
            let slice = &mono[start..end];
            let bar_rms = (slice.iter().map(|&x| x * x).sum::<f32>() / slice.len() as f32).sqrt();
            let center_dist =
                ((i as f32) - (count as f32 - 1.0) / 2.0).abs() / (count as f32 / 2.0);
            let weight = 1.0 - 0.35 * center_dist;
            (0.08 + (bar_rms * 7.5 * weight)).clamp(0.08, 1.0)
        })
        .collect();
    (rms, bars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_waveform_handles_empty_silence_and_loud_signal() {
        let (rms_empty, bars_empty) = analyze_waveform(&[], 8);
        assert_eq!(rms_empty, 0.0);
        assert_eq!(bars_empty.len(), 8);

        let (rms_zero, bars_zero) = analyze_waveform(&[0.0; 256], 12);
        assert_eq!(rms_zero, 0.0);
        assert!(bars_zero.iter().all(|&b| (b - 0.08).abs() < 1e-5));

        let loud: Vec<f32> = (0..1024)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16000.0).sin())
            .collect();
        let (rms_loud, bars_loud) = analyze_waveform(&loud, 12);
        assert!((0.5..=1.0).contains(&rms_loud));
        assert_eq!(bars_loud.len(), 12);
        assert!(bars_loud.iter().all(|&b| (0.08..=1.0).contains(&b)));
    }
}

