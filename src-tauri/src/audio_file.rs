use std::io::Cursor;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[derive(Debug, Clone)]
pub struct DecodedAudio {
    pub pcm_16k: Vec<f32>,
    pub duration_ms: u64,
    pub original_sample_rate: u32,
    pub original_channels: usize,
}

/// Decodes MP3, WAV, FLAC, OGG/Vorbis, M4A/AAC, or MP4 audio bytes into 16 kHz mono f32 PCM.
/// Pure Rust (zero FFmpeg required) — works identically on Windows 11, Android, macOS, and Linux.
pub fn decode_audio_bytes(bytes: Vec<u8>, file_name: Option<&str>) -> Result<DecodedAudio, String> {
    if bytes.is_empty() {
        return Err("El archivo de audio está vacío.".to_string());
    }

    let cursor = Cursor::new(bytes);
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = file_name
        .and_then(|n| n.rsplit('.').next())
        .map(|s| s.to_lowercase())
    {
        hint.with_extension(&ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| {
            format!(
                "Formato de audio no soportado o corrupto ({e}). Formatos soportados: WAV, MP3, M4A/AAC, OGG, FLAC."
            )
        })?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "El archivo no contiene ninguna pista de audio válida.".to_string())?;

    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| "No se pudo leer la frecuencia de muestreo del audio.".to_string())?;
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(1)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Codec de audio no soportado: {e}"))?;

    let mut mono_raw: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let frames = decoded.capacity();

        let buf = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(frames as u64, spec));
        if buf.capacity() < decoded.frames() * ch {
            *buf = SampleBuffer::<f32>::new(decoded.frames() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let interleaved = buf.samples();

        if ch == 1 {
            mono_raw.extend_from_slice(interleaved);
        } else {
            for frame in interleaved.chunks_exact(ch) {
                let sum: f32 = frame.iter().sum();
                mono_raw.push(sum / ch as f32);
            }
        }
    }

    if mono_raw.is_empty() {
        return Err("No se pudo extraer audio del archivo.".to_string());
    }

    let pcm_16k = if sample_rate == tinyasr::SAMPLE_RATE {
        mono_raw
    } else {
        tinyasr::lid::resample(&mono_raw, sample_rate, tinyasr::SAMPLE_RATE)
    };

    let duration_ms = ((pcm_16k.len() as f64 / tinyasr::SAMPLE_RATE as f64) * 1000.0).round() as u64;

    Ok(DecodedAudio {
        pcm_16k,
        duration_ms,
        original_sample_rate: sample_rate,
        original_channels: channels,
    })
}

/// Encodes 16 kHz mono f32 PCM into a standard 16-bit PCM WAV byte buffer.
pub fn encode_wav_16k_mono(pcm: &[f32]) -> Vec<u8> {
    let sample_rate: u32 = tinyasr::SAMPLE_RATE;
    let num_channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * num_channels as u32 * (bits_per_sample as u32 / 8);
    let block_align = num_channels * (bits_per_sample / 8);
    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36 + data_bytes;

    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&num_channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for &s in pcm {
        let clamped = s.clamp(-1.0, 1.0);
        let i16_val = (clamped * 32767.0).round() as i16;
        out.extend_from_slice(&i16_val.to_le_bytes());
    }
    out
}

/// Removes microphone DC offset and applies gentle windowed speech auto-gain normalization
/// so quiet desk/phone/watch recordings reach Silero VAD and TinyASR's optimal dynamic range
/// without clipping loud voices or boosting pure background silence.
pub fn normalize_speech_pcm(pcm: &[f32]) -> Vec<f32> {
    if pcm.is_empty() {
        return Vec::new();
    }

    // 1. One-pole DC-blocking high-pass filter (~13 Hz @ 16 kHz)
    let mut hp = Vec::with_capacity(pcm.len());
    let mut prev_x = 0.0f32;
    let mut prev_y = 0.0f32;
    for &x in pcm {
        let clean_x = if x.is_finite() { x } else { 0.0 };
        let y = clean_x - prev_x + 0.995 * prev_y;
        prev_x = clean_x;
        prev_y = y;
        hp.push(y);
    }

    // 2. Smooth windowed RMS AGC (0.5 s windows @ 16 kHz)
    // Target speech RMS ~0.12 (-18 dBFS), max boost 10x, noise floor gate 0.0025.
    const WIN: usize = 8_000;
    const TARGET_RMS: f32 = 0.12;
    const NOISE_FLOOR: f32 = 0.0025;
    const MAX_GAIN: f32 = 10.0;

    let mut out = Vec::with_capacity(hp.len());
    let mut smooth_gain = 1.0f32;

    for chunk in hp.chunks(WIN) {
        let sum_sq: f32 = chunk.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / chunk.len() as f32).sqrt();
        let desired_gain = if rms > NOISE_FLOOR {
            (TARGET_RMS / rms).clamp(0.5, MAX_GAIN)
        } else {
            1.0
        };
        // Smooth transition between windows to avoid pumping artifacts
        let alpha = if desired_gain < smooth_gain { 0.65 } else { 0.35 };
        smooth_gain += alpha * (desired_gain - smooth_gain);

        for &s in chunk {
            let scaled = s * smooth_gain;
            // Soft peak limiter above 0.90 so loud peaks never hard-clip
            let limited = if scaled.abs() > 0.90 {
                scaled.signum() * (0.90 + 0.08 * ((scaled.abs() - 0.90) / 0.5).tanh())
            } else {
                scaled
            };
            out.push(limited.clamp(-0.98, 0.98));
        }
    }

    out
}

/// Mixes two mono 16 kHz PCM tracks (e.g. Microphone + System Loopback) into one playable track.
pub fn mix_tracks_to_mono(a: &[f32], b: &[f32]) -> Vec<f32> {
    let len = a.len().max(b.len());
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let sa = a.get(i).copied().unwrap_or(0.0);
        let sb = b.get(i).copied().unwrap_or(0.0);
        let sum = sa + sb;
        out.push(if sum.abs() > 0.95 {
            sum.signum() * 0.95
        } else {
            sum
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_wav_encode_and_decode() {
        let sr = 16_000;
        let samples: Vec<f32> = (0..sr)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin() * 0.5)
            .collect();
        let wav = encode_wav_16k_mono(&samples);
        let decoded = decode_audio_bytes(wav, Some("tone.wav")).unwrap();
        assert_eq!(decoded.original_sample_rate, 16_000);
        assert!(decoded.duration_ms >= 990 && decoded.duration_ms <= 1010);
        assert_eq!(decoded.pcm_16k.len(), sr);
    }

    #[test]
    fn rejects_empty_or_corrupt_audio_bytes() {
        assert!(decode_audio_bytes(vec![], Some("empty.wav")).is_err());
        assert!(decode_audio_bytes(b"not a real audio file".to_vec(), Some("bad.mp3")).is_err());
    }

    #[test]
    fn wav_encoder_clamps_out_of_range_samples() {
        let wav = encode_wav_16k_mono(&[-5.0, 0.0, 5.0]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 6);
        let decoded = decode_audio_bytes(wav, Some("clamped.wav")).unwrap();
        assert_eq!(decoded.pcm_16k.len(), 3);
        assert!(decoded.pcm_16k[0] <= -0.99);
        assert!(decoded.pcm_16k[2] >= 0.99);
    }

    #[test]
    fn normalize_speech_boosts_quiet_voice_and_keeps_silence_quiet() {
        let sr = 16_000;
        // 1s of quiet speech (amplitude 0.025 + DC bias 0.15)
        let quiet: Vec<f32> = (0..sr)
            .map(|i| 0.15 + (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr as f32).sin() * 0.025)
            .collect();
        let norm = normalize_speech_pcm(&quiet);
        let tail = &norm[sr / 2..];
        let rms = (tail.iter().map(|&s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(rms > 0.06, "Expected quiet speech to be boosted, got rms={rms}");
        assert!(norm.iter().all(|&s| s.abs() <= 0.98));

        // Pure near-silence stays quiet
        let silence = vec![0.0005f32; sr];
        let norm_sil = normalize_speech_pcm(&silence);
        let sil_rms = (norm_sil.iter().map(|&s| s * s).sum::<f32>() / norm_sil.len() as f32).sqrt();
        assert!(sil_rms < 0.01, "Expected silence to remain quiet, got {sil_rms}");
    }
}

