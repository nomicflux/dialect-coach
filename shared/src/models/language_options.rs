use serde::{Deserialize, Serialize};
use std::fmt;

use super::dialect::Dialect;
use super::language::Language;

/// Arabic script options for learning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArabicScript {
    #[default]
    Naskh,
    Ruqa,
    Latin,
    FullyVoweled,
}

impl fmt::Display for ArabicScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            ArabicScript::Naskh => "Naskh",
            ArabicScript::Ruqa => "Ruq'a",
            ArabicScript::Latin => "Latin (Romanized)",
            ArabicScript::FullyVoweled => "Fully Voweled (with Harakat)",
        };
        write!(f, "{}", label)
    }
}

/// Japanese script options for learning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JapaneseScript {
    Romaji,
    OnlyKana,
    #[default]
    KanjiWithRuby,
    Kanji,
}

impl fmt::Display for JapaneseScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            JapaneseScript::Romaji => "Romaji",
            JapaneseScript::OnlyKana => "Kana Only",
            JapaneseScript::KanjiWithRuby => "Kanji with Furigana",
            JapaneseScript::Kanji => "Kanji",
        };
        write!(f, "{}", label)
    }
}

/// Persian script options for learning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersianScript {
    #[default]
    Naskh,
    Nastaliq,
    Latin,
    FullyVoweled,
}

impl fmt::Display for PersianScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            PersianScript::Naskh => "Naskh",
            PersianScript::Nastaliq => "Nasta'liq",
            PersianScript::Latin => "Latin (Romanized)",
            PersianScript::FullyVoweled => "Fully Voweled (with Diacritics)",
        };
        write!(f, "{}", label)
    }
}

/// Language-specific options enum for type-safe handling
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageOption {
    Arabic(ArabicScript),
    Japanese(JapaneseScript),
    Persian(PersianScript),
    TajikCyrillic,
}

/// Options container for all language-specific settings
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageOptions {
    pub arabic_script: ArabicScript,
    pub japanese_script: JapaneseScript,
    #[serde(default)]
    pub persian_script: PersianScript,
}

impl LanguageOptions {
    /// Get the language option for a specific dialect
    pub fn for_dialect(&self, dialect: Dialect) -> Option<LanguageOption> {
        match (dialect, dialect.language()) {
            (Dialect::PersianTajik, _) => Some(LanguageOption::TajikCyrillic),
            (_, Language::Arabic) => Some(LanguageOption::Arabic(self.arabic_script)),
            (_, Language::Japanese) => Some(LanguageOption::Japanese(self.japanese_script)),
            (_, Language::Persian) => Some(LanguageOption::Persian(self.persian_script)),
            _ => None,
        }
    }
}

/// Determines if separate pronunciation text is needed for TTS.
pub fn needs_pronunciation_text(
    dialect: Dialect,
    language_option: &Option<LanguageOption>,
) -> bool {
    match language_option {
        Some(LanguageOption::Arabic(script)) => arabic_needs_pronunciation(*script),
        Some(LanguageOption::Japanese(script)) => japanese_needs_pronunciation(*script),
        Some(LanguageOption::Persian(script)) => persian_needs_pronunciation(*script),
        Some(LanguageOption::TajikCyrillic) => true,
        None => has_dialect_pronunciation_guide(dialect),
    }
}

fn arabic_needs_pronunciation(script: ArabicScript) -> bool {
    !matches!(script, ArabicScript::Latin | ArabicScript::FullyVoweled)
}

fn persian_needs_pronunciation(script: PersianScript) -> bool {
    matches!(script, PersianScript::Naskh | PersianScript::Nastaliq)
}

fn japanese_needs_pronunciation(script: JapaneseScript) -> bool {
    matches!(script, JapaneseScript::Kanji)
}

fn has_dialect_pronunciation_guide(dialect: Dialect) -> bool {
    matches!(
        dialect,
        Dialect::SpanishMexican
            | Dialect::SpanishArgentinian
            | Dialect::SpanishCuban
            | Dialect::SpanishColombian
            | Dialect::FrenchQuebecois
            | Dialect::FrenchAfrican
            | Dialect::MalayJakarta
            | Dialect::MalayJohorRiau
            | Dialect::TurkishIstanbul
            | Dialect::TurkishCypriot
            | Dialect::SwahiliNairobi
            | Dialect::SwahiliKiunguja
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_arabic_script_default() {
        assert_eq!(ArabicScript::default(), ArabicScript::Naskh);
    }

    #[test]
    fn test_arabic_script_display() {
        assert_eq!(ArabicScript::Naskh.to_string(), "Naskh");
        assert_eq!(ArabicScript::Ruqa.to_string(), "Ruq'a");
        assert_eq!(ArabicScript::Latin.to_string(), "Latin (Romanized)");
        assert_eq!(
            ArabicScript::FullyVoweled.to_string(),
            "Fully Voweled (with Harakat)"
        );
    }

    #[test]
    fn test_japanese_script_default() {
        assert_eq!(JapaneseScript::default(), JapaneseScript::KanjiWithRuby);
    }

    #[test]
    fn test_japanese_script_display() {
        assert_eq!(JapaneseScript::Romaji.to_string(), "Romaji");
        assert_eq!(JapaneseScript::OnlyKana.to_string(), "Kana Only");
        assert_eq!(
            JapaneseScript::KanjiWithRuby.to_string(),
            "Kanji with Furigana"
        );
        assert_eq!(JapaneseScript::Kanji.to_string(), "Kanji");
    }

    #[test]
    fn test_persian_script_default_and_display() {
        assert_eq!(PersianScript::default(), PersianScript::Naskh);
        assert_eq!(PersianScript::Naskh.to_string(), "Naskh");
        assert_eq!(PersianScript::Nastaliq.to_string(), "Nasta'liq");
        assert_eq!(PersianScript::Latin.to_string(), "Latin (Romanized)");
        assert_eq!(
            PersianScript::FullyVoweled.to_string(),
            "Fully Voweled (with Diacritics)"
        );
    }

    #[test]
    fn test_language_options_default() {
        let opts = LanguageOptions::default();
        assert_eq!(opts.arabic_script, ArabicScript::default());
        assert_eq!(opts.japanese_script, JapaneseScript::default());
        assert_eq!(opts.persian_script, PersianScript::default());
    }

    #[test]
    fn test_language_options_deserialize_without_persian_script() {
        let opts: LanguageOptions =
            serde_json::from_str(r#"{"arabic_script":"ruqa","japanese_script":"romaji"}"#).unwrap();
        assert_eq!(opts.arabic_script, ArabicScript::Ruqa);
        assert_eq!(opts.japanese_script, JapaneseScript::Romaji);
        assert_eq!(opts.persian_script, PersianScript::Naskh);
    }

    #[test]
    fn test_persian_script_saved_names() {
        for (script, name) in [
            (PersianScript::Naskh, "naskh"),
            (PersianScript::Nastaliq, "nastaliq"),
            (PersianScript::Latin, "latin"),
            (PersianScript::FullyVoweled, "fullyvoweled"),
        ] {
            assert_eq!(
                serde_json::to_value(script).unwrap(),
                serde_json::Value::String(name.into())
            );
        }
    }

    #[test]
    fn test_for_dialect_arabic() {
        let opts = LanguageOptions {
            arabic_script: ArabicScript::Latin,
            ..LanguageOptions::default()
        };
        assert_eq!(
            opts.for_dialect(Dialect::ArabicEgyptian),
            Some(LanguageOption::Arabic(ArabicScript::Latin))
        );
    }

    #[test]
    fn test_for_dialect_japanese() {
        let opts = LanguageOptions {
            japanese_script: JapaneseScript::Romaji,
            ..LanguageOptions::default()
        };
        assert_eq!(
            opts.for_dialect(Dialect::JapaneseTokyo),
            Some(LanguageOption::Japanese(JapaneseScript::Romaji))
        );
    }

    #[test]
    fn test_for_dialect_persian_uses_persian_script() {
        let opts = LanguageOptions {
            persian_script: PersianScript::Nastaliq,
            ..LanguageOptions::default()
        };
        for dialect in [Dialect::PersianTehrani, Dialect::PersianDari] {
            assert_eq!(
                opts.for_dialect(dialect),
                Some(LanguageOption::Persian(PersianScript::Nastaliq))
            );
        }
    }

    #[test]
    fn test_for_dialect_tajik_ignores_persian_script() {
        let opts = LanguageOptions {
            persian_script: PersianScript::Latin,
            ..LanguageOptions::default()
        };
        assert_eq!(
            opts.for_dialect(Dialect::PersianTajik),
            Some(LanguageOption::TajikCyrillic)
        );
    }

    #[test]
    fn test_for_dialect_defaults() {
        let opts = LanguageOptions::default();
        assert_eq!(
            opts.for_dialect(Dialect::ArabicEgyptian),
            Some(LanguageOption::Arabic(ArabicScript::default()))
        );
        assert_eq!(
            opts.for_dialect(Dialect::JapaneseTokyo),
            Some(LanguageOption::Japanese(JapaneseScript::default()))
        );
        assert_eq!(opts.for_dialect(Dialect::SpanishMexican), None);
        assert_eq!(opts.for_dialect(Dialect::FrenchParisian), None);
        assert_eq!(opts.for_dialect(Dialect::EnglishRP), None);
    }

    #[test]
    fn test_for_dialect_unsupported_languages() {
        let opts = LanguageOptions {
            arabic_script: ArabicScript::Naskh,
            japanese_script: JapaneseScript::Kanji,
            persian_script: PersianScript::Nastaliq,
        };
        assert_eq!(opts.for_dialect(Dialect::SpanishMexican), None);
        assert_eq!(opts.for_dialect(Dialect::TurkishIstanbul), None);
        assert_eq!(opts.for_dialect(Dialect::SwahiliNairobi), None);
    }

    #[test]
    fn test_language_option_arabic_variant() {
        let opt = LanguageOption::Arabic(ArabicScript::Ruqa);
        assert_eq!(opt, LanguageOption::Arabic(ArabicScript::Ruqa));
    }

    #[test]
    fn test_language_option_japanese_variant() {
        let opt = LanguageOption::Japanese(JapaneseScript::OnlyKana);
        assert_eq!(opt, LanguageOption::Japanese(JapaneseScript::OnlyKana));
    }

    #[test]
    fn test_needs_pronunciation_arabic_naskh() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::Naskh));
        assert!(needs_pronunciation_text(Dialect::ArabicEgyptian, &opt));
    }

    #[test]
    fn test_needs_pronunciation_arabic_latin() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::Latin));
        assert!(!needs_pronunciation_text(Dialect::ArabicEgyptian, &opt));
    }

    #[test]
    fn test_needs_pronunciation_arabic_fully_voweled() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::FullyVoweled));
        assert!(!needs_pronunciation_text(Dialect::ArabicEgyptian, &opt));
    }

    #[test]
    fn test_needs_pronunciation_japanese_kanji() {
        let opt = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        assert!(needs_pronunciation_text(Dialect::JapaneseTokyo, &opt));
    }

    #[test]
    fn test_needs_pronunciation_japanese_kanji_with_ruby() {
        let opt = Some(LanguageOption::Japanese(JapaneseScript::KanjiWithRuby));
        assert!(!needs_pronunciation_text(Dialect::JapaneseTokyo, &opt));
    }

    #[test]
    fn test_needs_pronunciation_none() {
        assert!(!needs_pronunciation_text(
            Dialect::EnglishGeneralAmerican,
            &None
        ));
    }

    #[test]
    fn test_needs_pronunciation_spanish_mexican() {
        assert!(needs_pronunciation_text(Dialect::SpanishMexican, &None));
    }

    #[test]
    fn test_needs_pronunciation_spanish_cuban() {
        assert!(needs_pronunciation_text(Dialect::SpanishCuban, &None));
    }

    #[test]
    fn test_needs_pronunciation_french_quebecois() {
        assert!(needs_pronunciation_text(Dialect::FrenchQuebecois, &None));
    }

    #[test]
    fn test_needs_pronunciation_french_african() {
        assert!(needs_pronunciation_text(Dialect::FrenchAfrican, &None));
    }

    #[test]
    fn test_needs_pronunciation_english_no_guide() {
        assert!(!needs_pronunciation_text(Dialect::EnglishRP, &None));
    }

    #[test]
    fn test_needs_pronunciation_spanish_castilian_no_guide() {
        assert!(!needs_pronunciation_text(Dialect::SpanishCastilian, &None));
    }

    #[test]
    fn test_needs_pronunciation_new_dialects() {
        for dialect in [
            Dialect::MalayJakarta,
            Dialect::MalayJohorRiau,
            Dialect::TurkishIstanbul,
            Dialect::TurkishCypriot,
            Dialect::SwahiliNairobi,
            Dialect::SwahiliKiunguja,
        ] {
            assert!(needs_pronunciation_text(dialect, &None));
        }
    }

    #[test]
    fn test_needs_pronunciation_persian_per_script() {
        for (script, expected) in [
            (PersianScript::Naskh, true),
            (PersianScript::Nastaliq, true),
            (PersianScript::Latin, false),
            (PersianScript::FullyVoweled, false),
        ] {
            let opt = Some(LanguageOption::Persian(script));
            assert_eq!(
                needs_pronunciation_text(Dialect::PersianTehrani, &opt),
                expected
            );
            assert_eq!(persian_needs_pronunciation(script), expected);
        }
    }

    #[test]
    fn test_needs_pronunciation_tajik_cyrillic() {
        let opt = Some(LanguageOption::TajikCyrillic);
        assert!(needs_pronunciation_text(Dialect::PersianTajik, &opt));
    }

    #[test]
    fn test_arabic_needs_pronunciation_per_script() {
        assert!(arabic_needs_pronunciation(ArabicScript::Naskh));
        assert!(arabic_needs_pronunciation(ArabicScript::Ruqa));
        assert!(!arabic_needs_pronunciation(ArabicScript::Latin));
        assert!(!arabic_needs_pronunciation(ArabicScript::FullyVoweled));
    }

    #[test]
    fn test_japanese_needs_pronunciation_per_script() {
        assert!(japanese_needs_pronunciation(JapaneseScript::Kanji));
        assert!(!japanese_needs_pronunciation(JapaneseScript::Romaji));
        assert!(!japanese_needs_pronunciation(JapaneseScript::OnlyKana));
        assert!(!japanese_needs_pronunciation(JapaneseScript::KanjiWithRuby));
    }

    #[test]
    fn test_has_dialect_pronunciation_guide() {
        assert!(has_dialect_pronunciation_guide(Dialect::SpanishMexican));
        assert!(has_dialect_pronunciation_guide(Dialect::FrenchQuebecois));
        assert!(!has_dialect_pronunciation_guide(Dialect::EnglishRP));
        assert!(!has_dialect_pronunciation_guide(Dialect::SpanishCastilian));
    }
}
