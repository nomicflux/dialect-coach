use super::Language;
use super::{TTSProviderType, TTSVoice};
use crate::config::{ConfiguredVoice, DialectVoices, TtsVoices};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

/// Specific dialects within each language
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dialect {
    // Spanish dialects
    #[serde(rename = "spanish_mexican")]
    SpanishMexican,
    #[serde(rename = "spanish_castilian")]
    SpanishCastilian,
    #[serde(rename = "spanish_argentinian")]
    SpanishArgentinian,
    #[serde(rename = "spanish_cuban")]
    SpanishCuban,
    #[serde(rename = "spanish_chilean")]
    SpanishChilean,
    #[serde(rename = "spanish_colombian")]
    SpanishColombian,
    #[serde(rename = "spanish_andalusian")]
    SpanishAndalusian,

    // Arabic dialects
    #[serde(rename = "arabic_egyptian")]
    ArabicEgyptian,
    #[serde(rename = "arabic_levantine")]
    ArabicLevantine,
    #[serde(rename = "arabic_gulf")]
    ArabicGulf,
    #[serde(rename = "arabic_maghrebi")]
    ArabicMaghrebi,
    #[serde(rename = "arabic_iraqi")]
    ArabicIraqi,
    #[serde(rename = "arabic_msa")]
    ArabicMSA,

    // French dialects
    #[serde(rename = "french_quebecois")]
    FrenchQuebecois,
    #[serde(rename = "french_parisian")]
    FrenchParisian,
    #[serde(rename = "french_african")]
    FrenchAfrican,

    // English dialects
    #[serde(rename = "english_general_american")]
    EnglishGeneralAmerican,
    #[serde(rename = "english_rp")]
    EnglishRP,
    #[serde(rename = "english_australian")]
    EnglishAustralian,
    #[serde(rename = "english_irish")]
    EnglishIrish,
    #[serde(rename = "english_scottish")]
    EnglishScottish,
    #[serde(rename = "english_south_african")]
    EnglishSouthAfrican,

    // Japanese dialects
    #[serde(rename = "japanese_tokyo")]
    JapaneseTokyo,
    #[serde(rename = "japanese_kansai")]
    JapaneseKansai,
    #[serde(rename = "japanese_tohoku")]
    JapaneseTohoku,
    #[serde(rename = "japanese_kyushu")]
    JapaneseKyushu,
    #[serde(rename = "japanese_hokkaido")]
    JapaneseHokkaido,

    // Malay dialects
    #[serde(rename = "malay_jakarta")]
    MalayJakarta,
    #[serde(rename = "malay_johor_riau")]
    MalayJohorRiau,

    // Turkish dialects
    #[serde(rename = "turkish_istanbul")]
    TurkishIstanbul,
    #[serde(rename = "turkish_cypriot")]
    TurkishCypriot,

    // Swahili dialects
    #[serde(rename = "swahili_nairobi")]
    SwahiliNairobi,
    #[serde(rename = "swahili_kiunguja")]
    SwahiliKiunguja,

    // Persian dialects
    #[serde(rename = "persian_tehrani")]
    PersianTehrani,
    #[serde(rename = "persian_dari")]
    PersianDari,
    #[serde(rename = "persian_tajik")]
    PersianTajik,

    #[serde(rename = "mandarin_putonghua")]
    MandarinPutonghua,
    #[serde(rename = "mandarin_taiwanese")]
    MandarinTaiwanese,
    #[serde(rename = "mandarin_beijing")]
    MandarinBeijing,
    #[serde(rename = "zulu_standard")]
    ZuluStandard,
    #[serde(rename = "xhosa_standard")]
    XhosaStandard,
    #[serde(rename = "vietnamese_northern")]
    VietnameseNorthern,
    #[serde(rename = "vietnamese_central")]
    VietnameseCentral,
    #[serde(rename = "vietnamese_southern")]
    VietnameseSouthern,
    #[serde(rename = "thai_central")]
    ThaiCentral,
    #[serde(rename = "thai_northern")]
    ThaiNorthern,
    #[serde(rename = "thai_isan")]
    ThaiIsan,
    #[serde(rename = "thai_southern")]
    ThaiSouthern,
    #[serde(rename = "portuguese_european")]
    PortugueseEuropean,
    #[serde(rename = "portuguese_brazilian")]
    PortugueseBrazilian,
}

type DialectEntry = (Dialect, &'static str, &'static str);

const SPANISH_DIALECTS: [DialectEntry; 7] = [
    (
        Dialect::SpanishMexican,
        "spanish_mexican",
        "Mexican Spanish",
    ),
    (
        Dialect::SpanishCastilian,
        "spanish_castilian",
        "Castilian Spanish",
    ),
    (
        Dialect::SpanishArgentinian,
        "spanish_argentinian",
        "Argentinian Spanish",
    ),
    (Dialect::SpanishCuban, "spanish_cuban", "Cuban Spanish"),
    (
        Dialect::SpanishChilean,
        "spanish_chilean",
        "Chilean Spanish",
    ),
    (
        Dialect::SpanishColombian,
        "spanish_colombian",
        "Colombian Spanish",
    ),
    (
        Dialect::SpanishAndalusian,
        "spanish_andalusian",
        "Andalusian Spanish",
    ),
];

const ARABIC_DIALECTS: [DialectEntry; 6] = [
    (
        Dialect::ArabicEgyptian,
        "arabic_egyptian",
        "Egyptian Arabic",
    ),
    (
        Dialect::ArabicLevantine,
        "arabic_levantine",
        "Levantine Arabic",
    ),
    (Dialect::ArabicGulf, "arabic_gulf", "Gulf Arabic"),
    (
        Dialect::ArabicMaghrebi,
        "arabic_maghrebi",
        "Maghrebi Arabic",
    ),
    (Dialect::ArabicIraqi, "arabic_iraqi", "Iraqi Arabic"),
    (Dialect::ArabicMSA, "arabic_msa", "Modern Standard Arabic"),
];

const FRENCH_DIALECTS: [DialectEntry; 3] = [
    (
        Dialect::FrenchQuebecois,
        "french_quebecois",
        "Quebec French",
    ),
    (
        Dialect::FrenchParisian,
        "french_parisian",
        "Parisian French",
    ),
    (Dialect::FrenchAfrican, "french_african", "African French"),
];

const ENGLISH_DIALECTS: [DialectEntry; 6] = [
    (
        Dialect::EnglishGeneralAmerican,
        "english_general_american",
        "General American",
    ),
    (Dialect::EnglishRP, "english_rp", "British English (RP)"),
    (
        Dialect::EnglishAustralian,
        "english_australian",
        "Australian English",
    ),
    (Dialect::EnglishIrish, "english_irish", "Irish English"),
    (
        Dialect::EnglishScottish,
        "english_scottish",
        "Scottish English",
    ),
    (
        Dialect::EnglishSouthAfrican,
        "english_south_african",
        "South African English",
    ),
];

const JAPANESE_DIALECTS: [DialectEntry; 5] = [
    (Dialect::JapaneseTokyo, "japanese_tokyo", "Tokyo Japanese"),
    (
        Dialect::JapaneseKansai,
        "japanese_kansai",
        "Kansai Japanese",
    ),
    (
        Dialect::JapaneseTohoku,
        "japanese_tohoku",
        "Tohoku Japanese",
    ),
    (
        Dialect::JapaneseKyushu,
        "japanese_kyushu",
        "Kyushu Japanese",
    ),
    (
        Dialect::JapaneseHokkaido,
        "japanese_hokkaido",
        "Hokkaido Japanese",
    ),
];

const MALAY_DIALECTS: [DialectEntry; 2] = [
    (Dialect::MalayJakarta, "malay_jakarta", "Jakarta Indonesian"),
    (
        Dialect::MalayJohorRiau,
        "malay_johor_riau",
        "Johor-Riau Malay",
    ),
];

const TURKISH_DIALECTS: [DialectEntry; 2] = [
    (
        Dialect::TurkishIstanbul,
        "turkish_istanbul",
        "Istanbul Turkish",
    ),
    (
        Dialect::TurkishCypriot,
        "turkish_cypriot",
        "Cypriot Turkish",
    ),
];

const SWAHILI_DIALECTS: [DialectEntry; 2] = [
    (
        Dialect::SwahiliNairobi,
        "swahili_nairobi",
        "Nairobi Kiswahili",
    ),
    (
        Dialect::SwahiliKiunguja,
        "swahili_kiunguja",
        "Zanzibar Kiswahili (Kiunguja)",
    ),
];

const PERSIAN_DIALECTS: [DialectEntry; 3] = [
    (
        Dialect::PersianTehrani,
        "persian_tehrani",
        "Tehrani Persian",
    ),
    (Dialect::PersianDari, "persian_dari", "Dari (Kabuli)"),
    (Dialect::PersianTajik, "persian_tajik", "Tajik"),
];

const MANDARIN_DIALECTS: [DialectEntry; 3] = [
    (
        Dialect::MandarinPutonghua,
        "mandarin_putonghua",
        "Putonghua (Standard Mandarin)",
    ),
    (
        Dialect::MandarinTaiwanese,
        "mandarin_taiwanese",
        "Taiwanese Mandarin",
    ),
    (
        Dialect::MandarinBeijing,
        "mandarin_beijing",
        "Beijing Mandarin",
    ),
];

const ZULU_DIALECTS: [DialectEntry; 1] =
    [(Dialect::ZuluStandard, "zulu_standard", "Standard isiZulu")];

const XHOSA_DIALECTS: [DialectEntry; 1] = [(
    Dialect::XhosaStandard,
    "xhosa_standard",
    "Standard isiXhosa",
)];

const VIETNAMESE_DIALECTS: [DialectEntry; 3] = [
    (
        Dialect::VietnameseNorthern,
        "vietnamese_northern",
        "Northern Vietnamese (Hà Nội)",
    ),
    (
        Dialect::VietnameseCentral,
        "vietnamese_central",
        "Central Vietnamese (Huế)",
    ),
    (
        Dialect::VietnameseSouthern,
        "vietnamese_southern",
        "Southern Vietnamese (Sài Gòn)",
    ),
];

const THAI_DIALECTS: [DialectEntry; 4] = [
    (
        Dialect::ThaiCentral,
        "thai_central",
        "Central Thai (Bangkok)",
    ),
    (
        Dialect::ThaiNorthern,
        "thai_northern",
        "Northern Thai (Kham Mueang)",
    ),
    (Dialect::ThaiIsan, "thai_isan", "Isan"),
    (
        Dialect::ThaiSouthern,
        "thai_southern",
        "Southern Thai (Pak Tai)",
    ),
];

const PORTUGUESE_DIALECTS: [DialectEntry; 2] = [
    (
        Dialect::PortugueseEuropean,
        "portuguese_european",
        "European Portuguese",
    ),
    (
        Dialect::PortugueseBrazilian,
        "portuguese_brazilian",
        "Brazilian Portuguese",
    ),
];

fn dialect_entries(language: Language) -> &'static [DialectEntry] {
    match language {
        Language::Spanish => &SPANISH_DIALECTS,
        Language::Arabic => &ARABIC_DIALECTS,
        Language::French => &FRENCH_DIALECTS,
        Language::English => &ENGLISH_DIALECTS,
        Language::Japanese => &JAPANESE_DIALECTS,
        Language::Malay => &MALAY_DIALECTS,
        Language::Turkish => &TURKISH_DIALECTS,
        Language::Swahili => &SWAHILI_DIALECTS,
        Language::Persian => &PERSIAN_DIALECTS,
        Language::Mandarin => &MANDARIN_DIALECTS,
        Language::Zulu => &ZULU_DIALECTS,
        Language::Xhosa => &XHOSA_DIALECTS,
        Language::Vietnamese => &VIETNAMESE_DIALECTS,
        Language::Thai => &THAI_DIALECTS,
        Language::Portuguese => &PORTUGUESE_DIALECTS,
    }
}

fn all_dialect_entries() -> impl Iterator<Item = &'static DialectEntry> {
    Language::all().into_iter().flat_map(dialect_entries)
}

impl Dialect {
    fn entry(&self) -> &'static DialectEntry {
        all_dialect_entries()
            .find(|entry| entry.0 == *self)
            .expect("every dialect is listed in its language's table")
    }

    /// Get the language this dialect belongs to
    pub fn language(&self) -> Language {
        Language::all()
            .into_iter()
            .find(|language| dialect_entries(*language).iter().any(|e| e.0 == *self))
            .expect("every dialect is listed in its language's table")
    }

    /// Get the machine-readable identifier (matches serde name)
    /// Used for database storage and filtering
    pub fn id(&self) -> &'static str {
        self.entry().1
    }

    /// Get the human-readable name of the dialect
    pub fn name(&self) -> &'static str {
        self.entry().2
    }

    /// Get the `lang` attribute code for text in this dialect
    pub fn lang_code(&self) -> &'static str {
        match self {
            Self::PersianTajik => "tg",
            _ => self.language().code(),
        }
    }

    pub fn all_dialects_for_language(language: Language) -> Vec<Dialect> {
        dialect_entries(language).iter().map(|e| e.0).collect()
    }

    /// Get all supported dialects
    pub fn all() -> Vec<Dialect> {
        all_dialect_entries().map(|e| e.0).collect()
    }

    /// Parse from serde ID format ("spanish_mexican", "arabic_egyptian", etc.)
    /// This is the canonical string format for database storage and serialization
    pub fn from_id(id: &str) -> Option<Self> {
        all_dialect_entries().find(|e| e.1 == id).map(|e| e.0)
    }
}

impl fmt::Display for Dialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// FromStr implementation for Dialect - ONLY accepts serde ID format
/// This enforces that string parsing uses the canonical database format
impl FromStr for Dialect {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_id(s).ok_or_else(|| {
            format!(
                "Invalid dialect ID: '{}'. Use serde ID format like 'spanish_mexican'.",
                s
            )
        })
    }
}

/// User feedback score for a dialect
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Feedback {
    pub score: Option<f64>,
}

/// Dialect with feature availability information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialectWithFeatures {
    pub dialect: Dialect,
    pub tts_voices: HashMap<TTSProviderType, Option<TTSVoice>>,
    pub is_experimental: bool,
    pub feedback: Feedback,
}

impl DialectWithFeatures {
    /// Check if this dialect has TTS support (at least one TTS voice available)
    pub fn has_tts(&self) -> bool {
        self.tts_voices.values().any(|v| v.is_some())
    }
}

fn tts_voice(provider: TTSProviderType, voice: Option<&ConfiguredVoice>) -> Option<TTSVoice> {
    voice.map(|voice| TTSVoice {
        provider,
        voice_name: voice.name.clone(),
        gender: voice.gender,
    })
}

fn get_tts_voices(
    dialect: Dialect,
    voices: &TtsVoices,
) -> HashMap<TTSProviderType, Option<TTSVoice>> {
    let DialectVoices { elevenlabs, azure } = voices.get(&dialect).cloned().unwrap_or_default();
    HashMap::from([
        (
            TTSProviderType::ElevenLabs,
            tts_voice(TTSProviderType::ElevenLabs, elevenlabs.as_ref()),
        ),
        (
            TTSProviderType::Azure,
            tts_voice(TTSProviderType::Azure, azure.as_ref()),
        ),
    ])
}

/// Whether a dialect is experimental, which needs no voices.
pub fn is_experimental(dialect: Dialect) -> bool {
    !matches!(
        dialect,
        Dialect::SpanishArgentinian | Dialect::ArabicLevantine
    )
}

/// Get feature availability for a dialect, with the voices the configuration gives it
pub fn dialect_features(dialect: Dialect, voices: &TtsVoices) -> DialectWithFeatures {
    DialectWithFeatures {
        dialect,
        tts_voices: get_tts_voices(dialect, voices),
        is_experimental: is_experimental(dialect),
        feedback: Feedback::default(),
    }
}

/// Formality level of language use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Formality {
    #[serde(rename = "formal")]
    Formal,
    #[serde(rename = "professional_casual")]
    ProfessionalCasual,
    #[default]
    #[serde(rename = "informal")]
    Informal,
    #[serde(rename = "slang")]
    Slang,
}

impl Formality {
    /// Get the serde ID for this formality level
    /// This is the canonical string format for database storage and serialization
    pub fn id(&self) -> &'static str {
        match self {
            Self::Formal => "formal",
            Self::ProfessionalCasual => "professional_casual",
            Self::Informal => "informal",
            Self::Slang => "slang",
        }
    }

    /// Get the human-readable name of the formality level
    pub fn name(&self) -> &'static str {
        match self {
            Self::Formal => "Formal",
            Self::ProfessionalCasual => "Professional Casual",
            Self::Informal => "Informal",
            Self::Slang => "Slang",
        }
    }

    /// Parse from serde ID format ("formal", "professional_casual", "informal", "slang")
    /// This is the canonical string format for database storage and serialization
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "formal" => Some(Self::Formal),
            "professional_casual" => Some(Self::ProfessionalCasual),
            "informal" => Some(Self::Informal),
            "slang" => Some(Self::Slang),
            _ => None,
        }
    }
}

impl FromStr for Formality {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_id(s).ok_or_else(|| {
            format!(
                "Invalid formality ID: '{}'. Use serde ID format like 'informal' or 'professional_casual'.",
                s
            )
        })
    }
}

impl fmt::Display for Formality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// Register (style) of language
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Register {
    Written,
    Spoken,
    SocialMedia,
}

/// Configuration for a dialect coach agent
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialectConfig {
    pub language: Language,
    pub dialect: Dialect,
    pub formality: Formality,
    pub teaching_mode: TeachingMode,
    pub personality_traits: Vec<String>,
}

/// Teaching mode for the dialect coach
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TeachingMode {
    #[default]
    #[serde(rename = "immersive", alias = "interleaved")]
    Immersive,
    #[serde(rename = "corrective")]
    Corrective,
    #[serde(rename = "explanatory")]
    Explanatory,
    #[serde(rename = "storyteller")]
    StoryTeller,
    #[serde(rename = "error_finding")]
    ErrorFinding,
    #[serde(rename = "debug")]
    Debug,
}

impl Default for DialectConfig {
    fn default() -> Self {
        Self {
            language: Language::Spanish,
            dialect: Dialect::SpanishMexican,
            formality: Formality::Informal,
            teaching_mode: TeachingMode::Immersive,
            personality_traits: vec!["friendly".to_string(), "patient".to_string()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Gender;

    #[test]
    fn test_dialect_language() {
        assert_eq!(Dialect::SpanishMexican.language(), Language::Spanish);
        assert_eq!(Dialect::ArabicEgyptian.language(), Language::Arabic);
        assert_eq!(Dialect::FrenchQuebecois.language(), Language::French);
    }

    #[test]
    fn test_feedback_default() {
        let feedback = Feedback::default();
        assert_eq!(feedback.score, None);
    }

    fn voice(name: &str, gender: Gender) -> Option<ConfiguredVoice> {
        Some(ConfiguredVoice {
            name: name.into(),
            gender,
        })
    }

    fn test_voices() -> TtsVoices {
        TtsVoices::from([
            (
                Dialect::SpanishCuban,
                DialectVoices {
                    elevenlabs: voice("el-cuban", Gender::MalePresenting),
                    azure: voice("az-cuban", Gender::FemalePresenting),
                },
            ),
            (
                Dialect::FrenchAfrican,
                DialectVoices {
                    elevenlabs: voice("el-african", Gender::MalePresenting),
                    azure: None,
                },
            ),
            (Dialect::SpanishCastilian, DialectVoices::default()),
        ])
    }

    #[test]
    fn test_dialect_features_active_dialect() {
        let features = dialect_features(Dialect::SpanishCuban, &test_voices());
        assert_eq!(features.dialect, Dialect::SpanishCuban);
        assert_eq!(features.feedback.score, None);
        assert!(features.tts_voices[&TTSProviderType::ElevenLabs].is_some());
        assert!(features.tts_voices[&TTSProviderType::Azure].is_some());
        assert!(features.has_tts());
    }

    #[test]
    fn test_dialect_features_inactive_dialect() {
        let features = dialect_features(Dialect::SpanishCastilian, &test_voices());
        assert_eq!(features.dialect, Dialect::SpanishCastilian);
        assert!(features.tts_voices[&TTSProviderType::ElevenLabs].is_none());
        assert!(features.tts_voices[&TTSProviderType::Azure].is_none());
        assert!(!features.has_tts());
    }

    #[test]
    fn test_dialect_features_french_african_no_azure() {
        let features = dialect_features(Dialect::FrenchAfrican, &test_voices());
        assert_eq!(features.dialect, Dialect::FrenchAfrican);
        assert!(features.tts_voices[&TTSProviderType::ElevenLabs].is_some());
        assert!(features.tts_voices[&TTSProviderType::Azure].is_none());
        assert!(features.has_tts());
    }

    #[test]
    fn test_dialect_without_an_entry_has_no_tts() {
        let features = dialect_features(Dialect::EnglishRP, &test_voices());
        assert_eq!(features.tts_voices.len(), 2);
        assert!(!features.has_tts());
    }

    #[test]
    fn test_dialect_with_both_options_null_has_no_tts() {
        let both_null: TtsVoices =
            serde_yaml::from_str("thai_isan: { elevenlabs: ~, azure: ~ }").unwrap();
        assert!(!dialect_features(Dialect::ThaiIsan, &both_null).has_tts());
    }

    #[test]
    fn test_tts_voice_has_gender() {
        let features = dialect_features(Dialect::SpanishCuban, &test_voices());
        let elevenlabs_voice = features.tts_voices[&TTSProviderType::ElevenLabs]
            .as_ref()
            .unwrap();
        assert_eq!(elevenlabs_voice.voice_name, "el-cuban");
        assert_eq!(elevenlabs_voice.gender, Gender::MalePresenting);
        assert_eq!(elevenlabs_voice.provider, TTSProviderType::ElevenLabs);

        let azure_voice = features.tts_voices[&TTSProviderType::Azure]
            .as_ref()
            .unwrap();
        assert_eq!(azure_voice.voice_name, "az-cuban");
        assert_eq!(azure_voice.gender, Gender::FemalePresenting);
        assert_eq!(azure_voice.provider, TTSProviderType::Azure);
    }

    #[test]
    fn test_all_tts_voices_carry_their_configured_gender() {
        let voices = test_voices();
        for dialect in Dialect::all() {
            let features = dialect_features(dialect, &voices);
            let configured = voices.get(&dialect).cloned().unwrap_or_default();
            let expected = [
                (TTSProviderType::ElevenLabs, configured.elevenlabs),
                (TTSProviderType::Azure, configured.azure),
            ];
            for (provider, voice) in expected {
                let actual = features.tts_voices[&provider].as_ref();
                assert_eq!(
                    actual.map(|v| (v.voice_name.as_str(), v.gender)),
                    voice.as_ref().map(|v| (v.name.as_str(), v.gender)),
                    "{} ({provider:?})",
                    dialect.name()
                );
            }
        }
    }

    const NEW_DIALECTS: [Dialect; 23] = [
        Dialect::MalayJakarta,
        Dialect::MalayJohorRiau,
        Dialect::TurkishIstanbul,
        Dialect::TurkishCypriot,
        Dialect::SwahiliNairobi,
        Dialect::SwahiliKiunguja,
        Dialect::PersianTehrani,
        Dialect::PersianDari,
        Dialect::PersianTajik,
        Dialect::MandarinPutonghua,
        Dialect::MandarinTaiwanese,
        Dialect::MandarinBeijing,
        Dialect::ZuluStandard,
        Dialect::XhosaStandard,
        Dialect::VietnameseNorthern,
        Dialect::VietnameseCentral,
        Dialect::VietnameseSouthern,
        Dialect::ThaiCentral,
        Dialect::ThaiNorthern,
        Dialect::ThaiIsan,
        Dialect::ThaiSouthern,
        Dialect::PortugueseEuropean,
        Dialect::PortugueseBrazilian,
    ];

    #[test]
    fn test_from_id_round_trips_every_dialect() {
        for dialect in Dialect::all() {
            assert_eq!(Dialect::from_id(dialect.id()), Some(dialect));
        }
    }

    #[test]
    fn test_saved_name_equals_id_for_every_dialect() {
        for dialect in Dialect::all() {
            assert_eq!(
                serde_json::to_value(dialect).unwrap(),
                serde_json::Value::String(dialect.id().into())
            );
        }
    }

    #[test]
    fn test_all_dialects_for_language_cover_all() {
        let from_languages: Vec<Dialect> = Language::all()
            .into_iter()
            .flat_map(Dialect::all_dialects_for_language)
            .collect();
        assert_eq!(from_languages.len(), Dialect::all().len());
        for dialect in Dialect::all() {
            assert!(from_languages.contains(&dialect));
        }
    }

    const NEW_DIALECT_FACTS: [(Language, &str, &str); 23] = [
        (Language::Malay, "malay_jakarta", "Jakarta Indonesian"),
        (Language::Malay, "malay_johor_riau", "Johor-Riau Malay"),
        (Language::Turkish, "turkish_istanbul", "Istanbul Turkish"),
        (Language::Turkish, "turkish_cypriot", "Cypriot Turkish"),
        (Language::Swahili, "swahili_nairobi", "Nairobi Kiswahili"),
        (
            Language::Swahili,
            "swahili_kiunguja",
            "Zanzibar Kiswahili (Kiunguja)",
        ),
        (Language::Persian, "persian_tehrani", "Tehrani Persian"),
        (Language::Persian, "persian_dari", "Dari (Kabuli)"),
        (Language::Persian, "persian_tajik", "Tajik"),
        (
            Language::Mandarin,
            "mandarin_putonghua",
            "Putonghua (Standard Mandarin)",
        ),
        (
            Language::Mandarin,
            "mandarin_taiwanese",
            "Taiwanese Mandarin",
        ),
        (Language::Mandarin, "mandarin_beijing", "Beijing Mandarin"),
        (Language::Zulu, "zulu_standard", "Standard isiZulu"),
        (Language::Xhosa, "xhosa_standard", "Standard isiXhosa"),
        (
            Language::Vietnamese,
            "vietnamese_northern",
            "Northern Vietnamese (Hà Nội)",
        ),
        (
            Language::Vietnamese,
            "vietnamese_central",
            "Central Vietnamese (Huế)",
        ),
        (
            Language::Vietnamese,
            "vietnamese_southern",
            "Southern Vietnamese (Sài Gòn)",
        ),
        (Language::Thai, "thai_central", "Central Thai (Bangkok)"),
        (
            Language::Thai,
            "thai_northern",
            "Northern Thai (Kham Mueang)",
        ),
        (Language::Thai, "thai_isan", "Isan"),
        (Language::Thai, "thai_southern", "Southern Thai (Pak Tai)"),
        (
            Language::Portuguese,
            "portuguese_european",
            "European Portuguese",
        ),
        (
            Language::Portuguese,
            "portuguese_brazilian",
            "Brazilian Portuguese",
        ),
    ];

    #[test]
    fn test_new_dialects_languages_ids_and_names() {
        for (dialect, (language, id, name)) in NEW_DIALECTS.into_iter().zip(NEW_DIALECT_FACTS) {
            assert_eq!(dialect.language(), language);
            assert_eq!(dialect.id(), id);
            assert_eq!(dialect.name(), name);
        }
    }

    #[test]
    fn test_all_mandarin_dialects() {
        assert_eq!(
            Dialect::all_dialects_for_language(Language::Mandarin),
            vec![
                Dialect::MandarinPutonghua,
                Dialect::MandarinTaiwanese,
                Dialect::MandarinBeijing
            ]
        );
    }

    #[test]
    fn test_all_vietnamese_dialects() {
        assert_eq!(
            Dialect::all_dialects_for_language(Language::Vietnamese),
            vec![
                Dialect::VietnameseNorthern,
                Dialect::VietnameseCentral,
                Dialect::VietnameseSouthern
            ]
        );
    }

    #[test]
    fn test_all_thai_dialects() {
        assert_eq!(
            Dialect::all_dialects_for_language(Language::Thai),
            vec![
                Dialect::ThaiCentral,
                Dialect::ThaiNorthern,
                Dialect::ThaiIsan,
                Dialect::ThaiSouthern
            ]
        );
    }

    #[test]
    fn test_all_portuguese_dialects() {
        assert_eq!(
            Dialect::all_dialects_for_language(Language::Portuguese),
            vec![Dialect::PortugueseEuropean, Dialect::PortugueseBrazilian]
        );
    }

    #[test]
    fn test_lang_code_is_tg_for_tajik_and_language_code_otherwise() {
        for dialect in Dialect::all() {
            let expected = if dialect == Dialect::PersianTajik {
                "tg"
            } else {
                dialect.language().code()
            };
            assert_eq!(dialect.lang_code(), expected);
        }
    }

    #[test]
    fn test_new_dialects_are_experimental_without_tts() {
        let voices = test_voices();
        for dialect in NEW_DIALECTS {
            let features = dialect_features(dialect, &voices);
            assert!(is_experimental(dialect));
            assert!(features.is_experimental);
            assert!(!features.has_tts());
        }
    }
}
