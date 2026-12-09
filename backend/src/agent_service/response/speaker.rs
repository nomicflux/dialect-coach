use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::{Dialect, Formality, Gender, TTSProviderType, dialect_features};

fn formality_description(base: &str, formality: &Formality) -> String {
    match formality {
        Formality::Formal => format!(
            "{} communicating in a professional, polite manner in a formal setting.",
            base
        ),
        Formality::ProfessionalCasual => format!(
            "{} communicating in a professional manner amongst colleagues, using more standard forms than usual but not being rigid in speech.",
            base
        ),
        Formality::Informal => format!(
            "{} speaking conversationally, using dialectal forms when appropriate and natural, and more standard forms when those become difficult to understand.",
            base
        ),
        Formality::Slang => format!("{} using informal slang and colloquialisms.", base),
    }
}

pub(crate) fn speaker_desc(dialect: &Dialect, formality: &Formality, gender: &Gender) -> String {
    let gender_str = match gender {
        Gender::MalePresenting => "male-presenting",
        Gender::FemalePresenting => "female-presenting",
    };
    let base = format!("You are a {} native {} speaker", gender_str, dialect.name());
    formality_description(&base, formality)
}

pub(crate) fn mimic_instruction(has_examples: bool) -> &'static str {
    if has_examples {
        "1. MIMIC THE PATTERNS: Study the dialect examples in the conversation history below and copy their vocabulary, grammar, style, and characteristic dialect constructions"
    } else {
        "1. MIMIC THE DIALECT: Use the vocabulary, grammar, style, and characteristic constructions for your dialect."
    }
}

pub(crate) fn formality_instruction(formality: Formality, reference_examples: bool) -> String {
    let label = match formality {
        Formality::Formal => "formal",
        Formality::ProfessionalCasual => "professional-casual",
        Formality::Informal => "informal",
        Formality::Slang => "slang",
    };
    let examples = if reference_examples {
        " shown in the examples"
    } else {
        ""
    };
    format!("2. MAINTAIN FORMALITY: Match the {label} formality level{examples}")
}

/// The coach's gender is the gender of the voice that speaks: the dialect's
/// configured voice for the running TTS provider.
pub(crate) fn voice_gender(
    dialect: Dialect,
    voices: &TtsVoices,
    provider: Option<TTSProviderType>,
) -> Gender {
    provider
        .and_then(|p| {
            dialect_features(dialect, voices)
                .tts_voices
                .remove(&p)
                .flatten()
        })
        .map_or(Gender::FemalePresenting, |voice| voice.gender)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::config::{ConfiguredVoice, DialectVoices};

    #[test]
    fn test_mimic_instruction_depends_on_examples() {
        assert!(mimic_instruction(true).contains("MIMIC THE PATTERNS"));
        assert!(mimic_instruction(false).contains("MIMIC THE DIALECT"));
    }

    #[test]
    fn test_speaker_desc_male_presenting_formal() {
        let desc = speaker_desc(
            &Dialect::SpanishMexican,
            &Formality::Formal,
            &Gender::MalePresenting,
        );
        assert!(desc.contains("male-presenting"));
        assert!(desc.contains("Mexican Spanish"));
        assert!(desc.contains("professional, polite manner"));
    }

    #[test]
    fn test_speaker_desc_female_presenting_informal() {
        let desc = speaker_desc(
            &Dialect::SpanishArgentinian,
            &Formality::Informal,
            &Gender::FemalePresenting,
        );
        assert!(desc.contains("female-presenting"));
        assert!(desc.contains("Argentinian Spanish"));
        assert!(desc.contains("conversationally"));
    }

    #[test]
    fn test_speaker_desc_includes_gender_in_all_formalities() {
        let formalities = vec![
            Formality::Formal,
            Formality::ProfessionalCasual,
            Formality::Informal,
            Formality::Slang,
        ];
        for formality in formalities {
            let desc_male = speaker_desc(
                &Dialect::ArabicEgyptian,
                &formality,
                &Gender::MalePresenting,
            );
            let desc_female = speaker_desc(
                &Dialect::ArabicEgyptian,
                &formality,
                &Gender::FemalePresenting,
            );
            assert!(desc_male.contains("male-presenting"));
            assert!(desc_female.contains("female-presenting"));
        }
    }

    #[test]
    fn test_voice_gender_is_the_running_providers_voice_gender() {
        let voice = |name: &str, gender| {
            Some(ConfiguredVoice {
                name: name.into(),
                gender,
            })
        };
        let voices = TtsVoices::from([(
            Dialect::SpanishArgentinian,
            DialectVoices {
                elevenlabs: voice("el-voice", Gender::MalePresenting),
                azure: voice("az-voice", Gender::FemalePresenting),
            },
        )]);
        let gender = |provider| voice_gender(Dialect::SpanishArgentinian, &voices, provider);
        assert_eq!(
            gender(Some(TTSProviderType::ElevenLabs)),
            Gender::MalePresenting
        );
        assert_eq!(
            gender(Some(TTSProviderType::Azure)),
            Gender::FemalePresenting
        );
    }
}
