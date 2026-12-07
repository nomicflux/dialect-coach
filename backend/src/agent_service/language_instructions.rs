use dialect_coach_shared::models::{
    ArabicScript, ChineseCharacters, JapaneseScript, LanguageOption, MandarinScript, PersianScript,
    ThaiScript,
};

pub fn build_language_instruction(language_option: &Option<LanguageOption>) -> String {
    language_option
        .map(language_instruction)
        .unwrap_or_default()
}

fn language_instruction(option: LanguageOption) -> String {
    match option {
        LanguageOption::Arabic(script) => arabic_instruction(script),
        LanguageOption::Japanese(script) => japanese_instruction(script),
        LanguageOption::Persian(script) => persian_instruction(script),
        LanguageOption::TajikCyrillic => TAJIK_INSTRUCTION.to_string(),
        LanguageOption::Mandarin(script, characters) => mandarin_instruction(script, characters),
        LanguageOption::Thai(script) => thai_instruction(script),
    }
}

fn arabic_instruction(script: ArabicScript) -> String {
    match script {
        ArabicScript::Naskh => "You must respond using Arabic script in Naskh style.",
        ArabicScript::Ruqa => "You must respond using Arabic script in Ruq'a style.",
        ArabicScript::Latin => "You must respond using romanized Arabic script. Use the appropriate romanization system for the user's dialect.",
        ArabicScript::FullyVoweled => "You must respond using fully-voweled Arabic script with complete harakat (tashkeel) on all letters.",
    }
    .to_string()
}

fn japanese_instruction(script: JapaneseScript) -> String {
    match script {
        JapaneseScript::Romaji => "You must respond using romanized Japanese (romaji).",
        JapaneseScript::OnlyKana => "You must respond using only hiragana and katakana. Do not use kanji.",
        JapaneseScript::KanjiWithRuby => "You must respond using kanji with furigana. ONLY wrap specific Kanji characters in ruby tags. NEVER wrap Hiragana, Katakana, or Okurigana (trailing hiragana). Examples: \n- Good: <ruby>私<rt>わたし</rt></ruby>は<ruby>食<rt>た</rt></ruby>べます\n- Bad (Wrapping Hiragana): <ruby>さむい<rt>さむい</rt></ruby>\n- Bad (Wrapping Okurigana): <ruby>飲んでいる<rt>のんでいる</rt></ruby>\n- Correct Okurigana handling: <ruby>飲<rt>の</rt></ruby>んでいる (only wrap the Kanji '飲')",
        JapaneseScript::Kanji => "You must respond using standard kanji without annotations.",
    }
    .to_string()
}

const TAJIK_INSTRUCTION: &str = "You must respond in Tajik using the Tajik Cyrillic alphabet.";

fn persian_instruction(script: PersianScript) -> String {
    match script {
        PersianScript::Naskh => "You must respond using Persian (Perso-Arabic) script in Naskh style.",
        PersianScript::Nastaliq => "You must respond using Persian (Perso-Arabic) script in Nasta'liq style.",
        PersianScript::Latin => "You must respond using romanized Persian. Use the appropriate romanization system for the user's dialect.",
        PersianScript::FullyVoweled => "You must respond using fully-voweled Persian script with complete diacritics (zabar, zir, pish, jazm, tashdid) on all letters.",
    }
    .to_string()
}

fn thai_instruction(script: ThaiScript) -> String {
    match script {
        ThaiScript::Thai => "You must respond using Thai script.",
        ThaiScript::Rtgs => "You must respond using Thai romanized in the Royal Thai General System of Transcription (RTGS) only. Do not use Thai script.",
        ThaiScript::TaiTham => "You must respond using the Tai Tham (Lanna) script. Do not use Thai script.",
    }
    .to_string()
}

fn mandarin_instruction(script: MandarinScript, characters: ChineseCharacters) -> String {
    let chars = match characters {
        ChineseCharacters::Simplified => "Simplified Chinese characters",
        ChineseCharacters::Traditional => "Traditional Chinese characters",
    };
    let instruction = match script {
        MandarinScript::Pinyin => "You must respond using Hanyu Pinyin with tone marks only. Do not use Chinese characters.".to_string(),
        MandarinScript::HanziWithPinyin => format!("You must respond using {chars} with pinyin. Wrap each Chinese character in its own ruby tag with its tone-marked Hanyu Pinyin reading. NEVER wrap punctuation, Latin letters or numbers. Example: <ruby>你<rt>nǐ</rt></ruby><ruby>好<rt>hǎo</rt></ruby>"),
        MandarinScript::HanziWithZhuyin => format!("You must respond using {chars} with Zhuyin (Bopomofo). Wrap each Chinese character in its own ruby tag with its Zhuyin reading, including tone marks. NEVER wrap punctuation, Latin letters or numbers. Example: <ruby>你<rt>ㄋㄧˇ</rt></ruby><ruby>好<rt>ㄏㄠˇ</rt></ruby>"),
        MandarinScript::Hanzi => format!("You must respond using {chars} without annotations."),
    };
    if script == MandarinScript::Pinyin {
        instruction
    } else {
        format!(
            "{instruction} The learner's {chars} setting overrides the dialect's customary writing and prior messages. Use only {chars} throughout the response; check every Chinese character before output."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHARACTER_LABELS: [(ChineseCharacters, &str); 2] = [
        (
            ChineseCharacters::Simplified,
            "Simplified Chinese characters",
        ),
        (
            ChineseCharacters::Traditional,
            "Traditional Chinese characters",
        ),
    ];

    #[test]
    fn mandarin_instructions_all_scripts_and_characters() {
        for (characters, chars) in CHARACTER_LABELS {
            for (script, expected) in [
                (MandarinScript::Pinyin, "You must respond using Hanyu Pinyin with tone marks only. Do not use Chinese characters.".to_string()),
                (MandarinScript::HanziWithPinyin, format!("You must respond using {chars} with pinyin. Wrap each Chinese character in its own ruby tag with its tone-marked Hanyu Pinyin reading. NEVER wrap punctuation, Latin letters or numbers. Example: <ruby>你<rt>nǐ</rt></ruby><ruby>好<rt>hǎo</rt></ruby>")),
                (MandarinScript::HanziWithZhuyin, format!("You must respond using {chars} with Zhuyin (Bopomofo). Wrap each Chinese character in its own ruby tag with its Zhuyin reading, including tone marks. NEVER wrap punctuation, Latin letters or numbers. Example: <ruby>你<rt>ㄋㄧˇ</rt></ruby><ruby>好<rt>ㄏㄠˇ</rt></ruby>")),
                (MandarinScript::Hanzi, format!("You must respond using {chars} without annotations.")),
            ] {
                let expected = if script == MandarinScript::Pinyin {
                    expected
                } else {
                    format!("{expected} The learner's {chars} setting overrides the dialect's customary writing and prior messages. Use only {chars} throughout the response; check every Chinese character before output.")
                };
                assert_eq!(mandarin_instruction(script, characters), expected);
                assert_eq!(build_language_instruction(&Some(LanguageOption::Mandarin(script, characters))), expected);
            }
        }
    }

    #[test]
    fn thai_instructions_all_scripts() {
        for (script, expected) in [
            (ThaiScript::Thai, "You must respond using Thai script."),
            (
                ThaiScript::Rtgs,
                "You must respond using Thai romanized in the Royal Thai General System of Transcription (RTGS) only. Do not use Thai script.",
            ),
            (
                ThaiScript::TaiTham,
                "You must respond using the Tai Tham (Lanna) script. Do not use Thai script.",
            ),
        ] {
            assert_eq!(thai_instruction(script), expected);
            assert_eq!(
                build_language_instruction(&Some(LanguageOption::Thai(script))),
                expected
            );
        }
    }

    #[test]
    fn test_arabic_instruction_matches_dispatcher() {
        for script in [
            ArabicScript::Naskh,
            ArabicScript::Ruqa,
            ArabicScript::Latin,
            ArabicScript::FullyVoweled,
        ] {
            assert_eq!(
                arabic_instruction(script),
                build_language_instruction(&Some(LanguageOption::Arabic(script)))
            );
        }
        assert!(arabic_instruction(ArabicScript::Ruqa).contains("Ruq'a"));
    }

    #[test]
    fn test_japanese_instruction_matches_dispatcher() {
        for script in [
            JapaneseScript::Romaji,
            JapaneseScript::OnlyKana,
            JapaneseScript::KanjiWithRuby,
            JapaneseScript::Kanji,
        ] {
            assert_eq!(
                japanese_instruction(script),
                build_language_instruction(&Some(LanguageOption::Japanese(script)))
            );
        }
        assert!(japanese_instruction(JapaneseScript::Romaji).contains("romaji"));
    }

    #[test]
    fn test_persian_instruction_matches_dispatcher() {
        for script in [
            PersianScript::Naskh,
            PersianScript::Nastaliq,
            PersianScript::Latin,
            PersianScript::FullyVoweled,
        ] {
            assert_eq!(
                persian_instruction(script),
                build_language_instruction(&Some(LanguageOption::Persian(script)))
            );
        }
    }

    #[test]
    fn test_persian_instruction_texts() {
        assert_eq!(
            persian_instruction(PersianScript::Naskh),
            "You must respond using Persian (Perso-Arabic) script in Naskh style."
        );
        assert_eq!(
            persian_instruction(PersianScript::Nastaliq),
            "You must respond using Persian (Perso-Arabic) script in Nasta'liq style."
        );
        assert_eq!(
            persian_instruction(PersianScript::Latin),
            "You must respond using romanized Persian. Use the appropriate romanization system for the user's dialect."
        );
        assert_eq!(
            persian_instruction(PersianScript::FullyVoweled),
            "You must respond using fully-voweled Persian script with complete diacritics (zabar, zir, pish, jazm, tashdid) on all letters."
        );
    }

    #[test]
    fn test_tajik_cyrillic_instruction() {
        assert_eq!(
            build_language_instruction(&Some(LanguageOption::TajikCyrillic)),
            "You must respond in Tajik using the Tajik Cyrillic alphabet."
        );
    }

    #[test]
    fn test_none_returns_empty() {
        assert_eq!(build_language_instruction(&None), "");
    }

    #[test]
    fn test_arabic_naskh() {
        let option = Some(LanguageOption::Arabic(ArabicScript::Naskh));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using Arabic script in Naskh style."
        );
    }

    #[test]
    fn test_arabic_ruqa() {
        let option = Some(LanguageOption::Arabic(ArabicScript::Ruqa));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using Arabic script in Ruq'a style."
        );
    }

    #[test]
    fn test_arabic_latin() {
        let option = Some(LanguageOption::Arabic(ArabicScript::Latin));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using romanized Arabic script. Use the appropriate romanization system for the user's dialect."
        );
    }

    #[test]
    fn test_arabic_fully_voweled() {
        let option = Some(LanguageOption::Arabic(ArabicScript::FullyVoweled));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using fully-voweled Arabic script with complete harakat (tashkeel) on all letters."
        );
    }

    #[test]
    fn test_japanese_romaji() {
        let option = Some(LanguageOption::Japanese(JapaneseScript::Romaji));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using romanized Japanese (romaji)."
        );
    }

    #[test]
    fn test_japanese_only_kana() {
        let option = Some(LanguageOption::Japanese(JapaneseScript::OnlyKana));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using only hiragana and katakana. Do not use kanji."
        );
    }

    #[test]
    fn test_japanese_kanji_with_ruby() {
        let option = Some(LanguageOption::Japanese(JapaneseScript::KanjiWithRuby));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using kanji with furigana. ONLY wrap specific Kanji characters in ruby tags. NEVER wrap Hiragana, Katakana, or Okurigana (trailing hiragana). Examples: \n- Good: <ruby>私<rt>わたし</rt></ruby>は<ruby>食<rt>た</rt></ruby>べます\n- Bad (Wrapping Hiragana): <ruby>さむい<rt>さむい</rt></ruby>\n- Bad (Wrapping Okurigana): <ruby>飲んでいる<rt>のんでいる</rt></ruby>\n- Correct Okurigana handling: <ruby>飲<rt>の</rt></ruby>んでいる (only wrap the Kanji '飲')"
        );
    }

    #[test]
    fn test_japanese_kanji() {
        let option = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        assert_eq!(
            build_language_instruction(&option),
            "You must respond using standard kanji without annotations."
        );
    }
}
