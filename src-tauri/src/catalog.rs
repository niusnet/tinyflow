use serde::Serialize;

pub const HF_MODELS_BASE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";
pub const GH_MODELS_BASE: &str =
    "https://github.com/dkaraush/tinyasr/raw/main/models";

#[derive(Debug, Clone, Serialize)]
pub struct CoreModelSpec {
    pub id: &'static str,
    pub file: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub size_mb: f32,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelPackSpec {
    pub id: &'static str,
    pub file: &'static str,
    pub name: &'static str,
    pub size_mb: f32,
    pub langs: &'static [&'static str],
    pub popular: bool,
}

pub const SPEAKER_EMBED_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx";

pub const CORE_MODELS: &[CoreModelSpec] = &[
    CoreModelSpec {
        id: "silero_vad",
        file: "silero_vad.onnx",
        name: "Silero VAD",
        description: "Detección de actividad vocal integrada para cortes precisos y bajo consumo",
        size_mb: 1.8,
        required: true,
    },
    CoreModelSpec {
        id: "tinylid",
        file: "tinylid.bin",
        name: "TinyLID (78 idiomas)",
        description: "Detección automática del idioma hablado antes de transcribir",
        size_mb: 4.1,
        required: false,
    },
    CoreModelSpec {
        id: "tinypar",
        file: "tinypar.tpar",
        name: "TinyPar (Párrafos)",
        description: "División automática en párrafos y saltos de línea para dictados largos",
        size_mb: 0.7,
        required: false,
    },
    CoreModelSpec {
        id: "speaker_embed",
        file: "speaker_embed.onnx",
        name: "WeSpeaker ResNet34 (Hablantes)",
        description: "Modelo neural local de embeddings de voz para separar múltiples hablantes en reuniones y audios",
        size_mb: 25.3,
        required: false,
    },
];

/// Complete catalog of all 38 TinyASR INT4 packs covering 75 languages and script/dialect variants.
pub const MODEL_PACKS: &[ModelPackSpec] = &[
    ModelPackSpec {
        id: "en-es-it-pt",
        file: "en-es-it-pt.tzf",
        name: "Español, Italiano, Portugués",
        size_mb: 32.2,
        langs: &["es", "it", "pt"],
        popular: true,
    },
    ModelPackSpec {
        id: "en-ru-uk",
        file: "en-ru-uk.tzf",
        name: "Inglés, Ruso, Ucraniano",
        size_mb: 33.4,
        langs: &["en", "ru", "uk"],
        popular: true,
    },
    ModelPackSpec {
        id: "fr-de",
        file: "fr-de.tzf",
        name: "Francés, Alemán",
        size_mb: 32.3,
        langs: &["fr", "de"],
        popular: true,
    },
    ModelPackSpec {
        id: "zh",
        file: "zh.tzf",
        name: "Chino (Simplificado y Tradicional)",
        size_mb: 37.2,
        langs: &["zh-Hans", "zh-Hant"],
        popular: true,
    },
    ModelPackSpec {
        id: "ja",
        file: "ja.tzf",
        name: "Japonés (Estándar, Hiragana, Katakana)",
        size_mb: 37.0,
        langs: &["ja", "ja-Hira", "ja-Kana"],
        popular: true,
    },
    ModelPackSpec {
        id: "ko",
        file: "ko.tzf",
        name: "Coreano",
        size_mb: 36.0,
        langs: &["ko"],
        popular: true,
    },
    ModelPackSpec {
        id: "ar",
        file: "ar.tzf",
        name: "Árabe (Estándar + 11 dialectos)",
        size_mb: 31.3,
        langs: &[
            "ar", "ar-EG", "ar-Levantine", "ar-Gulf", "ar-IQ", "ar-MA", "ar-DZ", "ar-TN",
            "ar-LY", "ar-SD", "ar-YE", "ar-MR",
        ],
        popular: true,
    },
    ModelPackSpec {
        id: "hi-mr-ur",
        file: "hi-mr-ur.tzf",
        name: "Hindi, Maratí, Urdu",
        size_mb: 31.8,
        langs: &["hi", "hi-Deva", "mr", "mr-Deva", "ur"],
        popular: true,
    },
    ModelPackSpec {
        id: "nl-sv-no-da-is-af",
        file: "nl-sv-no-da-is-af.tzf",
        name: "Neerlandés, Sueco, Noruego, Danés, Islandés, Afrikáans",
        size_mb: 36.5,
        langs: &["nl", "sv", "no-Bokmål", "no-Nynorsk", "da", "is", "af"],
        popular: false,
    },
    ModelPackSpec {
        id: "pl-cs-sk",
        file: "pl-cs-sk.tzf",
        name: "Polaco, Checo, Eslovaco",
        size_mb: 31.8,
        langs: &["pl", "cs", "sk"],
        popular: false,
    },
    ModelPackSpec {
        id: "tr-az",
        file: "tr-az.tzf",
        name: "Turco, Azerí",
        size_mb: 31.3,
        langs: &["tr", "az"],
        popular: false,
    },
    ModelPackSpec {
        id: "id-ms",
        file: "id-ms.tzf",
        name: "Indonesio, Malayo",
        size_mb: 31.3,
        langs: &["id", "ms"],
        popular: false,
    },
    ModelPackSpec {
        id: "vi",
        file: "vi.tzf",
        name: "Vietnamita",
        size_mb: 35.1,
        langs: &["vi"],
        popular: false,
    },
    ModelPackSpec {
        id: "th-lo",
        file: "th-lo.tzf",
        name: "Tailandés, Laosiano",
        size_mb: 35.1,
        langs: &["th", "lo"],
        popular: false,
    },
    ModelPackSpec {
        id: "fa",
        file: "fa.tzf",
        name: "Persa (Farsi)",
        size_mb: 35.8,
        langs: &["fa"],
        popular: false,
    },
    ModelPackSpec {
        id: "he",
        file: "he.tzf",
        name: "Hebreo",
        size_mb: 36.1,
        langs: &["he"],
        popular: false,
    },
    ModelPackSpec {
        id: "el",
        file: "el.tzf",
        name: "Griego",
        size_mb: 34.2,
        langs: &["el"],
        popular: false,
    },
    ModelPackSpec {
        id: "ro-sq",
        file: "ro-sq.tzf",
        name: "Rumano, Albanés",
        size_mb: 35.1,
        langs: &["ro", "sq"],
        popular: false,
    },
    ModelPackSpec {
        id: "hu-fi-et",
        file: "hu-fi-et.tzf",
        name: "Húngaro, Finés, Estonio",
        size_mb: 36.2,
        langs: &["hu", "fi", "et"],
        popular: false,
    },
    ModelPackSpec {
        id: "bg-sr-hr-bs-sl-mk",
        file: "bg-sr-hr-bs-sl-mk.tzf",
        name: "Búlgaro, Serbio, Croata, Bosnio, Esloveno, Macedonio",
        size_mb: 35.8,
        langs: &["bg", "sr", "sr_latn", "hr", "bs", "sl", "mk"],
        popular: false,
    },
    ModelPackSpec {
        id: "yue",
        file: "yue.tzf",
        name: "Cantonés",
        size_mb: 37.9,
        langs: &["yue"],
        popular: false,
    },
    ModelPackSpec {
        id: "bn",
        file: "bn.tzf",
        name: "Bengalí (dedicado)",
        size_mb: 34.2,
        langs: &["bn"],
        popular: false,
    },
    ModelPackSpec {
        id: "gu-bn-pa-si-or-as",
        file: "gu-bn-pa-si-or-as.tzf",
        name: "Guyaratí, Bengalí, Panyabí, Cingalés, Oriya, Asamés",
        size_mb: 36.5,
        langs: &["gu", "bn", "pa", "si", "or", "as"],
        popular: false,
    },
    ModelPackSpec {
        id: "ta-te-kn-ml",
        file: "ta-te-kn-ml.tzf",
        name: "Tamil, Telugu, Canarés, Malabar",
        size_mb: 37.0,
        langs: &["ta", "te", "kn", "ml"],
        popular: false,
    },
    ModelPackSpec {
        id: "lt-lv",
        file: "lt-lv.tzf",
        name: "Lituano, Letón",
        size_mb: 35.1,
        langs: &["lt", "lv"],
        popular: false,
    },
    ModelPackSpec {
        id: "ka-hy",
        file: "ka-hy.tzf",
        name: "Georgiano, Armenio",
        size_mb: 35.1,
        langs: &["ka", "hy"],
        popular: false,
    },
    ModelPackSpec {
        id: "kk-ky",
        file: "kk-ky.tzf",
        name: "Kazajo, Kirguís",
        size_mb: 36.0,
        langs: &["kk", "ky"],
        popular: false,
    },
    ModelPackSpec {
        id: "uz",
        file: "uz.tzf",
        name: "Uzbeko (Latino, Mixto, Cirílico)",
        size_mb: 34.2,
        langs: &["uz-Latn", "uz-Latin-Russian", "uz-Cyrl"],
        popular: false,
    },
    ModelPackSpec {
        id: "ku",
        file: "ku.tzf",
        name: "Kurdo (Kurmanji, Sorani)",
        size_mb: 35.1,
        langs: &["ku-Kurmanji", "ku-Sorani"],
        popular: false,
    },
    ModelPackSpec {
        id: "be",
        file: "be.tzf",
        name: "Bielorruso",
        size_mb: 35.1,
        langs: &["be"],
        popular: false,
    },
    ModelPackSpec {
        id: "tt-ba",
        file: "tt-ba.tzf",
        name: "Tártaro, Baskir",
        size_mb: 36.0,
        langs: &["tt", "ba"],
        popular: false,
    },
    ModelPackSpec {
        id: "mn",
        file: "mn.tzf",
        name: "Mongol",
        size_mb: 35.0,
        langs: &["mn"],
        popular: false,
    },
    ModelPackSpec {
        id: "tg",
        file: "tg.tzf",
        name: "Tayiko",
        size_mb: 35.0,
        langs: &["tg"],
        popular: false,
    },
    ModelPackSpec {
        id: "tk",
        file: "tk.tzf",
        name: "Turcomano",
        size_mb: 35.0,
        langs: &["tk"],
        popular: false,
    },
    ModelPackSpec {
        id: "am",
        file: "am.tzf",
        name: "Amhárico",
        size_mb: 35.0,
        langs: &["am"],
        popular: false,
    },
    ModelPackSpec {
        id: "my",
        file: "my.tzf",
        name: "Birmano",
        size_mb: 34.2,
        langs: &["my"],
        popular: false,
    },
    ModelPackSpec {
        id: "en-km",
        file: "en-km.tzf",
        name: "Jemer (Khmer)",
        size_mb: 30.1,
        langs: &["km"],
        popular: false,
    },
];

pub fn language_display_name(code: &str) -> &'static str {
    match code {
        "es" => "Español",
        "en" => "English",
        "pt" => "Português",
        "it" => "Italiano",
        "fr" => "Français",
        "de" => "Deutsch",
        "ru" => "Русский",
        "uk" => "Українська",
        "zh-Hans" => "中文 (简体)",
        "zh-Hant" => "中文 (繁體)",
        "ja" => "日本語",
        "ja-Hira" => "日本語 (ひらがな)",
        "ja-Kana" => "日本語 (カタカナ)",
        "ko" => "한국어",
        "ar" => "العربية",
        "ar-EG" => "العربية (مصر)",
        "ar-Levantine" => "العربية (الشام)",
        "ar-Gulf" => "العربية (الخليج)",
        "ar-IQ" => "العربية (العراق)",
        "ar-MA" => "العربية (المغرب)",
        "ar-DZ" => "العربية (الجزائر)",
        "ar-TN" => "العربية (تونس)",
        "ar-LY" => "العربية (ليبيا)",
        "ar-SD" => "العربية (السودان)",
        "ar-YE" => "العربية (اليمن)",
        "ar-MR" => "العربية (موريتانيا)",
        "hi" => "हिन्दी",
        "hi-Deva" => "हिन्दी (देवनागरी)",
        "mr" => "मराठी",
        "mr-Deva" => "मराठी (देवनागरी)",
        "ur" => "اردو",
        "nl" => "Nederlands",
        "sv" => "Svenska",
        "no-Bokmål" => "Norsk (Bokmål)",
        "no-Nynorsk" => "Norsk (Nynorsk)",
        "da" => "Dansk",
        "is" => "Íslenska",
        "af" => "Afrikaans",
        "pl" => "Polski",
        "cs" => "Čeština",
        "sk" => "Slovenčina",
        "tr" => "Türkçe",
        "az" => "Azərbaycan",
        "id" => "Bahasa Indonesia",
        "ms" => "Bahasa Melayu",
        "vi" => "Tiếng Việt",
        "th" => "ไทย",
        "lo" => "ລາວ",
        "fa" => "فارسی",
        "he" => "עברית",
        "el" => "Ελληνικά",
        "ro" => "Română",
        "sq" => "Shqip",
        "hu" => "Magyar",
        "fi" => "Suomi",
        "et" => "Eesti",
        "bg" => "Български",
        "sr" => "Српски",
        "sr_latn" => "Srpski (Latin)",
        "hr" => "Hrvatski",
        "bs" => "Bosanski",
        "sl" => "Slovenščina",
        "mk" => "Македонски",
        "yue" => "廣東話",
        "bn" => "বাংলা",
        "gu" => "ગુજરાતી",
        "pa" => "ਪੰਜਾਬੀ",
        "si" => "සිංහල",
        "or" => "ଓଡ଼ିଆ",
        "as" => "অসমীয়া",
        "ta" => "தமிழ்",
        "te" => "తెలుగు",
        "kn" => "ಕನ್ನಡ",
        "ml" => "മലയാളം",
        "lt" => "Lietuvių",
        "lv" => "Latviešu",
        "ka" => "ქართული",
        "hy" => "Հայերեն",
        "kk" => "Қазақша",
        "ky" => "Кыргызча",
        "uz-Latn" => "Oʻzbekcha (Latin)",
        "uz-Latin-Russian" => "Oʻzbekcha (Mixed)",
        "uz-Cyrl" => "Ўзбекча (Кирилл)",
        "ku-Kurmanji" => "Kurdî (Kurmancî)",
        "ku-Sorani" => "کوردی (سۆرانی)",
        "be" => "Беларуская",
        "tt" => "Татарча",
        "ba" => "Башҡортса",
        "mn" => "Монгол",
        "tg" => "Тоҷикӣ",
        "tk" => "Türkmençe",
        "am" => "አማርኛ",
        "my" => "မြန်မာ",
        "km" => "ខ្មែរ",
        _ => "Unknown",
    }
}

pub fn find_pack_by_id(id: &str) -> Option<&'static ModelPackSpec> {
    MODEL_PACKS.iter().find(|p| p.id == id || p.file == id)
}

pub fn find_pack_for_language(lang: &str) -> Option<&'static ModelPackSpec> {
    let trimmed = lang.trim();
    if let Some(pack) = MODEL_PACKS
        .iter()
        .find(|p| p.langs.iter().any(|l| l.eq_ignore_ascii_case(trimmed)))
    {
        return Some(pack);
    }
    // Base tag match (e.g. "zh" -> "zh-Hans", "uz" -> "uz-Latn", "no" -> "no-Bokmål")
    let base = trimmed.split(['-', '_']).next().unwrap_or(trimmed);
    MODEL_PACKS.iter().find(|p| {
        p.langs.iter().any(|l| {
            l.split(['-', '_'])
                .next()
                .is_some_and(|b| b.eq_ignore_ascii_case(base))
        })
    })
}

pub fn download_urls_for_file(file: &str) -> Vec<String> {
    if file == "speaker_embed.onnx" {
        return vec![SPEAKER_EMBED_URL.to_string()];
    }
    let gz = format!("{file}.gz");
    vec![
        format!("{HF_MODELS_BASE}/{gz}"),
        format!("{GH_MODELS_BASE}/{gz}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_packs_have_unique_ids_files_and_valid_download_urls() {
        let mut ids = HashSet::new();
        let mut files = HashSet::new();

        for pack in MODEL_PACKS {
            assert!(ids.insert(pack.id), "Duplicate pack id: {}", pack.id);
            assert!(files.insert(pack.file), "Duplicate pack file: {}", pack.file);
            assert!(!pack.langs.is_empty(), "Pack {} has no languages", pack.id);
            for url in download_urls_for_file(pack.file) {
                assert!(
                    crate::security::validate_model_url(&url).is_ok(),
                    "Pack {} URL rejected by security allowlist: {url}",
                    pack.id
                );
            }
        }

        for extra in CORE_MODELS {
            assert!(ids.insert(extra.id), "Duplicate extra id: {}", extra.id);
            assert!(files.insert(extra.file), "Duplicate extra file: {}", extra.file);
            for url in download_urls_for_file(extra.file) {
                assert!(
                    crate::security::validate_model_url(&url).is_ok(),
                    "Extra {} URL rejected by security allowlist: {url}",
                    extra.id
                );
            }
        }
    }

    #[test]
    fn every_language_has_label_and_resolves_to_pack() {
        let mut all_langs = HashSet::new();
        for pack in MODEL_PACKS {
            for &lang in pack.langs {
                all_langs.insert(lang);
                assert_ne!(language_display_name(lang), "Unknown", "Missing label for {lang}");
                let resolved = find_pack_for_language(lang).expect("pack must resolve");
                assert!(resolved.langs.contains(&lang));
            }
        }
        assert!(all_langs.len() >= 70, "Expected 70+ languages, got {}", all_langs.len());

        // Base-tag fallback resolution
        assert_eq!(find_pack_for_language("zh").unwrap().id, "zh");
        assert_eq!(find_pack_for_language("uz").unwrap().id, "uz");
        assert_eq!(find_pack_for_language("no").unwrap().id, "nl-sv-no-da-is-af");
        assert_eq!(find_pack_for_language("ES").unwrap().id, "en-es-it-pt");
        assert!(find_pack_by_id("en-es-it-pt.tzf").is_some());
    }
}

