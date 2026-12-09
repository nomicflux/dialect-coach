use crate::app::app_callbacks::on_create_user_click;
use crate::app::app_state::{AppState, SessionState, UIState};
use dialect_coach_shared::models::{
    CefrLevel, Dialect, InitialUserSettings, Language, LanguageLevel, UserGender, is_experimental,
};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct UserCreationProps {
    pub app_state: UseReducerHandle<AppState>,
    pub ui_state: UseReducerHandle<UIState>,
    pub session: UseReducerHandle<SessionState>,
}

#[derive(Clone)]
struct FormState {
    username: UseStateHandle<String>,
    email: UseStateHandle<String>,
    invite_code: UseStateHandle<String>,
    password: UseStateHandle<String>,
    password_confirm: UseStateHandle<String>,
    // Visibility toggles
    show_password: UseStateHandle<bool>,
    show_invite_code: UseStateHandle<bool>,
    // State for filtering
    show_experimental: UseStateHandle<bool>,
    // Selection state
    selected_language: UseStateHandle<Option<Language>>,
    selected_dialect: UseStateHandle<Option<Dialect>>,
    selected_level: UseStateHandle<LanguageLevel>,
    selected_gender: UseStateHandle<UserGender>,
}

#[hook]
fn use_form_state() -> FormState {
    FormState {
        username: use_state(String::new),
        email: use_state(String::new),
        invite_code: use_state(String::new),
        password: use_state(String::new),
        password_confirm: use_state(String::new),
        show_password: use_state(|| false),
        show_invite_code: use_state(|| false),
        show_experimental: use_state(|| false),
        selected_language: use_state(|| None),
        selected_dialect: use_state(|| None),
        selected_level: use_state(|| LanguageLevel::Cefr(CefrLevel::B1)),
        selected_gender: use_state(|| UserGender::NonBinary),
    }
}

fn language_from_name(name: &str) -> Option<Language> {
    Language::all().into_iter().find(|l| l.name() == name)
}

fn has_stable_dialect(language: Language) -> bool {
    // Check if language has ANY non-experimental dialects
    Dialect::all_dialects_for_language(language)
        .into_iter()
        .any(|d| !is_experimental(d))
}

// Derived data
fn visible_languages(show_experimental: bool) -> Vec<Language> {
    Language::all()
        .into_iter()
        .filter(|&l| show_experimental || has_stable_dialect(l))
        .collect()
}

fn visible_dialects(language: Option<Language>, show_experimental: bool) -> Vec<Dialect> {
    language
        .map(Dialect::all_dialects_for_language)
        .unwrap_or_default()
        .into_iter()
        .filter(|&d| show_experimental || !is_experimental(d))
        .collect()
}

fn passwords_mismatch(password: &str, confirm: &str) -> bool {
    !password.is_empty() && !confirm.is_empty() && password != confirm
}

fn submit_hint(password: &str, confirm: &str) -> &'static str {
    if passwords_mismatch(password, confirm) {
        "Passwords must match."
    } else {
        "Please fill in all fields to continue."
    }
}

fn gender_from_value(value: &str) -> Option<UserGender> {
    match value {
        "male" => Some(UserGender::Male),
        "female" => Some(UserGender::Female),
        "nonbinary" => Some(UserGender::NonBinary),
        _ => None,
    }
}

// Handlers
fn on_text_input(state: &UseStateHandle<String>) -> Callback<InputEvent> {
    let state = state.clone();
    Callback::from(move |e: InputEvent| {
        if let Some(input) = e.target_dyn_into::<web_sys::HtmlInputElement>() {
            state.set(input.value());
        }
    })
}

fn toggle_callback(state: &UseStateHandle<bool>) -> Callback<MouseEvent> {
    let state = state.clone();
    Callback::from(move |e: MouseEvent| {
        e.prevent_default();
        state.set(!*state);
    })
}

fn on_toggle_experimental(form: &FormState) -> Callback<MouseEvent> {
    let show_experimental = form.show_experimental.clone();
    let selected_dialect = form.selected_dialect.clone();
    Callback::from(move |_| {
        let new_val = !*show_experimental;
        show_experimental.set(new_val);
        if !new_val
            && let Some(d) = *selected_dialect
            && is_experimental(d)
        {
            selected_dialect.set(None);
        }
    })
}

fn on_language_select(form: &FormState) -> Callback<Event> {
    let form = form.clone();
    Callback::from(move |e: Event| {
        if let Some(select) = e.target_dyn_into::<web_sys::HtmlSelectElement>() {
            let language = language_from_name(&select.value());
            if let Some(new_lang) = language {
                form.selected_level
                    .set(form.selected_level.convert_for_language(new_lang));
            }
            form.selected_language.set(language);
            form.selected_dialect.set(None);
        }
    })
}

fn on_dialect_select(form: &FormState) -> Callback<Event> {
    let selected_dialect = form.selected_dialect.clone();
    Callback::from(move |e: Event| {
        if let Some(select) = e.target_dyn_into::<web_sys::HtmlSelectElement>() {
            selected_dialect.set(Dialect::from_id(&select.value()));
        }
    })
}

fn on_level_select(form: &FormState) -> Callback<Event> {
    let selected_level = form.selected_level.clone();
    Callback::from(move |e: Event| {
        if let Some(select) = e.target_dyn_into::<web_sys::HtmlSelectElement>()
            && let Some(level) = LanguageLevel::from_id(&select.value())
        {
            selected_level.set(level);
        }
    })
}

fn on_gender_select(form: &FormState) -> Callback<Event> {
    let selected_gender = form.selected_gender.clone();
    Callback::from(move |e: Event| {
        if let Some(select) = e.target_dyn_into::<web_sys::HtmlSelectElement>()
            && let Some(gender) = gender_from_value(&select.value())
        {
            selected_gender.set(gender);
        }
    })
}

struct Registration {
    username: String,
    email: String,
    password: String,
    password_confirm: String,
    invite_code: String,
    language: Option<Language>,
    dialect: Option<Dialect>,
    level: LanguageLevel,
    gender: UserGender,
    show_experimental: bool,
}

impl FormState {
    fn registration(&self) -> Registration {
        Registration {
            username: (*self.username).clone(),
            email: (*self.email).clone(),
            password: (*self.password).clone(),
            password_confirm: (*self.password_confirm).clone(),
            invite_code: (*self.invite_code).clone(),
            language: *self.selected_language,
            dialect: *self.selected_dialect,
            level: *self.selected_level,
            gender: *self.selected_gender,
            show_experimental: *self.show_experimental,
        }
    }
}

fn can_submit(registration: &Registration) -> bool {
    let required = [
        &registration.username,
        &registration.email,
        &registration.password,
        &registration.invite_code,
    ];
    required.iter().all(|field| !field.is_empty())
        && registration.password == registration.password_confirm
        && registration.language.is_some()
        && registration.dialect.is_some()
}

fn initial_settings(registration: &Registration) -> Option<InitialUserSettings> {
    Some(InitialUserSettings {
        language: registration.language?,
        dialect: registration.dialect?,
        level: registration.level,
        gender: registration.gender,
        show_experimental_dialects: registration.show_experimental,
    })
}

fn credentials(registration: &Registration) -> (String, String, String, String) {
    (
        registration.username.clone(),
        registration.email.clone(),
        registration.password.clone(),
        registration.invite_code.clone(),
    )
}

fn submit_callback(props: &UserCreationProps, form: &FormState) -> Callback<MouseEvent> {
    let create_user = on_create_user_click(
        props.app_state.clone(),
        props.ui_state.clone(),
        props.session.clone(),
    );
    let form = form.clone();
    Callback::from(move |_| {
        let registration = form.registration();
        if let Some(settings) = initial_settings(&registration) {
            let (username, email, password, invite_code) = credentials(&registration);
            create_user.emit((username, email, password, invite_code, Some(settings)));
        }
    })
}

fn dialect_prompt(language: Option<Language>) -> &'static str {
    if language.is_none() {
        "Select a language first"
    } else {
        "Select Dialect"
    }
}

// SVG Icons
fn eye_icon() -> Html {
    html! {
        <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"></path>
            <circle cx="12" cy="12" r="3"></circle>
        </svg>
    }
}

fn eye_off_icon() -> Html {
    html! {
        <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"></path>
            <line x1="1" y1="1" x2="23" y2="23"></line>
        </svg>
    }
}

fn visibility_icon(visible: bool) -> Html {
    if visible { eye_off_icon() } else { eye_icon() }
}

fn render_plain_input(
    state: &UseStateHandle<String>,
    input_type: &'static str,
    placeholder: &'static str,
) -> Html {
    html! {
        <div class="form-group">
            <input class="input-field" type={input_type} {placeholder} value={(**state).clone()} oninput={on_text_input(state)} />
        </div>
    }
}

fn render_secret_input(
    state: &UseStateHandle<String>,
    visible: bool,
    placeholder: &'static str,
    on_toggle: Callback<MouseEvent>,
) -> Html {
    let input_type = if visible { "text" } else { "password" };
    html! {
        <div class="input-wrapper">
            <input class="input-field" type={input_type} {placeholder} value={(**state).clone()} oninput={on_text_input(state)} />
            <button class="toggle-visibility-btn" onclick={on_toggle}>{visibility_icon(visible)}</button>
        </div>
    }
}

fn render_password(form: &FormState) -> Html {
    let toggle = toggle_callback(&form.show_password);
    let input = render_secret_input(&form.password, *form.show_password, "Password", toggle);
    html! { <div class="form-group">{input}</div> }
}

// Shared toggle with main password for UX simplicity or independent?
// Usually shared or independent. Let's make it follow the main toggle for now,
// or we can add another toggle.
// The request said "Fields should have option to show content".
// Let's reuse the same toggle button logic for simplicity of UI density.
fn render_password_confirm(form: &FormState) -> Html {
    let toggle = toggle_callback(&form.show_password);
    let visible = *form.show_password;
    let input = render_secret_input(&form.password_confirm, visible, "Confirm Password", toggle);
    html! {
        <div class="form-group">
            {input}
            if passwords_mismatch(&form.password, &form.password_confirm) {
                <div class="error-message" style="text-align: left; font-size: 0.8em; margin-top: 4px;">
                    {"Passwords do not match"}
                </div>
            }
        </div>
    }
}

fn render_invite_code(form: &FormState) -> Html {
    let toggle = toggle_callback(&form.show_invite_code);
    let input = render_secret_input(
        &form.invite_code,
        *form.show_invite_code,
        "Invite Code",
        toggle,
    );
    html! { <div class="form-group">{input}</div> }
}

fn render_credentials(form: &FormState) -> Html {
    html! {
        <>
            {render_plain_input(&form.username, "text", "Username")}
            {render_plain_input(&form.email, "email", "Email Address")}
            {render_password(form)}
            {render_password_confirm(form)}
            {render_invite_code(form)}
        </>
    }
}

fn render_experimental_toggle(form: &FormState) -> Html {
    html! {
        <div class="form-group">
            <label class="checkbox-group">
                <input
                    type="checkbox"
                    checked={*form.show_experimental}
                    onclick={on_toggle_experimental(form)}
                    style="opacity: 0; position: absolute;"
                />
                <div class="toggle-switch"></div>
                <span class="checkbox-label">{"Show Experimental Dialects"}</span>
            </label>
        </div>
    }
}

fn render_language_select(form: &FormState) -> Html {
    let selected = *form.selected_language;
    let languages = visible_languages(*form.show_experimental);
    html! {
        <div class="form-group">
            <div class="select-wrapper">
                <select class="select-field" onchange={on_language_select(form)}>
                    <option value="" selected={selected.is_none()} disabled=true>{"Select Language"}</option>
                    {for languages.iter().map(|lang| html! {
                        <option value={lang.name().to_string()} selected={selected == Some(*lang)}>{lang.name()}</option>
                    })}
                </select>
            </div>
        </div>
    }
}

fn render_dialect_select(form: &FormState) -> Html {
    let (language, selected) = (*form.selected_language, *form.selected_dialect);
    let dialects = visible_dialects(language, *form.show_experimental);
    let prompt = dialect_prompt(language);
    html! {
        <div class="form-group">
            <div class="select-wrapper">
                <select class="select-field" onchange={on_dialect_select(form)} disabled={language.is_none()}>
                    <option value="" selected={selected.is_none()} disabled=true>{prompt}</option>
                    {for dialects.iter().map(|d| html! {
                        <option value={d.id()} selected={selected == Some(*d)}>{d.name()}</option>
                    })}
                </select>
            </div>
        </div>
    }
}

fn render_level_options(form: &FormState) -> Html {
    let Some(language) = *form.selected_language else {
        return html! { <option value="" disabled=true selected=true>{"Select a language first"}</option> };
    };
    LanguageLevel::for_language(language)
        .into_iter()
        .map(|level| html! {
            <option value={level.id()} selected={*form.selected_level == level}>{level.name()}</option>
        })
        .collect::<Html>()
}

fn render_level_select(form: &FormState) -> Html {
    html! {
        <div class="form-group">
            <div class="select-wrapper">
                <select class="select-field" onchange={on_level_select(form)} disabled={form.selected_language.is_none()}>
                    {render_level_options(form)}
                </select>
            </div>
        </div>
    }
}

fn render_gender_select(form: &FormState) -> Html {
    html! {
        <div class="form-group">
            <div class="select-wrapper">
                <select class="select-field" onchange={on_gender_select(form)}>
                    <option value="male">{"Male"}</option>
                    <option value="female">{"Female"}</option>
                    <option value="nonbinary" selected=true>{"Non-binary"}</option>
                </select>
            </div>
        </div>
    }
}

fn render_selectors(form: &FormState) -> Html {
    html! {
        <>
            {render_experimental_toggle(form)}
            {render_language_select(form)}
            {render_dialect_select(form)}
            {render_level_select(form)}
            {render_gender_select(form)}
        </>
    }
}

fn render_submit(form: &FormState, on_submit: Callback<MouseEvent>) -> Html {
    let can_submit = can_submit(&form.registration());
    html! {
        <>
            <button class="btn btn-primary" onclick={on_submit} disabled={!can_submit}>
                {"Create Account"}
            </button>
            if !can_submit {
                <div class="error-message">{submit_hint(&form.password, &form.password_confirm)}</div>
            }
        </>
    }
}

#[function_component(UserCreation)]
pub fn user_creation(props: &UserCreationProps) -> Html {
    let form = use_form_state();
    let on_submit = submit_callback(props, &form);
    html! {
        <div class="user-creation-page">
            <div class="user-creation-card">
                <h2>{"Create Your Account"}</h2>
                <div class="user-creation-form">
                    {render_credentials(&form)}
                    {render_selectors(&form)}
                    {render_submit(&form, on_submit)}
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_from_name_maps_every_language_name() {
        for language in Language::all() {
            assert_eq!(language_from_name(language.name()), Some(language));
        }
        assert_eq!(language_from_name(""), None);
        assert_eq!(language_from_name("Klingon"), None);
    }

    #[test]
    fn visible_languages_hides_all_experimental_languages_until_toggled() {
        let stable = visible_languages(false);
        assert!(stable.contains(&Language::Spanish));
        assert!(stable.contains(&Language::Arabic));
        assert!(!stable.contains(&Language::Japanese));
        assert!(!stable.contains(&Language::Persian));
        assert!(!stable.contains(&Language::Mandarin));
        assert!(!stable.contains(&Language::Zulu));
        assert!(!stable.contains(&Language::Xhosa));
        assert!(!stable.contains(&Language::Vietnamese));
        assert!(!stable.contains(&Language::Thai));
        assert!(!stable.contains(&Language::Portuguese));
        assert_eq!(visible_languages(true), Language::all());
    }

    fn assert_experimental_only(language: Language, dialects: Vec<Dialect>) {
        assert!(visible_dialects(Some(language), false).is_empty());
        assert_eq!(visible_dialects(Some(language), true), dialects);
    }

    #[test]
    fn visible_dialects_follow_language_and_experimental_toggle() {
        for (language, dialect) in [
            (Language::Zulu, Dialect::ZuluStandard),
            (Language::Xhosa, Dialect::XhosaStandard),
        ] {
            assert_experimental_only(language, vec![dialect]);
        }
        assert!(visible_dialects(None, true).is_empty());
        let persian = Dialect::all_dialects_for_language(Language::Persian);
        assert_experimental_only(Language::Persian, persian);
        assert_eq!(
            visible_dialects(Some(Language::Spanish), false),
            vec![Dialect::SpanishArgentinian]
        );
        let mandarin = Dialect::all_dialects_for_language(Language::Mandarin);
        assert_experimental_only(Language::Mandarin, mandarin);
    }

    #[test]
    fn visible_dialects_list_southeast_asian_variants_only_when_experimental() {
        assert_experimental_only(
            Language::Vietnamese,
            vec![
                Dialect::VietnameseNorthern,
                Dialect::VietnameseCentral,
                Dialect::VietnameseSouthern,
            ],
        );
        assert_experimental_only(
            Language::Thai,
            vec![
                Dialect::ThaiCentral,
                Dialect::ThaiNorthern,
                Dialect::ThaiIsan,
                Dialect::ThaiSouthern,
            ],
        );
    }

    #[test]
    fn visible_dialects_list_portuguese_variants_only_when_experimental() {
        assert_experimental_only(
            Language::Portuguese,
            vec![Dialect::PortugueseEuropean, Dialect::PortugueseBrazilian],
        );
    }

    #[test]
    fn passwords_mismatch_only_when_both_filled_and_different() {
        assert!(passwords_mismatch("a", "b"));
        assert!(!passwords_mismatch("a", "a"));
        assert!(!passwords_mismatch("", "b"));
        assert!(!passwords_mismatch("a", ""));
    }

    #[test]
    fn submit_hint_names_the_mismatch_else_asks_for_all_fields() {
        assert_eq!(submit_hint("a", "b"), "Passwords must match.");
        assert_eq!(
            submit_hint("a", ""),
            "Please fill in all fields to continue."
        );
    }

    #[test]
    fn dialect_prompt_asks_for_a_language_first() {
        assert_eq!(dialect_prompt(None), "Select a language first");
        assert_eq!(dialect_prompt(Some(Language::Persian)), "Select Dialect");
    }

    fn registration() -> Registration {
        Registration {
            username: "user".to_string(),
            email: "user@example.com".to_string(),
            password: "secret".to_string(),
            password_confirm: "secret".to_string(),
            invite_code: "invite".to_string(),
            language: Some(Language::Persian),
            dialect: Some(Dialect::PersianTajik),
            level: LanguageLevel::Cefr(CefrLevel::B1),
            gender: UserGender::Female,
            show_experimental: true,
        }
    }

    #[test]
    fn can_submit_requires_every_field_matching_passwords_and_a_dialect() {
        assert!(can_submit(&registration()));
        let blank = |update: fn(&mut Registration)| {
            let mut r = registration();
            update(&mut r);
            can_submit(&r)
        };
        assert!(!blank(|r| r.username.clear()));
        assert!(!blank(|r| r.email.clear()));
        assert!(!blank(|r| r.password.clear()));
        assert!(!blank(|r| r.invite_code.clear()));
        assert!(!blank(|r| r.password_confirm = "other".to_string()));
        assert!(!blank(|r| r.language = None));
        assert!(!blank(|r| r.dialect = None));
    }

    #[test]
    fn initial_settings_carry_the_selections_only_when_complete() {
        let settings = initial_settings(&registration()).unwrap();
        assert_eq!(settings.language, Language::Persian);
        assert_eq!(settings.dialect, Dialect::PersianTajik);
        assert_eq!(settings.level, LanguageLevel::Cefr(CefrLevel::B1));
        assert_eq!(settings.gender, UserGender::Female);
        assert!(settings.show_experimental_dialects);
        let mut incomplete = registration();
        incomplete.dialect = None;
        assert!(initial_settings(&incomplete).is_none());
    }

    #[test]
    fn credentials_are_username_email_password_and_invite_code() {
        let expected = ("user", "user@example.com", "secret", "invite");
        let (username, email, password, invite_code) = credentials(&registration());
        assert_eq!(
            (username.as_str(), email.as_str()),
            (expected.0, expected.1)
        );
        assert_eq!(
            (password.as_str(), invite_code.as_str()),
            (expected.2, expected.3)
        );
    }

    #[test]
    fn gender_from_value_maps_every_option_value() {
        assert_eq!(gender_from_value("male"), Some(UserGender::Male));
        assert_eq!(gender_from_value("female"), Some(UserGender::Female));
        assert_eq!(gender_from_value("nonbinary"), Some(UserGender::NonBinary));
        assert_eq!(gender_from_value("other"), None);
    }
}
