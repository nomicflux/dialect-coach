use anyhow::Result;
use dialect_coach_shared::models::needs_pronunciation_text;
use dialect_coach_shared::{AgentUsage, Dialect, Language, LanguageOption};
use serde::Deserialize;
use std::sync::Arc;

use super::dialect_pronunciation_guides::build_dialect_pronunciation_guide;
use super::provider::{CompletionAgent, CompletionFormat, CompletionRequest};
use super::retry::retry_completion_call;
use super::util::{JSON_OUTPUT_INSTRUCTION, normalize_json_response};

pub struct PronunciationAgentParams<'a> {
    pub response_text: &'a str,
    pub dialect: Dialect,
    pub language_option: &'a Option<LanguageOption>,
}

pub struct PronunciationAgentOutput {
    pub pronunciation_text: Option<String>,
}

impl PronunciationAgentOutput {
    pub fn empty() -> Self {
        Self {
            pronunciation_text: None,
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RawPronunciationOutput {
    pronunciation_text: String,
}

pub struct PronunciationAgent {
    agent: Arc<dyn CompletionAgent>,
}

impl PronunciationAgent {
    pub fn new(agent: Arc<dyn CompletionAgent>) -> Self {
        Self { agent }
    }

    pub async fn generate_pronunciation(
        &self,
        params: &PronunciationAgentParams<'_>,
    ) -> (Result<PronunciationAgentOutput>, Vec<AgentUsage>) {
        if !needs_pronunciation_text(params.dialect, params.language_option) {
            return (Ok(PronunciationAgentOutput::empty()), Vec::new());
        }

        let system_content =
            build_pronunciation_system_content(params.dialect, params.language_option);
        let prompt = build_pronunciation_prompt(params.response_text);

        let request = CompletionRequest {
            format: CompletionFormat::JsonSchema(schemars::schema_for!(RawPronunciationOutput)),
            preamble: &system_content,
            prompt: &prompt,
            history: &[],
            max_tokens: 2048,
            temperature: 0.0,
        };

        let (result, usage) = retry_completion_call(self.agent.as_ref(), &request, 3).await;
        match result {
            Ok(response) => match try_parse_pronunciation_output(&response) {
                Ok(output) => (Ok(output), usage),
                Err(e) => (Err(e), usage),
            },
            Err(e) => (Err(e), usage),
        }
    }
}

fn build_pronunciation_system_content(
    dialect: Dialect,
    language_option: &Option<LanguageOption>,
) -> String {
    let dialect_name = dialect.name();
    let specific_instructions = pronunciation_instructions(dialect, language_option);
    let dialect_guide = build_dialect_pronunciation_guide(dialect);
    let dialect_guide_section = format_dialect_guide_section(dialect_guide);

    format!(
        r#"# PRONUNCIATION AGENT
Rewrite the given {dialect_name} text as it would actually be pronounced by a native speaker, for TTS rendering.

{specific_instructions}
{dialect_guide_section}
# OUTPUT FORMAT
{JSON_OUTPUT_INSTRUCTION}
{{"pronunciation_text": "...text as pronounced in {dialect_name}..."}}"#
    )
}

fn pronunciation_instructions(
    dialect: Dialect,
    language_option: &Option<LanguageOption>,
) -> String {
    match language_option {
        Some(LanguageOption::Arabic(_)) => build_arabic_pronunciation_system(dialect.name()),
        Some(LanguageOption::Japanese(_)) => build_japanese_pronunciation_system(dialect.name()),
        Some(LanguageOption::Persian(_)) => build_persian_pronunciation_system(dialect.name()),
        Some(LanguageOption::Mandarin(..)) => build_mandarin_pronunciation_system(dialect.name()),
        Some(LanguageOption::TajikCyrillic) => {
            build_respelling_pronunciation_system(dialect.name())
        }
        Some(LanguageOption::Thai(_)) | None => build_pronunciation_system_for_language(dialect),
    }
}

fn build_pronunciation_system_for_language(dialect: Dialect) -> String {
    match dialect.language() {
        Language::Spanish
        | Language::Malay
        | Language::Turkish
        | Language::Swahili
        | Language::Portuguese => build_respelling_pronunciation_system(dialect.name()),
        Language::French => build_french_pronunciation_system(dialect.name()),
        _ => String::new(),
    }
}

fn build_respelling_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Rewrite the text to reflect actual {dialect_name} pronunciation for TTS rendering.

# CRITICAL RULES
- Apply {dialect_name}-specific sound changes to the text
- Modify spelling to reflect how words are actually pronounced in this dialect
- Preserve meaning while adjusting pronunciation representation
- The output must sound like natural {dialect_name} when read by a TTS engine"#
    )
}

fn build_french_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Rewrite the text to reflect actual {dialect_name} pronunciation for TTS rendering.

# CRITICAL RULES
- Apply {dialect_name}-specific sound changes to the text
- Modify spelling to reflect how words are actually pronounced in this dialect
- Preserve meaning while adjusting pronunciation representation
- The output must sound like natural {dialect_name} when read by a TTS engine"#
    )
}

fn format_dialect_guide_section(guide: &str) -> String {
    if guide.is_empty() {
        String::new()
    } else {
        format!("\n# DIALECT-SPECIFIC PRONUNCIATION RULES\n{guide}\n")
    }
}

fn build_arabic_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Rewrite the text as it is actually pronounced in {dialect_name}, with full harakat (tashkeel) on all letters.

# CRITICAL RULES
- Replace consonants with their {dialect_name} equivalents (e.g., ق→أ in Egyptian Arabic)
- The harakat MUST reflect {dialect_name} pronunciation, NOT Modern Standard Arabic (Fus7a)
- Use dialect-specific vowel patterns (e.g., "i" sounds that would be "a" in MSA)
- Reflect dropped or altered vowels common in {dialect_name}
- Show sukun where consonant clusters occur in the dialect
- The output must sound like natural {dialect_name} when spoken aloud, not like formal Arabic"#
    )
}

fn build_japanese_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Add furigana ruby tags to kanji (e.g., <ruby>漢字<rt>かんじ</rt></ruby>) so TTS can pronounce them correctly.

# CRITICAL RULES
- The furigana MUST reflect {dialect_name} pronunciation
- Use readings that match how a native {dialect_name} speaker actually pronounces each word
- Include dialect-specific readings for common words
- The pronunciation_text must sound like natural {dialect_name} when read aloud"#
    )
}

fn build_persian_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Rewrite the text as it is actually pronounced in {dialect_name}, in Perso-Arabic script with full diacritics (zabar, zir, pish, jazm, tashdid).

# CRITICAL RULES
- Spell spoken forms where {dialect_name} pronunciation differs from the written form (e.g. in Tehrani Persian خانه → خونه, نمی‌دانم → نمی‌دونم, است → ـه)
- The diacritics MUST reflect {dialect_name} pronunciation
- The output must sound like natural {dialect_name} when read aloud"#
    )
}

fn build_mandarin_pronunciation_system(dialect_name: &str) -> String {
    format!(
        r#"# TASK
Add pinyin ruby tags to every Chinese character (e.g. <ruby>你<rt>nǐ</rt></ruby><ruby>好<rt>hǎo</rt></ruby>) so TTS can pronounce them correctly.

# CRITICAL RULES
- The pinyin MUST reflect {dialect_name} pronunciation, with tone marks
- Use dialect-specific readings (e.g. erhua in Beijing Mandarin; Taiwanese readings such as 垃圾 lèsè)
- Keep the characters exactly as given"#
    )
}

fn build_pronunciation_prompt(response_text: &str) -> String {
    format!("Write the pronunciation version of the following text:\n\n{response_text}")
}

fn try_parse_pronunciation_output(response: &str) -> Result<PronunciationAgentOutput> {
    let normalized = normalize_json_response(response);
    let parsed: RawPronunciationOutput = serde_json::from_str(&normalized)?;
    Ok(PronunciationAgentOutput {
        pronunciation_text: Some(parsed.pronunciation_text),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::models::{ArabicScript, JapaneseScript, PersianScript};

    #[test]
    fn test_pronunciation_output_empty() {
        let output = PronunciationAgentOutput::empty();
        assert!(output.pronunciation_text.is_none());
    }

    #[test]
    fn test_parse_valid_json() {
        let json = r#"{"pronunciation_text": "test annotated"}"#;
        let output = try_parse_pronunciation_output(json).unwrap();
        assert_eq!(output.pronunciation_text.unwrap(), "test annotated");
    }

    #[test]
    fn test_parse_invalid_json() {
        let json = r#"not valid json"#;
        assert!(try_parse_pronunciation_output(json).is_err());
    }

    #[test]
    fn test_system_content_arabic_naskh() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::Naskh));
        let content = build_pronunciation_system_content(Dialect::ArabicLevantine, &opt);
        assert!(content.contains("harakat"));
        assert!(content.contains("Levantine Arabic"));
    }

    #[test]
    fn test_system_content_arabic_ruqa() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::Ruqa));
        let content = build_pronunciation_system_content(Dialect::ArabicEgyptian, &opt);
        assert!(content.contains("harakat"));
        assert!(content.contains("Egyptian Arabic"));
    }

    #[test]
    fn test_system_content_japanese_kanji() {
        let opt = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        let content = build_pronunciation_system_content(Dialect::JapaneseKansai, &opt);
        assert!(content.contains("furigana"));
        assert!(content.contains("Kansai Japanese"));
    }

    #[test]
    fn test_prompt_includes_response_text() {
        let prompt = build_pronunciation_prompt("Hello world");
        assert!(prompt.contains("Hello world"));
    }

    #[test]
    fn test_system_content_spanish_mexican() {
        let content = build_pronunciation_system_content(Dialect::SpanishMexican, &None);
        assert!(content.contains("pronunciation"));
        assert!(content.contains("Mexican Spanish"));
    }

    #[test]
    fn test_system_content_french_quebecois() {
        let content = build_pronunciation_system_content(Dialect::FrenchQuebecois, &None);
        assert!(content.contains("pronunciation"));
        assert!(content.contains("Quebec French"));
    }

    #[test]
    fn test_pronunciation_system_for_language_spanish() {
        let result = build_pronunciation_system_for_language(Dialect::SpanishMexican);
        assert!(!result.is_empty());
    }

    #[test]
    fn test_pronunciation_system_for_language_english() {
        let result = build_pronunciation_system_for_language(Dialect::EnglishGeneralAmerican);
        assert!(result.is_empty());
    }

    #[test]
    fn test_system_content_mexican_has_guide() {
        let content = build_pronunciation_system_content(Dialect::SpanishMexican, &None);
        assert!(content.contains("/s/ fully retained"));
    }

    #[test]
    fn test_system_content_cuban_has_guide() {
        let content = build_pronunciation_system_content(Dialect::SpanishCuban, &None);
        assert!(content.contains("Lambdacism"));
    }

    #[test]
    fn test_system_content_quebec_has_guide() {
        let content = build_pronunciation_system_content(Dialect::FrenchQuebecois, &None);
        assert!(content.contains("Affrication"));
    }

    #[test]
    fn test_format_dialect_guide_section_empty() {
        let result = format_dialect_guide_section("");
        assert!(result.is_empty());
    }

    #[test]
    fn test_format_dialect_guide_section_content() {
        let result = format_dialect_guide_section("some guide");
        assert!(result.contains("DIALECT-SPECIFIC PRONUNCIATION RULES"));
        assert!(result.contains("some guide"));
    }

    #[test]
    fn test_system_content_egyptian_has_guide() {
        let opt = Some(LanguageOption::Arabic(ArabicScript::Naskh));
        let content = build_pronunciation_system_content(Dialect::ArabicEgyptian, &opt);
        assert!(content.contains("glottal stop"));
    }

    #[test]
    fn test_pronunciation_instructions_routes_by_option() {
        let arabic = Some(LanguageOption::Arabic(ArabicScript::Naskh));
        let japanese = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        assert!(pronunciation_instructions(Dialect::ArabicEgyptian, &arabic).contains("harakat"));
        assert!(pronunciation_instructions(Dialect::JapaneseTokyo, &japanese).contains("furigana"));
        assert!(
            pronunciation_instructions(Dialect::SpanishMexican, &None)
                .contains("Mexican Spanish pronunciation")
        );
        assert!(pronunciation_instructions(Dialect::EnglishRP, &None).is_empty());
    }

    #[test]
    fn test_respelling_system_text() {
        let text = build_respelling_pronunciation_system("Istanbul Turkish");
        assert!(text.contains("Rewrite the text to reflect actual Istanbul Turkish pronunciation"));
    }

    #[test]
    fn test_system_content_turkish_has_respelling_and_guide() {
        let content = build_pronunciation_system_content(Dialect::TurkishIstanbul, &None);
        assert!(content.contains("actual Istanbul Turkish pronunciation"));
        assert!(content.contains("gidecem"));
    }

    #[test]
    fn test_system_content_malay_has_respelling_and_guide() {
        let content = build_pronunciation_system_content(Dialect::MalayJakarta, &None);
        assert!(content.contains("actual Jakarta Indonesian pronunciation"));
        assert!(content.contains("nulis"));
    }

    #[test]
    fn test_system_content_swahili_has_respelling_and_guide() {
        let content = build_pronunciation_system_content(Dialect::SwahiliNairobi, &None);
        assert!(content.contains("actual Nairobi Kiswahili pronunciation"));
        assert!(content.contains("implosive"));
    }

    #[test]
    fn test_system_content_portuguese_has_respelling_and_guide() {
        let content = build_pronunciation_system_content(Dialect::PortugueseBrazilian, &None);
        assert!(content.contains("actual Brazilian Portuguese pronunciation"));
        assert!(content.contains("pɾeziˈdẽtʃi"));
    }

    #[test]
    fn test_persian_system_text() {
        let text = build_persian_pronunciation_system("Dari (Kabuli)");
        assert!(text.contains("pronounced in Dari (Kabuli), in Perso-Arabic script"));
        assert!(text.contains("zabar, zir, pish, jazm, tashdid"));
        assert!(text.contains("The diacritics MUST reflect Dari (Kabuli) pronunciation"));
    }

    #[test]
    fn test_pronunciation_instructions_routes_persian_and_tajik() {
        let persian = Some(LanguageOption::Persian(PersianScript::Naskh));
        let tajik = Some(LanguageOption::TajikCyrillic);
        assert!(
            pronunciation_instructions(Dialect::PersianTehrani, &persian)
                .contains("full diacritics")
        );
        assert!(
            pronunciation_instructions(Dialect::PersianTajik, &tajik)
                .contains("Rewrite the text to reflect actual Tajik pronunciation")
        );
    }

    #[test]
    fn test_system_content_tajik_has_respelling_and_guide() {
        let opt = Some(LanguageOption::TajikCyrillic);
        let content = build_pronunciation_system_content(Dialect::PersianTajik, &opt);
        assert!(content.contains("actual Tajik pronunciation"));
        assert!(content.contains("tu-ra didam"));
    }

    #[test]
    fn mandarin_respelling_text_and_dispatch() {
        let expected = "# TASK\nAdd pinyin ruby tags to every Chinese character (e.g. <ruby>你<rt>nǐ</rt></ruby><ruby>好<rt>hǎo</rt></ruby>) so TTS can pronounce them correctly.\n\n# CRITICAL RULES\n- The pinyin MUST reflect Taiwanese Mandarin pronunciation, with tone marks\n- Use dialect-specific readings (e.g. erhua in Beijing Mandarin; Taiwanese readings such as 垃圾 lèsè)\n- Keep the characters exactly as given";
        assert_eq!(
            build_mandarin_pronunciation_system("Taiwanese Mandarin"),
            expected
        );
        let option = Some(LanguageOption::Mandarin(
            dialect_coach_shared::models::MandarinScript::Hanzi,
            dialect_coach_shared::models::ChineseCharacters::Traditional,
        ));
        assert_eq!(
            pronunciation_instructions(Dialect::MandarinTaiwanese, &option),
            expected
        );
        assert!(
            build_pronunciation_system_content(Dialect::MandarinTaiwanese, &option)
                .contains(expected)
        );
    }

    #[test]
    fn test_system_content_kansai_has_guide() {
        let opt = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        let content = build_pronunciation_system_content(Dialect::JapaneseKansai, &opt);
        assert!(content.contains("devoicing RARE"));
    }
}
