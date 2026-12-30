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
}

