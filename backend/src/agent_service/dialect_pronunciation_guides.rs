use dialect_coach_shared::{Dialect, Language};

const MEXICAN_SPANISH_GUIDE: &str = r#"
- /s/ fully retained in all positions (key distinguishing feature)
- /x/ as strong velar [x] (not glottal [h]): "mejor" = [meˈxoɾ]
- Trill /r/ → assibilated [ʐ], especially word-initially
- /tl/ cluster as single onset (Nahuatl substrate)
- Unstressed vowel reduction/devoicing near /s/: "trastes" → [ˈtɾasts]
- Word-final /n/ stays alveolar [n]
"#;

const ARGENTINIAN_SPANISH_GUIDE: &str = r#"
- Sheísmo: /ʝ/ → [ʃ]: "calle" = [ˈkaʃe], "yo" = [ʃo]
- /s/ → [h] before consonants: "esto" → [ˈehto]
- Word-final /ɾ/ frequently deleted: "comer" → [koˈme]
- Intervocalic /d/ deletion in -ado: "cansado" → [kanˈsao]
- Italian-substrate intonation: rising-falling pitch contours
- Voseo verb forms shift stress: "tenés" [teˈneh]
"#;

const CUBAN_SPANISH_GUIDE: &str = r#"
- /s/ → [h] or ∅ everywhere: "estos" → [ˈehtoh] or [ˈetoh]
- Lambdacism: /ɾ/ → [l]: "puerto" → [ˈpwelto], "amor" → [aˈmol]
- Liquid gemination: "pulpo" → [ˈpuppo], "caldo" → [ˈkaddo]
- /x/ → [h]: "gente" = [ˈhente]
- Final /n/ → [ŋ]: "pan" → [paŋ]
- Intervocalic /d/ deletion: "nada" → [ˈnaa]
"#;

const COLOMBIAN_SPANISH_GUIDE: &str = r#"
- Conservative: consonants fully articulated
- /s/ fully retained in all positions (highland conservative)
- /x/ → [h] (glottal, lighter than Mexican velar [x])
- /b d ɡ/ after ANY consonant → full plosives (distinctive)
- Intervocalic /b d ɡ/ may elide: "Bogota" → [bo.oˈta]
- Clean, crisp vowel articulation; no reduction
- Word-final /n/ stays alveolar [n]
"#;

const QUEBEC_FRENCH_GUIDE: &str = r#"
- Affrication: /t/ → [t͡s] before /i y/: "tu" → [t͡sy], "petit" → [pət͡si]
- Affrication: /d/ → [d͡z] before /i y/: "dis" → [d͡zi], "du" → [d͡zy]
- High vowel laxing in closed syllables: /i/ → [ɪ], /y/ → [ʏ], /u/ → [ʊ]
- Diphthongization of long vowels: /ɛː/ → [aɪ̯], /oː/ → [oʊ̯]
- Nasal vowels differ from Parisian: diphthongized
- Final cluster simplification: "table" → [tab], "quatre" → [kat]
- Schwa contractions: "je suis" → "chu" [ʃy]
"#;

const AFRICAN_FRENCH_GUIDE: &str = r#"
- /ʁ/ → [r] alveolar trill or [ɾ] tap (not uvular)
- Front rounded vowel derounding: /y/ → [i], /ø/ → [e], /œ/ → [ɛ]
- Nasal vowel simplification: /ɑ̃/ → [a]
- Mid-vowel mergers: /e/~/ɛ/ and /o/~/ɔ/ may merge
- Fewer vowel contrasts than Metropolitan French
- Syllable-timed, even stress distribution
"#;

const EGYPTIAN_ARABIC_GUIDE: &str = r#"
- /q/ (qaf) → [ʔ] glottal stop: "qalb" → [ʔalb]
- /dʒ/ (jim) → [ɡ] voiced velar stop: "jabal" → [ɡæbæl] (most distinctive feature)
- /θ/ → [s]: "thalatha" → [salaːsa]
- /ð/ → [z]: "dhahab" → [zahab]
- Short /a/ splits: [æ] default, [ɑ] near emphatics (spreads through word)
- Diphthongs monophthongize: /aj/ → [eː], /aw/ → [oː]: "bayt" → [beːt]
"#;

const LEVANTINE_ARABIC_GUIDE: &str = r#"
- /q/ → [ʔ] (urban): "qaal" → [ʔaːl]
- /dʒ/ → [ʒ] voiced postalveolar fricative: "jamiil" → [ʒamiːl]
- /θ/ → [t] or [s]: "thalatha" → [tlaːte]
- /ð/ → [d] or [z]: "haadha" → [haːda]
- Imala: /aː/ → [eː] in front environments: "kitaab" → [kteːb]
- Word-final ta marbuta raised: /a/ → [e] or [i]: "madrasa" → [madrase]
- Consonant clusters allowed word-initially: [ktaːb], [tneːn]
"#;

const GULF_ARABIC_GUIDE: &str = r#"
- /q/ → [ɡ] voiced velar stop: "qaal" → [ɡaːl]
- /dʒ/ → [j] palatal approximant (Emirati): "jadiid" → [jadiːd]
- /k/ → [tʃ] before front vowels (kashkasha): "kiif" → [tʃiːf]
- /θ ð ðˤ/ generally RETAINED (more conservative than Egyptian/Levantine)
- Short vowel reduction: all may reduce to [ə] unstressed
- Emphasis spreading: [a] → [ɑ] → [ɒ] near emphatics
"#;

const TOKYO_JAPANESE_GUIDE: &str = r#"
- High vowel devoicing (MAJOR feature): /i ɯ/ devoice between voiceless consonants
  - "suki" → [sɯ̥ki], "desu" → [desɯ̥] or [des]
- /h/ → [ç] before /i/, → [ɸ] before /u/
- /s/ → [ɕ] before /i/, /t/ → [tɕ] before /i/, → [ts] before /u/
- Geminate consonants contrastive: "kite" vs "kitte"
- Tokyo pitch accent: downstep-only system, LH start pattern
"#;

const KANSAI_JAPANESE_GUIDE: &str = r#"
- Vowel devoicing RARE (key difference from Tokyo): full vowels preserved
  - Tokyo [des] vs Kansai [desɯ]
- Geminate → long vowel in verb past tense: "itta" → "yuːta", "katta" → "koːta"
- Monomoraic noun lengthening: /ki/ → [kiː], /me/ → [meː]
- Two-register pitch accent (H-group and L-group): more patterns than Tokyo
- Common word pitch differs: "ame" (rain) Tokyo LH, Kansai HL
"#;

const ISTANBUL_TURKISH_GUIDE: &str = r#"
- ğ word-finally and before consonants lengthens the preceding vowel
- 1sg future -AcAğIm → -AcAm / -IcAm: "gideceğim" → "gidecem", "yapacağım" → "yapıcam"
- Progressive -iyor drops its r: "korkuyor" → "korkuyo", "yapıyorum" → "yapıyom"
- bir → bi: "bi gün"
"#;

const CYPRIOT_TURKISH_GUIDE: &str = r#"
- 2sg future -AcAksIn → -AcAn / -AcAŋ: "gideceksin" → "gidecen"
- The velar nasal [ŋ] is kept
- Voiceless ç, k, t are often voiced to c, g, d
- Questions are formed without the suffix mi: "Gideceñ okula?"
"#;

const JAKARTA_INDONESIAN_GUIDE: &str = r#"
- -kan → -in: "dibilangin"
- meN- → bare nasal: "tulis" → "nulis"
- a → e in final closed syllables: "benar" → "bener", "pintar" → "pinter"
- sudah → udah, saja → aja; tidak → enggak / nggak, alongside tidak
- Word-final k is a glottal stop for many speakers, an unreleased [k] for others
"#;

const JOHOR_RIAU_MALAY_GUIDE: &str = r#"
- Word-final -a → [ə]: "saya" → "saye"
- Word-final -r omitted: "pasar" → "pasa"
- In informal registers: tidak → tak, hendak → nak, dekat → kat, sahaja → ja (informal spelling "jer"), sudah → dah, particle lah
"#;

const NAIROBI_KISWAHILI_GUIDE: &str = r#"
- dh → d or z, th → t or s, gh → implosive g, kh → h, as in Nairobi slang (Sheng) and other non-standard dialects
"#;

const ZANZIBAR_KISWAHILI_GUIDE: &str = r#"
- Standard Kiswahili, which is based on Kiunguja: stress on the penultimate syllable
- ng' = [ŋ]
"#;

const EUROPEAN_PORTUGUESE_GUIDE: &str = r#"
- Unstressed /a e o/ are raised to [ɐ ɨ u], while /ɛ ɔ/ stay; [ɨ] is often dropped: "presidente" = [pɾɨziˈðẽtɨ]
- Word-initial unstressed e is often [i]: "energia" → [inɨɾˈʒiɐ]
- Syllable-final s is postalveolar: [ʃ] before voiceless consonants and word-finally, [ʒ] before voiced ones: "pasto" = [ˈpaʃtu]
- t and d do not affricate: "presidente" ends in [tɨ]
- /l/ is velarized [ɫ] in every position, even before front vowels
- In northern and central Portugal, /b d ɡ/ become [β ð ɣ], except word-initially and after nasal vowels
- In Greater Lisbon, ei is [ɐj] ("roupeiro" → [ʁoˈpɐjɾu]), and e before palatals may centralize ("vejo" → [ˈvɐ(j)ʒu])
- rr and word-initial r are typically uvular [ʁ]; the alveolar trill [r] remains common in some dialects
- Nasal diphthongs: "mãe" [ˈmɐ̃j̃], "pão" [ˈpɐ̃w̃], "põe" [ˈpõj̃]; in Greater Lisbon [ẽj̃] has merged with [ɐ̃j̃]
"#;

const BRAZILIAN_PORTUGUESE_GUIDE: &str = r#"
- In most dialects, t and d → [tʃ dʒ] before [i] and [ĩ], including a final unstressed e: "presidente" = [pɾeziˈdẽtʃi]; also "tio"
- Unstressed /a e o/ before the final syllable stay full; final syllables have only [ɐ i u]
- In most dialects, syllable-final /l/ → [w]; the far south keeps [l]
- Syllable-final r is a voiceless fricative ([h]/[x]) in many dialects (Brasília, Minas Gerais, the North and Northeast), and is often dropped in infinitives; rural "caipira" speech in São Paulo uses an approximant [ɻ]
- An epenthetic [i] sometimes appears between consonants in learned words and borrowings: "adverso" → [adʒiˈvɛʁsu]
- Rio de Janeiro makes syllable-final s postalveolar before consonants; dialects without that keep [s]: "paz" = [pa(j)s] (Rio [pa(j)ʃ]), with an optional [j] glide
- Vowels nasalize before a nasal consonant in the next syllable: "soma" [ˈsõmɐ]; nasal palatal: "ninho" [ˈnĩj̃u]
"#;

const TAJIK_GUIDE: &str = r#"
- Keep қ /q/, ғ /ʁ/ and ӯ /ɵ̞/ distinct
- Colloquial speech contracts the written forms
- Object marker -ро → -(р)а: "tu-ra didam"
"#;

pub fn build_dialect_pronunciation_guide(dialect: Dialect) -> &'static str {
    match dialect.language() {
        Language::Spanish => spanish_guide(dialect),
        Language::Arabic => arabic_guide(dialect),
        Language::French => french_guide(dialect),
        Language::English => "",
        Language::Japanese => japanese_guide(dialect),
        Language::Malay => malay_guide(dialect),
        Language::Turkish => turkish_guide(dialect),
        Language::Swahili => swahili_guide(dialect),
        Language::Persian => persian_guide(dialect),
        Language::Mandarin => "",
        Language::Portuguese => portuguese_guide(dialect),
        Language::Zulu | Language::Xhosa | Language::Vietnamese | Language::Thai => "",
    }
}

fn spanish_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::SpanishMexican => MEXICAN_SPANISH_GUIDE,
        Dialect::SpanishArgentinian => ARGENTINIAN_SPANISH_GUIDE,
        Dialect::SpanishCuban => CUBAN_SPANISH_GUIDE,
        Dialect::SpanishColombian => COLOMBIAN_SPANISH_GUIDE,
        _ => "",
    }
}

fn arabic_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::ArabicEgyptian => EGYPTIAN_ARABIC_GUIDE,
        Dialect::ArabicLevantine => LEVANTINE_ARABIC_GUIDE,
        Dialect::ArabicGulf => GULF_ARABIC_GUIDE,
        _ => "",
    }
}

fn french_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::FrenchQuebecois => QUEBEC_FRENCH_GUIDE,
        Dialect::FrenchAfrican => AFRICAN_FRENCH_GUIDE,
        _ => "",
    }
}

fn japanese_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::JapaneseTokyo => TOKYO_JAPANESE_GUIDE,
        Dialect::JapaneseKansai => KANSAI_JAPANESE_GUIDE,
        _ => "",
    }
}

fn malay_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::MalayJakarta => JAKARTA_INDONESIAN_GUIDE,
        Dialect::MalayJohorRiau => JOHOR_RIAU_MALAY_GUIDE,
        _ => "",
    }
}

fn turkish_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::TurkishIstanbul => ISTANBUL_TURKISH_GUIDE,
        Dialect::TurkishCypriot => CYPRIOT_TURKISH_GUIDE,
        _ => "",
    }
}

fn swahili_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::SwahiliNairobi => NAIROBI_KISWAHILI_GUIDE,
        Dialect::SwahiliKiunguja => ZANZIBAR_KISWAHILI_GUIDE,
        _ => "",
    }
}

fn portuguese_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::PortugueseEuropean => EUROPEAN_PORTUGUESE_GUIDE,
        Dialect::PortugueseBrazilian => BRAZILIAN_PORTUGUESE_GUIDE,
        _ => "",
    }
}

fn persian_guide(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::PersianTajik => TAJIK_GUIDE,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_guide_mexican() {
        let guide = build_dialect_pronunciation_guide(Dialect::SpanishMexican);
        assert!(!guide.is_empty());
        assert!(guide.contains("/s/ fully retained"));
    }

    #[test]
    fn test_guide_argentinian() {
        let guide = build_dialect_pronunciation_guide(Dialect::SpanishArgentinian);
        assert!(!guide.is_empty());
        assert!(guide.contains("ʃ"));
    }

    #[test]
    fn test_guide_cuban() {
        let guide = build_dialect_pronunciation_guide(Dialect::SpanishCuban);
        assert!(!guide.is_empty());
        assert!(guide.contains("Lambdacism"));
    }

    #[test]
    fn test_guide_colombian() {
        let guide = build_dialect_pronunciation_guide(Dialect::SpanishColombian);
        assert!(!guide.is_empty());
        assert!(guide.contains("conservative"));
    }

    #[test]
    fn test_guide_quebec() {
        let guide = build_dialect_pronunciation_guide(Dialect::FrenchQuebecois);
        assert!(!guide.is_empty());
        assert!(guide.contains("Affrication"));
    }

    #[test]
    fn test_guide_african() {
        let guide = build_dialect_pronunciation_guide(Dialect::FrenchAfrican);
        assert!(!guide.is_empty());
        assert!(guide.contains("alveolar"));
    }

    #[test]
    fn test_guide_no_guide_dialect() {
        let guide = build_dialect_pronunciation_guide(Dialect::SpanishCastilian);
        assert!(guide.is_empty());
    }

    #[test]
    fn test_guide_egyptian() {
        let guide = build_dialect_pronunciation_guide(Dialect::ArabicEgyptian);
        assert!(!guide.is_empty());
        assert!(guide.contains("glottal stop"));
    }

    #[test]
    fn test_guide_levantine() {
        let guide = build_dialect_pronunciation_guide(Dialect::ArabicLevantine);
        assert!(!guide.is_empty());
        assert!(guide.contains("ʒ"));
    }

    #[test]
    fn test_guide_gulf() {
        let guide = build_dialect_pronunciation_guide(Dialect::ArabicGulf);
        assert!(!guide.is_empty());
        assert!(guide.contains("kashkasha"));
    }

    #[test]
    fn test_guide_tokyo() {
        let guide = build_dialect_pronunciation_guide(Dialect::JapaneseTokyo);
        assert!(!guide.is_empty());
        assert!(guide.contains("devoicing"));
    }

    #[test]
    fn test_guide_kansai() {
        let guide = build_dialect_pronunciation_guide(Dialect::JapaneseKansai);
        assert!(!guide.is_empty());
        assert!(guide.contains("devoicing RARE"));
    }

    #[test]
    fn test_guide_istanbul_turkish() {
        let guide = build_dialect_pronunciation_guide(Dialect::TurkishIstanbul);
        assert!(!guide.is_empty());
        assert!(guide.contains("gidecem"));
    }

    #[test]
    fn test_guide_cypriot_turkish() {
        let guide = build_dialect_pronunciation_guide(Dialect::TurkishCypriot);
        assert!(!guide.is_empty());
        assert!(guide.contains("gidecen"));
    }

    #[test]
    fn test_guide_jakarta_indonesian() {
        let guide = build_dialect_pronunciation_guide(Dialect::MalayJakarta);
        assert!(!guide.is_empty());
        assert!(guide.contains("nulis"));
    }

    #[test]
    fn test_guide_johor_riau_malay() {
        let guide = build_dialect_pronunciation_guide(Dialect::MalayJohorRiau);
        assert!(!guide.is_empty());
        assert!(guide.contains("pasa"));
    }

    #[test]
    fn test_guide_nairobi_kiswahili() {
        let guide = build_dialect_pronunciation_guide(Dialect::SwahiliNairobi);
        assert!(!guide.is_empty());
        assert!(guide.contains("implosive"));
    }

    #[test]
    fn test_guide_zanzibar_kiswahili() {
        let guide = build_dialect_pronunciation_guide(Dialect::SwahiliKiunguja);
        assert!(!guide.is_empty());
        assert!(guide.contains("penultimate"));
    }

    #[test]
    fn test_guide_tajik() {
        let guide = build_dialect_pronunciation_guide(Dialect::PersianTajik);
        assert!(!guide.is_empty());
        assert!(guide.contains("tu-ra didam"));
    }

    #[test]
    fn test_guide_european_portuguese() {
        let guide = build_dialect_pronunciation_guide(Dialect::PortugueseEuropean);
        assert!(!guide.is_empty());
        assert!(guide.contains("pɾɨziˈðẽtɨ"));
    }

    #[test]
    fn test_guide_brazilian_portuguese() {
        let guide = build_dialect_pronunciation_guide(Dialect::PortugueseBrazilian);
        assert!(!guide.is_empty());
        assert!(guide.contains("pɾeziˈdẽtʃi"));
    }
}
