use std::path::{Path, PathBuf};

/// Maximum accepted raw audio upload size (100 MiB) to prevent memory exhaustion / OOM on mobile and desktop.
pub const MAX_AUDIO_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
/// Maximum accepted base64 string size corresponding to MAX_AUDIO_UPLOAD_BYTES.
pub const MAX_AUDIO_UPLOAD_B64_LEN: usize = (MAX_AUDIO_UPLOAD_BYTES * 4) / 3 + 64;
/// Maximum compressed model download size (120 MiB).
pub const MAX_MODEL_DOWNLOAD_BYTES: u64 = 120 * 1024 * 1024;
/// Maximum decompressed model size (220 MiB) — protects against gzip bombs.
pub const MAX_DECOMPRESSED_MODEL_BYTES: u64 = 220 * 1024 * 1024;
/// Maximum in-memory samples per track during a live meeting (~4 hours @ 16 kHz).
pub const MAX_MEETING_SAMPLES: usize = 16_000 * 60 * 60 * 4;

const ALLOWED_MODEL_HOSTS: &[&str] = &[
    "huggingface.co",
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validates user-configured external API endpoints (Ollama, OpenAI-compatible, Deepgram, custom diarizer):
/// - Allows only `http://` and `https://` schemes
/// - Blocks cloud-metadata / link-local SSRF targets (e.g. `169.254.169.254`, `metadata.google.internal`)
/// - Requires `https://` whenever an API key is attached to a non-localhost endpoint
pub fn validate_external_endpoint(raw_url: &str, has_api_key: bool) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("La URL del endpoint no puede estar vacía.".to_string());
    }
    if trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("La URL del endpoint contiene caracteres inválidos.".to_string());
    }

    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http", r)
    } else {
        return Err("Solo se permiten endpoints con protocolo http:// o https://.".to_string());
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("La URL del endpoint tiene una autoridad inválida.".to_string());
    }

    // Extract host (handling IPv6 brackets like [::1]:11434)
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
            .to_lowercase()
    } else {
        authority.split(':').next().unwrap_or("").to_lowercase()
    };

    if host.is_empty() {
        return Err("Falta el nombre de host en la URL del endpoint.".to_string());
    }

    // Block SSRF metadata & link-local addresses
    if host == "169.254.169.254"
        || host.starts_with("169.254.")
        || host == "0.0.0.0"
        || host == "::"
        || host.starts_with("fe80:")
        || host.starts_with("fd00:")
        || host == "metadata.google.internal"
        || host.ends_with(".internal")
    {
        return Err("Endpoint bloqueado por seguridad (dirección reservada/metadata).".to_string());
    }

    let is_loopback = host == "localhost" || host == "127.0.0.1" || host == "::1";
    if scheme == "http" && has_api_key && !is_loopback {
        return Err(
            "Por seguridad, usa https:// al enviar una API Key a un servidor remoto (http:// solo se permite en localhost)."
                .to_string(),
        );
    }

    Ok(trimmed.to_string())
}

/// Validates that a model download URL uses HTTPS and points to an allowlisted host.
pub fn validate_model_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Las descargas de modelos deben usar HTTPS.".to_string())?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();

    if ALLOWED_MODEL_HOSTS.iter().any(|&h| host == h) {
        Ok(())
    } else {
        Err(format!("Host de descarga de modelo no permitido: {host}"))
    }
}

/// Validates base64 audio upload payload size before decoding to prevent OOM.
pub fn validate_audio_upload_base64(b64: &str) -> Result<(), String> {
    let len = b64.trim().len();
    if len == 0 {
        return Err("El archivo de audio está vacío.".to_string());
    }
    if len > MAX_AUDIO_UPLOAD_B64_LEN {
        return Err(format!(
            "El archivo supera el límite seguro de {} MB.",
            MAX_AUDIO_UPLOAD_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Sanitizes any user-provided title or filename into a safe single-segment ASCII/Unicode filename
/// free of path traversal (`..`, `/`, `\`), control chars, and Windows reserved device names.
pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(56)
        .collect();

    let trimmed = cleaned.trim_matches(['_', '-', '.']);
    let candidate = if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    };

    let upper = candidate.to_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&upper.as_str()) {
        format!("_{candidate}")
    } else {
        candidate
    }
}

/// Safely joins a single filename under `base_dir`, preventing path traversal outside `base_dir`.
pub fn safe_join_under(base_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
    {
        return Err("Nombre de archivo inválido o inseguro.".to_string());
    }
    Ok(base_dir.join(filename))
}

/// Redacts sensitive API keys for safe logging or UI previews.
pub fn redact_secret(secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return String::new();
    }
    if s.len() <= 8 {
        return "••••••••".to_string();
    }
    format!("{}••••{}", &s[..3], &s[s.len() - 3..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_endpoints_and_blocks_ssrf_and_plaintext_remote_keys() {
        assert!(validate_external_endpoint("http://localhost:11434", false).is_ok());
        assert!(validate_external_endpoint("http://127.0.0.1:8000/diarize", true).is_ok());
        assert!(validate_external_endpoint("https://api.deepgram.com/v1/listen", true).is_ok());

        // Block plaintext HTTP with API key to remote server
        assert!(validate_external_endpoint("http://api.example.com/v1", true).is_err());
        // Block non-HTTP schemes
        assert!(validate_external_endpoint("file:///etc/passwd", false).is_err());
        assert!(validate_external_endpoint("javascript:alert(1)", false).is_err());
        // Block SSRF metadata endpoints
        assert!(validate_external_endpoint("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_external_endpoint("http://metadata.google.internal/", false).is_err());
        // Block userinfo credential spoofing
        assert!(validate_external_endpoint("https://evil@api.openai.com/v1", true).is_err());
    }

    #[test]
    fn sanitizes_traversal_and_windows_reserved_filenames() {
        assert_eq!(sanitize_filename("../../etc/passwd", "doc"), "etc_passwd");
        assert_eq!(sanitize_filename("CON", "doc"), "_CON");
        assert_eq!(sanitize_filename("nul", "doc"), "_nul");
        assert_eq!(sanitize_filename("   ...///   ", "sesion"), "sesion");
        assert!(safe_join_under(Path::new("/tmp"), "../evil.txt").is_err());
        assert!(safe_join_under(Path::new("/tmp"), "ok_file.md").is_ok());
    }

    #[test]
    fn validates_model_hosts_and_upload_limits() {
        assert!(validate_model_url("https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/es.tzf.gz").is_ok());
        assert!(validate_model_url("http://huggingface.co/file").is_err());
        assert!(validate_model_url("https://evil.example.com/model.onnx").is_err());

        assert!(validate_audio_upload_base64("").is_err());
        assert!(validate_audio_upload_base64("AAAA").is_ok());
        assert_eq!(redact_secret("sk-1234567890abcdef"), "sk-••••def");
        assert_eq!(redact_secret("short"), "••••••••");
    }
}
