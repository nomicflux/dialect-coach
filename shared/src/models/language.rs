use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported languages in the dialect coach system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Spanish,
    Arabic,
    French,
    English,
    Japanese,
    Malay,
    Turkish,
    Swahili,
    Persian,
    Mandarin,
    Zulu,
    Xhosa,
    Vietnamese,
    Thai,
    Portuguese,
}

impl Language {
    /// Get all supported languages
    pub fn all() -> Vec<Language> {
        vec![
            Language::Spanish,
            Language::Arabic,
            Language::French,
            Language::English,
            Language::Japanese,
            Language::Malay,
            Language::Turkish,
            Language::Swahili,
            Language::Persian,
            Language::Mandarin,
            Language::Zulu,
            Language::Xhosa,
            Language::Vietnamese,
            Language::Thai,
            Language::Portuguese,
        ]
    }

    /// Get the ISO 639-1 language code
    pub fn code(&self) -> &'static str {
        match self {
            Language::Spanish => "es",
            Language::Arabic => "ar",
            Language::French => "fr",
            Language::English => "en",
            Language::Japanese => "ja",
            Language::Malay => "ms",
            Language::Turkish => "tr",
            Language::Swahili => "sw",
            Language::Persian => "fa",
            Language::Mandarin => "zh",
            Language::Zulu => "zu",
            Language::Xhosa => "xh",
            Language::Vietnamese => "vi",
            Language::Thai => "th",
            Language::Portuguese => "pt",
        }
    }

    /// Get the English name of the language
    pub fn name(&self) -> &'static str {
        match self {
            Language::Spanish => "Spanish",
            Language::Arabic => "Arabic",
            Language::French => "French",
            Language::English => "English",
            Language::Japanese => "Japanese",
            Language::Malay => "Indonesian / Malay",
            Language::Turkish => "Turkish",
            Language::Swahili => "Kiswahili",
            Language::Persian => "Persian",
            Language::Mandarin => "Mandarin Chinese",
            Language::Zulu => "isiZulu",
            Language::Xhosa => "isiXhosa",
            Language::Vietnamese => "Vietnamese",
            Language::Thai => "Thai",
            Language::Portuguese => "Portuguese",
        }
    }

    /// Get the language family (returns self as Language represents language families)
    pub fn language_family(&self) -> Language {
        *self
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_code() {
        assert_eq!(Language::Spanish.code(), "es");
        assert_eq!(Language::Arabic.code(), "ar");
        assert_eq!(Language::French.code(), "fr");
        assert_eq!(Language::English.code(), "en");
        assert_eq!(Language::Japanese.code(), "ja");
        assert_eq!(Language::Malay.code(), "ms");
        assert_eq!(Language::Turkish.code(), "tr");
        assert_eq!(Language::Swahili.code(), "sw");
        assert_eq!(Language::Persian.code(), "fa");
        assert_eq!(Language::Mandarin.code(), "zh");
        assert_eq!(Language::Zulu.code(), "zu");
        assert_eq!(Language::Xhosa.code(), "xh");
        assert_eq!(Language::Vietnamese.code(), "vi");
        assert_eq!(Language::Thai.code(), "th");
        assert_eq!(Language::Portuguese.code(), "pt");
    }

    #[test]
    fn test_all_languages() {
        let languages = Language::all();
        assert_eq!(languages.len(), 15);
        assert!(languages.contains(&Language::Spanish));
        assert!(languages.contains(&Language::Arabic));
        assert!(languages.contains(&Language::French));
        assert!(languages.contains(&Language::English));
        assert!(languages.contains(&Language::Japanese));
        assert!(languages.contains(&Language::Malay));
        assert!(languages.contains(&Language::Turkish));
        assert!(languages.contains(&Language::Swahili));
        assert!(languages.contains(&Language::Persian));
        assert!(languages.contains(&Language::Mandarin));
        assert!(languages.contains(&Language::Zulu));
        assert!(languages.contains(&Language::Xhosa));
        assert!(languages.contains(&Language::Vietnamese));
        assert!(languages.contains(&Language::Thai));
        assert!(languages.contains(&Language::Portuguese));
    }

    #[test]
    fn test_new_language_names() {
        assert_eq!(Language::Malay.name(), "Indonesian / Malay");
        assert_eq!(Language::Turkish.name(), "Turkish");
        assert_eq!(Language::Swahili.name(), "Kiswahili");
        assert_eq!(Language::Persian.name(), "Persian");
        assert_eq!(Language::Mandarin.name(), "Mandarin Chinese");
        assert_eq!(Language::Zulu.name(), "isiZulu");
        assert_eq!(Language::Xhosa.name(), "isiXhosa");
        assert_eq!(Language::Vietnamese.name(), "Vietnamese");
        assert_eq!(Language::Thai.name(), "Thai");
        assert_eq!(Language::Portuguese.name(), "Portuguese");
    }

    #[test]
    fn test_language_family() {
        assert_eq!(Language::Spanish.language_family(), Language::Spanish);
        assert_eq!(Language::Arabic.language_family(), Language::Arabic);
        assert_eq!(Language::French.language_family(), Language::French);
        assert_eq!(Language::English.language_family(), Language::English);
        assert_eq!(Language::Japanese.language_family(), Language::Japanese);
        assert_eq!(Language::Malay.language_family(), Language::Malay);
        assert_eq!(Language::Turkish.language_family(), Language::Turkish);
        assert_eq!(Language::Swahili.language_family(), Language::Swahili);
        assert_eq!(Language::Persian.language_family(), Language::Persian);
        assert_eq!(Language::Mandarin.language_family(), Language::Mandarin);
    }
}
