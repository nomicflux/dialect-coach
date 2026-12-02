use crate::app::app_state::{ActivityOperation, ActivityUi};
use crate::components::learning_goals_panel::render_goals_list;
use crate::components::{message_bubble::font_class, ruby_text::render_text_with_ruby};
use dialect_coach_shared::{ActivitySnapshot, LanguageOption};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct ActivityControlProps {
    pub activity: Option<ActivitySnapshot>,
    pub language_option: Option<LanguageOption>,
    pub state: ActivityUi,
    pub on_start: Callback<()>,
    pub on_expand: Callback<bool>,
    pub on_edit: Callback<()>,
    pub on_end: Callback<()>,
    pub on_retry_open: Callback<()>,
    pub on_retry_check: Callback<()>,
}

#[function_component(ActivityControl)]
pub fn activity_control(props: &ActivityControlProps) -> Html {
    let Some(activity) = props.activity.as_ref().filter(|s| s.is_active()) else {
        return render_launch(props);
    };
    let expanded = props.state.expanded;
    let on_expand = props.on_expand.clone();
    let toggle = Callback::from(move |_| on_expand.emit(!expanded));
    html! {
        <section class={classes!("activity-control", font_class(&props.language_option))} aria-label="Activity">
            <div class="activity-row">
                <button type="button" class={classes!("activity-title", expanded.then_some("expanded"))} onclick={toggle} aria-expanded={expanded.to_string()} aria-controls="activity-body">
                    <span aria-hidden="true">{if expanded { "▾ " } else { "▸ " }}</span>{render_text_with_ruby(&activity.definition.title)}
                </button>
                {render_count(&activity_progress(activity, &props.state))}
                <button type="button" aria-label="End activity" onclick={props.on_end.reform(|_| ())}>{"End"}</button>
            </div>
            if expanded { {render_body(activity, props)} }
        </section>
    }
}

fn render_launch(props: &ActivityControlProps) -> Html {
    let state = &props.state;
    html! {
        <div class="activity-launch">
            <button id="activity-start" type="button" class="btn btn--secondary" onclick={props.on_start.reform(|_| ())} aria-haspopup="dialog">{"Start activity"}</button>
            if state.busy == Some(ActivityOperation::Generate) { <span role="status">{"Creating activity…"}</span> }
            if state.error == Some(ActivityOperation::Generate) { <span role="status">{"Couldn't create activity"}</span> }
        </div>
    }
}

fn render_count(progress: &ActivityProgress) -> Html {
    let counted = progress.error.is_empty() && progress.total > 0;
    let label = if counted {
        format!(
            "{} of {} activity goals achieved",
            progress.completed, progress.total
        )
    } else {
        activity_status(progress)
    };
    html! {
        <span class={classes!("activity-count", progress.checking.then_some("pending"))} role="status" aria-label={label} aria-busy={progress.checking.to_string()}>
            {activity_status(progress)}
            if counted { <span class="activity-count-word">{" goals"}</span> }
        </span>
    }
}

fn activity_status(progress: &ActivityProgress) -> String {
    if !progress.error.is_empty() {
        progress.error.to_string()
    } else if progress.total == 0 {
        "No goals".into()
    } else {
        format!("{}/{}", progress.completed, progress.total)
    }
}

fn render_body(activity: &ActivitySnapshot, props: &ActivityControlProps) -> Html {
    let definition = &activity.definition;
    html! {
        <div id="activity-body" class="activity-body">
            <p dir="auto" data-activity-id={definition.activity_id.to_string()}>{render_text_with_ruby(&definition.learner_brief)}</p>
            {render_activity_feedback(activity, &props.state, props.on_retry_open.clone(), props.on_retry_check.clone())}
            {render_goals_list(&definition.goals, None, None, true, Some(definition.activity_id))}
            <div class="form-buttons">
                <button id="activity-edit" type="button" class="btn btn--secondary" onclick={props.on_edit.reform(|_| ())}>{"Edit goals"}</button>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ActivityCreateFormProps {
    pub state: ActivityUi,
    pub on_generate: Callback<String>,
    pub on_description: Callback<String>,
}

#[function_component(ActivityCreateForm)]
pub fn activity_create_form(props: &ActivityCreateFormProps) -> Html {
    let busy = props.state.busy.is_some();
    let generate = props.on_generate.clone();
    let description = props.state.description.clone();
    let onsubmit = Callback::from(move |event: SubmitEvent| {
        event.prevent_default();
        if !busy {
            generate.emit(description.clone());
        }
    });
    let change = props.on_description.clone();
    let oninput = Callback::from(move |event: InputEvent| {
        if let Some(input) = event.target_dyn_into::<web_sys::HtmlTextAreaElement>() {
            change.emit(input.value());
        }
    });
    html! {
        <form class="plan-generator" {onsubmit}>
            <div class="panel-field">
                <label for="activity-description">{"Description (optional)"}</label>
                <textarea id="activity-description" class="generator-textarea" rows="3" value={props.state.description.clone()} {oninput} disabled={busy} aria-describedby="activity-description-help" />
                <div id="activity-description-help" class="field-help">{"Leave blank to generate a random activity based on this conversation and your settings."}</div>
            </div>
            if props.state.error == Some(ActivityOperation::Generate) {
                <div class="error-message" role="alert">{"Couldn't create activity. Try again."}</div>
            }
            <div class="form-buttons">
                <button type="submit" class="btn btn--primary" disabled={busy}>{if busy { "Creating activity…" } else { "Start activity" }}</button>
            </div>
        </form>
    }
}

struct ActivityProgress {
    completed: usize,
    total: usize,
    error: &'static str,
    checking: bool,
}

fn activity_progress(activity: &ActivitySnapshot, state: &ActivityUi) -> ActivityProgress {
    let total = activity.definition.goals.len();
    ActivityProgress {
        completed: activity
            .definition
            .goals
            .iter()
            .filter(|g| g.completed == Some(true))
            .count(),
        total,
        error: match state.error {
            Some(ActivityOperation::Open) => "Opening failed",
            Some(ActivityOperation::Check) if total > 0 => "Check failed",
            _ => "",
        },
        checking: total > 0
            && matches!(
                state.busy,
                Some(ActivityOperation::Check | ActivityOperation::Chat)
            ),
    }
}

pub(super) fn render_activity_feedback(
    activity: &ActivitySnapshot,
    state: &ActivityUi,
    retry_open: Callback<()>,
    retry_check: Callback<()>,
) -> Html {
    let progress = activity_progress(activity, state);
    html! { <div class="activity-feedback">
        if !progress.error.is_empty() { <p>{progress.error}</p> }
        if progress.error == "Check failed" { <p class="activity-stale">{"Previous results await a fresh check."}</p> }
        if progress.total == 0 { <p>{"No activity goals"}</p> }
        if progress.total > 0 && progress.completed == progress.total && progress.error.is_empty() { <p>{"All goals achieved"}</p> }
        if progress.error == "Opening failed" { <button type="button" class="btn btn--secondary" onclick={retry_open.reform(|_| ())} disabled={state.busy.is_some()}>{"Retry opening"}</button> }
        if progress.error == "Check failed" { <button type="button" class="btn btn--secondary" onclick={retry_check.reform(|_| ())} disabled={state.busy.is_some()}>{"Retry check"}</button> }
    </div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_current_goals_hide_obsolete_check_failure() {
        let activity = ActivitySnapshot::new(dialect_coach_shared::ActivityDefinition {
            activity_id: uuid::Uuid::new_v4(),
            title: "Task".into(),
            shared_context: "Context".into(),
            learner_brief: "Brief".into(),
            partner_brief: "Hidden".into(),
            goals: vec![],
        });
        let state = ActivityUi {
            error: Some(ActivityOperation::Check),
            busy: Some(ActivityOperation::Chat),
            ..ActivityUi::default()
        };
        let progress = activity_progress(&activity, &state);
        assert_eq!(progress.total, 0);
        assert!(progress.error.is_empty());
        assert!(!progress.checking);
    }

    #[test]
    fn awaiting_chat_reply_and_standalone_check_are_both_pending() {
        let activity = ActivitySnapshot::new(dialect_coach_shared::ActivityDefinition {
            activity_id: uuid::Uuid::new_v4(),
            title: "Task".into(),
            shared_context: "Context".into(),
            learner_brief: "Brief".into(),
            partner_brief: "Hidden".into(),
            goals: vec![dialect_coach_shared::LearningGoal {
                goal: "Greet".into(),
                dialect: dialect_coach_shared::Dialect::ArabicEgyptian,
                completed: None,
            }],
        });
        let busy = |op| ActivityUi {
            busy: Some(op),
            ..ActivityUi::default()
        };
        assert!(activity_progress(&activity, &busy(ActivityOperation::Chat)).checking);
        assert!(activity_progress(&activity, &busy(ActivityOperation::Check)).checking);
    }

    #[test]
    fn status_keeps_count_text_while_pending() {
        let progress = |error, checking| ActivityProgress {
            completed: 2,
            total: 3,
            error,
            checking,
        };
        assert_eq!(activity_status(&progress("", true)), "2/3");
        assert_eq!(activity_status(&progress("", false)), "2/3");
        assert_eq!(
            activity_status(&progress("Check failed", false)),
            "Check failed"
        );
        let none = ActivityProgress {
            total: 0,
            ..progress("", false)
        };
        assert_eq!(activity_status(&none), "No goals");
    }
}
