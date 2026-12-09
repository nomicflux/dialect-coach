use super::ruby_text::render_text_with_ruby;
use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::models::dialect::dialect_features;
use dialect_coach_shared::models::{
    ArabicScript, ChineseCharacters, Dialect, LanguageOption, Message, PersianScript, ThaiScript,
};
use std::rc::Rc;
use uuid::Uuid;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct MessageBubbleProps {
    pub message: Message,
    pub voices: Rc<TtsVoices>,
    pub is_own_message: bool,
    #[prop_or_default]
    pub on_replay: Option<Callback<Message>>,
    #[prop_or_default]
    pub on_delete: Option<Callback<Uuid>>,
    #[prop_or_default]
    pub on_create_branch: Option<Callback<Uuid>>,
    #[prop_or(false)]
    pub has_child_branches: bool,
    #[prop_or_default]
    pub on_explain: Option<Callback<Uuid>>,
    #[prop_or_default]
    pub language_option: Option<LanguageOption>,
    #[prop_or(false)]
    pub is_explain_loading: bool,
}

fn render_delete_button(on_delete: &Option<Callback<Uuid>>, msg_id: Uuid) -> Html {
    if let Some(callback) = on_delete {
        let cb = callback.clone();
        let onclick = Callback::from(move |_| cb.emit(msg_id));
        html! {
            <button class="message-delete-button" {onclick} title="Delete message">{"×"}</button>
        }
    } else {
        html! {}
    }
}

fn render_replay_button(
    on_replay: &Option<Callback<Message>>,
    msg: &Message,
    voices: &TtsVoices,
) -> Html {
    if let Some(callback) = on_replay {
        let dialect = msg.metadata.dialect;
        if !dialect_features(dialect, voices).has_tts() {
            return html! {};
        }
        let cb = callback.clone();
        let m = msg.clone();
        let onclick = Callback::from(move |_| cb.emit(m.clone()));
        html! {
            <button class="replay-button" {onclick} title="Replay audio">{"🔊"}</button>
        }
    } else {
        html! {}
    }
}

fn get_css_classes(is_own: bool) -> (&'static str, &'static str) {
    if is_own {
        ("message message--user", "bubble bubble--user")
    } else {
        ("message message--bot", "bubble bubble--bot")
    }
}

fn language_code(dialect: Dialect, option: &Option<LanguageOption>) -> &'static str {
    match option {
        Some(LanguageOption::Mandarin(_, ChineseCharacters::Simplified)) => "zh-Hans",
        Some(LanguageOption::Mandarin(_, ChineseCharacters::Traditional)) => "zh-Hant",
        _ => dialect.lang_code(),
    }
}

pub(super) fn font_class(lang_option: &Option<LanguageOption>) -> &'static str {
    match lang_option {
        Some(LanguageOption::Arabic(script)) => arabic_font_class(*script),
        Some(LanguageOption::Persian(script)) => persian_font_class(*script),
        Some(LanguageOption::Thai(ThaiScript::TaiTham)) => "tai-tham",
        _ => "",
    }
}

fn arabic_font_class(script: ArabicScript) -> &'static str {
    match script {
        ArabicScript::Naskh => "arabic-naskh",
        ArabicScript::Ruqa => "arabic-ruqa",
        ArabicScript::Latin => "arabic-latin",
        ArabicScript::FullyVoweled => "arabic-naskh",
    }
}

fn persian_font_class(script: PersianScript) -> &'static str {
    match script {
        PersianScript::Naskh | PersianScript::FullyVoweled => "arabic-naskh",
        PersianScript::Nastaliq => "persian-nastaliq",
        PersianScript::Latin => "arabic-latin",
    }
}

fn render_action_buttons(
    on_explain: &Option<Callback<Uuid>>,
    msg_id: Uuid,
    is_explain_loading: bool,
) -> Html {
    if on_explain.is_none() {
        return html! {};
    }

    html! {
        <div class="message-actions">
            {render_explain_button(on_explain, msg_id, is_explain_loading)}
        </div>
    }
}

fn render_explain_button(
    on_explain: &Option<Callback<Uuid>>,
    msg_id: Uuid,
    is_loading: bool,
) -> Html {
    if let Some(callback) = on_explain {
        let cb = callback.clone();
        let onclick = Callback::from(move |_| cb.emit(msg_id));
        let button_text = if is_loading {
            "Explaining..."
        } else {
            "Explain"
        };
        html! {
            <button class="action-button explain-button" {onclick} disabled={is_loading}>{button_text}</button>
        }
    } else {
        html! {}
    }
}

fn render_bot_header(props: &MessageBubbleProps) -> Html {
    if props.is_own_message {
        return html! {};
    }
    html! { <div class="message-header">{render_replay_button(&props.on_replay, &props.message, &props.voices)}</div> }
}

fn render_bubble(props: &MessageBubbleProps, bubble_class: &str) -> Html {
    let lang = language_code(props.message.metadata.dialect, &props.language_option);
    html! {
        <div class={bubble_class.to_string()}>
            {render_delete_button(&props.on_delete, props.message.id)}
            {render_bot_header(props)}
            <div class={classes!("message-content", font_class(&props.language_option))} {lang} data-message-id={props.message.id.to_string()}>
                {render_text_with_ruby(&props.message.get_content())}
            </div>
            {if props.message.is_agent() { render_action_buttons(&props.on_explain, props.message.id, props.is_explain_loading) } else { html! {} }}
            <div class="message-time">{props.message.metadata.timestamp.format("%H:%M").to_string()}</div>
        </div>
    }
}

#[function_component(MessageBubble)]
pub fn message_bubble(props: &MessageBubbleProps) -> Html {
    let (msg_class, bubble_class) = get_css_classes(props.is_own_message);
    let wrapper_class = if props.is_own_message {
        "message-wrapper message-wrapper--user"
    } else {
        "message-wrapper message-wrapper--agent"
    };
    html! {
        <div class={wrapper_class} style="position: relative; width: 100%;">
            <div class={msg_class}>
                {render_bubble(props, bubble_class)}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::models::JapaneseScript;

    #[test]
    fn font_class_maps_every_arabic_script() {
        let class = |script| font_class(&Some(LanguageOption::Arabic(script)));
        assert_eq!(class(ArabicScript::Naskh), "arabic-naskh");
        assert_eq!(class(ArabicScript::Ruqa), "arabic-ruqa");
        assert_eq!(class(ArabicScript::Latin), "arabic-latin");
        assert_eq!(class(ArabicScript::FullyVoweled), "arabic-naskh");
    }

    #[test]
    fn font_class_maps_every_persian_script() {
        let class = |script| font_class(&Some(LanguageOption::Persian(script)));
        assert_eq!(class(PersianScript::Naskh), "arabic-naskh");
        assert_eq!(class(PersianScript::Nastaliq), "persian-nastaliq");
        assert_eq!(class(PersianScript::Latin), "arabic-latin");
        assert_eq!(class(PersianScript::FullyVoweled), "arabic-naskh");
    }

    #[test]
    fn font_class_uses_tai_tham_font_only_for_tai_tham() {
        let class = |script| font_class(&Some(LanguageOption::Thai(script)));
        assert_eq!(class(ThaiScript::TaiTham), "tai-tham");
        assert_eq!(class(ThaiScript::Thai), "");
        assert_eq!(class(ThaiScript::Rtgs), "");
    }

    #[test]
    fn language_code_is_the_dialect_lang_code() {
        for dialect in Dialect::all() {
            assert_eq!(language_code(dialect, &None), dialect.lang_code());
        }
        assert_eq!(language_code(Dialect::PersianTajik, &None), "tg");
        assert_eq!(language_code(Dialect::PersianTehrani, &None), "fa");
        assert_eq!(language_code(Dialect::SwahiliNairobi, &None), "sw");
        assert_eq!(language_code(Dialect::SpanishMexican, &None), "es");
    }

    #[test]
    fn mandarin_language_code_follows_characters() {
        use dialect_coach_shared::models::MandarinScript;
        for (characters, expected) in [
            (ChineseCharacters::Simplified, "zh-Hans"),
            (ChineseCharacters::Traditional, "zh-Hant"),
        ] {
            let option = Some(LanguageOption::Mandarin(MandarinScript::Hanzi, characters));
            assert_eq!(language_code(Dialect::MandarinTaiwanese, &option), expected);
        }
    }

    #[test]
    fn font_class_is_empty_for_other_options_and_none() {
        let japanese = Some(LanguageOption::Japanese(JapaneseScript::Kanji));
        assert_eq!(font_class(&japanese), "");
        assert_eq!(font_class(&Some(LanguageOption::TajikCyrillic)), "");
        assert_eq!(font_class(&None), "");
    }
}
