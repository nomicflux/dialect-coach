use super::Language;
use super::{Gender, TTSProviderType, TTSVoice};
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
    #[serde(rename = "french_swiss")]
    FrenchSwiss,
    #[serde(rename = "french_belgian")]
    FrenchBelgian,
    #[serde(rename = "french_african")]
    FrenchAfrican,
    #[serde(rename = "french_chti")]
    FrenchChti,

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
}

impl Dialect {
    /// Get the language this dialect belongs to
    pub fn language(&self) -> Language {
        match self {
            Self::SpanishMexican
            | Self::SpanishCastilian
            | Self::SpanishArgentinian
            | Self::SpanishCuban
            | Self::SpanishChilean
            | Self::SpanishColombian
            | Self::SpanishAndalusian => Language::Spanish,

            Self::ArabicEgyptian
            | Self::ArabicLevantine
            | Self::ArabicGulf
            | Self::ArabicMaghrebi
            | Self::ArabicIraqi
            | Self::ArabicMSA => Language::Arabic,

            Self::FrenchQuebecois
            | Self::FrenchParisian
            | Self::FrenchSwiss
            | Self::FrenchBelgian
            | Self::FrenchAfrican
            | Self::FrenchChti => Language::French,

            Self::EnglishGeneralAmerican
            | Self::EnglishRP
            | Self::EnglishAustralian
            | Self::EnglishIrish
            | Self::EnglishScottish
            | Self::EnglishSouthAfrican => Language::English,

            Self::JapaneseTokyo
            | Self::JapaneseKansai
            | Self::JapaneseTohoku
            | Self::JapaneseKyushu
            | Self::JapaneseHokkaido => Language::Japanese,

            Self::MalayJakarta | Self::MalayJohorRiau => Language::Malay,

            Self::TurkishIstanbul | Self::TurkishCypriot => Language::Turkish,

            Self::SwahiliNairobi | Self::SwahiliKiunguja => Language::Swahili,
        }
    }

    /// Get the machine-readable identifier (matches serde name)
    /// Used for database storage and filtering
    pub fn id(&self) -> &'static str {
        match self {
            Self::SpanishMexican => "spanish_mexican",
            Self::SpanishCastilian => "spanish_castilian",
            Self::SpanishArgentinian => "spanish_argentinian",
            Self::SpanishCuban => "spanish_cuban",
            Self::SpanishChilean => "spanish_chilean",
            Self::SpanishColombian => "spanish_colombian",
            Self::SpanishAndalusian => "spanish_andalusian",

            Self::ArabicEgyptian => "arabic_egyptian",
            Self::ArabicLevantine => "arabic_levantine",
            Self::ArabicGulf => "arabic_gulf",
            Self::ArabicMaghrebi => "arabic_maghrebi",
            Self::ArabicIraqi => "arabic_iraqi",
            Self::ArabicMSA => "arabic_msa",

            Self::FrenchQuebecois => "french_quebecois",
            Self::FrenchParisian => "french_parisian",
            Self::FrenchSwiss => "french_swiss",
            Self::FrenchBelgian => "french_belgian",
            Self::FrenchAfrican => "french_african",
            Self::FrenchChti => "french_chti",

            Self::EnglishGeneralAmerican => "english_general_american",
            Self::EnglishRP => "english_rp",
            Self::EnglishAustralian => "english_australian",
            Self::EnglishIrish => "english_irish",
            Self::EnglishScottish => "english_scottish",
            Self::EnglishSouthAfrican => "english_south_african",

            Self::JapaneseTokyo => "japanese_tokyo",
            Self::JapaneseKansai => "japanese_kansai",
            Self::JapaneseTohoku => "japanese_tohoku",
            Self::JapaneseKyushu => "japanese_kyushu",
            Self::JapaneseHokkaido => "japanese_hokkaido",

            Self::MalayJakarta => "malay_jakarta",
            Self::MalayJohorRiau => "malay_johor_riau",

            Self::TurkishIstanbul => "turkish_istanbul",
            Self::TurkishCypriot => "turkish_cypriot",

            Self::SwahiliNairobi => "swahili_nairobi",
            Self::SwahiliKiunguja => "swahili_kiunguja",
        }
    }

    /// Get the human-readable name of the dialect
    pub fn name(&self) -> &'static str {
        match self {
            Self::SpanishMexican => "Mexican Spanish",
            Self::SpanishCastilian => "Castilian Spanish",
            Self::SpanishArgentinian => "Argentinian Spanish",
            Self::SpanishCuban => "Cuban Spanish",
            Self::SpanishChilean => "Chilean Spanish",
            Self::SpanishColombian => "Colombian Spanish",
            Self::SpanishAndalusian => "Andalusian Spanish",

            Self::ArabicEgyptian => "Egyptian Arabic",
            Self::ArabicLevantine => "Levantine Arabic",
            Self::ArabicGulf => "Gulf Arabic",
            Self::ArabicMaghrebi => "Maghrebi Arabic",
            Self::ArabicIraqi => "Iraqi Arabic",
            Self::ArabicMSA => "Modern Standard Arabic",

            Self::FrenchQuebecois => "Quebec French",
            Self::FrenchParisian => "Parisian French",
            Self::FrenchSwiss => "Swiss French",
            Self::FrenchBelgian => "Belgian French",
            Self::FrenchAfrican => "African French",
            Self::FrenchChti => "Ch'ti French",

            Self::EnglishGeneralAmerican => "General American",
            Self::EnglishRP => "British English (RP)",
            Self::EnglishAustralian => "Australian English",
            Self::EnglishIrish => "Irish English",
            Self::EnglishScottish => "Scottish English",
            Self::EnglishSouthAfrican => "South African English",

            Self::JapaneseTokyo => "Tokyo Japanese",
            Self::JapaneseKansai => "Kansai Japanese",
            Self::JapaneseTohoku => "Tohoku Japanese",
            Self::JapaneseKyushu => "Kyushu Japanese",
            Self::JapaneseHokkaido => "Hokkaido Japanese",

            Self::MalayJakarta => "Jakarta Indonesian",
            Self::MalayJohorRiau => "Johor-Riau Malay",

            Self::TurkishIstanbul => "Istanbul Turkish",
            Self::TurkishCypriot => "Cypriot Turkish",

            Self::SwahiliNairobi => "Nairobi Kiswahili",
            Self::SwahiliKiunguja => "Zanzibar Kiswahili (Kiunguja)",
        }
    }

    fn all_spanish_dialects() -> Vec<Dialect> {
        vec![
            Self::SpanishMexican,
            Self::SpanishCastilian,
            Self::SpanishArgentinian,
            Self::SpanishCuban,
            Self::SpanishChilean,
            Self::SpanishColombian,
            Self::SpanishAndalusian,
        ]
    }

    fn all_arabic_dialects() -> Vec<Dialect> {
        vec![
            Self::ArabicEgyptian,
            Self::ArabicLevantine,
            Self::ArabicGulf,
            Self::ArabicMaghrebi,
            Self::ArabicIraqi,
            Self::ArabicMSA,
        ]
    }

    fn all_french_dialects() -> Vec<Dialect> {
        vec![
            Self::FrenchQuebecois,
            Self::FrenchParisian,
            Self::FrenchSwiss,
            Self::FrenchBelgian,
            Self::FrenchAfrican,
            Self::FrenchChti,
        ]
    }

    fn all_english_dialects() -> Vec<Dialect> {
        vec![
            Self::EnglishGeneralAmerican,
            Self::EnglishRP,
            Self::EnglishAustralian,
            Self::EnglishIrish,
            Self::EnglishScottish,
            Self::EnglishSouthAfrican,
        ]
    }

    fn all_japanese_dialects() -> Vec<Dialect> {
        vec![
            Self::JapaneseTokyo,
            Self::JapaneseKansai,
            Self::JapaneseTohoku,
            Self::JapaneseKyushu,
            Self::JapaneseHokkaido,
        ]
    }

    fn all_malay_dialects() -> Vec<Dialect> {
        vec![Self::MalayJakarta, Self::MalayJohorRiau]
    }

    fn all_turkish_dialects() -> Vec<Dialect> {
        vec![Self::TurkishIstanbul, Self::TurkishCypriot]
    }

    fn all_swahili_dialects() -> Vec<Dialect> {
        vec![Self::SwahiliNairobi, Self::SwahiliKiunguja]
    }

    pub fn all_dialects_for_language(language: Language) -> Vec<Dialect> {
        match language {
            Language::Spanish => Self::all_spanish_dialects(),
            Language::Arabic => Self::all_arabic_dialects(),
            Language::French => Self::all_french_dialects(),
            Language::English => Self::all_english_dialects(),
            Language::Japanese => Self::all_japanese_dialects(),
            Language::Malay => Self::all_malay_dialects(),
            Language::Turkish => Self::all_turkish_dialects(),
            Language::Swahili => Self::all_swahili_dialects(),
        }
    }

    /// Get all dialects for a specific language, optionally filtered by feature availability
    pub fn for_language(language: Language, with_tts: bool, with_corpus: bool) -> Vec<Dialect> {
        Self::all_dialects_for_language(language)
            .into_iter()
            .filter(|dialect| {
                let features = dialect_features(*dialect);
                let matches_tts =
                    !with_tts || features.tts_voices.values().any(|voice| voice.is_some());
                let matches_corpus = !with_corpus || features.has_corpus;
                matches_tts && matches_corpus
            })
            .collect()
    }

    /// Get all supported dialects
    pub fn all() -> Vec<Dialect> {
        vec![
            Self::SpanishMexican,
            Self::SpanishCastilian,
            Self::SpanishArgentinian,
            Self::SpanishCuban,
            Self::SpanishChilean,
            Self::SpanishColombian,
            Self::SpanishAndalusian,
            Self::ArabicEgyptian,
            Self::ArabicLevantine,
            Self::ArabicGulf,
            Self::ArabicMaghrebi,
            Self::ArabicIraqi,
            Self::ArabicMSA,
            Self::FrenchQuebecois,
            Self::FrenchParisian,
            Self::FrenchSwiss,
            Self::FrenchBelgian,
            Self::FrenchAfrican,
            Self::FrenchChti,
            Self::EnglishGeneralAmerican,
            Self::EnglishRP,
            Self::EnglishAustralian,
            Self::EnglishIrish,
            Self::EnglishScottish,
            Self::EnglishSouthAfrican,
            Self::JapaneseTokyo,
            Self::JapaneseKansai,
            Self::JapaneseTohoku,
            Self::JapaneseKyushu,
            Self::JapaneseHokkaido,
            Self::MalayJakarta,
            Self::MalayJohorRiau,
            Self::TurkishIstanbul,
            Self::TurkishCypriot,
            Self::SwahiliNairobi,
            Self::SwahiliKiunguja,
        ]
    }

    /// Parse from serde ID format ("spanish_mexican", "arabic_egyptian", etc.)
    /// This is the canonical string format for database storage and serialization
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "spanish_mexican" => Some(Self::SpanishMexican),
            "spanish_castilian" => Some(Self::SpanishCastilian),
            "spanish_argentinian" => Some(Self::SpanishArgentinian),
            "spanish_cuban" => Some(Self::SpanishCuban),
            "spanish_chilean" => Some(Self::SpanishChilean),
            "spanish_colombian" => Some(Self::SpanishColombian),
            "spanish_andalusian" => Some(Self::SpanishAndalusian),
            "arabic_egyptian" => Some(Self::ArabicEgyptian),
            "arabic_levantine" => Some(Self::ArabicLevantine),
            "arabic_gulf" => Some(Self::ArabicGulf),
            "arabic_maghrebi" => Some(Self::ArabicMaghrebi),
            "arabic_iraqi" => Some(Self::ArabicIraqi),
            "arabic_msa" => Some(Self::ArabicMSA),
            "french_quebecois" => Some(Self::FrenchQuebecois),
            "french_parisian" => Some(Self::FrenchParisian),
            "french_swiss" => Some(Self::FrenchSwiss),
            "french_belgian" => Some(Self::FrenchBelgian),
            "french_african" => Some(Self::FrenchAfrican),
            "french_chti" => Some(Self::FrenchChti),
            "english_general_american" => Some(Self::EnglishGeneralAmerican),
            "english_rp" => Some(Self::EnglishRP),
            "english_australian" => Some(Self::EnglishAustralian),
            "english_irish" => Some(Self::EnglishIrish),
            "english_scottish" => Some(Self::EnglishScottish),
            "english_south_african" => Some(Self::EnglishSouthAfrican),
            "japanese_tokyo" => Some(Self::JapaneseTokyo),
            "japanese_kansai" => Some(Self::JapaneseKansai),
            "japanese_tohoku" => Some(Self::JapaneseTohoku),
            "japanese_kyushu" => Some(Self::JapaneseKyushu),
            "japanese_hokkaido" => Some(Self::JapaneseHokkaido),
            "malay_jakarta" => Some(Self::MalayJakarta),
            "malay_johor_riau" => Some(Self::MalayJohorRiau),
            "turkish_istanbul" => Some(Self::TurkishIstanbul),
            "turkish_cypriot" => Some(Self::TurkishCypriot),
            "swahili_nairobi" => Some(Self::SwahiliNairobi),
            "swahili_kiunguja" => Some(Self::SwahiliKiunguja),
            _ => None,
        }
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
    pub has_corpus: bool,
    pub is_experimental: bool,
    pub feedback: Feedback,
}

impl From<Dialect> for DialectWithFeatures {
    fn from(dialect: Dialect) -> Self {
        dialect_features(dialect)
    }
}

impl DialectWithFeatures {
    /// Check if this dialect has TTS support (at least one TTS voice available)
    pub fn has_tts(&self) -> bool {
        self.tts_voices.values().any(|v| v.is_some())
    }
}

fn build_voice_map(
    elevenlabs: Option<(&str, Gender)>,
    azure: Option<(&str, Gender)>,
) -> HashMap<TTSProviderType, Option<TTSVoice>> {
    let mut voices = HashMap::new();
    voices.insert(
        TTSProviderType::ElevenLabs,
        elevenlabs.map(|(name, gender)| TTSVoice {
            provider: TTSProviderType::ElevenLabs,
            voice_name: name.to_string(),
            gender,
        }),
    );
    voices.insert(
        TTSProviderType::Azure,
        azure.map(|(name, gender)| TTSVoice {
            provider: TTSProviderType::Azure,
            voice_name: name.to_string(),
            gender,
        }),
    );
    voices
}

fn get_tts_voices(dialect: Dialect) -> HashMap<TTSProviderType, Option<TTSVoice>> {
    use Gender::FemalePresenting as F;
    use Gender::MalePresenting as M;

    match dialect {
        Dialect::SpanishMexican => build_voice_map(Some(("hHjbwzYZW17oh0p05AKv", F)), None),
        Dialect::SpanishArgentinian => build_voice_map(
            Some(("XmoCtjPCefjeLDu0eMSl", M)),
            Some(("es-AR-ElenaNeural", F)),
        ),
        Dialect::SpanishCuban => build_voice_map(
            Some(("1hB7zCGWj11SeMuBseeI", M)),
            Some(("es-CU-BelkysNeural", F)),
        ),
        Dialect::SpanishColombian => build_voice_map(
            Some(("86V9x9hrQds83qf7zaGn", F)),
            Some(("es-CO-SalomeNeural", F)),
        ),
        Dialect::ArabicEgyptian => build_voice_map(
            Some(("LXrTqFIgiubkrMkwvOUr", M)),
            Some(("ar-EG-SalmaNeural", F)),
        ),
        Dialect::ArabicLevantine => build_voice_map(
            Some(("4wf10lgibMnboGJGCLrP", F)),
            Some(("ar-LB-LaylaNeural", F)),
        ),
        Dialect::ArabicGulf => build_voice_map(None, Some(("ar-SA-ZariyahNeural", F))),
        Dialect::ArabicMSA => build_voice_map(None, None),
        Dialect::FrenchQuebecois => build_voice_map(
            Some(("j9RedbMRSNQ74PyikQwD", F)),
            Some(("fr-CA-SylvieNeural", F)),
        ),
        Dialect::FrenchAfrican => build_voice_map(Some(("FgHDn7bpgpKqz7QttoyC", M)), None),
        Dialect::SpanishAndalusian => build_voice_map(None, None),
        Dialect::FrenchChti => build_voice_map(None, None),
        Dialect::EnglishGeneralAmerican => build_voice_map(None, None),
        Dialect::EnglishRP => build_voice_map(None, None),
        Dialect::EnglishAustralian => build_voice_map(None, None),
        Dialect::EnglishIrish => build_voice_map(None, None),
        Dialect::EnglishScottish => build_voice_map(None, None),
        Dialect::EnglishSouthAfrican => build_voice_map(None, None),
        Dialect::JapaneseTokyo => build_voice_map(Some(("Mv8AjrYZCBkdsmDHNwcB", M)), None),
        Dialect::JapaneseKansai => build_voice_map(Some(("nHEVPT3LS1V37bXZNr82", M)), None),
        Dialect::JapaneseTohoku => build_voice_map(None, None),
        Dialect::JapaneseKyushu => build_voice_map(None, None),
        Dialect::JapaneseHokkaido => build_voice_map(None, None),
        _ => build_voice_map(None, None),
    }
}

fn has_corpus(dialect: Dialect) -> bool {
    matches!(
        dialect,
        Dialect::SpanishArgentinian
            | Dialect::SpanishCuban
            | Dialect::SpanishColombian
            | Dialect::ArabicEgyptian
            | Dialect::ArabicLevantine
            | Dialect::ArabicGulf
            | Dialect::FrenchQuebecois
            | Dialect::FrenchAfrican
    )
}

fn get_is_experimental(dialect: Dialect) -> bool {
    !matches!(
        dialect,
        Dialect::SpanishArgentinian | Dialect::ArabicLevantine
    )
}

/// Get feature availability for a dialect
pub fn dialect_features(dialect: Dialect) -> DialectWithFeatures {
    DialectWithFeatures {
        dialect,
        tts_voices: get_tts_voices(dialect),
        has_corpus: has_corpus(dialect),
        is_experimental: get_is_experimental(dialect),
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

    #[test]
    fn test_dialect_language() {
        assert_eq!(Dialect::SpanishMexican.language(), Language::Spanish);
        assert_eq!(Dialect::ArabicEgyptian.language(), Language::Arabic);
        assert_eq!(Dialect::FrenchQuebecois.language(), Language::French);
    }

    #[test]
    fn test_dialects_for_language() {
        let spanish_dialects = Dialect::for_language(Language::Spanish, true, true);
        assert_eq!(spanish_dialects.len(), 3);
        assert!(spanish_dialects.contains(&Dialect::SpanishCuban));
        assert!(spanish_dialects.contains(&Dialect::SpanishArgentinian));
        assert!(spanish_dialects.contains(&Dialect::SpanishColombian));
    }

    #[test]
    fn test_dialects_for_language_no_filters() {
        let spanish_dialects = Dialect::for_language(Language::Spanish, false, false);
        assert_eq!(spanish_dialects.len(), 7);
    }

    #[test]
    fn test_dialects_for_language_with_tts_only() {
        let spanish_dialects = Dialect::for_language(Language::Spanish, true, false);
        assert!(spanish_dialects.len() >= 3);
        assert!(spanish_dialects.contains(&Dialect::SpanishCuban));
        assert!(spanish_dialects.contains(&Dialect::SpanishArgentinian));
        assert!(spanish_dialects.contains(&Dialect::SpanishColombian));
    }

    #[test]
    fn test_dialects_for_language_with_corpus_only() {
        let spanish_dialects = Dialect::for_language(Language::Spanish, false, true);
        assert!(spanish_dialects.len() >= 3);
        assert!(spanish_dialects.contains(&Dialect::SpanishCuban));
        assert!(spanish_dialects.contains(&Dialect::SpanishArgentinian));
        assert!(spanish_dialects.contains(&Dialect::SpanishColombian));
    }

    #[test]
    fn test_feedback_default() {
        let feedback = Feedback::default();
        assert_eq!(feedback.score, None);
    }

    #[test]
    fn test_dialect_with_features_from_dialect() {
        let features: DialectWithFeatures = Dialect::SpanishArgentinian.into();
        assert_eq!(features.dialect, Dialect::SpanishArgentinian);
        assert!(features.has_corpus);
        assert_eq!(features.feedback.score, None);
    }

    #[test]
    fn test_dialect_features_active_dialect() {
        let features = dialect_features(Dialect::SpanishCuban);
        assert_eq!(features.dialect, Dialect::SpanishCuban);
        assert!(features.has_corpus);
        assert!(
            features
                .tts_voices
                .contains_key(&TTSProviderType::ElevenLabs)
        );
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::ElevenLabs)
                .unwrap()
                .is_some()
        );
        assert!(features.tts_voices.contains_key(&TTSProviderType::Azure));
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::Azure)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn test_dialect_features_inactive_dialect() {
        let features = dialect_features(Dialect::SpanishCastilian);
        assert_eq!(features.dialect, Dialect::SpanishCastilian);
        assert!(!features.has_corpus);
        assert!(
            features
                .tts_voices
                .contains_key(&TTSProviderType::ElevenLabs)
        );
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::ElevenLabs)
                .unwrap()
                .is_none()
        );
        assert!(features.tts_voices.contains_key(&TTSProviderType::Azure));
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::Azure)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_dialect_features_french_african_no_azure() {
        let features = dialect_features(Dialect::FrenchAfrican);
        assert_eq!(features.dialect, Dialect::FrenchAfrican);
        assert!(features.has_corpus);
        assert!(
            features
                .tts_voices
                .contains_key(&TTSProviderType::ElevenLabs)
        );
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::ElevenLabs)
                .unwrap()
                .is_some()
        );
        assert!(features.tts_voices.contains_key(&TTSProviderType::Azure));
        assert!(
            features
                .tts_voices
                .get(&TTSProviderType::Azure)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_tts_voice_has_gender() {
        let features = dialect_features(Dialect::SpanishCuban);
        let elevenlabs_voice = features
            .tts_voices
            .get(&TTSProviderType::ElevenLabs)
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(elevenlabs_voice.gender, Gender::MalePresenting);
        assert_eq!(elevenlabs_voice.provider, TTSProviderType::ElevenLabs);

        let azure_voice = features
            .tts_voices
            .get(&TTSProviderType::Azure)
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(azure_voice.gender, Gender::FemalePresenting);
        assert_eq!(azure_voice.provider, TTSProviderType::Azure);
    }

    #[test]
    fn test_all_tts_voices_have_gender_set() {
        for dialect in Dialect::all() {
            let features = dialect_features(dialect);
            for (provider, voice) in features.tts_voices {
                if let Some(v) = voice {
                    // Verify gender is set (either MalePresenting or FemalePresenting)
                    // This test ensures all voices have an explicit gender assignment
                    assert!(
                        matches!(v.gender, Gender::MalePresenting | Gender::FemalePresenting),
                        "Voice for {} ({:?}) should have gender set",
                        dialect.name(),
                        provider
                    );
                }
            }
        }
    }

    const NEW_DIALECTS: [Dialect; 6] = [
        Dialect::MalayJakarta,
        Dialect::MalayJohorRiau,
        Dialect::TurkishIstanbul,
        Dialect::TurkishCypriot,
        Dialect::SwahiliNairobi,
        Dialect::SwahiliKiunguja,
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

    #[test]
    fn test_new_dialects_languages_ids_and_names() {
        let expected = [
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
        ];
        for (dialect, (language, id, name)) in NEW_DIALECTS.into_iter().zip(expected) {
            assert_eq!(dialect.language(), language);
            assert_eq!(dialect.id(), id);
            assert_eq!(dialect.name(), name);
        }
    }

    #[test]
    fn test_new_dialects_are_experimental_without_tts_or_corpus() {
        for dialect in NEW_DIALECTS {
            let features = dialect_features(dialect);
            assert!(features.is_experimental);
            assert!(!features.has_tts());
            assert!(!features.has_corpus);
        }
    }
}
